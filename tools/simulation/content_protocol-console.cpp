/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file content_protocol-console.cpp Content client steps, callbacks and state against a local server. */
#include "stdafx.h"
#include "3rdparty/fmt/ranges.h"
#include "console_internal.h"
#include "core/string_consumer.hpp"
#include "network/core/http.h"
#include "network/network_content.h"
#include "network/network_func.h"
#include "network/network_survey.h"
#include "settings_type.h"
#include "timer/timer_manager.h"
#include "timer/timer_window.h"
#include <chrono>
#include <condition_variable>
#include <cstdlib>
#include <fstream>
#include <mutex>
#include <netdb.h>
#include <thread>

static std::string Hex(std::string_view text)
{
	std::string out = text.empty() ? "-" : "";
	for (unsigned char c : text) out += fmt::format("{:02x}", c);
	return out;
}

static std::string Dump(const ContentInfo &ci)
{
	std::string deps, tags;
	for (ContentID d : ci.dependencies) deps += fmt::format("{},", d);
	for (const std::string &tag : ci.tags) tags += Hex(tag) + ",";
	std::string md5;
	for (uint8_t b : ci.md5sum) md5 += fmt::format("{:02x}", b);
	return fmt::format("{} type={} state={} upgrade={} size={} uid={:08x} md5={} name={} version={} url={} desc={} file={} deps={} tags={}",
		ci.id, static_cast<int>(ci.type), static_cast<int>(ci.state), ci.upgrade, ci.filesize, ci.unique_id, md5,
		Hex(ci.name), Hex(ci.version), Hex(ci.url), Hex(ci.description), Hex(ci.filename), deps, tags);
}

enum Event : uint8_t { CONNECT, FAIL, DISCONNECT, INFO, PROGRESS, COMPLETE, EVENTS };
static const std::string_view EVENT_NAMES[EVENTS] = {"connect", "fail", "disconnect", "info", "progress", "complete"};
static int _events[EVENTS];
/* Each wait counts events since the previous wait on that event or the last mark. */
static int _seen[EVENTS];

struct ProbeCallback : ContentCallback {
	void OnConnect(bool success) override
	{
		_events[success ? CONNECT : FAIL]++;
		fmt::print(stderr, "CONTENT event connect {}\n", success);
	}
	void OnDisconnect() override
	{
		_events[DISCONNECT]++;
		fmt::print(stderr, "CONTENT event disconnect\n");
	}
	void OnReceiveContentInfo(const ContentInfo &ci) override
	{
		_events[INFO]++;
		fmt::print(stderr, "CONTENT event info {}\n", Dump(ci));
	}
	void OnDownloadProgress(const ContentInfo &ci, int bytes) override
	{
		_events[PROGRESS]++;
		/* HTTP chunk sizes follow transport segmentation; only the stream's failure marker is ordered. */
		fmt::print(stderr, "CONTENT progress {} {}\n", ci.id, bytes);
		if (bytes < 0) fmt::print(stderr, "CONTENT event progress-failed {}\n", ci.id);
	}
	void OnDownloadComplete(ContentID cid) override
	{
		_events[COMPLETE]++;
		fmt::print(stderr, "CONTENT event complete {}\n", cid);
	}
};

/* TCPConnecter::CheckActivity stores Status::Resolving after it has started the resolver
 * thread. A resolver that finishes first has its Status::Connecting overwritten, and the
 * connecter never connects (#693). The game thread stores inside NetworkBackgroundLoop,
 * so a resolver waits here until a call that ended after it started. */
static std::mutex _pump_mutex;
static std::condition_variable _pump_ended;
static uint64_t _pumps; ///< Ended NetworkBackgroundLoop calls, under the mutex.
static const std::thread::id _game_thread = std::this_thread::get_id();

