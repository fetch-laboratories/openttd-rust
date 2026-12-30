/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network.cpp Base functions for networking support. */

#include "../stdafx.h"

#include "../company_cmd.h"
#include "../timer/timer_game_tick.h"
#include "../timer/timer_game_economy.h"
#include "network_admin.h"
#include "network_internal.h"
#include "network_server.h"
#include "network_content.h"
#include "network_gamelist.h"
#include "network_base.h"
#include "network_coordinator.h"
#include "network_gui.h"
#include "../console_func.h"
#include "../core/random_func.hpp"
#include "../window_func.h"
#include "../company_func.h"
#include "../landscape_type.h"
#include "../core/pool_func.hpp"
#include "../error.h"
#include "../misc_cmd.h"
#include "../rust/network_client_ffi.h"
#include "../rust/network_connection_ffi.h"
#include "../rust/network_frame_table.h"
#include "../rust/session_native.hpp"
#include "../rust/string_services.h"

#include "table/strings.h"
#include "../rust/network_lifecycle_table.h"
#include "abi-table-network_client.h"
#include "abi-table-network_connection.h"
#include "abi-table-tcp_connect.h"
#include "../rust/owned_bytes.h"

#include "../safeguards.h"

/* The place in PoolBase's registration, for PoolBase::Clean, of the clients' pool. */
static RustRecordPoolBase _networkclientinfo_pool_base(PoolType::NetworkClient, openttd_rust_network_client_info_pool());

bool _networking;         ///< are we in networking mode?
bool _network_server;     ///< network-server is active
bool _network_dedicated;  ///< are we a dedicated server?
bool _is_network_server;  ///< Does this client wants to be a network-server?
/* Rust owns the keys: it adds and removes them, and frees them (network_type.rs). */
extern "C" {
uint8_t openttd_rust_authorized_keys_add(NetworkAuthorizedKeys *, OpenTTDByteSpan);
uint8_t openttd_rust_authorized_keys_remove(NetworkAuthorizedKeys *, OpenTTDByteSpan);
}

/**
 * Check whether the given key is contains in these authorized keys.
 * @param key The key to look for.
 * @return \c true when the key has been found, otherwise \c false.
 */
bool NetworkAuthorizedKeys::Contains(std::string_view key) const
{
	return std::ranges::any_of(*this, [key](const auto &value) { return StrEqualsIgnoreCase(RustBytesView(value), key); });
}

/**
 * Add the given key to the authorized keys, when it is not already contained.
 * @param key The key to add.
 * @return \c true when the key was added, \c false when the key already existed or the key was empty.
 */
bool NetworkAuthorizedKeys::Add(std::string_view key)
{
	return openttd_rust_authorized_keys_add(this, RustByteSpan(key)) != 0;
}

/**
 * Remove the given key from the authorized keys, when it is exists.
 * @param key The key to remove.
 * @return \c true when the key was removed, \c false when the key did not exist.
 */
bool NetworkAuthorizedKeys::Remove(std::string_view key)
{
	return openttd_rust_authorized_keys_remove(this, RustByteSpan(key)) != 0;
}

/* There was a non-recoverable error, drop back to the main menu with a nice
 *  error */
void ShowNetworkError(StringID error_string)
{
	_switch_mode = SM_MENU;
	ShowErrorMessage(GetEncodedString(error_string), {}, WL_CRITICAL);
}

/**
 * Retrieve the string id of an internal error number
 * @param err NetworkErrorCode
 * @return the StringID
 */
