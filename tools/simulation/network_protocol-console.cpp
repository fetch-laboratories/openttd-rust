/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_protocol-console.cpp Loopback observation after production packet decryption, also in the games of admin-protocol and coordinator-protocol. */
#include "stdafx.h"
#include "3rdparty/fmt/ranges.h"
#include "command_func.h"
#include "company_cmd.h"
#include "company_base.h"
#include "console_internal.h"
#include "console_func.h"
#include "core/random_func.hpp"
#include "core/string_consumer.hpp"
#include "map_func.h"
#include "network/network.h"
#include "network/network_func.h"
#include "network/network_internal.h"
#ifndef WITH_RUST
#include "network/network_client.h"
#include "network/network_server.h"
#endif
#include "querystring_gui.h"
#include "road_cmd.h"
#include "settings_type.h"
#include "signs_cmd.h"
#include "terraform_cmd.h"
#include "timer/timer.h"
#include "timer/timer_game_realtime.h"
#include "timer/timer_game_tick.h"
#include "timer/timer_window.h"
#include "vehicle_base.h"
#include "vehicle_cmd.h"
#include "viewport_func.h"
#include "window_func.h"
#include "window_gui.h"
#include "widgets/misc_widget.h"
#include "table/strings.h"
#include "clock-step.hpp"
#include "resolver-order.hpp"
#include <atomic>
#include <fstream>
#include <sstream>
#include <thread>
#include <utility>

static bool armed, held_map, saved, awaiting_key, posted;
static uint connections;
static uint64_t stop_tick, hold_tick;

/** Block this thread until the scenario writes to its FIFO. */
static void AwaitRelease(const std::string &fifo)
{
	std::ifstream release(fifo);
	std::string line;
	if (!std::getline(release, line) || line != "release") std::abort();
}

/** Log a packet that a socket of the game received, and hold the map's last one where the file hold-map asks for it. */
static void ObservePacket(uint32_t client_id, std::span<const uint8_t> payload)
{
	if (payload.empty()) return;
	if (payload[0] == PACKET_SERVER_MAP_DATA) {
		/* The builds compress differently, so the bytes themselves are not compared. */
		fmt::print(stderr, "NET574 data {} {}\n", client_id, payload.size() - 1);
		return;
	}
	std::string hex;
	for (auto byte : payload) fmt::format_to(std::back_inserter(hex), "{:02x}", byte);
	fmt::print(stderr, "NET574 packet {} {} {} {} {}\n", _network_server, client_id, _frame_counter, payload[0], hex);
	if (!held_map && payload[0] == PACKET_SERVER_MAP_DONE && std::ifstream("hold-map").good()) {
		held_map = true;
		/* The peer keeps receiving commands while this joiner awaits its map completion. */
		AwaitRelease("map-release");
	}
}

#ifdef WITH_RUST
/** Observe each packet before its handler runs (native_test_support.rs). */
extern "C" void openttd_test_observe_game_packets(void (*)(uint32_t client_id, const uint8_t *data, size_t size) noexcept) noexcept;
extern "C" void openttd_test_observe_background_loops(void (*)() noexcept) noexcept;
static void ObserveGamePackets()
{
	openttd_test_observe_background_loops([]() noexcept { LoopEnded(); });
	openttd_test_observe_game_packets([](uint32_t client_id, const uint8_t *data, size_t size) noexcept { ObservePacket(client_id, {data, size}); });
}
#else
extern "C" std::unique_ptr<Packet> __real__ZN23NetworkTCPSocketHandler13ReceivePacketEv(NetworkTCPSocketHandler *);
extern "C" std::unique_ptr<Packet> __wrap__ZN23NetworkTCPSocketHandler13ReceivePacketEv(NetworkTCPSocketHandler *socket)
{
	auto packet = __real__ZN23NetworkTCPSocketHandler13ReceivePacketEv(socket);
	/* An admin's socket has deleted itself where it closed instead of giving a packet. */
	if (packet == nullptr) return packet;
	if (auto *game = dynamic_cast<NetworkGameSocketHandler *>(socket); game != nullptr) {
		Packet copy(*packet);
		std::vector<uint8_t> payload(copy.RemainingBytesToTransfer());
		for (auto &byte : payload) byte = copy.Recv_uint8();
		ObservePacket(game->client_id, payload);
	}
	return packet;
}
static void ObserveGamePackets() {}
#endif

