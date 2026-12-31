/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file network_server.h The server's sockets of clients, which are Rust's (network_server.rs), for the admins and the Game Coordinator. */

#ifndef NETWORK_SERVER_H
#define NETWORK_SERVER_H

#include "network_base.h"
#include "network_internal.h"
#include "../rust/network_server_ffi.h"

/** Make the code look slightly nicer/simpler. */
using NetworkClientSocket = ServerNetworkGameSocketHandler;

/** Pool with all client sockets: Rust's, read in place. */
inline const RustPoolView<NetworkClientSocket, ClientPoolID> _networkclientsocket_pool{openttd_rust_network_client_socket_pool()};

/**
 * Return the client state given it's client-identifier
 * @param client_id the ClientID to search for
 * @return return a pointer to the corresponding NetworkClientSocket struct or nullptr when not found
 */
inline NetworkClientSocket *GetNetworkClientSocket(ClientID client_id) { return openttd_rust_network_client_socket_by_id(client_id); }

/**
 * Get the name used by the listener.
 * @return the name to show in debug logs and the like.
 */
inline std::string_view GetNetworkClientSocketName() { return RustByteSpanView(openttd_rust_network_client_socket_name()); }

/** Whether the client may join; if not, it is told why and its socket is closed. */
inline bool ValidateNetworkClient(SOCKET s, NetworkAddress &address) { return openttd_rust_network_server_validate_client(s, &address) != 0; }

/** Handle the accepting of a connection to the server. */
inline void AcceptNetworkClient(SOCKET s, const NetworkAddress &address) { openttd_rust_network_server_accept_connection(s, &address); }

#endif /* NETWORK_SERVER_H */
