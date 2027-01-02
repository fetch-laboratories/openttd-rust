/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file glyph_search_ffi.h The search for missing glyphs and the numbers that measure a column, which Rust owns (`strings/glyphs.rs`). */
#ifndef RUST_GLYPH_SEARCH_FFI_H
#define RUST_GLYPH_SEARCH_FFI_H
#include "../gfx_type.h"
#include "call_ffi.h"
extern "C" {
uint64_t OPENTTD_RUST_CALL openttd_rust_get_param_max_digits(uint32_t count, FontSize size);
}
#endif /* RUST_GLYPH_SEARCH_FFI_H */