StringID GetNetworkErrorMsg(NetworkErrorCode err)
{
	/* List of possible network errors, used by
	 * PACKET_SERVER_ERROR and PACKET_CLIENT_ERROR */
	static const StringID network_error_strings[] = {
		STR_NETWORK_ERROR_CLIENT_GENERAL,
		STR_NETWORK_ERROR_CLIENT_DESYNC,
		STR_NETWORK_ERROR_CLIENT_SAVEGAME,
		STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST,
		STR_NETWORK_ERROR_CLIENT_PROTOCOL_ERROR,
		STR_NETWORK_ERROR_CLIENT_NEWGRF_MISMATCH,
		STR_NETWORK_ERROR_CLIENT_NOT_AUTHORIZED,
		STR_NETWORK_ERROR_CLIENT_NOT_EXPECTED,
		STR_NETWORK_ERROR_CLIENT_WRONG_REVISION,
		STR_NETWORK_ERROR_CLIENT_NAME_IN_USE,
		STR_NETWORK_ERROR_CLIENT_WRONG_PASSWORD,
		STR_NETWORK_ERROR_CLIENT_COMPANY_MISMATCH,
		STR_NETWORK_ERROR_CLIENT_KICKED,
		STR_NETWORK_ERROR_CLIENT_CHEATER,
		STR_NETWORK_ERROR_CLIENT_SERVER_FULL,
		STR_NETWORK_ERROR_CLIENT_TOO_MANY_COMMANDS,
		STR_NETWORK_ERROR_CLIENT_TIMEOUT_PASSWORD,
		STR_NETWORK_ERROR_CLIENT_TIMEOUT_COMPUTER,
		STR_NETWORK_ERROR_CLIENT_TIMEOUT_MAP,
		STR_NETWORK_ERROR_CLIENT_TIMEOUT_JOIN,
		STR_NETWORK_ERROR_CLIENT_INVALID_CLIENT_NAME,
		STR_NETWORK_ERROR_CLIENT_NOT_ON_ALLOW_LIST,
		STR_NETWORK_ERROR_CLIENT_NO_AUTHENTICATION_METHOD_AVAILABLE,
	};
	static_assert(lengthof(network_error_strings) == NETWORK_ERROR_END);

	if (err >= (ptrdiff_t)lengthof(network_error_strings)) err = NETWORK_ERROR_GENERAL;

	return network_error_strings[err];
}

/**
 * Resets the pools used for network clients, and the admin pool if needed.
 * @param close_admins Whether the admin pool has to be cleared as well.
 */
static void InitializeNetworkPools(bool close_admins)
{
	PoolTypes to_clean{PoolType::NetworkClient};
	if (close_admins) to_clean.Set(PoolType::NetworkAdmin);
	PoolBase::Clean(to_clean);
}

/**
 * Get the addresses to bind to.
 * @param addresses the list to write to.
 * @param port the port to bind to.
 */
void GetBindAddresses(NetworkAddressList *addresses, uint16_t port)
{
	for (const auto &iter : _network_bind_list) {
		addresses->emplace_back(RustBytesView(iter), port);
	}

	/* No address, so bind to everything. */
	if (addresses->empty()) {
		addresses->emplace_back("", port);
	}
}

/**
 * We want to disconnect from the host/clients.
 * @param close_admins Whether the admin sockets need to be closed as well.
 */
void NetworkDisconnect(bool close_admins)
{
	openttd_rust_network_disconnect(&GetRustNetworkLifecycleServices(), &GetRustNetworkFrameServices(), close_admins);
}

/**
 * We have to do some (simple) background stuff that runs normally,
 * even when we are not in multiplayer. For example stuff needed
 * for finding servers or downloading content.
 */
void NetworkBackgroundLoop()
{
	OpenTTDSessionFrame frame;
	openttd_rust_network_background_loop(&GetRustSessionServices(), &frame);
	frame.Rethrow();
}

static_assert(std::is_same_v<std::chrono::steady_clock::duration, std::chrono::nanoseconds>); // network_frame.rs now
static_assert(PACKET_SERVER_FRAME == 26 && PACKET_CLIENT_ACK == 27 && PACKET_SERVER_SYNC == 28);
static_assert(NETWORK_ERROR_NOT_AUTHORIZED == 6 && NETWORK_ERROR_TIMEOUT_PASSWORD == 16 && NETWORK_ERROR_TIMEOUT_COMPUTER == 17);
static_assert(NETWORK_ERROR_TIMEOUT_MAP == 18 && NETWORK_ERROR_TIMEOUT_JOIN == 19);
static_assert(NETWORK_RECV_STATUS_OKAY == 0 && NETWORK_RECV_STATUS_MALFORMED_PACKET == 5);

