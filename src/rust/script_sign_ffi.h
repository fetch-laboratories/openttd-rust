/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_sign_ffi.h Rust-owned `ScriptSign` bodies; see `script_sign.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_SIGN_FFI_H
#define OPENTTD_RUST_SCRIPT_SIGN_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
struct OpenTTDScriptTextInput;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_sign_is_valid_sign(const OpenTTDScriptHostServices *, uint16_t);
int32_t OPENTTD_RUST_CALL openttd_rust_script_sign_get_owner(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_sign_set_name(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t, const OpenTTDScriptTextInput *);
uint32_t OPENTTD_RUST_CALL openttd_rust_script_sign_get_location(const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_sign_remove_sign(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint16_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_sign_build_sign(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, const OpenTTDScriptTextInput *);
}
#endif /* OPENTTD_RUST_SCRIPT_SIGN_FFI_H */
