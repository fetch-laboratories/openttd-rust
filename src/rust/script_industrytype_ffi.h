/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_industrytype_ffi.h Rust-owned `ScriptIndustryType` and `ScriptIndustryTypeList` bodies; see `script_industrytype.rs` and `script_industrytypelist.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_INDUSTRYTYPE_FFI_H
#define OPENTTD_RUST_SCRIPT_INDUSTRYTYPE_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptList;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_is_valid_industry_type(uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_is_raw_industry(uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_is_processing_industry(uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_production_can_increase(const OpenTTDScriptHostServices *, uint8_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_get_construction_cost(const OpenTTDScriptHostServices *, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_can_build_industry(const OpenTTDScriptHostServices *, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_can_prospect_industry(const OpenTTDScriptHostServices *, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_build_industry(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint8_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_prospect_industry(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_is_built_on_water(uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_has_heliport(uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_has_dock(uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_industrytype_resolve_new_grf_id(int64_t, int64_t);
void OPENTTD_RUST_CALL openttd_rust_script_industrytype_get_produced_cargo(OpenTTDScriptList *, uint8_t);
void OPENTTD_RUST_CALL openttd_rust_script_industrytype_get_accepted_cargo(OpenTTDScriptList *, uint8_t);
void OPENTTD_RUST_CALL openttd_rust_script_industry_type_list(OpenTTDScriptList *);
}
#endif /* OPENTTD_RUST_SCRIPT_INDUSTRYTYPE_FFI_H */
