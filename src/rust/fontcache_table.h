/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fontcache_table.h The table a platform with fonts of its own fills (`fontcache/native_fontcache.cpp`), and the search it calls back; only that file includes this header. */
#ifndef RUST_FONTCACHE_TABLE_H
#define RUST_FONTCACHE_TABLE_H
#include "fontcache_ffi.h"
#include "abi-table-fontcache.h"
extern "C" {
void OPENTTD_RUST_CALL openttd_rust_fontcache_bind(const OpenTTDFontServices *services);
/* `searcher` is the one `find_fallback_font` was called with. */
uint8_t OPENTTD_RUST_CALL openttd_rust_missing_glyphs_find(const void *searcher);
uint8_t OPENTTD_RUST_CALL openttd_rust_missing_glyphs_monospace(const void *searcher);
void OPENTTD_RUST_CALL openttd_rust_missing_glyphs_set_font_names(const void *searcher, OpenTTDByteSpan font_name, const void *os_data);
}
#endif /* RUST_FONTCACHE_TABLE_H */
