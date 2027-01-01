/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * @file network-content-fixture.hpp The candidate's content client (`network_content.rs`),
 * HTTP callback table (`http.rs`), and survey transmitter (`network_survey.rs`) by the original's
 * names. All production windows and the survey are Rust's; `content_protocol-console.cpp` still
 * exercises them (#736), and `windows-abi.cpp` includes the table definitions.
 */
#ifndef NETWORK_CONTENT_FIXTURE_HPP
#define NETWORK_CONTENT_FIXTURE_HPP
#include "network/core/config.h"
#include "network/core/tcp_content_type.h"
#include "rust/byte_span_ffi.h"
#include "rust/string_services.h"
#include <algorithm>
#include <array>
#include <cstddef>
#include <cstdint>
#include <memory>
#include <ranges>
#include <span>
#include <string_view>
#include <vector>

/** Callback for when the HTTP handler has something to tell us. */
struct HTTPCallback {
	virtual void OnFailure() = 0;
	virtual void OnReceiveData(const char *data, size_t length) = 0;
	virtual bool IsCancelled() const = 0;
	virtual ~HTTPCallback() = default;
};

/** Callbacks for notifying others about incoming content data. */
struct ContentCallback {
	virtual void OnConnect([[maybe_unused]] bool success) {}
	virtual void OnDisconnect() {}
	virtual void OnReceiveContentInfo([[maybe_unused]] const ContentInfo &ci) {}
	virtual void OnDownloadProgress([[maybe_unused]] const ContentInfo &ci, [[maybe_unused]] int bytes) {}
	virtual void OnDownloadComplete([[maybe_unused]] ContentID cid) {}
	virtual ~ContentCallback() = default;
};

#include "abi-table-http.h"
#include "abi-table-network_content.h"

extern "C" {
void openttd_rust_content_info_delete(ContentInfo *info) noexcept;
ContentInfo *openttd_rust_content_info_new() noexcept;

void openttd_rust_content_bind(const OpenTTDContentServices *) noexcept;
void openttd_rust_content_add_callback(ContentCallback *) noexcept;
void openttd_rust_content_cancel() noexcept;
void openttd_rust_content_clear() noexcept;
void openttd_rust_content_close() noexcept;
void openttd_rust_content_connect() noexcept;
void openttd_rust_content_download(uint32_t *files, uint32_t *bytes, bool fallback) noexcept;
ContentInfo *const *openttd_rust_content_infos(size_t *count) noexcept;
void openttd_rust_content_remove_callback(ContentCallback *) noexcept;
void openttd_rust_content_request_ids(const ContentID *ids, size_t count) noexcept;
void openttd_rust_content_request_type(uint8_t type) noexcept;
void openttd_rust_content_request_vector(ContentInfo **infos, size_t count, bool send_md5sum) noexcept;
void openttd_rust_content_select(ContentID) noexcept;
void openttd_rust_content_select_all() noexcept;
void openttd_rust_content_select_upgrade() noexcept;
void openttd_rust_content_toggle(const ContentInfo *) noexcept;
void openttd_rust_content_tree(void *tree, const ContentInfo *child, void (*push)(void *, const ContentInfo *) noexcept) noexcept;
void openttd_rust_content_unselect(ContentID) noexcept;
void openttd_rust_content_unselect_all() noexcept;

void openttd_rust_http_connect(const OpenTTDHttpCallbackServices *, OpenTTDByteSpan uri, HTTPCallback *, OpenTTDByteSpan data) noexcept;
void openttd_rust_network_survey_transmit(uint8_t reason, bool blocking) noexcept;
}

/** Frees a content info Rust made. */
struct ContentInfoDeleter {
	void operator()(ContentInfo *ci) const noexcept { openttd_rust_content_info_delete(ci); }
};
using ContentInfoPtr = std::unique_ptr<ContentInfo, ContentInfoDeleter>;
using ContentVector = std::vector<ContentInfoPtr>;
using ConstContentVector = std::vector<const ContentInfo *>;

inline ContentInfoPtr MakeContentInfo() { return ContentInfoPtr(openttd_rust_content_info_new()); }

inline const OpenTTDContentServices &GetRustContentServices() noexcept
{
	static const OpenTTDContentServices services{
		.complete = [](ContentCallback *cb, ContentID cid) noexcept { cb->OnDownloadComplete(cid); },
		.connect = [](ContentCallback *cb, bool success) noexcept { cb->OnConnect(success); },
		.disconnect = [](ContentCallback *cb) noexcept { cb->OnDisconnect(); },
		.progress = [](ContentCallback *cb, const ContentInfo *ci, int bytes) noexcept { cb->OnDownloadProgress(*ci, bytes); },
		.receive = [](ContentCallback *cb, const ContentInfo *ci) noexcept { cb->OnReceiveContentInfo(*ci); },
	};
	return services;
}

inline const OpenTTDHttpCallbackServices &GetRustHttpCallbackServices() noexcept
{
	static const OpenTTDHttpCallbackServices services{
		.is_cancelled = [](const HTTPCallback *callback) noexcept -> uint8_t { return callback->IsCancelled(); },
		.on_failure = [](HTTPCallback *callback) noexcept { callback->OnFailure(); },
		.on_receive_data = [](HTTPCallback *callback, const uint8_t *data, size_t length) noexcept { callback->OnReceiveData(reinterpret_cast<const char *>(data), length); },
	};
	return services;
}

/** The content client, whose state is Rust's (`network_content.rs`), for `content_protocol-console.cpp`. */
class ClientNetworkContentSocketHandler {
public:
	static void Connect() { openttd_rust_content_connect(); }
	static void CloseConnection() { openttd_rust_content_close(); }
	static void Cancel() { openttd_rust_content_cancel(); }

	static void RequestContentList(ContentType type) { openttd_rust_content_request_type(type); }
	static void RequestContentList(std::span<const ContentID> content_ids) { openttd_rust_content_request_ids(content_ids.data(), content_ids.size()); }

	static void RequestContentList(ContentVector *cv, bool send_md5sum = true)
	{
		if (cv == nullptr) return;

		std::array<ContentInfo *, NETWORK_MAX_GRF_COUNT> infos;
		const size_t count = std::min(cv->size(), infos.size());
		for (size_t i = 0; i < count; i++) infos[i] = (*cv)[i].get();
		openttd_rust_content_request_vector(infos.data(), count, send_md5sum);
		for (size_t i = 0; i < count; i++) {
			if (infos[i] == nullptr) static_cast<void>((*cv)[i].release());
		}
	}

	static void DownloadSelectedContent(uint &files, uint &bytes, bool fallback = false)
	{
		files = bytes = 0;
		openttd_rust_content_download(&files, &bytes, fallback);
	}

	static void Select(ContentID cid) { openttd_rust_content_select(cid); }
	static void Unselect(ContentID cid) { openttd_rust_content_unselect(cid); }
	static void SelectAll() { openttd_rust_content_select_all(); }
	static void SelectUpgrade() { openttd_rust_content_select_upgrade(); }
	static void UnselectAll() { openttd_rust_content_unselect_all(); }
	static void ToggleSelectedState(const ContentInfo &ci) { openttd_rust_content_toggle(&ci); }

	static void ReverseLookupTreeDependency(ConstContentVector &tree, const ContentInfo *child)
	{
		openttd_rust_content_tree(&tree, child, [](void *tree, const ContentInfo *ci) noexcept { static_cast<ConstContentVector *>(tree)->push_back(ci); });
	}

	static auto Info()
	{
		size_t count = 0;
		ContentInfo *const *infos = openttd_rust_content_infos(&count);
		return std::span(infos, count) | std::views::transform([](const ContentInfo *ci) -> const ContentInfo & { return *ci; });
	}

	static void Clear() { openttd_rust_content_clear(); }

	static void AddCallback(ContentCallback *cb)
	{
		[[maybe_unused]] static const bool bound = (openttd_rust_content_bind(&GetRustContentServices()), true);
		openttd_rust_content_add_callback(cb);
	}
	static void RemoveCallback(ContentCallback *cb) { openttd_rust_content_remove_callback(cb); }
};

inline constexpr ClientNetworkContentSocketHandler _network_content_client;

/** Base socket handler for HTTP traffic; Rust (`http.rs`) has the clients. */
class NetworkHTTPSocketHandler {
public:
	static void Connect(std::string_view uri, HTTPCallback *callback, std::string_view data)
	{
		openttd_rust_http_connect(&GetRustHttpCallbackServices(), RustByteSpan(uri), callback, RustByteSpan(data));
	}
};

/** Survey handler face for `content_protocol-console.cpp`; Rust (`network_survey.rs`) owns the survey. */
class NetworkSurveyHandler {
public:
	enum class Reason : uint8_t {
		PREVIEW,
		LEAVE,
		EXIT,
		CRASH,
	};

	static void Transmit(Reason reason, bool blocking = false)
	{
		openttd_rust_network_survey_transmit(static_cast<uint8_t>(reason), blocking);
	}
};

inline constexpr NetworkSurveyHandler _survey{};

#endif /* NETWORK_CONTENT_FIXTURE_HPP */
