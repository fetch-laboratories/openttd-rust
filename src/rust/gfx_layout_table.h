/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file gfx_layout_table.h The table a platform with a text layout of its own fills (`gfx_layout_native.cpp`), and the entry it calls back; only that file includes this header. */
#ifndef RUST_GFX_LAYOUT_TABLE_H
#define RUST_GFX_LAYOUT_TABLE_H
#include "gfx_layout_ffi.h"
#include "abi-table-gfx_layout.h"
extern "C" {
/** Copies the run's arrays of `count` elements; `runs` is what `next_line` was called with. */
void OPENTTD_RUST_CALL openttd_rust_layout_add_run(void *runs, LayoutFont font, const uint32_t *glyphs, const GlyphPosition *positions, const int32_t *glyph_to_char, size_t count);
void OPENTTD_RUST_CALL openttd_rust_layout_bind(const OpenTTDLayoutServices *services);
}
#endif /* RUST_GFX_LAYOUT_TABLE_H */
