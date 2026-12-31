/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_game_ffi.h Rust's game info, game list and discovery (network_game_info.rs, network_gamelist.rs, network_udp.rs). */
#ifndef RUST_NETWORK_GAME_FFI_H
#define RUST_NETWORK_GAME_FFI_H
#include "byte_span_ffi.h"
struct NetworkGame;
struct NetworkGameInfo;
extern "C" {
NetworkGame *openttd_rust_network_add_server(OpenTTDByteSpan connection_string, bool manually, bool never_expire) noexcept;
void openttd_rust_network_game_list_remove_item(const NetworkGame *) noexcept;
void openttd_rust_network_query_server(OpenTTDByteSpan connection_string) noexcept;
void openttd_rust_network_rebuild_host_list() noexcept;
uint8_t openttd_rust_network_spectator_count() noexcept;
void openttd_rust_network_udp_search_game() noexcept;
}
#endif /* RUST_NETWORK_GAME_FFI_H */
