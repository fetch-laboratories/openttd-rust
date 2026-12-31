/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_base_ffi.h Rust's clients of a network game (network_base.rs), and what is said over their list (network_server.rs, network_client.rs, network_lifecycle.rs), for their C++ callers. */
#ifndef RUST_NETWORK_BASE_FFI_H
#define RUST_NETWORK_BASE_FFI_H
#include "byte_span_ffi.h"
struct NetworkClientInfo;
struct NetworkCompanyStats;
struct RustPoolCore;
extern "C" {
RustPoolCore *openttd_rust_network_client_info_pool();
NetworkClientInfo *openttd_rust_network_client_info_by_id(uint32_t client_id);
uint8_t openttd_rust_network_client_info_can_join(const NetworkClientInfo *info, uint8_t company_id);

uint8_t openttd_rust_network_can_join_company(uint8_t company_id);
uint8_t openttd_rust_network_client_is_connected();
uint8_t openttd_rust_network_client_prefer_team_chat(const NetworkClientInfo *cio);
void openttd_rust_network_client_request_move(uint8_t company_id);
void openttd_rust_network_client_send_chat(uint8_t action, uint8_t type, int32_t dest, OpenTTDByteSpan msg, int64_t data);
void openttd_rust_network_client_send_rcon(OpenTTDByteSpan password, OpenTTDByteSpan command);
uint8_t openttd_rust_network_is_valid_client_name(OpenTTDByteSpan client_name);
uint32_t openttd_rust_network_max_companies_allowed();
uint8_t openttd_rust_network_max_companies_reached();
uint8_t openttd_rust_network_validate_our_client_name();

uint8_t openttd_rust_network_company_has_clients(uint8_t company);
uint8_t openttd_rust_network_connect_game(OpenTTDByteSpan connection_string, uint8_t default_company, OpenTTDByteSpan join_server_password);
void openttd_rust_network_company_stats(NetworkCompanyStats *stats);
void openttd_rust_network_print_clients();
OpenTTDByteSpan openttd_rust_network_public_key_of_client(uint32_t client_id);
void openttd_rust_network_register_timers();
uint8_t openttd_rust_network_server_change_client_name(uint32_t client_id, OpenTTDByteSpan new_name);
void openttd_rust_network_server_do_move(uint32_t client_id, uint8_t company_id);
void openttd_rust_network_server_kick_client(uint32_t client_id, OpenTTDByteSpan reason);
uint32_t openttd_rust_network_server_kick_or_ban_client_ip(uint32_t client_id, bool ban, OpenTTDByteSpan reason);
uint32_t openttd_rust_network_server_kick_or_ban_ip(OpenTTDByteSpan ip, bool ban, OpenTTDByteSpan reason);
void openttd_rust_network_server_send_chat(uint8_t action, uint8_t desttype, int32_t dest, OpenTTDByteSpan msg, uint32_t from_id, int64_t data, bool from_admin);
void openttd_rust_network_server_send_external_chat(OpenTTDByteSpan source, uint16_t colour, OpenTTDByteSpan user, OpenTTDByteSpan msg);
void openttd_rust_network_server_show_status();

void openttd_rust_network_update_server_game_type();
/** Checks a name that its caller has trimmed. */
uint8_t openttd_rust_network_validate_server_name(OpenTTDByteSpan server_name);
}
#endif /* RUST_NETWORK_BASE_FFI_H */
