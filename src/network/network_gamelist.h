/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_gamelist.h Handling of the list of games. */

#ifndef NETWORK_GAMELIST_H
#define NETWORK_GAMELIST_H

#include "core/address.h"
#include "core/network_game_info.h"
#include "network_type.h"

/** The status a server can be in. */
enum NetworkGameStatus : uint8_t {
	NGLS_OFFLINE, ///< Server is offline (or cannot be queried).
	NGLS_ONLINE,  ///< Server is online.
	NGLS_FULL,    ///< Server is full and cannot be queried.
	NGLS_BANNED,  ///< You are banned from this server.
	NGLS_TOO_OLD, ///< Server is too old to query.
};

#include "abi-record-network_gamelist.h"

/* Rust's (network_gamelist.rs), used in place. */
extern "C" {
extern RustVector<NetworkGame *> _network_game_list; ///< Game list of this client.
extern int _network_game_list_version;               ///< Current version of all items in the list.
}

/** Add a new item to the gamelist, or return the existing one for the address. */
inline NetworkGame *NetworkGameListAddItem(std::string_view connection_string) { return openttd_rust_network_game_list_add_item(RustByteSpan(connection_string)); }
/** Remove an item from the gamelist. */
inline void NetworkGameListRemoveItem(NetworkGame *remove) { openttd_rust_network_game_list_remove_item(remove); }
/** Remove all servers that have not recently been updated. */
inline void NetworkGameListRemoveExpired() { openttd_rust_network_game_list_remove_expired(); }

/** Find all servers. */
inline void NetworkUDPSearchGame() { openttd_rust_network_udp_search_game(); }

#endif /* NETWORK_GAMELIST_H */
