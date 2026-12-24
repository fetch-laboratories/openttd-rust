/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_engine_ffi.h Rust-owned `ScriptEngine`, `ScriptEngineList` and engine preview event bodies; see `script_engine.rs`, `script_enginelist.rs` and `script_event_types.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_ENGINE_FFI_H
#define OPENTTD_RUST_SCRIPT_ENGINE_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_is_valid(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_is_buildable(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_cargo_type(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_can_refit_cargo(const OpenTTDScriptHostServices *, uint16_t, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_can_pull_cargo(const OpenTTDScriptHostServices *, uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_capacity(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_reliability(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_max_speed(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_price(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_max_age(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_running_cost(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_power(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_weight(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_max_tractive_effort(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_engine_design_date(const OpenTTDScriptHostServices *, uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_engine_vehicle_type(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_is_wagon(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_can_run_on_rail(const OpenTTDScriptHostServices *, uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_has_power_on_rail(const OpenTTDScriptHostServices *, uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_has_power_on_road(const OpenTTDScriptHostServices *, uint16_t, int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_engine_road_type(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_engine_rail_type(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_is_articulated(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_engine_plane_type(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_maximum_order_distance(const OpenTTDScriptHostServices *, uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_engine_all_rail_types(const OpenTTDScriptHostServices *, uint16_t, OpenTTDScriptList *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_enable_for_company(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_disable_for_company(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int32_t);

void OPENTTD_RUST_CALL openttd_rust_script_engine_list(const OpenTTDScriptHostServices *, OpenTTDScriptList *, uint8_t);

uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_preview_is_engine_valid(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_preview_cargo_type(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_engine_preview_capacity(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_engine_preview_max_speed(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_preview_price(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_engine_preview_running_cost(const OpenTTDScriptHostServices *, uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_engine_preview_vehicle_type(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_engine_preview_accept(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_event_accept_merger(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t);
}
#endif /* OPENTTD_RUST_SCRIPT_ENGINE_FFI_H */
