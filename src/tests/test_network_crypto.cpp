/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file test_network_crypto.cpp Tests for network related crypto functions. */

#include "../stdafx.h"

#include "../3rdparty/catch2/catch.hpp"

#include "../core/format.hpp"
#include "../network/network_crypto_internal.h"
#include "../network/core/packet.h"
#include "../string_func.h"

#include "../safeguards.h"

/* The length of the hexadecimal representation of a X25519 key must fit in the key length. */
static_assert(NETWORK_SECRET_KEY_LENGTH >= X25519_KEY_SIZE * 2 + 1);
static_assert(NETWORK_PUBLIC_KEY_LENGTH >= X25519_KEY_SIZE * 2 + 1);

class MockNetworkSocketHandler : public NetworkSocketHandler {
public:
	MockNetworkSocketHandler(OpenTTDAuthStream *receive = nullptr, OpenTTDAuthStream *send = nullptr) { this->EnableEncryption(receive, send); }
};

static MockNetworkSocketHandler mock_socket_handler;

static std::tuple<Packet, bool> CreatePacketForReading(Packet &source, MockNetworkSocketHandler *socket_handler)
{
	source.PrepareToSend();

	Packet dest(socket_handler, COMPAT_MTU, source.Size());

	auto transfer_in = [&source](std::span<uint8_t> dest_data) {
		auto transfer_out = [&dest_data](std::span<const uint8_t> source_data) {
			std::ranges::copy(source_data, dest_data.begin());
			return source_data.size();
		};
		return source.TransferOutWithLimit(transfer_out, dest_data.size());
	};
	dest.TransferIn(transfer_in);

	bool valid = dest.PrepareToRead();
	dest.Recv_uint8(); // Ignore the type
	return { dest, valid };
}

class TestPasswordRequestHandler : public NetworkAuthenticationPasswordRequestHandler {
private:
	std::string password;
public:
	TestPasswordRequestHandler(std::string &password) : password(password) {}
	void SendResponse() override {}
	void AskUserForPassword(std::shared_ptr<NetworkAuthenticationPasswordRequest> request) override { request->Reply(this->password); }
};

static void TestAuthentication(NetworkAuthenticationServerHandler &server, NetworkAuthenticationClientHandler &client,
		NetworkAuthenticationServerHandler::ResponseResult expected_response_result,
		NetworkAuthenticationClientHandler::RequestResult expected_request_result)
{
	Packet request(&mock_socket_handler, PacketType{});
	server.SendRequest(request);

	bool valid;
	std::tie(request, valid) = CreatePacketForReading(request, &mock_socket_handler);
	CHECK(valid);
	CHECK(client.ReceiveRequest(request) == expected_request_result);

	Packet response(&mock_socket_handler, PacketType{});
	client.SendResponse(response);

	std::tie(response, valid) = CreatePacketForReading(response, &mock_socket_handler);
	CHECK(valid);
	CHECK(server.ReceiveResponse(response) == expected_response_result);
}


/* The single-method handlers are reached through the production factories with a one-method mask. */
static std::unique_ptr<NetworkAuthenticationClientHandler> CreateClient(const X25519SecretKey &secret_key, std::shared_ptr<NetworkAuthenticationPasswordRequestHandler> password_handler = {})
{
	std::string secret_key_str = FormatArrayAsHex(secret_key);
	std::string public_key_str;
	return NetworkAuthenticationClientHandler::Create(std::move(password_handler), secret_key_str, public_key_str);
}

TEST_CASE("Authentication_KeyExchangeOnly")
{
	auto server = NetworkAuthenticationServerHandler::Create(nullptr, nullptr, NetworkAuthenticationMethodMask{NetworkAuthenticationMethod::X25519_KeyExchangeOnly});
	auto client = CreateClient(X25519SecretKey::CreateRandom());

	TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::Authenticated, NetworkAuthenticationClientHandler::RequestResult::ReadyForResponse);
}


/** A view of \a text without capacity, so that nothing in it is Rust's to free. */
static RustVector<uint8_t> BorrowedText(std::string_view text)
{
	return {reinterpret_cast<const uint8_t *>(text.data()), text.size(), 0};
}

static void TestAuthenticationPAKE(std::string server_password, std::string client_password,
		NetworkAuthenticationServerHandler::ResponseResult expected_response_result)
{
	const RustVector<uint8_t> server_password_view = BorrowedText(server_password);
	NetworkAuthenticationDefaultPasswordProvider server_password_provider(server_password_view);
	auto server = NetworkAuthenticationServerHandler::Create(&server_password_provider, nullptr, NetworkAuthenticationMethodMask{NetworkAuthenticationMethod::X25519_PAKE});
	auto client = CreateClient(X25519SecretKey::CreateRandom(), std::make_shared<TestPasswordRequestHandler>(client_password));

	TestAuthentication(*server, *client, expected_response_result, NetworkAuthenticationClientHandler::RequestResult::AwaitUserInput);
}

