/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_internal.h Variables and function used internally. */

#ifndef NETWORK_INTERNAL_H
#define NETWORK_INTERNAL_H

#include "network_func.h"
#include "core/tcp_coordinator.h"
#include "core/tcp_game.h"

#include "../command_type.h"
#include "../command_func.h"
#include "../misc/endian_buffer.hpp"
#include "../strings_type.h"
#include "../rust/network_frame_ffi.h"
#include "../rust/network_game_ffi.h"
#include "../rust/string_services.h"

typedef class ServerNetworkGameSocketHandler NetworkClientSocket;

/** Status of the clients during joining. */
enum NetworkJoinStatus : uint8_t {
	NETWORK_JOIN_STATUS_CONNECTING,
	NETWORK_JOIN_STATUS_AUTHORIZING,
	NETWORK_JOIN_STATUS_WAITING,
	NETWORK_JOIN_STATUS_DOWNLOADING,
	NETWORK_JOIN_STATUS_PROCESSING,
	NETWORK_JOIN_STATUS_REGISTERING,

	NETWORK_JOIN_STATUS_GETTING_COMPANY_INFO,
	NETWORK_JOIN_STATUS_END,
};

inline uint32_t &_frame_counter_server = GetRustNetworkFrameState().frame_counter_server; ///< The frame_counter of the server, if in network-mode
inline uint32_t &_frame_counter_max = GetRustNetworkFrameState().frame_counter_max; ///< To where we may go with our clients
inline uint32_t &_frame_counter = GetRustNetworkFrameState().frame_counter; ///< The current frame.

inline uint32_t &_last_sync_frame = GetRustNetworkFrameState().last_sync_frame; ///< Used in the server to store the last time a sync packet was sent to clients.

inline uint32_t &_sync_seed_1 = GetRustNetworkFrameState().sync_seed_1; ///< Seed to compare during sync checks.
inline uint32_t &_sync_seed_2 = GetRustNetworkFrameState().sync_seed_2; ///< Second part of the seed.
inline uint32_t &_sync_frame = GetRustNetworkFrameState().sync_frame; ///< The frame to perform the sync check.
inline bool &_network_first_time = GetRustNetworkFrameState().network_first_time; ///< Whether we have finished joining or not.
/* Vars needed for the join-GUI */
extern NetworkJoinStatus _network_join_status;
extern uint8_t _network_join_waiting;
extern uint32_t _network_join_bytes;
extern uint32_t _network_join_bytes_total;
extern ConnectionType _network_server_connection_type;
extern std::string _network_server_invite_code;

/* Variable available for clients. */
extern std::string _network_server_name;

extern uint8_t _network_reconnect;

/** Query a server to fetch the game-info. */
inline void NetworkQueryServer(std::string_view connection_string) { openttd_rust_network_query_server(RustByteSpan(connection_string)); }

void GetBindAddresses(NetworkAddressList *addresses, uint16_t port);
/** Adds the server to the game list, and queries it when nothing is known of it. */
inline struct NetworkGame *NetworkAddServer(std::string_view connection_string, bool manually = true, bool never_expire = false) { return openttd_rust_network_add_server(RustByteSpan(connection_string), manually, never_expire); }
inline void NetworkRebuildHostList() { openttd_rust_network_rebuild_host_list(); }
inline void UpdateNetworkGameWindow() { openttd_rust_network_update_game_window(); }

/* From network_command.cpp */

void ShowNetworkError(StringID error_string);
void NetworkTextMessage(NetworkAction action, TextColour colour, bool self_send, std::string_view name, std::string_view str = {}, StringParameter &&data = {});
uint NetworkCalculateLag(const NetworkClientSocket *cs);
StringID GetNetworkErrorMsg(NetworkErrorCode err);
bool NetworkMakeClientNameUnique(std::string &new_name);

void ClientNetworkEmergencySave();

#endif /* NETWORK_INTERNAL_H */
