/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_connection.cpp Admission behavior at the native packet boundary. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../network/core/tcp_game.h"
#include "../network/network_func.h"
#include "../network/network.h"
#include "../console_internal.h"
#include "../core/backup_type.hpp"
#include "../core/bitmath_func.hpp"
#include "../rust/network_frame_ffi.h"
#include "../rust/owned_bytes.h"
#include "../rust/session_native.hpp"

/** Have a client of the server, which is catching up, receive these bytes: production framing, dispatch and cleanup run (native_test_support.rs). */
extern "C" void openttd_test_client_catches_up(const OpenTTDSessionServices *session, const OpenTTDNetworkFrameServices *network, OpenTTDSessionFrame *frame, OpenTTDByteSpan bytes, uint32_t (*fields)[6]) noexcept;

/** The console command `exec`, which throws: no game registers its own in this program. */
static bool ThrowingExec(std::span<std::string_view>) { throw 574; }

TEST_CASE("Network ack - console exception stops before token consumption")
{
	AutoRestoreBackup server(_network_server, true); // The deletion of the client's socket is the server's.
	IConsole::CmdRegister("exec", ThrowingExec);
	/* The size, the type and the frame, without the token. */
	const uint32_t frame_counter = GetRustNetworkFrameState().frame_counter;
	const std::array<uint8_t, 7> packet{7, 0, PACKET_CLIENT_ACK, static_cast<uint8_t>(GB(frame_counter, 0, 8)), static_cast<uint8_t>(GB(frame_counter, 8, 8)), static_cast<uint8_t>(GB(frame_counter, 16, 8)), static_cast<uint8_t>(GB(frame_counter, 24, 8))};
	OpenTTDSessionFrame frame;
	uint32_t fields[6];
	openttd_test_client_catches_up(&GetRustSessionServices(), &GetRustNetworkFrameServices(), &frame, {packet.data(), packet.size()}, &fields);
	const auto [result, status, has_quit, last_token_frame, last_frame, last_frame_server] = fields;
	CHECK(result == 0);
	CHECK(has_quit == 0); // Reading the missing token would mark it so.
	CHECK(status == 9); // Server STATUS_ACTIVE.
	CHECK(last_token_frame == GetRustNetworkFrameState().frame_counter);
	CHECK(last_frame == 123);
	CHECK(last_frame_server == 456);
	CHECK_THROWS_AS(frame.Rethrow(), int);
}
