/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file spritecache_ffi.h The sprite cache (`spritecache.rs`) and the pixel buffers of the sprite loaders (`spriteloader.rs`). */
#ifndef RUST_SPRITECACHE_FFI_H
#define RUST_SPRITECACHE_FFI_H
#include <cstddef>
#include <cstdint>
#include "call_ffi.h"
#include "abi-record-spriteloader.h"
class SpriteFile;
extern "C" {
extern unsigned int _sprite_cache_size; ///< The size of the sprite cache in MiB of 8bpp sprites, which Rust defines.
SpriteFile *const *OPENTTD_RUST_CALL openttd_rust_get_cached_sprite_files(size_t *count);
uint32_t OPENTTD_RUST_CALL openttd_rust_get_max_sprite_id();
SpriteFile *OPENTTD_RUST_CALL openttd_rust_get_origin_file(uint32_t sprite);
void *OPENTTD_RUST_CALL openttd_rust_get_raw_sprite(uint32_t sprite, uint8_t type, OpenTTDSpriteAllocator *allocator, const OpenTTDSpriteEncoder *encoder);
uint32_t OPENTTD_RUST_CALL openttd_rust_get_sprite_local_id(uint32_t sprite);
uint8_t OPENTTD_RUST_CALL openttd_rust_get_sprite_type(uint32_t sprite);
void OPENTTD_RUST_CALL openttd_rust_gfx_clear_font_sprite_cache();
void OPENTTD_RUST_CALL openttd_rust_gfx_clear_sprite_cache();
void *OPENTTD_RUST_CALL openttd_rust_sprite_allocate_data(int8_t zoom, size_t size);
uint8_t OPENTTD_RUST_CALL openttd_rust_sprite_exists(uint32_t sprite);
}
#endif /* RUST_SPRITECACHE_FFI_H */
