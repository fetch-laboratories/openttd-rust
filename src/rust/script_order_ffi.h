/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_order_ffi.h Rust-owned `ScriptOrder`, `ScriptDate`, `ScriptBase` and `ScriptNewGRF` bodies; see `script_order.rs`, `script_date.rs`, `script_base.rs` and `script_newgrf.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_ORDER_FFI_H
#define OPENTTD_RUST_SCRIPT_ORDER_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDClockServices;
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
const OpenTTDClockServices &GetRustClockServices() noexcept;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_are_order_flags_valid(const OpenTTDScriptHostServices *, uint32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_valid_conditional_order(int32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_valid_vehicle_order(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_goto_station_order(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_goto_depot_order(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_goto_waypoint_order(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_conditional_order(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_void_order(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_refit_order(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_current_order_part_of_order_list(const OpenTTDScriptHostServices *, uint32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_order_resolve_order_position(const OpenTTDScriptHostServices *, uint32_t, int32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_count(const OpenTTDScriptHostServices *, uint32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_destination(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_flags(const OpenTTDScriptHostServices *, uint32_t, int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_jump_to(const OpenTTDScriptHostServices *, uint32_t, int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_condition(const OpenTTDScriptHostServices *, uint32_t, int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_compare_function(const OpenTTDScriptHostServices *, uint32_t, int32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_compare_value(const OpenTTDScriptHostServices *, uint32_t, int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_order_get_stop_location(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_refit(const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_set_order_jump_to(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_set_order_condition(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_set_order_compare_function(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_set_order_compare_value(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_set_stop_location(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_set_order_refit(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_append_order(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_append_conditional_order(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_insert_order(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, uint32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_insert_conditional_order(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_remove_order(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_skip_to_order(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t);
void OPENTTD_RUST_CALL openttd_rust_script_order_set_order_flags(uint32_t, int32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_set_order_flags_round(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_move_order(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_copy_orders(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_share_orders(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_unshare_orders(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_distance(const OpenTTDScriptHostServices *, uint32_t, uint32_t, uint32_t);

uint8_t OPENTTD_RUST_CALL openttd_rust_script_date_is_valid_date(int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_date_get_current_date();
int64_t OPENTTD_RUST_CALL openttd_rust_script_date_get_year(const OpenTTDClockServices *, int32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_date_get_month(const OpenTTDClockServices *, int32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_date_get_day_of_month(const OpenTTDClockServices *, int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_date_get_date(const OpenTTDClockServices *, int64_t, int64_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_date_get_system_time();

uint32_t OPENTTD_RUST_CALL openttd_rust_script_base_rand();
uint32_t OPENTTD_RUST_CALL openttd_rust_script_base_rand_range(int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_base_chance(int64_t, int64_t);

void OPENTTD_RUST_CALL openttd_rust_script_newgrf_list(OpenTTDScriptList *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_newgrf_is_loaded(int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_newgrf_get_version(int64_t);
}
#endif /* OPENTTD_RUST_SCRIPT_ORDER_FFI_H */
