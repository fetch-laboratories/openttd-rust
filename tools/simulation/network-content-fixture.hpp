/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * @file network-content-fixture.hpp The candidate's HTTP callback table (`http.rs`) and survey
 * transmitter (`network_survey.rs`) by the original's names. The survey is Rust's;
 * `content_protocol-console.cpp` still exercises them (#736), and `windows-abi.cpp` includes
 * the table definitions.
 */
#ifndef NETWORK_CONTENT_FIXTURE_HPP
#define NETWORK_CONTENT_FIXTURE_HPP
#include "rust/byte_span_ffi.h"
#include "rust/string_services.h"
#include <cstddef>
#include <cstdint>
#include <string_view>

/** Callback for when the HTTP handler has something to tell us. */
struct HTTPCallback {
	virtual void OnFailure() = 0;
	virtual void OnReceiveData(const char *data, size_t length) = 0;
	virtual bool IsCancelled() const = 0;
	virtual ~HTTPCallback() = default;
};

#include "abi-table-http.h"

extern "C" {
void openttd_rust_http_connect(const OpenTTDHttpCallbackServices *, OpenTTDByteSpan uri, HTTPCallback *, OpenTTDByteSpan data) noexcept;
void openttd_rust_network_survey_transmit(uint8_t reason, bool blocking) noexcept;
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
