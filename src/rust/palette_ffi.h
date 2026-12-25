/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file palette_ffi.h The current palette and the colour functions of `palette.rs`. */
#ifndef RUST_PALETTE_FFI_H
#define RUST_PALETTE_FFI_H
#include <cstdint>
#include "call_ffi.h"
#include "../gfx_type.h"
extern "C" {
extern Palette _cur_palette; ///< Current palette, which Rust defines.
uint8_t OPENTTD_RUST_CALL openttd_rust_copy_palette(Palette *local_palette, uint8_t force_copy);
uint8_t OPENTTD_RUST_CALL openttd_rust_get_colour_gradient(uint8_t colour, uint8_t shade);
uint16_t OPENTTD_RUST_CALL openttd_rust_get_contrast_colour(uint8_t background, uint8_t threshold);
void OPENTTD_RUST_CALL openttd_rust_gfx_init_palettes();
void OPENTTD_RUST_CALL openttd_rust_set_colour_gradient(uint8_t colour, uint8_t shade, uint8_t palette_index);
}
#endif /* RUST_PALETTE_FFI_H */
