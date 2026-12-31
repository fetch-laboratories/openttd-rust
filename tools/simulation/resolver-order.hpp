/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file resolver-order.hpp Connections and datagrams of both builds: loopback alone, and a resolver behind the game thread's own store. */
#ifndef RESOLVER_ORDER_HPP
#define RESOLVER_ORDER_HPP

#include "3rdparty/fmt/format.h"
#include <chrono>
#include <condition_variable>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <mutex>
#include <netdb.h>
#include <netinet/in.h>
#include <pthread.h>
#include <string_view>
#include <sys/socket.h>

/* TCPConnecter::CheckActivity stores Status::Resolving after it has started the resolver
 * thread. A resolver that finishes first has its Status::Connecting overwritten, and the
 * connecter never connects (#1016). The game stores inside NetworkBackgroundLoop, so a
 * resolver waits here until a call that ended after it started. An adapter that includes this
 * wraps console_adapter.RESOLVER_ORDER. The Rust game loop calls the loop's body without the
 * symbol, so an adapter whose clients connect there also has LoopEnded called by the observer of
 * native_test_support.rs. */
static std::mutex _loop_mutex;
static std::condition_variable _loop_ended;
static uint64_t _loops; ///< Ended NetworkBackgroundLoop calls, under the mutex.

extern "C" int __real_getaddrinfo(const char *, const char *, const addrinfo *, addrinfo **);
extern "C" int __wrap_getaddrinfo(const char *node, const char *service, const addrinfo *hints, addrinfo **res)
{
	char name[16] = {};
	pthread_getname_np(pthread_self(), name, sizeof(name));
	if (std::string_view(name) == "ottd:resolve") {
		/* Bounded, as a connecter's destructor joins its resolver on the game's thread. */
		std::unique_lock lock(_loop_mutex);
		/* By the system's clock, which clock-step.hpp does not move. */
		bool ordered = _loop_ended.wait_until(lock, std::chrono::system_clock::now() + std::chrono::seconds(2), [entered = _loops]() { return _loops > entered; });
		fmt::print(stderr, "RESOLVE {}\n", ordered ? "ordered" : "expired");
	}
	/* No name server is asked: a name has no address, except `localhost`, which has two. The game always
	 * passes hints, and asks for `localhost` in any family. */
	addrinfo numeric = *hints;
	numeric.ai_flags |= AI_NUMERICHOST;
	if (node == nullptr || std::string_view(node) != "localhost") return __real_getaddrinfo(node, service, &numeric, res);
	numeric.ai_flags &= ~AI_ADDRCONFIG;
	int error = __real_getaddrinfo("::1", service, &numeric, res);
	/* The C library frees each entry of a list by itself. */
	return error != 0 ? error : __real_getaddrinfo("127.0.0.1", service, &numeric, &(*res)->ai_next);
}

/** Whether the address is one of this machine's own loopback addresses, or of no network. */
static bool IsLocal(const sockaddr *address)
{
	if (address->sa_family == AF_INET) return ntohl(reinterpret_cast<const sockaddr_in *>(address)->sin_addr.s_addr) >> 24 == 127;
	if (address->sa_family == AF_INET6) return IN6_IS_ADDR_LOOPBACK(&reinterpret_cast<const sockaddr_in6 *>(address)->sin6_addr);
	return true;
}

/* A connection that would leave this machine ends the game. */
extern "C" int __real_connect(int, const sockaddr *, socklen_t);
extern "C" int __wrap_connect(int sock, const sockaddr *address, socklen_t length)
{
	if (!IsLocal(address)) {
		fmt::print(stderr, "CONNECT leaves this machine\n");
		std::abort();
	}
	return __real_connect(sock, address, length);
}

static uint _broadcasts; ///< Datagrams sent to the scripted peer in place of a network.

/* A broadcast goes to the peer whose loopback port the scenario names instead, once for each network of
 * this machine; any other datagram that would leave it ends the game. */
extern "C" ssize_t __real_sendto(int, const void *, size_t, int, const sockaddr *, socklen_t);
extern "C" ssize_t __wrap_sendto(int sock, const void *data, size_t size, int flags, const sockaddr *address, socklen_t length)
{
	if (address == nullptr || IsLocal(address)) return __real_sendto(sock, data, size, flags, address, length);
	int broadcast = 0;
	socklen_t option = sizeof(broadcast);
	const char *port = std::getenv("CONTENT_PROBE_UDP");
	if (port == nullptr || address->sa_family != AF_INET || getsockopt(sock, SOL_SOCKET, SO_BROADCAST, &broadcast, &option) != 0 || broadcast == 0) {
		fmt::print(stderr, "SENDTO leaves this machine\n");
		std::abort();
	}
	sockaddr_in peer{};
	peer.sin_family = AF_INET;
	peer.sin_port = htons(static_cast<uint16_t>(std::atoi(port)));
	peer.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
	_broadcasts++;
	return __real_sendto(sock, data, size, flags, reinterpret_cast<const sockaddr *>(&peer), sizeof(peer));
}

/** Let the resolvers go on that started before this. */
static void LoopEnded()
{
	{
		std::lock_guard lock(_loop_mutex);
		_loops++;
	}
	_loop_ended.notify_all();
}

extern "C" void __real__Z21NetworkBackgroundLoopv();
extern "C" void __wrap__Z21NetworkBackgroundLoopv()
{
	__real__Z21NetworkBackgroundLoopv();
	LoopEnded();
}

#endif /* RESOLVER_ORDER_HPP */