static_assert(CLIENT_ID_FIRST == 2 && COMPANY_NEW_COMPANY == CompanyID(254));
static_assert(NETWORK_REVISION_LENGTH == 33 && NETWORK_CLIENT_NAME_LENGTH == 25);
static_assert(NETWORK_ERROR_WRONG_REVISION == 8 && NETWORK_ERROR_FULL == 14 && NETWORK_ERROR_COMPANY_MISMATCH == 11);
static_assert(NETWORK_ERROR_INVALID_CLIENT_NAME == 20 && NETWORK_ERROR_NAME_IN_USE == 9 && NETWORK_ERROR_KICKED == 12 && NETWORK_ERROR_ILLEGAL_PACKET == 4);
static_assert(NETWORK_RECV_STATUS_CLIENT_QUIT == 4 && NETWORK_RECV_STATUS_SERVER_ERROR == 6);
static_assert(PACKET_SERVER_ERROR == 3 && PACKET_SERVER_ERROR_QUIT == 43 && PACKET_SERVER_QUIT == 41 && PACKET_SERVER_SHUTDOWN == 9 && PACKET_SERVER_NEWGAME == 8);
static_assert(PACKET_SERVER_WELCOME == 16 && PACKET_SERVER_WAIT == 19 && PACKET_SERVER_MAP_BEGIN == 20 && PACKET_SERVER_JOIN == 25);
static_assert(NETWORK_JOIN_STATUS_CONNECTING == 0 && NETWORK_JOIN_STATUS_AUTHORIZING == 1 && NETWORK_JOIN_STATUS_WAITING == 2);
static_assert(NETWORK_JOIN_STATUS_DOWNLOADING == 3 && NETWORK_JOIN_STATUS_PROCESSING == 4 && NETWORK_JOIN_STATUS_REGISTERING == 5);
static_assert(NETWORK_CHAT_LENGTH == 900);
static_assert(PACKET_CLIENT_JOIN == 2 && PACKET_CLIENT_IDENTIFY == 13 && PACKET_CLIENT_NEWGRFS_CHECKED == 15);
static_assert(PACKET_CLIENT_GETMAP == 18 && PACKET_CLIENT_MAP_OK == 24 && PACKET_CLIENT_ERROR == 42 && PACKET_CLIENT_QUIT == 40);
static_assert(NETWORK_ERROR_GENERAL == 0 && NETWORK_ERROR_DESYNC == 1 && NETWORK_ERROR_SAVEGAME_FAILED == 2 && NETWORK_ERROR_CONNECTION_LOST == 3 && NETWORK_ERROR_NEWGRF_MISMATCH == 5);
static_assert(NETWORK_RECV_STATUS_DESYNC == 1 && NETWORK_RECV_STATUS_NEWGRF_MISMATCH == 2 && NETWORK_RECV_STATUS_SAVEGAME == 3);
static_assert(NETWORK_RECV_STATUS_SERVER_FULL == 7 && NETWORK_RECV_STATUS_SERVER_BANNED == 8 && NETWORK_RECV_STATUS_CLOSE_QUERY == 9);

const OpenTTDNetworkConnectionServices &GetRustNetworkConnectionServices() noexcept
{
	static const OpenTTDNetworkConnectionServices services{
		.admin_chat = [](uint8_t action, uint8_t desttype, uint32_t client_id, OpenTTDByteSpan msg, int64_t data, bool from_admin) noexcept {
			NetworkAdminChat(static_cast<NetworkAction>(action), static_cast<DestType>(desttype), static_cast<ClientID>(client_id), RustByteSpanView(msg), data, from_admin);
		},
		.admin_client_update = [](const NetworkClientInfo *ci) noexcept { NetworkAdminClientUpdate(ci); },
		.admin_error = [](uint32_t client_id, uint8_t error) noexcept { NetworkAdminClientError(static_cast<ClientID>(client_id), static_cast<NetworkErrorCode>(error)); },
		.admin_joined = [](const ServerNetworkGameSocketHandler *cs) noexcept { NetworkAdminClientInfo(cs, true); },
		.admin_quit = [](uint32_t client_id) noexcept { NetworkAdminClientQuit(static_cast<ClientID>(client_id)); },
		.admin_update = [](uint8_t freq) noexcept { NetworkAdminUpdate(static_cast<AdminUpdateFrequency>(freq)); },
	};
	return services;
}

const OpenTTDNetworkClientServices &GetRustNetworkClientServices() noexcept
{
	static const OpenTTDNetworkClientServices services{
		.clear_error_messages = []() noexcept { ClearErrorMessages(); },
		.show_join_window = []() noexcept { ShowJoinStatusWindow(); },
		.show_need_password = []() noexcept { ShowNetworkNeedPassword(std::make_shared<NetworkAuthenticationPasswordRequest>()); },
	};
	return services;
}

const OpenTTDNetworkFrameServices &GetRustNetworkFrameServices() noexcept
{
	static const OpenTTDNetworkFrameServices services{
		.admins_receive = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [] { ServerNetworkAdminSocketHandler::Receive(); }); },
		.admins_send = [](OpenTTDSessionFrame *f) noexcept { return SessionException(f, [] { ServerNetworkAdminSocketHandler::Send(); }); },
		.client = &GetRustNetworkClientServices(),
		.command = &GetRustNetworkCommandServices(),
		.connection = &GetRustNetworkConnectionServices(),
		.content = &GetRustContentServices(),
		.lifecycle = &GetRustNetworkLifecycleServices(),
	};
	return services;
}