extern "C" int __real_getaddrinfo(const char *, const char *, const addrinfo *, addrinfo **);
extern "C" int __wrap_getaddrinfo(const char *node, const char *service, const addrinfo *hints, addrinfo **res)
{
	if (std::this_thread::get_id() != _game_thread) {
		/* Bounded, as a connecter's destructor joins its resolver on the game thread. */
		std::unique_lock lock(_pump_mutex);
		bool ordered = _pump_ended.wait_for(lock, std::chrono::seconds(2), [entered = _pumps]() { return _pumps > entered; });
		fmt::print(stderr, "RESOLVE {}\n", ordered ? "ordered" : "expired");
	}
	return __real_getaddrinfo(node, service, hints, res);
}

static void Pump()
{
	NetworkBackgroundLoop();
	{
		std::lock_guard lock(_pump_mutex);
		_pumps++;
	}
	_pump_ended.notify_all();
#ifdef WITH_RUST
	openttd_rust_window_elapsed(10);
#else
	TimerManager<TimerWindow>::Elapsed(std::chrono::milliseconds(10));
#endif
	std::this_thread::sleep_for(std::chrono::milliseconds(10));
}

static bool Wait(std::string_view name, int count, int timeout_ms)
{
	size_t event = 0;
	while (event < EVENTS && EVENT_NAMES[event] != name) event++;
	if (event == EVENTS) return false;
	auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(timeout_ms);
	while (_events[event] - _seen[event] < count && std::chrono::steady_clock::now() < end) Pump();
	fmt::print(stderr, "CONTENT {} {} {}\n", _events[event] - _seen[event] >= count ? "waited" : "timeout", name, count);
	_seen[event] = _events[event];
	return true;
}

static void Idle(int ms)
{
	auto end = std::chrono::steady_clock::now() + std::chrono::milliseconds(ms);
	while (std::chrono::steady_clock::now() < end) Pump();
}

static ContentID Id(std::string_view text)
{
	return ParseInteger<ContentID>(text).value_or(INVALID_CONTENT_ID);
}

static const ContentInfo *Find(ContentID id)
{
	for (const ContentInfo &ci : _network_content_client.Info()) {
		if (ci.id == id) return &ci;
	}
	return nullptr;
}

/** Parse "type:uid:md5hex" stubs for the external-ID requests. */
static std::unique_ptr<ContentInfo> Stub(std::string_view text)
{
	auto ci = std::make_unique<ContentInfo>();
	auto first = text.find(':'), second = text.rfind(':');
	ci->type = static_cast<ContentType>(ParseInteger<uint>(text.substr(0, first)).value_or(0));
	ci->unique_id = ParseInteger<uint32_t>(text.substr(first + 1, second - first - 1), 16).value_or(0);
	std::string_view md5 = text.substr(second + 1);
	for (size_t i = 0; i < ci->md5sum.size() && 2 * i + 1 < md5.size(); i++) {
		ci->md5sum[i] = ParseInteger<uint8_t>(md5.substr(2 * i, 2), 16).value_or(0);
	}
	return ci;
}

/** One transfer through the C++ callback; chunk sizes follow transport segmentation, so only the total is printed. */
struct FetchCallback : HTTPCallback {
	size_t total = 0;
	std::string end;
	void OnFailure() override { this->end += "failed"; }
#ifdef WITH_RUST
	void OnReceiveData(const char *data, size_t length) override
#else
	void OnReceiveData(std::unique_ptr<char[]> data, size_t length) override
#endif
	{
		this->total += length;
		if (data == nullptr) this->end += "done";
	}
	bool IsCancelled() const override { return false; }
};

static std::string Environment(const char *name)
{
	const char *value = std::getenv(name);
	return value == nullptr ? "" : value;
}

/** Fetch a path from the server whose address the scenario gives under this name. */
static void Fetch(std::string_view server, std::string_view path, std::string_view data)
{
	static std::vector<std::unique_ptr<FetchCallback>> callbacks; // A request may outlive a wait that ends early.
	FetchCallback &callback = *callbacks.emplace_back(std::make_unique<FetchCallback>());
	NetworkHTTPSocketHandler::Connect(Environment(fmt::format("CONTENT_PROBE_{}", server).c_str()) + std::string(path), &callback, std::string(data));
	auto end = std::chrono::steady_clock::now() + std::chrono::seconds(15);
	while (callback.end.empty() && std::chrono::steady_clock::now() < end) Pump();
	fmt::print(stderr, "CONTENT fetched {} {} {}\n", path, callback.end.empty() ? "timeout" : callback.end, callback.total);
}

