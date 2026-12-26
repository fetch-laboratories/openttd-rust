/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file tcp_connect_ffi.h Rust's connection attempts (tcp_connect.rs); os_abstraction.h includes the system's types first. */
#ifndef RUST_TCP_CONNECT_FFI_H
#define RUST_TCP_CONNECT_FFI_H
#include "byte_span_ffi.h"
#include "network_address_ffi.h"
class TCPConnecter;
class TCPServerConnecter;
/** A connection attempt, by the handle of it that C++ holds. */
struct OpenTTDTcpConnecter;
/** The table of callbacks, generated from `tcp_connect.rs`. */
struct OpenTTDTcpConnecterServices;
const OpenTTDTcpConnecterServices &GetRustTcpConnecterServices() noexcept;
extern "C" {
void openttd_rust_server_connecter_set_connected(TCPServerConnecter *, SOCKET) noexcept;
void openttd_rust_server_connecter_set_failure(TCPServerConnecter *) noexcept;
void openttd_rust_tcp_connecter_bind(const OpenTTDTcpConnecterServices *) noexcept;
void openttd_rust_tcp_connecter_check_callbacks() noexcept;
const OpenTTDTcpConnecter *openttd_rust_tcp_connecter_create(TCPConnecter *, OpenTTDByteSpan connection_string, uint16_t default_port, const OpenTTDNetworkAddress *bind_address, int family) noexcept;
void openttd_rust_tcp_connecter_create_query(OpenTTDByteSpan connection_string) noexcept;
void openttd_rust_tcp_connecter_kill(const OpenTTDTcpConnecter *) noexcept;
void openttd_rust_tcp_connecter_kill_all() noexcept;
void openttd_rust_tcp_connecter_release(const OpenTTDTcpConnecter *) noexcept;
}
#endif /* RUST_TCP_CONNECT_FFI_H */
