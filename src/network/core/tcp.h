/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file tcp.h Basic functions to receive and send TCP packets.
 */

#ifndef NETWORK_CORE_TCP_H
#define NETWORK_CORE_TCP_H

#include "address.h"
#include "packet.h"
#include "../../rust/network_tcp_ffi.h"
#include "../../rust/string_services.h"
#include "../../rust/tcp_connect_ffi.h"

#include <atomic>
#include <chrono>
#include <thread>

/** The states of sending the packets. */
enum SendPacketsState : uint8_t {
	SPS_CLOSED,      ///< The connection got closed.
	SPS_NONE_SENT,   ///< The buffer is still full, so no (parts of) packets could be sent.
	SPS_PARTLY_SENT, ///< The packets are partly sent; there are more packets to be sent in the queue.
	SPS_ALL_SENT,    ///< All packets in the queue are sent.
};

/**
 * Base socket handler for the TCP sockets that are still C++, over its Rust record (network_tcp.rs).
 * Rust owns the socket and the packets; the virtual CloseConnection stays here.
 */
class NetworkTCPSocketHandler : public OpenTTDNetworkTCPSocketHandler {
public:
	/**
	 * Whether this socket is currently bound to a socket.
	 * @return true when the socket is bound, false otherwise
	 */
	bool IsConnected() const { return this->sock != INVALID_SOCKET; }

	virtual NetworkRecvStatus CloseConnection(bool error = true);
	void CloseSocket();

	void SendPacket(std::unique_ptr<Packet> &&packet);
	SendPacketsState SendPackets(bool closing_down = false);

	std::unique_ptr<Packet> ReceivePacket();

	bool CanSendReceive();

	/** NetworkSocketHandler::EnableEncryption over the embedded record. */
	void EnableEncryption(OpenTTDAuthStream *receive, OpenTTDAuthStream *send) { openttd_rust_network_socket_enable_encryption(&this->handler, receive, send); }
	/** NetworkSocketHandler::MarkClosed over the embedded record. */
	void MarkClosed() { this->handler.has_quit = true; }
	/** NetworkSocketHandler::HasClientQuit over the embedded record. */
	bool HasClientQuit() const { return this->handler.has_quit; }
	/** NetworkSocketHandler::Reopen over the embedded record. */
	void Reopen() { this->handler.has_quit = false; }

	/**
	 * Construct a socket handler for a TCP connection.
	 * @param s The just opened TCP connection.
	 */
	NetworkTCPSocketHandler(SOCKET s = INVALID_SOCKET) { openttd_rust_tcp_socket_new(this, s); }
	NetworkTCPSocketHandler(const NetworkTCPSocketHandler &) = delete;
	NetworkTCPSocketHandler &operator=(const NetworkTCPSocketHandler &) = delete;
	/** Close the socket, then free the partly received packet, the queue and the streams. */
	virtual ~NetworkTCPSocketHandler() { openttd_rust_tcp_socket_free(this); }
};

inline Packet::Packet(NetworkTCPSocketHandler *cs, PacketType type, size_t limit) { openttd_rust_packet_init_outgoing(&this->state, &cs->handler, type, limit); }

/**
 * Handle of a connection attempt, which Rust (tcp_connect.rs) makes and owns together with its handles.
 * It holds no attempt when it equals \c nullptr.
 */
class TCPConnecterHandle {
private:
	const OpenTTDTcpConnecter *connecter = nullptr; ///< The attempt, or \c nullptr.

public:
	TCPConnecterHandle(std::nullptr_t = nullptr) {}
	explicit TCPConnecterHandle(const OpenTTDTcpConnecter *connecter) : connecter(connecter) {}
	TCPConnecterHandle(TCPConnecterHandle &&other) noexcept : connecter(std::exchange(other.connecter, nullptr)) {}
	~TCPConnecterHandle() { if (this->connecter != nullptr) openttd_rust_tcp_connecter_release(this->connecter); }

	TCPConnecterHandle &operator=(TCPConnecterHandle other) noexcept
	{
		std::swap(this->connecter, other.connecter);
		return *this;
	}

	bool operator==(std::nullptr_t) const { return this->connecter == nullptr; }

	/**
	 * Kill this connecter.
	 * It will abort as soon as it can and not call any of the callbacks.
	 */
	void Kill() { openttd_rust_tcp_connecter_kill(this->connecter); }
};

/**
 * "Helper" class for creating TCP connections in a non-blocking manner: where to connect to, and the callbacks.
 * Rust (tcp_connect.rs) connects, and deletes this object once the attempt has ended.
 */
class TCPConnecter {
private:
	std::string connection_string; ///< Address we are connecting to.
	uint16_t default_port;         ///< The port to use when connection_string names none.
	NetworkAddress bind_address;   ///< Address we're binding to, if any.
	int family;                    ///< Family we are using to connect with.

public:
	/**
	 * Create a new connecter for the given address.
	 * @param connection_string The address to connect to.
	 * @param default_port If not indicated in connection_string, what port to use.
	 * @param bind_address The local bind address to use. Defaults to letting the OS find one.
	 * @param family The only family to connect with. Defaults to any.
	 */
	TCPConnecter(std::string_view connection_string, uint16_t default_port, const NetworkAddress &bind_address = {}, int family = AF_UNSPEC) :
		connection_string(connection_string), default_port(default_port), bind_address(bind_address), family(family) {}
	virtual ~TCPConnecter() = default;

	/**
	 * Callback when the connection succeeded.
	 * @param s the socket that we opened
	 */
	virtual void OnConnect([[maybe_unused]] SOCKET s) {}

	/**
	 * Callback for when the connection attempt failed.
	 */
	virtual void OnFailure() {}

	/**
	 * Create the connecter, and initiate connecting by putting it in the collection of TCP connections to make.
	 * @tparam T The type of connecter to create.
	 * @param args The arguments to the constructor of T.
	 * @return Handle of the connecter.
	 */
	template <class T, typename... Args>
	static TCPConnecterHandle Create(Args &&... args)
	{
		TCPConnecter *connecter = new T(std::forward<Args>(args)...);
		return TCPConnecterHandle(openttd_rust_tcp_connecter_create(connecter, RustByteSpan(connecter->connection_string), connecter->default_port, &connecter->bind_address, connecter->family));
	}
};

/** A connecter to a game server, which Rust (tcp_connect.rs) makes; the Game Coordinator tells it the result for an invite code. */
class TCPServerConnecter {
public:
	TCPServerConnecter() = delete;

	/**
	 * The connection was successfully established.
	 * This socket is fully setup and ready to send/recv game protocol packets.
	 * @param sock The socket of the established connection.
	 */
	void SetConnected(SOCKET sock) { openttd_rust_server_connecter_set_connected(this, sock); }

	/** The connection couldn't be established. */
	void SetFailure() { openttd_rust_server_connecter_set_failure(this); }
};

#endif /* NETWORK_CORE_TCP_H */
