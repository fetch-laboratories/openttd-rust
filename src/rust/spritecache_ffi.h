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
uint32_t OPENTTD_RUST_CALL openttd_rust_get_max_sprite_id();
SpriteFile *OPENTTD_RUST_CALL openttd_rust_get_origin_file(uint32_t sprite);
void *OPENTTD_RUST_CALL openttd_rust_get_raw_sprite(uint32_t sprite, uint8_t type);
uint32_t OPENTTD_RUST_CALL openttd_rust_get_sprite_local_id(uint32_t sprite);
void OPENTTD_RUST_CALL openttd_rust_gfx_clear_sprite_cache();
}
#endif /* RUST_SPRITECACHE_FFI_H */