TEST_CASE("Authentication_PAKE")
{
	SECTION("Correct password") {
		TestAuthenticationPAKE("sikrit", "sikrit", NetworkAuthenticationServerHandler::ResponseResult::Authenticated);
	}

	/* "Empty password" is in the Rust auth tests: the factory never offers PAKE without a password. */

	SECTION("Wrong password") {
		TestAuthenticationPAKE("sikrit", "secret", NetworkAuthenticationServerHandler::ResponseResult::NotAuthenticated);
	}
}


static void TestAuthenticationAuthorizedKey(const X25519SecretKey &client_secret_key, const X25519PublicKey &server_expected_public_key,
		NetworkAuthenticationServerHandler::ResponseResult expected_response_result)
{
	const std::string authorized_key = FormatArrayAsHex(server_expected_public_key);
	const RustVector<uint8_t> authorized_key_view = BorrowedText(authorized_key);
	const NetworkAuthorizedKeys authorized_keys{{&authorized_key_view, 1, 0}};

	NetworkAuthenticationDefaultAuthorizedKeyHandler authorized_key_handler(authorized_keys);
	auto server = NetworkAuthenticationServerHandler::Create(nullptr, &authorized_key_handler, NetworkAuthenticationMethodMask{NetworkAuthenticationMethod::X25519_AuthorizedKey});
	auto client = CreateClient(client_secret_key);

	TestAuthentication(*server, *client, expected_response_result, NetworkAuthenticationClientHandler::RequestResult::ReadyForResponse);
}

TEST_CASE("Authentication_AuthorizedKey")
{
	auto client_secret_key = X25519SecretKey::CreateRandom();
	auto valid_client_public_key = client_secret_key.CreatePublicKey();
	auto invalid_client_public_key = X25519SecretKey::CreateRandom().CreatePublicKey();

	SECTION("Correct public key") {
		TestAuthenticationAuthorizedKey(client_secret_key, valid_client_public_key, NetworkAuthenticationServerHandler::ResponseResult::Authenticated);
	}

	SECTION("Incorrect public key") {
		TestAuthenticationAuthorizedKey(client_secret_key, invalid_client_public_key, NetworkAuthenticationServerHandler::ResponseResult::NotAuthenticated);
	}
}


TEST_CASE("Authentication_Combined")
{
	auto client_secret_key = X25519SecretKey::CreateRandom();
	std::string client_secret_key_str = FormatArrayAsHex(client_secret_key);
	auto client_public_key = client_secret_key.CreatePublicKey();
	std::string client_public_key_str = FormatArrayAsHex(client_public_key);

	const std::string valid_key = client_public_key_str;
	const RustVector<uint8_t> valid_key_view = BorrowedText(valid_key);
	const NetworkAuthorizedKeys valid_authorized_keys{{&valid_key_view, 1, 0}};
	NetworkAuthenticationDefaultAuthorizedKeyHandler valid_authorized_key_handler(valid_authorized_keys);

	const RustVector<uint8_t> invalid_key_view = BorrowedText("not-a-valid-authorized-key");
	const NetworkAuthorizedKeys invalid_authorized_keys{{&invalid_key_view, 1, 0}};
	NetworkAuthenticationDefaultAuthorizedKeyHandler invalid_authorized_key_handler(invalid_authorized_keys);

	const NetworkAuthorizedKeys no_authorized_keys{};
	NetworkAuthenticationDefaultAuthorizedKeyHandler no_authorized_key_handler(no_authorized_keys);

	const RustVector<uint8_t> no_password{};
	NetworkAuthenticationDefaultPasswordProvider no_password_provider(no_password);
	std::string valid_password = "sikrit";
	const RustVector<uint8_t> valid_password_view = BorrowedText(valid_password);
	NetworkAuthenticationDefaultPasswordProvider valid_password_provider(valid_password_view);
	const RustVector<uint8_t> invalid_password = BorrowedText("secret");
	NetworkAuthenticationDefaultPasswordProvider invalid_password_provider(invalid_password);

	auto client = NetworkAuthenticationClientHandler::Create(std::make_shared<TestPasswordRequestHandler>(valid_password), client_secret_key_str, client_public_key_str);

	SECTION("Invalid authorized keys, invalid password") {
		auto server = NetworkAuthenticationServerHandler::Create(&invalid_password_provider, &invalid_authorized_key_handler);

		TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::RetryNextMethod, NetworkAuthenticationClientHandler::RequestResult::ReadyForResponse);
		TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::NotAuthenticated, NetworkAuthenticationClientHandler::RequestResult::AwaitUserInput);
	}

	SECTION("Invalid authorized keys, valid password") {
		auto server = NetworkAuthenticationServerHandler::Create(&valid_password_provider, &invalid_authorized_key_handler);

		TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::RetryNextMethod, NetworkAuthenticationClientHandler::RequestResult::ReadyForResponse);
		TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::Authenticated, NetworkAuthenticationClientHandler::RequestResult::AwaitUserInput);
	}

	SECTION("Valid authorized keys, valid password") {
		auto server = NetworkAuthenticationServerHandler::Create(&valid_password_provider, &valid_authorized_key_handler);

		TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::Authenticated, NetworkAuthenticationClientHandler::RequestResult::ReadyForResponse);
	}

	SECTION("No authorized keys, invalid password") {
		auto server = NetworkAuthenticationServerHandler::Create(&invalid_password_provider, &no_authorized_key_handler);

		TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::NotAuthenticated, NetworkAuthenticationClientHandler::RequestResult::AwaitUserInput);
	}

	SECTION("No authorized keys, valid password") {
		auto server = NetworkAuthenticationServerHandler::Create(&valid_password_provider, &no_authorized_key_handler);

		TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::Authenticated, NetworkAuthenticationClientHandler::RequestResult::AwaitUserInput);
	}

	SECTION("No authorized keys, no password") {
		auto server = NetworkAuthenticationServerHandler::Create(&no_password_provider, &no_authorized_key_handler);

		TestAuthentication(*server, *client, NetworkAuthenticationServerHandler::ResponseResult::Authenticated, NetworkAuthenticationClientHandler::RequestResult::ReadyForResponse);
	}
}


