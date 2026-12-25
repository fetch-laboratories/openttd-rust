/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file blitter_ffi.h The Rust registry of the blitters, and their calls. */
#ifndef RUST_BLITTER_FFI_H
#define RUST_BLITTER_FFI_H
#include <cstddef>
#include <cstdint>
#include "call_ffi.h"
#include "byte_span_ffi.h"
#include "abi-record-blitter.h"
#include "abi-record-spriteloader.h"
#include "../gfx_type.h"

struct OpenTTDBlitterServices;
struct Sprite;

/** Rust's `BlitterKind`: the blitters in the order of their names. */
enum class OpenTTDBlitterKind : uint8_t {
	Bpp32Anim,
	Bpp32Optimized,
	Bpp32Simple,
	Bpp32Sse2,
	Bpp32Sse2Anim,
	Bpp32Sse4,
	Bpp32Sse4Anim,
	Bpp32Ssse3,
	Bpp40Anim,
	Bpp8Optimized,
	Bpp8Simple,
	Null,
	Invalid = 0xFF, ///< No blitter.
};

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_blitter_bind(const OpenTTDBlitterServices *services);
OpenTTDBlitterKind OPENTTD_RUST_CALL openttd_rust_blitter_find(OpenTTDByteSpan name);
OpenTTDBlitterKind OPENTTD_RUST_CALL openttd_rust_blitter_select(OpenTTDByteSpan name);
void OPENTTD_RUST_CALL openttd_rust_blitters_info(void *output);
OpenTTDBlitterTraits OPENTTD_RUST_CALL openttd_rust_blitter_traits(OpenTTDBlitterKind kind);
size_t OPENTTD_RUST_CALL openttd_rust_blitter_buffer_size(OpenTTDBlitterKind kind, uint32_t width, uint32_t height);
void OPENTTD_RUST_CALL openttd_rust_blitter_copy_from_buffer(OpenTTDBlitterKind kind, void *video, const void *src, int32_t width, int32_t height);
void OPENTTD_RUST_CALL openttd_rust_blitter_copy_image_to_buffer(OpenTTDBlitterKind kind, const void *video, void *dst, int32_t width, int32_t height, int32_t dst_pitch);
void OPENTTD_RUST_CALL openttd_rust_blitter_copy_to_buffer(OpenTTDBlitterKind kind, const void *video, void *dst, int32_t width, int32_t height);
void OPENTTD_RUST_CALL openttd_rust_blitter_draw(OpenTTDBlitterKind kind, const OpenTTDBlitterParams *bp, uint8_t mode, int8_t zoom);
void OPENTTD_RUST_CALL openttd_rust_blitter_draw_colour_mapping_rect(OpenTTDBlitterKind kind, void *dst, int32_t width, int32_t height, uint32_t pal);
void OPENTTD_RUST_CALL openttd_rust_blitter_draw_line(OpenTTDBlitterKind kind, const OpenTTDBlitterLine *line);
void OPENTTD_RUST_CALL openttd_rust_blitter_draw_rect(OpenTTDBlitterKind kind, void *video, int32_t width, int32_t height, uint8_t colour);
Sprite *OPENTTD_RUST_CALL openttd_rust_blitter_encode(OpenTTDBlitterKind kind, uint8_t sprite_type, const void *sprite, OpenTTDSpriteAllocator *allocator);
void *OPENTTD_RUST_CALL openttd_rust_blitter_move_to(OpenTTDBlitterKind kind, void *video, int32_t x, int32_t y);
void OPENTTD_RUST_CALL openttd_rust_blitter_palette_animate(OpenTTDBlitterKind kind, const Palette *palette);
void OPENTTD_RUST_CALL openttd_rust_blitter_post_resize(OpenTTDBlitterKind kind);
void OPENTTD_RUST_CALL openttd_rust_blitter_scroll_buffer(OpenTTDBlitterKind kind, void *video, OpenTTDBlitterScroll *area, int32_t scroll_x, int32_t scroll_y);
void OPENTTD_RUST_CALL openttd_rust_blitter_set_pixel(OpenTTDBlitterKind kind, void *video, int32_t x, int32_t y, uint8_t colour);
}
#endif /* RUST_BLITTER_FFI_H */