/** The callback of the commands that this console posts, before it runs. */
static void ObserveCallback(Commands cmd, const CommandCost &result, TileIndex tile)
{
	if (cmd == CMD_PLACE_SIGN) {
		/* This client alone leaves the sequence of random numbers, in the frame of its command where that ends with a comparison: it must
		 * lose its sync there. A number drawn too many is not enough: it is one step along the same sequence, and how many the frame draws
		 * after it depends on their values, so that a frame which draws one fewer ends in the server's state. */
		const bool due = _sync_frame == _frame_counter;
		if (due) _random.state[0] = ~_random.state[0];
		fmt::print(stderr, "NET574 drew {} {}\n", _frame_counter, due);
		return;
	}
	fmt::print(stderr, "NET574 callback {} {} {} {} {}\n", _network_own_client_id, cmd, result.Succeeded(), result.GetCost(), tile.base());
}

#ifdef WITH_RUST
/** Observe each callback before it runs (native_test_support.rs). */
extern "C" void openttd_test_observe_callbacks(void (*)(uint8_t callback, Commands cmd, const OpenTTDCommandCost *result, uint32_t tile) noexcept) noexcept;
static void ObserveCallbacks()
{
	openttd_test_observe_callbacks([](uint8_t callback, Commands cmd, const OpenTTDCommandCost *result, uint32_t tile) noexcept {
		if (callback == GetNetworkCallbackIndex(CcPlaySound_CONSTRUCTION_OTHER)) ObserveCallback(cmd, CommandCost::ScalarsOnly(*result), TileIndex{tile});
	});
}
#else
extern "C" void __real__Z30CcPlaySound_CONSTRUCTION_OTHER8CommandsRK11CommandCostN10StrongType7TypedefIj12TileIndexTagJNS3_7CompareENS3_7IntegerENS3_10CompatibleIiEENS8_IlEEEEE(Commands, const CommandCost &, TileIndex);
extern "C" void __wrap__Z30CcPlaySound_CONSTRUCTION_OTHER8CommandsRK11CommandCostN10StrongType7TypedefIj12TileIndexTagJNS3_7CompareENS3_7IntegerENS3_10CompatibleIiEENS8_IlEEEEE(Commands cmd, const CommandCost &result, TileIndex tile)
{
	ObserveCallback(cmd, result, tile);
	__real__Z30CcPlaySound_CONSTRUCTION_OTHER8CommandsRK11CommandCostN10StrongType7TypedefIj12TileIndexTagJNS3_7CompareENS3_7IntegerENS3_10CompatibleIiEENS8_IlEEEEE(cmd, result, tile);
}
static void ObserveCallbacks() {}
#endif

static std::atomic<bool> save_held;

/**
 * Hold a save thread before its body where the file hold-save asks for it, once for each such file.
 * The nth held save has the FIFO save-n-release to itself: the writer of one may still be open when the next is held.
 */
extern "C" int __real_pthread_setname_np(pthread_t, const char *);
extern "C" int __wrap_pthread_setname_np(pthread_t thread, const char *name)
{
	int result = __real_pthread_setname_np(thread, name);
	if (std::string_view(name) == "ottd:savegame" && std::remove("hold-save") == 0) {
		static std::atomic<uint> held_saves = 0;
		save_held = true;
		fmt::print(stderr, "NET574 save held\n");
		AwaitRelease(fmt::format("save-{}-release", ++held_saves));
		save_held = false;
	}
	return result;
}

