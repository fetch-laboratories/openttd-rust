/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_viewport_ffi.h Rust-owned `ScriptViewport` bodies; see `script_viewport.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_VIEWPORT_FFI_H
#define OPENTTD_RUST_SCRIPT_VIEWPORT_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptCommandPlan;
struct OpenTTDScriptHostServices;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_viewport_scroll_everyone_to(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_viewport_scroll_company_clients_to(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, int32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_viewport_scroll_client_to(OpenTTDScriptCommandPlan *, const OpenTTDScriptHostServices *, uint32_t, uint32_t);
}
#endif /* OPENTTD_RUST_SCRIPT_VIEWPORT_FFI_H */
