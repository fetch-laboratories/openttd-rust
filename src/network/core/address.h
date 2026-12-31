/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file core/address.h Wrapper for network addresses. */

#ifndef NETWORK_CORE_ADDRESS_H
#define NETWORK_CORE_ADDRESS_H

#include "os_abstraction.h"
#include "config.h"
#include "../../company_type.h"
#include "../../string_func.h"
#include "../../3rdparty/fmt/format.h"


class NetworkAddress;
typedef std::vector<NetworkAddress> NetworkAddressList; ///< Type for a list of addresses.

/** View of the hostname of a NetworkAddress, valid until that address changes. */
struct NetworkHostname : std::string_view {
	NetworkHostname(const char *text) : std::string_view(text) {}
	explicit NetworkHostname(const RustVector<uint8_t> &hostname) :
		std::string_view(hostname.empty() ? "" : reinterpret_cast<const char *>(hostname.items), hostname.empty() ? 0 : hostname.size() - 1) {}

	/** The hostname with its NUL, which Rust keeps behind it. */
	const char *c_str() const { return this->data(); }
};
template <> struct fmt::formatter<NetworkHostname> : fmt::formatter<std::string_view> {};

/** NetworkAddress::GetHostname of an address that Rust holds, which keeps the name for the next call. */
inline NetworkHostname GetNetworkHostname(OpenTTDNetworkAddress &address)
{
	openttd_rust_network_address_get_hostname(&address);
	return NetworkHostname(address.hostname);
}

/**
 * Wrapper for (un)resolved network addresses; there's no reason to transform
 * a numeric IP to a string and then back again to pass it to functions. It
 * furthermore allows easier delaying of the hostname lookup.
 * Rust (address.rs) defines the record and its operations; this class adds no member.
 */
class NetworkAddress : public OpenTTDNetworkAddress {
public:
	/**
	 * Create a network address based on a resolved IP and port.
	 * @param address The IP address with port.
	 * @param address_length The length of the address.
	 */
	NetworkAddress(struct sockaddr_storage &address, int address_length) :
		NetworkAddress(reinterpret_cast<const sockaddr *>(&address), address_length)
	{
	}

	/**
	 * Create a network address based on a resolved IP and port.
	 * @param address The IP address with port.
	 * @param address_length The length of the address.
	 */
	NetworkAddress(const sockaddr *address, int address_length) : OpenTTDNetworkAddress{}
	{
		this->address_length = address_length;
		this->resolved = address_length != 0;
		std::copy_n(reinterpret_cast<const std::byte *>(address), address_length, reinterpret_cast<std::byte *>(&this->address));
	}

	/**
	 * Create a network address based on a unresolved host and port
	 * @param hostname the unresolved hostname
	 * @param port the port
	 * @param family the address family
	 */
	NetworkAddress(std::string_view hostname = "", uint16_t port = 0, int family = AF_UNSPEC) : OpenTTDNetworkAddress{}
	{
		openttd_rust_network_address_new(this, {reinterpret_cast<const uint8_t *>(hostname.data()), hostname.size()}, port, family);
	}

	NetworkAddress(const NetworkAddress &other) : OpenTTDNetworkAddress{} { openttd_rust_network_address_copy(this, &other); }
	NetworkAddress(NetworkAddress &&other) noexcept : OpenTTDNetworkAddress(other) { other.hostname = {}; }
	NetworkAddress &operator=(NetworkAddress other) noexcept { std::swap(static_cast<OpenTTDNetworkAddress &>(*this), static_cast<OpenTTDNetworkAddress &>(other)); return *this; }
	~NetworkAddress() { openttd_rust_network_address_free(this); }

	NetworkHostname GetHostname() { return GetNetworkHostname(*this); }

	std::string GetAddressAsString(bool with_family = true)
	{
		std::string text;
		openttd_rust_network_address_as_string(this, with_family, &text);
		return text;
	}

	const sockaddr_storage *GetAddress()
	{
		openttd_rust_network_address_get_address(this);
		return &this->address;
	}

	/**
	 * Get the (valid) length of the address.
	 * @return the length
	 */
	int GetAddressLength()
	{
		/* Resolve it if we didn't do it already */
		this->GetAddress();
		return this->address_length;
	}

	uint16_t GetPort() const { return openttd_rust_network_address_get_port(this); }
	void SetPort(uint16_t port) { openttd_rust_network_address_set_port(this, port); }
	bool IsFamily(int family) { return openttd_rust_network_address_is_family(this, family) != 0; }
	bool IsInNetmask(std::string_view netmask) { return openttd_rust_network_address_is_in_netmask(this, {reinterpret_cast<const uint8_t *>(netmask.data()), netmask.size()}) != 0; }

	void Listen(int socktype, RustVector<OpenTTDSocketListEntry> *sockets) { openttd_rust_network_address_listen(this, socktype, sockets); }

	static std::string_view SocketTypeAsString(int socktype)
	{
		OpenTTDByteSpan text = openttd_rust_socket_type_as_string(socktype);
		return {reinterpret_cast<const char *>(text.data), text.size};
	}

	static std::string_view AddressFamilyAsString(int family)
	{
		OpenTTDByteSpan text = openttd_rust_address_family_as_string(family);
		return {reinterpret_cast<const char *>(text.data), text.size};
	}

	static NetworkAddress GetPeerAddress(SOCKET sock)
	{
		NetworkAddress address;
		openttd_rust_get_peer_address(sock, &address);
		return address;
	}

	static NetworkAddress GetSockAddress(SOCKET sock)
	{
		NetworkAddress address;
		openttd_rust_get_sock_address(sock, &address);
		return address;
	}
};
static_assert(sizeof(NetworkAddress) == sizeof(OpenTTDNetworkAddress));

#include "abi-record-socket_list.h"

/** Type for a mapping between address and socket: Rust's list, in ascending order of the sockets. */
class SocketList : public RustVector<OpenTTDSocketListEntry> {
public:
	SocketList() : RustVector{} {}
	SocketList(const SocketList &) = delete;
	~SocketList() { this->clear(); }

	void clear() { openttd_rust_socket_list_clear(this); }
};

/**
 * Types of server addresses we know.
 *
 * Sorting will prefer entries at the top of this list above ones at the bottom.
 */
enum ServerAddressType : uint8_t {
	SERVER_ADDRESS_DIRECT,      ///< Server-address is based on an hostname:port.
	SERVER_ADDRESS_INVITE_CODE, ///< Server-address is based on an invite code.
};

/**
 * Address to a game server.
 *
 * This generalises addresses which are based on different identifiers.
 */
class ServerAddress {
private:
	ServerAddress() = default;

public:
	ServerAddressType type;        ///< The type of this ServerAddress.
	std::string connection_string; ///< The connection string for this ServerAddress.

	/**
	 * Convert a string containing either "hostname", "hostname:port" or invite code to a ServerAddress.
	 * @param connection_string The string to parse.
	 * @param default_port The default port to set port to if not in connection_string.
	 * @param company_id Pointer to the company variable to set iff indicated.
	 * @return A valid ServerAddress of the parsed information.
	 */
	static ServerAddress Parse(std::string_view connection_string, uint16_t default_port, CompanyID *company_id = nullptr)
	{
		ServerAddress address;
		address.type = static_cast<ServerAddressType>(openttd_rust_server_address_parse({reinterpret_cast<const uint8_t *>(connection_string.data()), connection_string.size()}, default_port, reinterpret_cast<uint8_t *>(company_id), &address.connection_string));
		return address;
	}
};

#endif /* NETWORK_CORE_ADDRESS_H */
