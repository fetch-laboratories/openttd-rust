/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file blitter_adapter.hpp The C++ class of the blitters that are in Rust; it only forwards. */
#ifndef RUST_BLITTER_ADAPTER_HPP
#define RUST_BLITTER_ADAPTER_HPP
#include "blitter_ffi.h"
#include "../blitter/base.hpp"

/** A blitter in Rust. What it answers alike for its whole life is kept here, so those calls do not cross. */
class RustBlitter : public Blitter {
	const OpenTTDBlitterKind kind;
	const OpenTTDBlitterTraits traits;
public:
	explicit RustBlitter(OpenTTDBlitterKind kind) : kind(kind), traits(openttd_rust_blitter_traits(kind)) {}

	uint8_t GetScreenDepth() override { return this->traits.screen_depth; }
	void Draw(Blitter::BlitterParams *bp, BlitterMode mode, ZoomLevel zoom) override { openttd_rust_blitter_draw(this->kind, bp, to_underlying(mode), to_underlying(zoom)); }
	void DrawColourMappingRect(void *dst, int width, int height, PaletteID pal) override { openttd_rust_blitter_draw_colour_mapping_rect(this->kind, dst, width, height, pal); }
	Sprite *Encode(SpriteType sprite_type, const SpriteLoader::SpriteCollection &sprite, SpriteAllocator &allocator) override
	{
		OpenTTDSpriteAllocator rust_allocator{.context = &allocator, .allocate = [](void *context, size_t size) noexcept -> void * { return static_cast<SpriteAllocator *>(context)->Allocate<void>(size); }};
		return openttd_rust_blitter_encode(this->kind, to_underlying(sprite_type), &sprite, &rust_allocator);
	}
	void *MoveTo(void *video, int x, int y) override { return openttd_rust_blitter_move_to(this->kind, video, x, y); }
	void SetPixel(void *video, int x, int y, PixelColour colour) override { openttd_rust_blitter_set_pixel(this->kind, video, x, y, colour.p); }
	void DrawRect(void *video, int width, int height, PixelColour colour) override { openttd_rust_blitter_draw_rect(this->kind, video, width, height, colour.p); }
	void DrawLine(void *video, int x, int y, int x2, int y2, int screen_width, int screen_height, PixelColour colour, int width, int dash) override
	{
		const OpenTTDBlitterLine line{.video = video, .x = x, .y = y, .x2 = x2, .y2 = y2, .screen_width = screen_width, .screen_height = screen_height, .width = width, .dash = dash, .colour = colour.p};
		openttd_rust_blitter_draw_line(this->kind, &line);
	}
	void CopyFromBuffer(void *video, const void *src, int width, int height) override { openttd_rust_blitter_copy_from_buffer(this->kind, video, src, width, height); }
	void CopyToBuffer(const void *video, void *dst, int width, int height) override { openttd_rust_blitter_copy_to_buffer(this->kind, video, dst, width, height); }
	void CopyImageToBuffer(const void *video, void *dst, int width, int height, int dst_pitch) override { openttd_rust_blitter_copy_image_to_buffer(this->kind, video, dst, width, height, dst_pitch); }
	void ScrollBuffer(void *video, int &left, int &top, int &width, int &height, int scroll_x, int scroll_y) override
	{
		OpenTTDBlitterScroll area{.left = left, .top = top, .width = width, .height = height};
		openttd_rust_blitter_scroll_buffer(this->kind, video, &area, scroll_x, scroll_y);
		left = area.left;
		top = area.top;
		width = area.width;
		height = area.height;
	}
	size_t BufferSize(uint width, uint height) override { return openttd_rust_blitter_buffer_size(this->kind, width, height); }
	void PaletteAnimate(const Palette &palette) override { openttd_rust_blitter_palette_animate(this->kind, &palette); }
	Blitter::PaletteAnimation UsePaletteAnimation() override { return static_cast<Blitter::PaletteAnimation>(this->traits.palette_animation); }
	bool NeedsAnimationBuffer() override { return this->traits.needs_animation_buffer; }
	std::string_view GetName() override { return {reinterpret_cast<const char *>(this->traits.name), this->traits.name_size}; }
};
#endif /* RUST_BLITTER_ADAPTER_HPP */
