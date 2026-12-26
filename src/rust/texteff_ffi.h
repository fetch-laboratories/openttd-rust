/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file texteff_ffi.h Text effects, which Rust owns (`texteff.rs`). */
#ifndef RUST_TEXTEFF_FFI_H
#define RUST_TEXTEFF_FFI_H
#include <cstdint>
#include "call_ffi.h"
#include "byte_span_ffi.h"
extern "C" {
/** Add an encoded string that rises for a day from a place in the viewports. */
void OPENTTD_RUST_CALL openttd_rust_add_rising_text(OpenTTDByteSpan msg, int32_t center, int32_t y);
void OPENTTD_RUST_CALL openttd_rust_init_text_effects();
/** Move the rising texts upwards for a number of intervals of 30 milliseconds. */
void OPENTTD_RUST_CALL openttd_rust_move_all_text_effects(uint32_t count);
}
#endif /* RUST_TEXTEFF_FFI_H */
