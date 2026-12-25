/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file fontcache_ffi.h The fonts, their settings and the width of characters, which Rust owns (`fontcache.rs`, `gfx_func.rs`). */
#ifndef RUST_FONTCACHE_FFI_H
#define RUST_FONTCACHE_FFI_H
#include "../gfx_type.h"
#include "byte_span_ffi.h"
#include "call_ffi.h"
#include "owned_bytes.h"
#include "string_sink_ffi.h"
#include "abi-record-fontcache.h"
struct Sprite;
extern "C" {
extern CurrentFont _current_fonts[FS_END]; ///< The current font of each size.
extern FontCacheSettings _fcsettings;

void OPENTTD_RUST_CALL openttd_rust_clear_font_caches(uint8_t fontsizes);
uint8_t OPENTTD_RUST_CALL openttd_rust_get_character_width(FontSize size, uint32_t key);
uint8_t OPENTTD_RUST_CALL openttd_rust_get_digit_width(FontSize size);
uint8_t OPENTTD_RUST_CALL openttd_rust_get_draw_glyph_shadow(FontSize fs);
uint8_t OPENTTD_RUST_CALL openttd_rust_get_font_aa_state();
void OPENTTD_RUST_CALL openttd_rust_get_font_cache_font_name(FontSize fs, OpenTTDRustStringSink sink, void *target);
uint32_t OPENTTD_RUST_CALL openttd_rust_get_font_cache_font_size(FontSize fs);
void OPENTTD_RUST_CALL openttd_rust_get_font_name(FontSize fs, OpenTTDRustStringSink sink, void *target);
const void *OPENTTD_RUST_CALL openttd_rust_get_font_os_handle(FontSize fs);
const Sprite *OPENTTD_RUST_CALL openttd_rust_get_glyph(FontSize fs, uint32_t key);
uint32_t OPENTTD_RUST_CALL openttd_rust_get_glyph_width(FontSize fs, uint32_t key);
void OPENTTD_RUST_CALL openttd_rust_initialize_unicode_glyph_map();
void OPENTTD_RUST_CALL openttd_rust_load_font_caches(uint8_t fontsizes);
void OPENTTD_RUST_CALL openttd_rust_load_string_width_table(uint8_t fontsizes);
uint32_t OPENTTD_RUST_CALL openttd_rust_map_char_to_glyph(FontSize fs, uint32_t key, bool allow_fallback);
/** Up to what the caller does with the windows; whether anything changed. */
uint8_t OPENTTD_RUST_CALL openttd_rust_set_font(FontSize fontsize, OpenTTDByteSpan font, uint32_t size);
uint32_t OPENTTD_RUST_CALL openttd_rust_sprite_font_map_char_to_glyph(FontSize fs, uint32_t key);
void OPENTTD_RUST_CALL openttd_rust_uninitialize_font_caches();
}
#endif /* RUST_FONTCACHE_FFI_H */