/* A game that waits for a held save has cancelled it: PacketWriter::Destroy clears the socket before WaitTillSaved. */
#ifdef WITH_RUST
extern "C" int __real_pthread_join(pthread_t, void **);
extern "C" int __wrap_pthread_join(pthread_t thread, void **value)
{
	if (save_held) fmt::print(stderr, "NET574 save awaited\n");
	return __real_pthread_join(thread, value);
}
#else
extern "C" void __real__ZNSt6thread4joinEv(std::thread *);
extern "C" void __wrap__ZNSt6thread4joinEv(std::thread *thread)
{
	if (save_held) fmt::print(stderr, "NET574 save awaited\n");
	__real__ZNSt6thread4joinEv(thread);
}
#endif

/** Whether the company's allow list holds the key. */
static bool CompanyAllows(const Company *c, std::string_view key)
{
#ifdef WITH_RUST
	return c->AllowsPublicKey(key);
#else
	return c->allow_list.Contains(key);
#endif
}

/** A client builds with "build SIGN VEHICLE DEPOT CLEAR...": the last command of each clear place alone reports back. */
static void PostConstruction(std::istringstream args)
{
	uint32_t bus, depot, clear;
	std::string sign;
	if (!(args >> sign >> bus >> depot >> clear) || !Vehicle::IsValidID(bus) || !IsValidTile(depot)) std::abort();
	do {
		const TileIndex tile{clear};
		if (!IsValidTile(tile) || TileX(tile) + 3 >= Map::SizeX() || TileY(tile) + 3 >= Map::SizeY()) std::abort();
		Command<CMD_CLONE_VEHICLE>::Post(STR_NULL, TileIndex{depot}, VehicleID(bus), true);
		Command<CMD_PLACE_SIGN>::Post(STR_NULL, tile, sign);
		Command<CMD_TERRAFORM_LAND>::Post(STR_NULL, tile + TileDiffXY(3, 3), SLOPE_N, true);
		Command<CMD_BUILD_ROAD_DEPOT>::Post(STR_NULL, CcPlaySound_CONSTRUCTION_OTHER, tile, ROADTYPE_ROAD, DIAGDIR_NE);
	} while (args >> clear);
	if (!args.eof()) std::abort();
	posted = true;
}

/** Answer the dialog that asks for the server's password: its text, and a click on its button. */
static void GivePassword(std::string_view password)
{
	Window *w = FindWindowByClass(WC_QUERY_STRING);
	if (w == nullptr) std::abort();
	w->querystrings[WID_QS_TEXT]->text.Assign(password);
	w->OnClick({}, WID_QS_OK, 1);
}

static void RunControl()
{
	if (!armed) return;
	/* GameLoop runs this timer before NetworkGameLoop, whose NetworkSend writes what the client posted. So the commands of
	 * one pass are in the socket when the timer runs in the next one, and not before. */
	if (std::exchange(posted, false)) fmt::print(stderr, "NET574 sent\n");
	if (awaiting_key && CompanyAllows(Company::Get(CompanyID{0}), std::getenv("OPENTTD_PROTOCOL_KEY"))) {
		awaiting_key = false;
		fmt::print(stderr, "NET574 allowed\n");
	}
	std::ifstream trigger("trigger.txt");
	std::string action;
	if (!std::getline(trigger, action)) return;
	trigger.close();
	std::remove("trigger.txt");
	if (action == "issue") {
		for (uint i = 0; i < 24; i++) Command<CMD_RENAME_PRESIDENT>::Post(STR_NULL, CcPlaySound_CONSTRUCTION_OTHER, fmt::format("Protocol574_{}", i));
	} else if (action.starts_with("build ")) {
		PostConstruction(std::istringstream(action.substr(6)));
	} else if (action.starts_with("password ")) {
		GivePassword(std::string_view(action).substr(9));
	} else if (action == "draw") {
		Command<CMD_PLACE_SIGN>::Post(STR_NULL, CcPlaySound_CONSTRUCTION_OTHER, TileXY(1, 1), "Draw574");
	} else {
		IConsoleCmdExec(action);
	}
	fmt::print(stderr, "NET574 action {}\n", action);
}
static IntervalTimer<TimerGameRealtime> control_timer({std::chrono::milliseconds{1}, TimerGameRealtime::ALWAYS}, [](auto) { RunControl(); });
/* The game's clocks stand still in the menu, where a client waits for its map. */
static IntervalTimer<TimerWindow> menu_timer(std::chrono::milliseconds{1}, [](auto) { if (_game_mode == GM_MENU) RunControl(); });

