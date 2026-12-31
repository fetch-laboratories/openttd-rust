/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_server_ffi.h Rust's sockets of the server's clients (network_server.rs), for the C++ that reads or makes one. */
#ifndef RUST_NETWORK_SERVER_FFI_H
#define RUST_NETWORK_SERVER_FFI_H
#include "network_address_ffi.h"
#include "network_command_ffi.h"
#include "network_tcp_ffi.h"
#include "owned_bytes.h"
#include "../network/network_type.h"
#include <array>
struct NetworkClientInfo;
struct RustPoolCore;
#include "abi-record-network_server.h"
extern "C" {
ServerNetworkGameSocketHandler *openttd_rust_network_client_socket_by_id(uint32_t client_id) noexcept;
OpenTTDByteSpan openttd_rust_network_client_socket_name() noexcept;
RustPoolCore *openttd_rust_network_client_socket_pool() noexcept;
void openttd_rust_network_server_accept_connection(SOCKET s, const OpenTTDNetworkAddress *address) noexcept;
/** ServerNetworkGameSocketHandler::ValidateClient; the socket is closed where the answer is 0. */
uint8_t openttd_rust_network_server_validate_client(SOCKET s, OpenTTDNetworkAddress *address) noexcept;
}
#endif /* RUST_NETWORK_SERVER_FFI_H */
