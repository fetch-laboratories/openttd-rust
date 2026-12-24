/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_subsidy_ffi.h Rust-owned `ScriptSubsidy` bodies; see `script_subsidy.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_SUBSIDY_FFI_H
#define OPENTTD_RUST_SCRIPT_SUBSIDY_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDClockServices;
const OpenTTDClockServices &GetRustClockServices() noexcept;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_is_valid_subsidy(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_is_awarded(uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_create(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint8_t, uint32_t, int64_t, uint32_t, int64_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_get_awarded_to(uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_get_expire_date(const OpenTTDClockServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_get_cargo_type(uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_get_source_type(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_get_source_index(uint16_t);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_get_destination_type(uint16_t);
int64_t OPENTTD_RUST_CALL openttd_rust_script_subsidy_get_destination_index(uint16_t);
}
#endif /* OPENTTD_RUST_SCRIPT_SUBSIDY_FFI_H */
