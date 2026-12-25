/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file os_abstraction.h Network stuff has many things that needs to be
 *                        included and/or implemented by default.
 *                        All those things are in this file.
 */

#ifndef NETWORK_CORE_OS_ABSTRACTION_H
#define NETWORK_CORE_OS_ABSTRACTION_H

/* Include standard stuff per OS */

/* Windows stuff */
#if defined(_WIN32)
#include <errno.h>
#include <winsock2.h>
#include <ws2tcpip.h>
#include <windows.h>

/* Windows has some different names for some types */
typedef unsigned long in_addr_t;

/* Handle cross-compilation with --build=*-*-cygwin --host=*-*-mingw32 */
#if defined(__MINGW32__) && !defined(AI_ADDRCONFIG)
#	define AI_ADDRCONFIG               0x00000400
#endif

#if !(defined(__MINGW32__) || defined(__CYGWIN__))
	/* Windows has some different names for some types */
	typedef SSIZE_T ssize_t;
	typedef int socklen_t;
#	define IPPROTO_IPV6 41
#endif /* !(__MINGW32__ && __CYGWIN__) */
#endif /* _WIN32 */

/* UNIX stuff */
#if defined(UNIX)
#	if defined(OPENBSD) || defined(__NetBSD__)
#		define AI_ADDRCONFIG 0
#	endif
#	define SOCKET int
#	define INVALID_SOCKET -1
#	define closesocket close
/* Need this for FIONREAD on solaris */
#	define BSD_COMP

/* Includes needed for UNIX-like systems */
#	include <unistd.h>
#	include <sys/ioctl.h>
#	include <sys/socket.h>
#	include <netinet/in.h>
#	include <netinet/tcp.h>
#	include <arpa/inet.h>
#	include <net/if.h>
#	include <ifaddrs.h>
#	if !defined(INADDR_NONE)
#		define INADDR_NONE 0xffffffff
#	endif

#	if defined(__GLIBC__) && (__GLIBC__ <= 2) && (__GLIBC_MINOR__ <= 1)
		typedef uint32_t in_addr_t;
#	endif

#	include <errno.h>
#	include <sys/time.h>
#	include <netdb.h>

/* Haiku says it supports FD_SETSIZE fds, but it really only supports 512. */
#   if defined(__HAIKU__)
#		undef FD_SETSIZE
#		define FD_SETSIZE 512
#   endif

#endif /* UNIX */


#include "../../rust/network_address_ffi.h"

/**
 * Abstraction of a network error where all implementation details of the
 * error codes are encapsulated in Rust (os_abstraction.rs), which defines the record.
 */
class NetworkError : public OpenTTDNetworkError {
private:
	NetworkError() : OpenTTDNetworkError{} {}
	friend NetworkError GetSocketError(SOCKET d);
public:
	NetworkError(NetworkError &&other) noexcept : OpenTTDNetworkError(other) { other.message = {}; }
	~NetworkError() { openttd_rust_network_error_free(this); }

	bool HasError() const { return openttd_rust_network_error_has_error(this) != 0; }
	bool IsConnectInProgress() const { return openttd_rust_network_error_is_connect_in_progress(this) != 0; }

	/**
	 * Get the string representation of the error message.
	 * @return The string representation, valid as long as this error.
	 */
	std::string_view AsString()
	{
		OpenTTDByteSpan text = openttd_rust_network_error_as_string(this);
		return {reinterpret_cast<const char *>(text.data), text.size};
	}

	static NetworkError GetLast()
	{
		NetworkError error;
		openttd_rust_network_error_get_last(&error);
		return error;
	}
};

inline bool SetNonBlocking(SOCKET d) { return openttd_rust_set_non_blocking(d) != 0; }
inline bool SetNoDelay(SOCKET d) { return openttd_rust_set_no_delay(d) != 0; }
inline bool SetReusePort(SOCKET d) { return openttd_rust_set_reuse_port(d) != 0; }
inline NetworkError GetSocketError(SOCKET d)
{
	NetworkError error;
	openttd_rust_get_socket_error(d, &error);
	return error;
}

/* Make sure these structures have the size we expect them to be */
static_assert(sizeof(in_addr)  ==  4); ///< IPv4 addresses should be 4 bytes.
static_assert(sizeof(in6_addr) == 16); ///< IPv6 addresses should be 16 bytes.

struct SocketSender {
	SOCKET sock;

	ssize_t operator()(std::span<const uint8_t> buffer)
	{
		return send(this->sock, reinterpret_cast<const char *>(buffer.data()), static_cast<int>(buffer.size()), 0);
	}
};

struct SocketReceiver {
	SOCKET sock;

	ssize_t operator()(std::span<uint8_t> buffer)
	{
		return recv(this->sock, reinterpret_cast<char *>(buffer.data()), static_cast<int>(buffer.size()), 0);
	}
};

#endif /* NETWORK_CORE_OS_ABSTRACTION_H */
