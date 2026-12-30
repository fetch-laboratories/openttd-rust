/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_connection.cpp Admission behavior at the native packet boundary. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../network/core/core.h"
#include "../network/core/packet.h"
#include "../network/core/tcp_game.h"
#include "../network/network_crypto_internal.h"
#include "../network/network_func.h"
#include "../network/network.h"
#include "../console_internal.h"
#include "../core/backup_type.hpp"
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
	NetworkSocketHandler sender;
	Packet packet(&sender, PACKET_CLIENT_ACK);
	packet.Send_uint32(GetRustNetworkFrameState().frame_counter);
	packet.PrepareToSend();
	OpenTTDSessionFrame frame;
	uint32_t fields[6];
	openttd_test_client_catches_up(&GetRustSessionServices(), &GetRustNetworkFrameServices(), &frame, {packet.Record()->data, packet.Size()}, &fields);
	const auto [result, status, has_quit, last_token_frame, last_frame, last_frame_server] = fields;
	CHECK(result == 0);
	CHECK(has_quit == 0); // Reading the missing token would mark it so.
	CHECK(status == 9); // Server STATUS_ACTIVE.
	CHECK(last_token_frame == GetRustNetworkFrameState().frame_counter);
	CHECK(last_frame == 123);
	CHECK(last_frame_server == 456);
	CHECK_THROWS_AS(frame.Rethrow(), int);
}

TEST_CASE("Network authentication - server adapters report usability and the active method name")
{
	/* #736/#730: the server handler's CanBeUsed and GetName adapters, which network_admin.cpp's secure
	 * join reaches. Expectations are the original's `usable` and `state` results in auth/endpoints-oracle.txt. */
	RustVector<uint8_t> password{};
	NetworkAuthorizedKeys keys{};
	RustBytesAssign(password, "password");
	REQUIRE(keys.Add("no key"));
	struct Case { bool password, keys; uint16_t mask; bool usable; std::string_view name; };
	const Case cases[]{
		{false, false, 7, true, "X25519-KeyExchangeOnly-server"}, // no-password
		{true, true, 7, true, "X25519-AuthorizedKey-server"}, // key-before-password
		{true, true, 0, false, "Unknown"}, // no-supported-methods
		{true, true, 2, true, "X25519-PAKE-server"}, // only-password-supported
	};
	for (const auto &test : cases) {
		auto server = NetworkAuthenticationServerHandler::Create(test.password ? &password : nullptr, test.keys ? &keys : nullptr, NetworkAuthenticationMethodMask(test.mask));
		CHECK(server->CanBeUsed() == test.usable);
		CHECK(server->GetName() == test.name);
	}
	RustBytesAssign(password, {});
	keys.Remove("no key");
}
