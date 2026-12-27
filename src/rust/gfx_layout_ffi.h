/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file gfx_layout_ffi.h The text layout, which Rust owns (`gfx_layout.rs`): its lines, which C++ reads in place, and its entries. */
#ifndef RUST_GFX_LAYOUT_FFI_H
#define RUST_GFX_LAYOUT_FFI_H
#include "../gfx_type.h"
#include "byte_span_ffi.h"
#include "call_ffi.h"
#include "rust_vector.h"
class LayoutLine;
class LayoutRun;
#include "abi-record-gfx_layout.h"
/** The lines of a text, each of which Rust shares with its cache. */
using LayoutLines = RustVector<const LayoutLine *>;
extern "C" {
ptrdiff_t OPENTTD_RUST_CALL openttd_rust_get_char_at_position(OpenTTDByteSpan str, int32_t x, FontSize start_fontsize);
GlyphPosition OPENTTD_RUST_CALL openttd_rust_get_char_pos_in_string(OpenTTDByteSpan str, size_t pos, FontSize start_fontsize);
void OPENTTD_RUST_CALL openttd_rust_layouter_free(LayoutLines *layouter);
void OPENTTD_RUST_CALL openttd_rust_layouter_get_bounds(const LayoutLines *layouter, uint32_t *width, uint32_t *height);
/** `string` is the text that `layouter` was made of. */
ptrdiff_t OPENTTD_RUST_CALL openttd_rust_layouter_get_char_at_position(const LayoutLines *layouter, OpenTTDByteSpan string, int32_t x, size_t line_index);
/** Fills `layouter`, which holds nothing yet. */
void OPENTTD_RUST_CALL openttd_rust_layouter_new(LayoutLines *layouter, OpenTTDByteSpan str, int32_t maxw, FontSize fontsize);
}
#endif /* RUST_GFX_LAYOUT_FFI_H */