static void CheckEncryption(MockNetworkSocketHandler *sending_socket_handler, MockNetworkSocketHandler *receiving_socket_handler)
{
	PacketType sent_packet_type{ 1 };
	uint64_t sent_value = 0x1234567890ABCDEF;
	std::set<PacketType> encrypted_packet_types;

	for (int i = 0; i < 10; i++) {
		Packet request(sending_socket_handler, sent_packet_type);
		request.Send_uint64(sent_value);

		auto [response, valid] = CreatePacketForReading(request, receiving_socket_handler);
		CHECK(valid);
		/* The packet is little-endian: the low half comes first. */
		uint64_t received_value = response.Recv_uint32();
		received_value |= static_cast<uint64_t>(response.Recv_uint32()) << 32;
		CHECK(received_value == sent_value);

		encrypted_packet_types.insert(request.GetPacketType());
	}
	/*
	 * Check whether it looks like encryption has happened. This is done by checking the value
	 * of the packet type after encryption. If after a few iterations more than one encrypted
	 * value has been seen, then we know that some type of encryption/scrambling is happening.
	 *
	 * Technically this check could fail erroneously when 16 subsequent encryptions yield the
	 * same encrypted packet type. However, with encryption that byte should have random value
	 * value, so the chance of this happening are tiny given enough iterations.
	 * Roughly in the order of 2**((iterations - 1) * 8), which with 10 iterations is in the
	 * one-in-sextillion (10**21) order of magnitude.
	 */
	CHECK(encrypted_packet_types.size() != 1);

}

TEST_CASE("Encryption handling")
{
	auto server_handler = NetworkAuthenticationServerHandler::Create(nullptr, nullptr, NetworkAuthenticationMethodMask{NetworkAuthenticationMethod::X25519_KeyExchangeOnly});
	auto client_handler = CreateClient(X25519SecretKey::CreateRandom());
	auto &server = *server_handler;
	auto &client = *client_handler;

	TestAuthentication(server, client, NetworkAuthenticationServerHandler::ResponseResult::Authenticated, NetworkAuthenticationClientHandler::RequestResult::ReadyForResponse);

	Packet packet(&mock_socket_handler, PacketType{});
	server.SendEnableEncryption(packet);

	bool valid;
	std::tie(packet, valid) = CreatePacketForReading(packet, &mock_socket_handler);
	CHECK(valid);
	CHECK(client.ReceiveEnableEncryption(packet));

	MockNetworkSocketHandler server_socket_handler(server.CreateClientToServerEncryptionHandler(), server.CreateServerToClientEncryptionHandler());
	MockNetworkSocketHandler client_socket_handler(client.CreateServerToClientEncryptionHandler(), client.CreateClientToServerEncryptionHandler());

	SECTION("Encryption happening client -> server") {
		CheckEncryption(&client_socket_handler, &server_socket_handler);
	}

	SECTION("Encryption happening server -> client") {
		CheckEncryption(&server_socket_handler, &client_socket_handler);
	}

	SECTION("Unencrypted packet sent causes invalid read packet") {
		Packet request(&mock_socket_handler, PacketType{});
		request.Send_uint64(0);

		auto [response, valid] = CreatePacketForReading(request, &client_socket_handler);
		CHECK(!valid);
	}
}
