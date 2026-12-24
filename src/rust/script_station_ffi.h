/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_station_ffi.h Rust-owned bodies of `ScriptStation`, `ScriptBaseStation`, `ScriptWaypoint` and `ScriptAirport`, and of the station, waypoint, depot, industry and station tile list constructors; see `script_station.rs`, `script_basestation.rs`, `script_waypoint.rs`, `script_airport.rs`, `script_stationlist.rs`, `script_waypointlist.rs`, `script_depotlist.rs` and `script_tilelist.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_STATION_FFI_H
#define OPENTTD_RUST_SCRIPT_STATION_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
struct OpenTTDScriptTextInput;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_station_is_valid_station(const OpenTTDScriptHostServices *, uint16_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_station_id(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_station_cargo_waiting(const OpenTTDScriptHostServices *, uint16_t, bool, uint16_t, bool, uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_station_cargo_planned(const OpenTTDScriptHostServices *, uint16_t, bool, uint16_t, bool, uint16_t, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_station_has_cargo_rating(const OpenTTDScriptHostServices *, uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_station_cargo_rating(const OpenTTDScriptHostServices *, uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_station_coverage_radius(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_station_station_coverage_radius(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_station_distance_manhattan(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_station_distance_square(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_station_is_within_town_influence(const OpenTTDScriptHostServices *, uint16_t, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_station_has_station_type(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_station_has_road_type(const OpenTTDScriptHostServices *, uint16_t, int32_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_station_nearest_town(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_station_is_airport_closed(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_station_open_close_airport(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);

int32_t OPENTTD_RUST_CALL openttd_rust_script_base_station_owner(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_base_station_set_name(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_base_station_location(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_base_station_construction_date(const OpenTTDScriptHostServices *, uint16_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_waypoint_id(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_waypoint_has_type(const OpenTTDScriptHostServices *, uint16_t, uint32_t);

uint8_t OPENTTD_RUST_CALL openttd_rust_script_airport_is_valid_type(uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_airport_is_information_available(uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_price(uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_airport_is_hangar_tile(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_airport_is_airport_tile(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_width(uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_height(uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_coverage_radius(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_num_hangars(const OpenTTDScriptHostServices *, uint32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_airport_hangar_of_airport(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_airport_build(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint32_t, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_airport_remove(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_airport_type(const OpenTTDScriptHostServices *, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_noise_level_increase(const OpenTTDScriptHostServices *, uint32_t, uint32_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_airport_nearest_town(const OpenTTDScriptHostServices *, uint32_t, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_maintenance_cost_factor(uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_monthly_maintenance_cost(uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_airport_num_helipads(uint32_t);

void OPENTTD_RUST_CALL openttd_rust_script_station_list(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_script_station_list_vehicle(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_script_station_list_cargo(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t, uint32_t, uint16_t, uint8_t, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_station_list_cargo_waiting(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t, uint16_t, uint8_t, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_station_list_cargo_planned(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t, uint16_t, uint8_t, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_waypoint_list(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_script_waypoint_list_vehicle(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_script_depot_list(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_script_tile_list_industry_accepting(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_script_tile_list_industry_producing(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_script_tile_list_station_type(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t, uint32_t);
void OPENTTD_RUST_CALL openttd_rust_script_tile_list_station_coverage(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint16_t);
}
#endif /* OPENTTD_RUST_SCRIPT_STATION_FFI_H */
