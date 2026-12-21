/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_league_ffi.h Rust-owned `ScriptLeagueTable` bodies; see `script_league.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_LEAGUE_FFI_H
#define OPENTTD_RUST_SCRIPT_LEAGUE_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptTextInput;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_league_is_valid_league_table(const OpenTTDScriptHostServices *, uint8_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_league_new(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, const OpenTTDScriptTextInput *, const OpenTTDScriptTextInput *, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_league_is_valid_league_table_element(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_league_new_element(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint8_t, int64_t, int32_t, const OpenTTDScriptTextInput *, const OpenTTDScriptTextInput *, uint8_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_league_update_element_data(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int32_t, const OpenTTDScriptTextInput *, uint8_t, int64_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_league_update_element_score(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, int64_t, const OpenTTDScriptTextInput *);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_league_remove_element(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);
}
#endif /* OPENTTD_RUST_SCRIPT_LEAGUE_FFI_H */
