/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file core.h Base for all network types (UDP and TCP)
 */

#ifndef NETWORK_CORE_CORE_H
#define NETWORK_CORE_CORE_H

#include "../../newgrf_config.h"
#include "../network_crypto.h"
#include "config.h"
#include "../../rust/packet_ffi.h"

extern "C" uint8_t openttd_rust_network_core_initialize() noexcept;
extern "C" void openttd_rust_network_core_shutdown() noexcept;
inline bool NetworkCoreInitialize() { return openttd_rust_network_core_initialize() != 0; }
inline void NetworkCoreShutdown() { openttd_rust_network_core_shutdown(); }

/** Status of a network client; reasons why a client has quit */
enum NetworkRecvStatus : uint8_t {
	NETWORK_RECV_STATUS_OKAY,             ///< Everything is okay.
	NETWORK_RECV_STATUS_DESYNC,           ///< A desync did occur.
	NETWORK_RECV_STATUS_NEWGRF_MISMATCH,  ///< We did not have the required NewGRFs.
	NETWORK_RECV_STATUS_SAVEGAME,         ///< Something went wrong (down)loading the savegame.
	NETWORK_RECV_STATUS_CLIENT_QUIT,      ///< The connection is lost gracefully. Other clients are already informed of this leaving client.
	NETWORK_RECV_STATUS_MALFORMED_PACKET, ///< We apparently send a malformed packet.
	NETWORK_RECV_STATUS_SERVER_ERROR,     ///< The server told us we made an error.
	NETWORK_RECV_STATUS_SERVER_FULL,      ///< The server is full.
	NETWORK_RECV_STATUS_SERVER_BANNED,    ///< The server has banned us.
	NETWORK_RECV_STATUS_CLOSE_QUERY,      ///< Done querying the server.
	NETWORK_RECV_STATUS_CONNECTION_LOST,  ///< The connection is lost unexpectedly.
};

/** Forward declaration due to circular dependencies */
struct Packet;

/**
 * SocketHandler for all network sockets in OpenTTD, over its Rust record (network_core.rs).
 */
class NetworkSocketHandler : public OpenTTDNetworkSocketHandler {
public:
	/** Create a new unbound socket */
	NetworkSocketHandler() : OpenTTDNetworkSocketHandler{.has_quit = false, .receive_stream = nullptr, .send_stream = nullptr} {}
	NetworkSocketHandler(const NetworkSocketHandler &) = delete;
	NetworkSocketHandler &operator=(const NetworkSocketHandler &) = delete;

	/** Close the socket when destructing the socket handler */
	virtual ~NetworkSocketHandler() { this->EnableEncryption(nullptr, nullptr); }

	/**
	 * Encrypt the connection from now on.
	 * @param receive The stream for decrypting received packets, which this socket then owns.
	 * @param send The stream for encrypting sent packets, which this socket then owns.
	 */
	void EnableEncryption(OpenTTDAuthStream *receive, OpenTTDAuthStream *send) { openttd_rust_network_socket_enable_encryption(this, receive, send); }

	/**
	 * Mark the connection as closed.
	 *
	 * This doesn't mean the actual connection is closed, but just that we
	 * act like it is. This is useful for UDP, which doesn't normally close
	 * a socket, but its handler might need to pretend it does.
	 */
	void MarkClosed() { this->has_quit = true; }

	/**
	 * Whether the current client connected to the socket has quit.
	 * In the case of UDP, for example, once a client quits (send bad
	 * data), the socket in not closed; only the packet is dropped.
	 * @return true when the current client has quit, false otherwise
	 */
	bool HasClientQuit() const { return this->has_quit; }

	/**
	 * Reopen the socket so we can send/receive stuff again.
	 */
	void Reopen() { this->has_quit = false; }
};

#endif /* NETWORK_CORE_CORE_H */
