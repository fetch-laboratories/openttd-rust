/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_industry_ffi.h Rust-owned `ScriptIndustry` bodies and cargo lists; see `script_industry.rs` and `script_industrylist.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_INDUSTRY_FFI_H
#define OPENTTD_RUST_SCRIPT_INDUSTRY_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
struct OpenTTDScriptTextInput;
extern "C" {
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_industry_count(void);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_is_valid_industry(uint16_t);
uint16_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_industry_id(const OpenTTDScriptHostServices *, uint32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_construction_date(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_set_text(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
int32_t OPENTTD_RUST_CALL openttd_rust_script_industry_is_cargo_accepted(uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_stockpiled_cargo(uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_last_month_production(uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_last_month_transported(uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_last_month_transported_percentage(uint16_t, uint8_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_location(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_amount_of_stations_around(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_distance_manhattan_to_tile(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_distance_square_to_tile(const OpenTTDScriptHostServices *, uint16_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_is_built_on_water(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_has_heliport(uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_heliport_location(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_has_dock(uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_dock_location(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_industry_type(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_last_production_year(uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_cargo_last_accepted_date(uint16_t, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_control_flags(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_set_control_flags(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int64_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_exclusive_supplier(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_set_exclusive_supplier(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int32_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_exclusive_consumer(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_set_exclusive_consumer(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int32_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industry_get_production_level(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industry_set_production_level(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int64_t, bool, const OpenTTDScriptTextInput *);
void OPENTTD_RUST_CALL openttd_rust_script_industry_list_cargo_accepting(OpenTTDScriptList *, uint8_t);
void OPENTTD_RUST_CALL openttd_rust_script_industry_list_cargo_producing(OpenTTDScriptList *, uint8_t);
}
#endif /* OPENTTD_RUST_SCRIPT_INDUSTRY_FFI_H */
