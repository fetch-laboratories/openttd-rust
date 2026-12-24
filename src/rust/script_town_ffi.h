/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_town_ffi.h Rust-owned `ScriptTown` and `ScriptTownEffectList` bodies; see `script_town.rs` and `script_townlist.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_TOWN_FFI_H
#define OPENTTD_RUST_SCRIPT_TOWN_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
struct OpenTTDScriptTextInput;
struct OpenTTDTownCommandServices;
const OpenTTDTownCommandServices &GetRustTownCommandServices() noexcept;
extern "C" {
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_town_count(void);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_is_valid_town(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_set_name(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_set_text(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_population(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_house_count(uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_town_get_location(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_last_month_production(uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_last_month_supplied(uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_last_month_transported_percentage(uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_last_month_received(uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_set_cargo_goal(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int32_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_cargo_goal(const OpenTTDScriptHostServices *, uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_set_growth_rate(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_growth_rate(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_distance_manhattan_to_tile(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_distance_square_to_tile(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_is_within_town_influence(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_has_statue(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_is_city(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_road_rework_duration(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_fund_buildings_duration(uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_town_get_exclusive_rights_company(const OpenTTDScriptHostServices *, uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_exclusive_rights_duration(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_is_action_available(const OpenTTDScriptHostServices *, const OpenTTDTownCommandServices *, uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_perform_town_action(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, const OpenTTDTownCommandServices *, uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_expand_town(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_found_town(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, int32_t, bool, int32_t, const OpenTTDScriptTextInput *);
int32_t OPENTTD_RUST_CALL openttd_rust_script_town_get_rating(const OpenTTDScriptHostServices *, uint16_t, int32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_detailed_rating(const OpenTTDScriptHostServices *, uint16_t, int32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_town_change_rating(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int32_t, int64_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_town_get_allowed_noise(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_town_get_road_layout(uint16_t);
void OPENTTD_RUST_CALL openttd_rust_script_town_effect_list(OpenTTDScriptList *);
}
#endif /* OPENTTD_RUST_SCRIPT_TOWN_FFI_H */
