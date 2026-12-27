/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file network_game_ffi.h Rust's game info, game list and discovery (network_game_info.rs, network_gamelist.rs, network_udp.rs). */
#ifndef RUST_NETWORK_GAME_FFI_H
#define RUST_NETWORK_GAME_FFI_H
#include "byte_span_ffi.h"
struct NetworkGame;
struct NetworkGameInfo;
struct OpenTTDPacketState;
extern "C" {
NetworkGame *openttd_rust_network_add_server(OpenTTDByteSpan connection_string, bool manually, bool never_expire) noexcept;
void openttd_rust_network_background_udp_loop() noexcept;
void openttd_rust_network_check_game_compatibility(NetworkGameInfo *) noexcept;
/** With \a newgrf_lookup_table, the NewGRFs may be indices in the table that openttd_rust_network_newgrf_lookup_read fills. */
void openttd_rust_network_game_info_deserialize(OpenTTDPacketState *, NetworkGameInfo *, bool newgrf_lookup_table) noexcept;
/** Writes the server's current info. */
void openttd_rust_network_game_info_serialize_current(OpenTTDPacketState *, bool send_newgrf_names) noexcept;
NetworkGame *openttd_rust_network_game_list_add_item(OpenTTDByteSpan connection_string) noexcept;
void openttd_rust_network_game_list_remove_expired() noexcept;
void openttd_rust_network_game_list_remove_item(const NetworkGame *) noexcept;
/** Reads the NewGRF at \a index of the lookup table. */
void openttd_rust_network_newgrf_lookup_read(OpenTTDPacketState *, uint32_t index) noexcept;
void openttd_rust_network_query_server(OpenTTDByteSpan connection_string) noexcept;
void openttd_rust_network_rebuild_host_list() noexcept;
OpenTTDByteSpan openttd_rust_network_revision_string() noexcept;
uint8_t openttd_rust_network_spectator_count() noexcept;
void openttd_rust_network_udp_search_game() noexcept;
void openttd_rust_network_update_game_window() noexcept;
}
#endif /* RUST_NETWORK_GAME_FFI_H */
