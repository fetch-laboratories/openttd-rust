/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_order_ffi.h Rust-owned `ScriptOrder` order rules; see `script_order.rs`. */
#ifndef OPENTTD_RUST_SCRIPT_ORDER_FFI_H
#define OPENTTD_RUST_SCRIPT_ORDER_FFI_H
#include <stdint.h>
#include "call_ffi.h"
struct OpenTTDScriptHostServices;
extern "C" {
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_get_order_type_by_tile(const OpenTTDScriptHostServices *, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_are_order_flags_valid(const OpenTTDScriptHostServices *, uint32_t, uint32_t);
uint8_t OPENTTD_RUST_CALL openttd_rust_script_order_is_valid_conditional_order(int32_t, int32_t);
}
#endif /* OPENTTD_RUST_SCRIPT_ORDER_FFI_H */
