/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/**
 * @file network-game-fixture.hpp The candidate's list of servers (network_gamelist.rs) and what adds,
 * asks, finds and removes a server, by the original's names. The windows that used them are Rust's;
 * content_protocol-console.cpp still does (#736), and windows-abi.cpp includes both records.
 */
#ifndef NETWORK_GAME_FIXTURE_HPP
#define NETWORK_GAME_FIXTURE_HPP
#include "landscape_type.h"
#include "newgrf_config.h"
#include "rust/network_game_ffi.h"
#include "rust/owned_bytes.h"
#include "rust/string_services.h"
#include "timer/timer_game_calendar.h"

/** The status a server can be in. */
enum NetworkGameStatus : uint8_t {
	NGLS_OFFLINE, ///< Server is offline (or cannot be queried).
	NGLS_ONLINE,  ///< Server is online.
	NGLS_FULL,    ///< Server is full and cannot be queried.
	NGLS_BANNED,  ///< You are banned from this server.
	NGLS_TOO_OLD, ///< Server is too old to query.
};

#include "abi-record-network_game_info.h"
#include "abi-record-network_gamelist.h"

extern "C" RustVector<NetworkGame *> _network_game_list; ///< Game list of this client; Rust's (network_gamelist.rs), read in place.

inline NetworkGame *NetworkAddServer(std::string_view connection_string, bool manually, bool never_expire) { return openttd_rust_network_add_server(RustByteSpan(connection_string), manually, never_expire); }
inline void NetworkGameListRemoveItem(NetworkGame *remove) { openttd_rust_network_game_list_remove_item(remove); }
inline void NetworkQueryServer(std::string_view connection_string) { openttd_rust_network_query_server(RustByteSpan(connection_string)); }
inline void NetworkRebuildHostList() { openttd_rust_network_rebuild_host_list(); }
inline void NetworkUDPSearchGame() { openttd_rust_network_udp_search_game(); }

/** The connection to the Game Coordinator. */
inline constexpr struct ClientNetworkCoordinatorSocketHandler {
	void GetListing() const { openttd_rust_network_coordinator_get_listing(); }
} _network_coordinator_client;

#endif /* NETWORK_GAME_FIXTURE_HPP */
