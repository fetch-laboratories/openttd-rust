/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_connection.cpp Admission behavior at the native packet boundary. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../network/core/packet.h"
#include "../network/core/tcp.h"
#include "../network/core/tcp_game.h"
#include "../network/network_crypto_internal.h"
#include "../network/network_func.h"
#include "../settings_type.h"
#include "../string_func.h"
#include "../console_internal.h"
#include "../rust/network_dispatch_ffi.h"
#include "../rust/network_frame_table.h"
#include "abi-table-network_connection.h"
#include "abi-table-network_dispatch.h"
#include "../rust/session_native.hpp"

/** Connect the socket within this machine to a peer that has sent these bytes and stays (native_test_support.rs). */
extern "C" void openttd_test_tcp_receive(OpenTTDNetworkTCPSocketHandler *socket, OpenTTDByteSpan bytes) noexcept;

/** Let the socket receive the packet: production framing, dispatch and cleanup run. */
static void SendToFixture(OpenTTDNetworkTCPSocketHandler &socket, Packet &source)
{
	source.PrepareToSend();
	openttd_test_tcp_receive(&socket, {source.Record()->data, source.Size()});
}

/** The console command `exec`, which throws: no game registers its own in this program. */
static bool ThrowingExec(std::span<std::string_view>) { throw 574; }

TEST_CASE("Network ack - console exception stops before token consumption")
{
	IConsole::CmdRegister("exec", ThrowingExec);
	auto network = GetRustNetworkFrameServices();
	NetworkTCPSocketHandler socket;
	Packet packet(&socket, PACKET_CLIENT_ACK);
	packet.Send_uint32(GetRustNetworkFrameState().frame_counter);
	OpenTTDSessionServices session = GetRustSessionServices();
	OpenTTDNetworkGameSocket game{};
	game.status = 8; // Server STATUS_PRE_ACTIVE.
	game.role = 1;
	game.base = &socket.handler;
	game.tcp = &socket;
	OpenTTDNetworkSocketSync sync{};
	game.sync = &sync;
	sync.receive_limit = COMPAT_MTU;
	sync.last_frame = 123;
	sync.last_frame_server = 456;
	OpenTTDSessionFrame frame;
	SendToFixture(socket, packet);
	CHECK(openttd_rust_network_receive_packets(&session, &network, &game, &frame) == 0);
	CHECK_FALSE(socket.HasClientQuit()); // Reading the missing token would mark it so.
	CHECK(game.status == 9); // Server STATUS_ACTIVE.
	CHECK(sync.last_token_frame == GetRustNetworkFrameState().frame_counter);
	CHECK(sync.last_frame == 123);
	CHECK(sync.last_frame_server == 456);
	CHECK_THROWS_AS(frame.Rethrow(), int);
}

TEST_CASE("Network authentication - server adapters report usability and the active method name")
{
	/* #736/#730: the server handler's CanBeUsed and GetName adapters, which network_admin.cpp's secure
	 * join reaches. Expectations are the original's `usable` and `state` results in auth/endpoints-oracle.txt. */
	struct Password : NetworkAuthenticationPasswordProvider {
		std::string_view GetPassword() const override { return "password"; }
	} password;
	struct Keys : NetworkAuthenticationAuthorizedKeyHandler {
		bool CanBeUsed() const override { return true; }
		bool IsAllowed(std::string_view) const override { return false; }
	} keys;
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
}

/* What throws nothing is a Rust test (network_dispatch.rs). */
TEST_CASE("Network game receive - encrypted dispatch preserves consumption and native unwind")
{
	NetworkSocketHandler handshake;
	/* #658: the key-exchange-only handlers come from the production factories with a one-method mask. */
	X25519SecretKey client_secret{};
	client_secret[0] = 1;
	std::string client_secret_text = FormatArrayAsHex(client_secret), client_public_text;
	auto client_handler = NetworkAuthenticationClientHandler::Create({}, client_secret_text, client_public_text);
	auto server_handler = NetworkAuthenticationServerHandler::Create(nullptr, nullptr, NetworkAuthenticationMethodMask{NetworkAuthenticationMethod::X25519_KeyExchangeOnly});
	auto &client_auth = *client_handler;
	auto &server_auth = *server_handler;
	Packet request(&handshake, PacketType{});
	server_auth.SendRequest(request);
	request.PrepareToSend(); REQUIRE(request.PrepareToRead()); request.Recv_uint8();
	REQUIRE(client_auth.ReceiveRequest(request) == NetworkAuthenticationClientHandler::RequestResult::ReadyForResponse);
	Packet response(&handshake, PacketType{});
	REQUIRE(client_auth.SendResponse(response));
	response.PrepareToSend(); REQUIRE(response.PrepareToRead()); response.Recv_uint8();
	REQUIRE(server_auth.ReceiveResponse(response) == NetworkAuthenticationServerHandler::ResponseResult::Authenticated);
	Packet enable(&handshake, PacketType{});
	server_auth.SendEnableEncryption(enable);
	enable.PrepareToSend(); REQUIRE(enable.PrepareToRead()); enable.Recv_uint8();
	REQUIRE(client_auth.ReceiveEnableEncryption(enable));

	IConsole::CmdRegister("exec", ThrowingExec);
	RustBytesAssign(_settings_client.network.rcon_password, "574");
	NetworkSocketHandler sender;
	class ReceivingSocket : public NetworkGameSocketHandler {
	public:
		ReceivingSocket() : NetworkGameSocketHandler(INVALID_SOCKET, 1) {}
		NetworkRecvStatus CloseConnection(NetworkRecvStatus result) override { return result; }
	} receiver;
	sender.EnableEncryption(nullptr, server_auth.CreateServerToClientEncryptionHandler());
	receiver.EnableEncryption(client_auth.CreateServerToClientEncryptionHandler(), nullptr);
	Packet source(&sender, PACKET_CLIENT_RCON);
	source.Send_string("574");
	source.Send_string("exec");
	SendToFixture(receiver, source);

	receiver.client_id = static_cast<ClientID>(574);
	auto &game = static_cast<OpenTTDNetworkGameSocket &>(receiver);
	game.status = 9; // Server STATUS_ACTIVE.
	game.last_packet_ns = 77;
	game.sync->receive_limit = 100;
	/* The receiver is no socket of the server's pool, which holds the key of a client. */
	auto connection = GetRustNetworkConnectionServices();
	connection.peer_public_key = [](void *) noexcept { return OpenTTDByteSpan{}; };
	auto network = GetRustNetworkFrameServices();
	network.connection = &connection;
	OpenTTDSessionFrame frame;
	CHECK(openttd_rust_network_receive_packets(&GetRustSessionServices(), &network, &game, &frame) == 0);
	CHECK_THROWS_AS(frame.Rethrow(), int);
	/* The exception skips the end of the console's redirection. */
	CHECK(_redirect_console_to_client == receiver.client_id);
	_redirect_console_to_client = INVALID_CLIENT_ID;
	CHECK(game.last_packet_ns != 77);
	CHECK(game.sync->receive_limit == 72);
	CHECK_FALSE(receiver.HasClientQuit());
	CHECK(receiver.IsConnected());
}
