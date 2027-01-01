/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_base_ffi.h Rust's clients of a network game (network_base.rs), and what is said over their list (network_server.rs, network_client.rs, network_lifecycle.rs), for their C++ callers. */
#ifndef RUST_NETWORK_BASE_FFI_H
#define RUST_NETWORK_BASE_FFI_H
#include "byte_span_ffi.h"
struct NetworkClientInfo;
struct NetworkCompanyStats;
struct RustPoolCore;
extern "C" {
RustPoolCore *openttd_rust_network_admin_socket_pool();
RustPoolCore *openttd_rust_network_client_info_pool();
RustPoolCore *openttd_rust_network_client_socket_pool() noexcept;
NetworkClientInfo *openttd_rust_network_client_info_by_id(uint32_t client_id);

uint8_t openttd_rust_network_can_join_company(uint8_t company_id);
uint8_t openttd_rust_network_client_is_connected();
void openttd_rust_network_client_request_move(uint8_t company_id);

void openttd_rust_network_company_stats(NetworkCompanyStats *stats);
void openttd_rust_network_register_timers();
void openttd_rust_network_server_do_move(uint32_t client_id, uint8_t company_id);
}
#endif /* RUST_NETWORK_BASE_FFI_H */