/** The game's answer to each case of address/cases.txt, in the form of its lines. */
static void AddressCases()
{
	std::ifstream file(Environment("CONTENT_PROBE_CASES"));
	for (std::string line; std::getline(file, line);) {
		if (line.starts_with('#')) continue;
		std::vector<std::string> f;
		size_t start = 0, end;
		do {
			end = line.find('|', start);
			f.push_back(line.substr(start, end - start));
			start = end + 1;
		} while (end != std::string::npos);
		uint16_t port = ParseInteger<uint16_t>(f[2]).value_or(0);
		if (f[0] == "address") {
			auto address = [&] { return NetworkAddress(f[1], port); };
			fmt::print(stderr, "ADDRESS address|{}|{}|{}|{}|{}|{}|{}|{}\n", f[1], f[2], f[3], address().GetAddressAsString(), address().GetAddressAsString(false),
				address().GetHostname(), address().GetPort(), address().IsInNetmask(f[3]) ? 1 : 0);
		} else {
			CompanyID company(7);
			ServerAddress server = ServerAddress::Parse(f[1], port, &company);
			fmt::print(stderr, "ADDRESS server|{}|{}|{}|{}|{}\n", f[1], f[2], static_cast<int>(server.type), server.connection_string, company.base());
		}
	}
}

/** Lookups and netmasks whose answers depend on this machine's interfaces. */
static void AddressLookups()
{
	for (std::string_view host : {"::1", "::1.2.3.4", "2001:db8::ab", "fe80::1%lo", "[::1]", "::ffff:1.2.3.4"}) {
		NetworkAddress address(host, 80);
		const sockaddr_storage *storage = address.GetAddress();
		int length = address.GetAddressLength();
		fmt::print(stderr, "CONTENT lookup {} {} {} {}\n", host, length, address.IsFamily(AF_INET6), address.GetAddressAsString());
		if (length == 0) continue;
		fmt::print(stderr, "CONTENT printed {}\n", NetworkAddress(reinterpret_cast<const sockaddr *>(storage), length).GetAddressAsString());
		for (std::string_view mask : {"::/1", "::1", "::/64", "::/127", "2001:db8::/32", "2001:db8::/33", "fe80::/10", "8000::/1", "1.2.3.4"}) {
			fmt::print(stderr, "CONTENT masked {} {} {}\n", host, mask, address.IsInNetmask(mask));
		}
	}
	/* No name server is asked for a label over 63 characters. */
	NetworkAddress unknown(std::string(70, 'x'), 80);
	fmt::print(stderr, "CONTENT unknown {} {}\n", unknown.GetAddressLength(), unknown.IsFamily(AF_INET));
}

/** Listen on addresses of this machine, twice, and on two that must fail. */
static void AddressListen(int socktype)
{
	SocketList sockets;
	for (const std::string &host : {std::string("127.0.0.1"), std::string("127.0.0.1"), std::string("::1"), std::string("192.0.2.1"), std::string(70, 'x')}) {
		NetworkAddress(host, 0).Listen(socktype, &sockets);
	}
	SOCKET last = INVALID_SOCKET;
	for (auto &s : sockets) {
		NetworkAddress bound = NetworkAddress::GetSockAddress(s.first);
		int reuse = 0, only = -1;
		socklen_t length = sizeof(int);
		getsockopt(s.first, SOL_SOCKET, SO_REUSEPORT, &reuse, &length);
		getsockopt(s.first, IPPROTO_IPV6, IPV6_V6ONLY, &only, &length);
		fmt::print(stderr, "CONTENT listening {} {} {} ordered={} port={} reuse={} only={} family={}\n", NetworkAddress::SocketTypeAsString(socktype),
			s.second.GetAddressAsString(), bound.GetHostname(), s.first > last, bound.GetPort() != 0, reuse, only, NetworkAddress::AddressFamilyAsString(s.second.GetAddress()->ss_family));
		last = s.first;
	}
	for (auto &s : sockets) closesocket(s.first);
	sockets.clear();
}