static IntervalTimer<TimerGameTick> stop_timer({TimerGameTick::NONE, 1}, [](auto) {
	if (!armed || saved || !_networking || (!_network_server && !MyClient::IsConnected()) || TimerGameTick::counter < stop_tick) return;
	saved = true;
	/* Equal local camera inputs retain the full VIEW chunk comparison. */
	auto *window = GetMainWindow();
	assert(window != nullptr && window->viewport != nullptr);
	window->viewport->scrollpos_x = window->viewport->scrollpos_y = 0;
	IConsoleCmdExec("save stop");
	fmt::print(stderr, "NET574 saved {} {} {}\n", TimerGameTick::counter, _random.state[0], _random.state[1]);
});

/* A client says which frames end with a comparison of its random state: it makes one where a sync packet for the frame waits,
 * and none in the menu, where both counters stand still once its connection has closed.
 * The server stops inside two live ticks, unpaused: its next loop receives what the clients sent meanwhile before it distributes. */
static IntervalTimer<TimerGameTick> live_timer({TimerGameTick::NONE, 1}, [](auto) {
	static uint holds = 0;
	if (!armed || hold_tick == 0) return;
	if (_networking && !_network_server && _sync_frame == _frame_counter) fmt::print(stderr, "NET574 compares {}\n", _frame_counter);
	if (!_network_server || holds == 2 || TimerGameTick::counter != hold_tick + 4 * holds) return;
	fmt::print(stderr, "NET574 held {} {}\n", TimerGameTick::counter, _frame_counter);
	AwaitRelease(fmt::format("tick-{}-release", ++holds));
});

static bool ProtocolCommand(std::span<std::string_view> argv)
{
	if (argv.size() != 2) return false;
	if (argv[0] == "talk574") {
		auto stats = NetworkGetCompanyStats();
		for (const Company *c : Company::Iterate()) {
			std::string line = fmt::format("stats {}:", c->index);
			for (uint count : stats[c->index].num_vehicle) fmt::format_to(std::back_inserter(line), " {}", count);
			for (uint count : stats[c->index].num_station) fmt::format_to(std::back_inserter(line), " {}", count);
			IConsolePrint(CC_INFO, "{}", line);
		}
		return true;
	}
	armed = true;
	stop_tick = ParseInteger<uint64_t>(std::getenv("OPENTTD_PROTOCOL_STOP")).value();
	if (const char *hold = std::getenv("OPENTTD_PROTOCOL_HOLD"); hold != nullptr) hold_tick = ParseInteger<uint64_t>(hold).value();
	if (_network_server) {
		_settings_client.network.commands_per_frame = 1;
		_settings_client.network.commands_per_frame_server = 1;
		_settings_client.network.frame_freq = 0;
		Backup<CompanyID> current(_current_company, CompanyID{0});
		Command<CMD_COMPANY_ALLOW_LIST_CTRL>::Post(STR_NULL, CALCA_ADD, std::string(std::getenv("OPENTTD_PROTOCOL_KEY")));
		awaiting_key = true;
	}
	fmt::print(stderr, "NET574 ready {} {} {} {}\n", argv[1], ++connections, _network_own_client_id, TimerGameTick::counter);
	return true;
}

/** Run the command of "step574 SECONDS [COMMAND...]", then step the clock. */
static bool StepCommand(std::span<std::string_view> argv)
{
	if (argv.size() < 2) return false;
	if (argv.size() > 2) IConsoleCmdExec(fmt::format("{}", fmt::join(argv.subspan(2), " ")));
	StepClock(ParseInteger<int64_t>(argv[1]).value());
	return true;
}

extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	ObserveGamePackets();
	ObserveCallbacks();
	IConsole::CmdRegister("network574", ProtocolCommand);
	IConsole::CmdRegister("step574", StepCommand);
	IConsole::CmdRegister("talk574", ProtocolCommand);
}
