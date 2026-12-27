/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_client.cpp Client part of the network protocol. */

#include "../stdafx.h"
#include "network_gui.h"
#include "../saveload/saveload.h"
#include "../command_func.h"
#include "../console_func.h"
#include "../strings_func.h"
#include "../window_func.h"
#include "../company_func.h"
#include "../company_base.h"
#include "../company_gui.h"
#include "../company_cmd.h"
#include "../core/random_func.hpp"
#include "../timer/timer_game_tick.h"
#include "../timer/timer_game_calendar.h"
#include "../gfx_func.h"
#include "../error.h"
#include "../rev.h"
#include "network.h"
#include "network_base.h"
#include "network_client.h"
#include "network_gamelist.h"
#include "../core/backup_type.hpp"
#include "../thread.h"

#include "table/strings.h"

#include "../rust/network_client_ffi.h"
#include "abi-table-network_client.h"
#include "../rust/network_auth_ffi.h"
#include "../rust/session_native.hpp"
#include "../rust/owned_bytes.h"

#include "../safeguards.h"

/* This file handles all the client-commands */

/**
 * Create an emergency savegame when the network connection is lost.
 */
void ClientNetworkEmergencySave()
{
	static FiosNumberedSaveName _netsave_ctr("netsave");
	DoAutoOrNetsave(_netsave_ctr);
}

/**
 * Create a new socket for the client side of the game connection.
 * @param s The socket to connect with.
 */
ClientNetworkGameSocketHandler::ClientNetworkGameSocketHandler(SOCKET s, std::string_view connection_string) : NetworkGameSocketHandler(s, 0), connection_string(connection_string)
{
	assert(ClientNetworkGameSocketHandler::my_client == nullptr);
	ClientNetworkGameSocketHandler::my_client = this;
}

/** Clear whatever we assigned. */
ClientNetworkGameSocketHandler::~ClientNetworkGameSocketHandler()
{
	assert(ClientNetworkGameSocketHandler::my_client == this);
	ClientNetworkGameSocketHandler::my_client = nullptr;

	openttd_rust_network_client_info_delete(this->GetInfo());
}

NetworkRecvStatus ClientNetworkGameSocketHandler::CloseConnection(NetworkRecvStatus status)
{
	return static_cast<NetworkRecvStatus>(openttd_rust_network_client_close(&GetRustNetworkClientServices(), &GetRustNetworkFrameServices(), static_cast<OpenTTDNetworkGameSocket *>(this), status));
}

/** Our client's connection. */
ClientNetworkGameSocketHandler * ClientNetworkGameSocketHandler::my_client = nullptr;

/** Information about the game to join to. */
NetworkJoinInfo _network_join;

/**
 * Set the game password as requested.
 * @param password The game password.
 */
NetworkRecvStatus ClientNetworkGameSocketHandler::SendAuthResponse()
{
	return static_cast<NetworkRecvStatus>(openttd_rust_network_auth_send_response(&GetRustNetworkFrameServices()));
}

/**
 * Check whether the client is actually connected (and in the game).
 * @return True when the client is connected.
 */
bool ClientNetworkGameSocketHandler::IsConnected()
{
	return openttd_rust_network_client_is_connected(&GetRustNetworkClientServices(), &GetRustNetworkFrameServices());
}

/***********
 * Receiving functions
 ************/

class ClientGamePasswordRequestHandler : public NetworkAuthenticationPasswordRequestHandler {
	virtual void SendResponse() override { MyClient::SendAuthResponse(); }
	virtual void AskUserForPassword(std::shared_ptr<NetworkAuthenticationPasswordRequest> request) override
	{
		if (!_network_join.server_password.empty()) {
			request->Reply(_network_join.server_password);
		} else {
			ShowNetworkNeedPassword(std::move(request));
		}
	}
};

/** Is called after a client is connected to the server */
void NetworkClient_Connected()
{
	openttd_rust_network_client_connected(&GetRustNetworkClientServices(), &GetRustNetworkFrameServices());
}

