/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_tcp_ffi.h Rust TCP sockets; os_abstraction.h includes the system's types first. */
#ifndef RUST_NETWORK_TCP_FFI_H
#define RUST_NETWORK_TCP_FFI_H
#include <array>
#include "packet_ffi.h"
#include "abi-record-network_tcp.h"
/** The answer of a sending or a receipt that asks for the virtual CloseConnection. */
static constexpr uint8_t RUST_TCP_CLOSE_CONNECTION = UINT8_MAX;
extern "C" {
void openttd_rust_tcp_socket_new(OpenTTDNetworkTCPSocketHandler *, SOCKET s) noexcept;
void openttd_rust_tcp_socket_free(OpenTTDNetworkTCPSocketHandler *) noexcept;
uint8_t openttd_rust_tcp_can_send_receive(OpenTTDNetworkTCPSocketHandler *) noexcept;
void openttd_rust_tcp_close_connection(OpenTTDNetworkTCPSocketHandler *) noexcept;
void openttd_rust_tcp_close_socket(OpenTTDNetworkTCPSocketHandler *) noexcept;
uint8_t openttd_rust_tcp_receive_packet(OpenTTDNetworkTCPSocketHandler *, OpenTTDPacketState *packet) noexcept;
void openttd_rust_tcp_send_packet(OpenTTDNetworkTCPSocketHandler *, OpenTTDPacketState *packet) noexcept;
uint8_t openttd_rust_tcp_send_packets(OpenTTDNetworkTCPSocketHandler *, bool closing_down) noexcept;
}
#endif /* RUST_NETWORK_TCP_FFI_H */
