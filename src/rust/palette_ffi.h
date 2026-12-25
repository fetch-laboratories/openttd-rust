/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file palette_ffi.h The colour functions of palette.cpp that are in Rust. */
#ifndef RUST_PALETTE_FFI_H
#define RUST_PALETTE_FFI_H
#include <cstdint>
#include "call_ffi.h"
struct Palette;
extern "C" {
void OPENTTD_RUST_CALL openttd_rust_palette_bind(const Palette *palette);
uint8_t OPENTTD_RUST_CALL openttd_rust_get_nearest_colour_index(uint8_t r, uint8_t g, uint8_t b);
uint8_t OPENTTD_RUST_CALL openttd_rust_get_nearest_colour_reshade_index(uint8_t b);
uint32_t OPENTTD_RUST_CALL openttd_rust_really_adjust_brightness(uint32_t colour, int32_t brightness);
}
#endif /* RUST_PALETTE_FFI_H */
