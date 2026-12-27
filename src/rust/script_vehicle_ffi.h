/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_vehicle_ffi.h Rust-owned `ScriptVehicle` and vehicle list bodies, and the predicates of `ScriptBaseStation`, `ScriptGameSettings` and `ScriptWaypoint` they call; see `script_vehicle.rs`, `script_vehiclelist.rs`, `script_basestation.rs`, `script_gamesettings.rs` and `script_waypoint.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_VEHICLE_FFI_H
#define OPENTTD_RUST_SCRIPT_VEHICLE_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
struct OpenTTDScriptTextInput;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_is_valid(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_is_primary(const OpenTTDScriptHostServices *, uint32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_owner(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_num_wagons(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_length(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_build(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_build_with_refit(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_build_with_refit_capacity(const OpenTTDScriptHostServices *, uint32_t, uint16_t, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_clone(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint32_t, bool);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_move_wagon(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int64_t, int64_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_move_wagon_chain(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int64_t, int64_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_refit_capacity(const OpenTTDScriptHostServices *, uint32_t, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_refit(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_sell(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_sell_wagon(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_sell_wagon_chain(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_send_to_depot(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_send_to_depot_for_servicing(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_is_in_depot(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_is_stopped_in_depot(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_start_stop(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_reverse(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_set_name(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, const OpenTTDScriptTextInput *);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_location(const OpenTTDScriptHostServices *, uint32_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_engine_type(const OpenTTDScriptHostServices *, uint32_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_wagon_engine_type(const OpenTTDScriptHostServices *, uint32_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_unit_number(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_age(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_wagon_age(const OpenTTDScriptHostServices *, uint32_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_max_age(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_age_left(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_current_speed(const OpenTTDScriptHostServices *, uint32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_state(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_running_cost(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_profit_this_year(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_profit_last_year(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_current_value(const OpenTTDScriptHostServices *, uint32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_vehicle_type(const OpenTTDScriptHostServices *, uint32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_road_type(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_capacity(const OpenTTDScriptHostServices *, uint32_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_cargo_load(const OpenTTDScriptHostServices *, uint32_t, uint8_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_group_id(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_is_articulated(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_has_shared_orders(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_reliability(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_vehicle_maximum_order_distance(const OpenTTDScriptHostServices *, uint32_t);

void OPENTTD_RUST_CALL openttd_rust_script_vehicle_list_station(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t, bool, int64_t);
void OPENTTD_RUST_CALL openttd_rust_script_vehicle_list_waypoint(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_vehicle_list_depot(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_script_vehicle_list_shared_orders(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_script_vehicle_list_group(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_vehicle_list_default_group(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t);

uint8_t OPENTTD_RUST_CALL openttd_rust_script_base_station_is_valid(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_game_settings_is_disabled_vehicle_type(uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_game_settings_is_valid(OpenTTDByteSpan setting);
int64_t OPENTTD_RUST_CALL openttd_rust_script_game_settings_get_value(OpenTTDByteSpan setting);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_game_settings_set_value(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, OpenTTDByteSpan setting, int64_t value);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_waypoint_is_valid(const OpenTTDScriptHostServices *, uint16_t);
}
#endif /* OPENTTD_RUST_SCRIPT_VEHICLE_FFI_H */