static bool ContentProbe(std::span<std::string_view> args)
{
	static ProbeCallback probe;
	if (args.size() < 2) return false;
	std::string_view op = args[1];
	fmt::print(stderr, "CONTENT step {}\n", fmt::join(args.subspan(1), " "));
	if (op == "listen") {
		_network_content_client.AddCallback(&probe);
	} else if (op == "wait" && args.size() == 4) {
		return Wait(args[2], ParseInteger<int>(args[3]).value_or(0), 10000);
	} else if (op == "mark") {
		std::copy(std::begin(_events), std::end(_events), std::begin(_seen));
	} else if (op == "idle" && args.size() == 3) {
		Idle(ParseInteger<int>(args[2]).value_or(0));
	} else if (op == "update" && args.size() == 3) {
		_network_content_client.RequestContentList(static_cast<ContentType>(ParseInteger<uint>(args[2]).value_or(0)));
	} else if (op == "ids") {
		std::vector<ContentID> ids;
		for (auto arg : args.subspan(2)) ids.push_back(Id(arg));
		_network_content_client.RequestContentList(ids);
	} else if (op == "extid" && args.size() >= 3) {
		ContentVector cv;
		for (auto arg : args.subspan(3)) cv.push_back(Stub(arg));
		_network_content_client.RequestContentList(&cv, args[2] == "1");
		for (const auto &ci : cv) fmt::print(stderr, "CONTENT kept {}\n", ci == nullptr ? std::string("moved") : Dump(*ci));
	} else if (op == "select" && args.size() == 3) {
		_network_content_client.Select(Id(args[2]));
	} else if (op == "unselect" && args.size() == 3) {
		_network_content_client.Unselect(Id(args[2]));
	} else if (op == "toggle" && args.size() == 3) {
		if (const ContentInfo *ci = Find(Id(args[2])); ci != nullptr) _network_content_client.ToggleSelectedState(*ci);
	} else if (op == "selectall") {
		_network_content_client.SelectAll();
	} else if (op == "upgrade") {
		_network_content_client.SelectUpgrade();
	} else if (op == "unselectall") {
		_network_content_client.UnselectAll();
	} else if (op == "tree" && args.size() == 3) {
		const ContentInfo *ci = Find(Id(args[2]));
		if (ci == nullptr) return false;
		ConstContentVector tree;
		_network_content_client.ReverseLookupTreeDependency(tree, ci);
		std::string ids;
		for (const ContentInfo *t : tree) ids += fmt::format(" {}", t->id);
		fmt::print(stderr, "CONTENT tree {}:{}\n", ci->id, ids);
	} else if (op == "state") {
		for (const ContentInfo &ci : _network_content_client.Info()) fmt::print(stderr, "CONTENT state {}\n", Dump(ci));
		fmt::print(stderr, "CONTENT state-end\n");
	} else if (op == "download" && args.size() == 3) {
		uint files, bytes;
		_network_content_client.DownloadSelectedContent(files, bytes, args[2] == "1");
		fmt::print(stderr, "CONTENT downloading {} {}\n", files, bytes);
	} else if (op == "cancel") {
		_network_content_client.Cancel();
	} else if (op == "close") {
		_network_content_client.CloseConnection();
	} else if (op == "connect") {
		_network_content_client.Connect();
	} else if (op == "fetch" && (args.size() == 4 || args.size() == 5)) {
		Fetch(args[2], args[3], args.size() == 5 ? args[4] : std::string_view{});
	} else if (op == "survey") {
		_settings_client.network.participate_survey = PS_YES;
		_survey.Transmit(NetworkSurveyHandler::Reason::EXIT, true);
	} else if (op == "addresses") {
		AddressCases();
		AddressLookups();
		AddressListen(SOCK_STREAM);
		AddressListen(SOCK_DGRAM);
	} else if (op == "clear") {
		_network_content_client.Clear();
	} else {
		return false;
	}
	return true;
}

extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("content_probe", ContentProbe);
}