#include "../rust/service_table_check.hpp"
#include "abi-visit-OpenTTDNetworkClientServices.hpp"
#include "abi-visit-OpenTTDNetworkConnectionServices.hpp"
#include "abi-visit-OpenTTDNetworkFrameServices.hpp"
bool CheckAbi_network_client() { return AbiServicesComplete(GetRustNetworkClientServices()); }
bool CheckAbi_network_connection() { return AbiServicesComplete(GetRustNetworkConnectionServices()); }
bool CheckAbi_network_frame()
{
	return AbiServicesComplete(GetRustNetworkFrameServices());
}

static_assert(CMD_RENAME_PRESIDENT == 63 && CMD_COMPANY_ALLOW_LIST_CTRL == 91 && CALCA_ADD == 0);
const OpenTTDNetworkLifecycleServices &GetRustNetworkLifecycleServices() noexcept
{
	static_assert(SERVER_GAME_TYPE_LOCAL == 0 && CLIENT_ID_SERVER == 1);
	static const OpenTTDNetworkLifecycleServices services{
		.admins_close = []() noexcept {
			for (ServerNetworkAdminSocketHandler *as : ServerNetworkAdminSocketHandler::Iterate()) {
				as->CloseConnection(true);
			}
		},
		.admins_newgame = []() noexcept {
			for (ServerNetworkAdminSocketHandler *as : ServerNetworkAdminSocketHandler::IterateActive()) {
				as->SendNewGame();
				as->SendPackets();
			}
		},
		.admins_shutdown = []() noexcept {
			for (ServerNetworkAdminSocketHandler *as : ServerNetworkAdminSocketHandler::IterateActive()) {
				as->SendShutdown();
				as->SendPackets();
			}
		},
		.admins_welcome = []() noexcept { ServerNetworkAdminSocketHandler::WelcomeAll(); },
		.close_admin_listeners = []() noexcept { ServerNetworkAdminSocketHandler::CloseListeners(); },
		.coordinator_close_client = []() noexcept { _network_coordinator_client.CloseAllConnections(); },
		.coordinator_close_server = []() noexcept { _network_coordinator_client.CloseConnection(); },
		.coordinator_register = []() noexcept { _network_coordinator_client.Register(); },
		.coordinator_send_receive = []() noexcept { _network_coordinator_client.SendReceive(); },
		.initialize_pools = [](bool close_admins) noexcept { InitializeNetworkPools(close_admins); },
		.listen_admins = [](uint16_t port) noexcept -> bool { return ServerNetworkAdminSocketHandler::Listen(port); },
		.set_network_server = RustSetNetworkServer,
		.set_networking = RustSetNetworking,
	};
	return services;
}

const OpenTTDTcpConnecterServices &GetRustTcpConnecterServices() noexcept
{
	static const OpenTTDTcpConnecterServices services{
		.connect_to_server = [](OpenTTDByteSpan invite_code, TCPServerConnecter *connecter) noexcept { _network_coordinator_client.ConnectToServer(RustByteSpanView(invite_code), connecter); },
		.destroy = [](TCPConnecter *connecter) noexcept { delete connecter; },
		.on_connect = [](TCPConnecter *connecter, intptr_t s) noexcept { connecter->OnConnect(static_cast<SOCKET>(s)); },
		.on_failure = [](TCPConnecter *connecter) noexcept { connecter->OnFailure(); },
	};
	return services;
}
/** Ends, at exit, what the original's statics own: Rust drops no static. */
static struct NetworkSocketsAtExit {
	~NetworkSocketsAtExit() { openttd_rust_network_sockets_shutdown(); }
} _network_sockets_at_exit;
/* The timers register while the statics are made, as those of C++ do. */
[[maybe_unused]] static const bool _rust_network_timers_registered = (openttd_rust_network_register_timers(), true);
[[maybe_unused]] static const bool _rust_tcp_connecter_bound = (openttd_rust_tcp_connecter_bind(&GetRustTcpConnecterServices()), true);

#include "abi-visit-OpenTTDNetworkLifecycleServices.hpp"
#include "abi-visit-OpenTTDTcpConnecterServices.hpp"
bool CheckAbi_network_lifecycle() { return AbiServicesComplete(GetRustNetworkLifecycleServices()); }
bool CheckAbi_tcp_connect() { return AbiServicesComplete(GetRustTcpConnecterServices()); }