static ClientNetworkGameSocketHandler *ClientFromGame(void *game) noexcept
{
	return static_cast<ClientNetworkGameSocketHandler *>(static_cast<NetworkGameSocketHandler *>(game));
}
const OpenTTDNetworkClientServices &GetRustNetworkClientServices() noexcept
{
	static_assert(ClientNetworkGameSocketHandler::STATUS_JOIN == 1 && ClientNetworkGameSocketHandler::STATUS_ENCRYPTED == 3);
	static_assert(ClientNetworkGameSocketHandler::STATUS_AUTHORIZED == 5 && ClientNetworkGameSocketHandler::STATUS_MAP_WAIT == 6);
	static_assert(ClientNetworkGameSocketHandler::STATUS_MAP == 7 && ClientNetworkGameSocketHandler::STATUS_ACTIVE == 8);
	static_assert(NETWORK_JOIN_STATUS_CONNECTING == 0 && NETWORK_JOIN_STATUS_AUTHORIZING == 1 && NETWORK_JOIN_STATUS_WAITING == 2);
	static_assert(NETWORK_JOIN_STATUS_DOWNLOADING == 3 && NETWORK_JOIN_STATUS_PROCESSING == 4 && NETWORK_JOIN_STATUS_REGISTERING == 5);
	static_assert(NETWORK_CHAT_LENGTH == 900);
	static_assert(PACKET_CLIENT_JOIN == 2 && PACKET_CLIENT_IDENTIFY == 13 && PACKET_CLIENT_NEWGRFS_CHECKED == 15);
	static_assert(PACKET_CLIENT_GETMAP == 18 && PACKET_CLIENT_MAP_OK == 24 && PACKET_CLIENT_ERROR == 42 && PACKET_CLIENT_QUIT == 40);
	static_assert(NETWORK_ERROR_GENERAL == 0 && NETWORK_ERROR_DESYNC == 1 && NETWORK_ERROR_SAVEGAME_FAILED == 2 && NETWORK_ERROR_CONNECTION_LOST == 3 && NETWORK_ERROR_NEWGRF_MISMATCH == 5);
	static_assert(NETWORK_RECV_STATUS_DESYNC == 1 && NETWORK_RECV_STATUS_NEWGRF_MISMATCH == 2 && NETWORK_RECV_STATUS_SAVEGAME == 3);
	static_assert(NETWORK_RECV_STATUS_SERVER_FULL == 7 && NETWORK_RECV_STATUS_SERVER_BANNED == 8 && NETWORK_RECV_STATUS_CLOSE_QUERY == 9);

	static const OpenTTDNetworkClientServices services{
		.auth = [](void *game) noexcept -> const NetworkAuthenticationHandler * { return ClientFromGame(game)->authentication_handler.get(); },
		.auth_create = [](void *game) noexcept {
			std::string secret_key{RustBytesView(_settings_client.network.client_secret_key)};
			std::string public_key{RustBytesView(_settings_client.network.client_public_key)};
			ClientFromGame(game)->authentication_handler = NetworkAuthenticationClientHandler::Create(std::make_shared<ClientGamePasswordRequestHandler>(), secret_key, public_key);
			RustBytesAssign(_settings_client.network.client_secret_key, secret_key);
			RustBytesAssign(_settings_client.network.client_public_key, public_key);
		},
		.check_grf = [](uint32_t id, const uint8_t *hash) noexcept -> bool {
			GRFIdentifier c{};
			c.grfid = id;
			std::copy_n(hash, MD5_HASH_BYTES, c.md5sum.begin());
			const GRFConfig *f = FindGRFConfig(c.grfid, FGCM_EXACT, &c.md5sum);
			if (f != nullptr) return true;
			Debug(grf, 0, "NewGRF {:08X} not found; checksum {}", std::byteswap(c.grfid), FormatArrayAsHex(c.md5sum));
			return false;
		},
		.clear_error_messages = []() noexcept { ClearErrorMessages(); },
		.emergency_save = []() noexcept { ClientNetworkEmergencySave(); },
		.enable_encryption = [](void *game, void *receive, void *send) noexcept {
			auto *cs = ClientFromGame(game);
			cs->receive_encryption_handler = MakeNetworkEncryptionHandler(static_cast<OpenTTDAuthStream *>(receive));
			cs->send_encryption_handler = MakeNetworkEncryptionHandler(static_cast<OpenTTDAuthStream *>(send));
			cs->authentication_handler = nullptr;
		},
		.join_bytes = &_network_join_bytes,
		.join_bytes_total = &_network_join_bytes_total,
		.join_company = reinterpret_cast<const uint8_t *>(&_network_join.company),
		.join_status = reinterpret_cast<uint8_t *>(&_network_join_status),
		.join_waiting = &_network_join_waiting,
		.map_buffer = [](void *game) noexcept -> void * { auto *cs = ClientFromGame(game); return cs->savegame.has_value() ? &*cs->savegame : nullptr; },
		.map_create = [](void *game) noexcept { ClientFromGame(game)->savegame.emplace(); },
		.map_release = [](void *game) noexcept { ClientFromGame(game)->savegame.reset(); },
		.reconnect = &_network_reconnect,
		.revision = []() noexcept -> OpenTTDByteSpan { auto value = GetNetworkRevisionString(); return {reinterpret_cast<const uint8_t *>(value.data()), value.size()}; },
		.show_client_list = []() noexcept { ShowClientList(); },
		.show_join_window = []() noexcept { ShowJoinStatusWindow(); },

		.wait_for_quit_packets = []() noexcept { CSleep(3 * MILLISECONDS_PER_TICK); },
	};
	return services;
}
#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDNetworkClientServices.hpp"
bool CheckAbi_network_client() { return AbiServicesComplete(GetRustNetworkClientServices()); }
