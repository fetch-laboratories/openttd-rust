/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_address_ffi.h Rust network addresses, sockets and their errors; os_abstraction.h includes the system's types first. */
#ifndef RUST_NETWORK_ADDRESS_FFI_H
#define RUST_NETWORK_ADDRESS_FFI_H
#include "byte_span_ffi.h"
#include "rust_vector.h"
#include "abi-record-network_address.h"
struct OpenTTDSocketListEntry;
extern "C" {
OpenTTDByteSpan openttd_rust_address_family_as_string(int family) noexcept;
void openttd_rust_get_peer_address(SOCKET, OpenTTDNetworkAddress *) noexcept;
void openttd_rust_get_sock_address(SOCKET, OpenTTDNetworkAddress *) noexcept;
void openttd_rust_get_socket_error(SOCKET, OpenTTDNetworkError *) noexcept;
void openttd_rust_network_address_as_string(OpenTTDNetworkAddress *, bool with_family, void *text) noexcept;
void openttd_rust_network_address_copy(OpenTTDNetworkAddress *, const OpenTTDNetworkAddress *) noexcept;
void openttd_rust_network_address_free(OpenTTDNetworkAddress *) noexcept;
void openttd_rust_network_address_get_address(OpenTTDNetworkAddress *) noexcept;
void openttd_rust_network_address_get_hostname(OpenTTDNetworkAddress *) noexcept;
uint16_t openttd_rust_network_address_get_port(const OpenTTDNetworkAddress *) noexcept;
uint8_t openttd_rust_network_address_is_family(OpenTTDNetworkAddress *, int family) noexcept;
uint8_t openttd_rust_network_address_is_in_netmask(OpenTTDNetworkAddress *, OpenTTDByteSpan netmask) noexcept;
void openttd_rust_network_address_listen(OpenTTDNetworkAddress *, int socktype, RustVector<OpenTTDSocketListEntry> *) noexcept;
void openttd_rust_network_address_new(OpenTTDNetworkAddress *, OpenTTDByteSpan hostname, uint16_t port, int family) noexcept;
void openttd_rust_network_address_set_port(OpenTTDNetworkAddress *, uint16_t port) noexcept;
OpenTTDNetworkAddress *openttd_rust_network_broadcast_list(size_t *count) noexcept;
OpenTTDByteSpan openttd_rust_network_error_as_string(OpenTTDNetworkError *) noexcept;
void openttd_rust_network_error_free(OpenTTDNetworkError *) noexcept;
void openttd_rust_network_error_get_last(OpenTTDNetworkError *) noexcept;
uint8_t openttd_rust_network_error_has_error(const OpenTTDNetworkError *) noexcept;
uint8_t openttd_rust_network_error_is_connect_in_progress(const OpenTTDNetworkError *) noexcept;
void openttd_rust_network_find_broadcast_ips() noexcept;
uint8_t openttd_rust_server_address_parse(OpenTTDByteSpan connection_string, uint16_t default_port, uint8_t *company_id, void *resolved) noexcept;
uint8_t openttd_rust_set_no_delay(SOCKET) noexcept;
uint8_t openttd_rust_set_non_blocking(SOCKET) noexcept;
uint8_t openttd_rust_set_reuse_port(SOCKET) noexcept;
void openttd_rust_socket_list_clear(RustVector<OpenTTDSocketListEntry> *) noexcept;
OpenTTDByteSpan openttd_rust_socket_type_as_string(int socktype) noexcept;
}
#endif /* RUST_NETWORK_ADDRESS_FFI_H */
