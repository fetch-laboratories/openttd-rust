/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file base.hpp The C++ class of all blitters, which are in Rust; it only forwards. */

#ifndef BLITTER_BASE_HPP
#define BLITTER_BASE_HPP

#include "../rust/blitter_ffi.h"
#include "../spritecache.h"
#include "../spriteloader/spriteloader.hpp"

/** The modes of blitting we can do. */
enum class BlitterMode : uint8_t {
	Normal, ///< Perform the simple blitting.
	ColourRemap, ///< Perform a colour remapping.
	Transparent, ///< Perform transparency darkening remapping.
	TransparentRemap, ///< Perform transparency colour remapping.
	CrashRemap, ///< Perform a crash remapping.
	BlackRemap, ///< Perform remapping to a completely blackened sprite
};

/** A blitter, which is in Rust. What it answers alike for its whole life is kept here, so those calls do not cross. */
class Blitter final : public SpriteEncoder {
	const OpenTTDBlitterKind kind;
	const OpenTTDBlitterTraits traits;

public:
	explicit Blitter(OpenTTDBlitterKind kind) : kind(kind), traits(openttd_rust_blitter_traits(to_underlying(kind))) {}

	/** Parameters related to blitting; Rust declares the record. */
	using BlitterParams = OpenTTDBlitterParams;

	/** Types of palette animation. */
	enum class PaletteAnimation : uint8_t {
		None, ///< No palette animation
		VideoBackend, ///< Palette animation should be done by video backend (8bpp only!)
		Blitter, ///< The blitter takes care of the palette animation
	};

	/**
	 * Get the screen depth this blitter works for.
	 *  This is either: 8, 16, 24 or 32.
	 */
	uint8_t GetScreenDepth() { return this->traits.screen_depth; }

	Sprite *Encode(SpriteType sprite_type, const SpriteLoader::SpriteCollection &sprite, SpriteAllocator &allocator) override
	{
		OpenTTDSpriteAllocator rust_allocator = RustSpriteAllocator(allocator);
		return openttd_rust_blitter_encode(to_underlying(this->kind), to_underlying(sprite_type), &sprite, &rust_allocator);
	}

	bool Is32BppSupported() override
	{
		return this->GetScreenDepth() > 8;
	}

	/**
	 * Draw an image to the screen, given an amount of params defined above.
	 */
	void Draw(Blitter::BlitterParams *bp, BlitterMode mode, ZoomLevel zoom) { openttd_rust_blitter_draw(to_underlying(this->kind), bp, to_underlying(mode), to_underlying(zoom)); }

	/**
	 * Draw a colourtable to the screen. This is: the colour of the screen is read
	 *  and is looked-up in the palette to match a new colour, which then is put
	 *  on the screen again.
	 * @param dst the destination pointer (video-buffer).
	 * @param width the width of the buffer.
	 * @param height the height of the buffer.
	 * @param pal the palette to use.
	 */
	void DrawColourMappingRect(void *dst, int width, int height, PaletteID pal) { openttd_rust_blitter_draw_colour_mapping_rect(to_underlying(this->kind), dst, width, height, pal); }

	/**
	 * Move the destination pointer the requested amount x and y, keeping in mind
	 *  any pitch and bpp of the renderer.
	 * @param video The destination pointer (video-buffer) to scroll.
	 * @param x How much you want to scroll to the right.
	 * @param y How much you want to scroll to the bottom.
	 * @return A new destination pointer moved the the requested place.
	 */
	void *MoveTo(void *video, int x, int y) { return openttd_rust_blitter_move_to(to_underlying(this->kind), video, x, y); }

	/**
	 * Draw a pixel with a given colour on the video-buffer.
	 * @param video The destination pointer (video-buffer).
	 * @param x The x position within video-buffer.
	 * @param y The y position within video-buffer.
	 * @param colour A pixel colour.
	 */
	void SetPixel(void *video, int x, int y, PixelColour colour) { openttd_rust_blitter_set_pixel(to_underlying(this->kind), video, x, y, colour.p); }

	/**
	 * Make a single horizontal line in a single colour on the video-buffer.
	 * @param video The destination pointer (video-buffer).
	 * @param width The length of the line.
	 * @param height The height of the line.
	 * @param colour A pixel colour.
	 */
	void DrawRect(void *video, int width, int height, PixelColour colour) { openttd_rust_blitter_draw_rect(to_underlying(this->kind), video, width, height, colour.p); }

	/**
	 * Draw a line with a given colour.
	 * @param video The destination pointer (video-buffer).
	 * @param x The x coordinate from where the line starts.
	 * @param y The y coordinate from where the line starts.
	 * @param x2 The x coordinate to where the line goes.
	 * @param y2 The y coordinate to where the lines goes.
	 * @param screen_width The width of the screen you are drawing in (to avoid buffer-overflows).
	 * @param screen_height The height of the screen you are drawing in (to avoid buffer-overflows).
	 * @param colour A pixel colour.
	 * @param width Line width.
	 * @param dash Length of dashes for dashed lines. 0 means solid line.
	 */
	void DrawLine(void *video, int x, int y, int x2, int y2, int screen_width, int screen_height, PixelColour colour, int width, int dash = 0)
	{
		const OpenTTDBlitterLine line{.video = video, .x = x, .y = y, .x2 = x2, .y2 = y2, .screen_width = screen_width, .screen_height = screen_height, .width = width, .dash = dash, .colour = colour.p};
		openttd_rust_blitter_draw_line(to_underlying(this->kind), &line);
	}

	/**
	 * Copy from a buffer to the screen.
	 * @param video The destination pointer (video-buffer).
	 * @param src The buffer from which the data will be read.
	 * @param width The width of the buffer.
	 * @param height The height of the buffer.
	 * @note You can not do anything with the content of the buffer, as the blitter can store non-pixel data in it too!
	 */
	void CopyFromBuffer(void *video, const void *src, int width, int height) { openttd_rust_blitter_copy_from_buffer(to_underlying(this->kind), video, src, width, height); }

	/**
	 * Copy from the screen to a buffer.
	 * @param video The destination pointer (video-buffer).
	 * @param dst The buffer in which the data will be stored.
	 * @param width The width of the buffer.
	 * @param height The height of the buffer.
	 * @note You can not do anything with the content of the buffer, as the blitter can store non-pixel data in it too!
	 */
	void CopyToBuffer(const void *video, void *dst, int width, int height) { openttd_rust_blitter_copy_to_buffer(to_underlying(this->kind), video, dst, width, height); }

	/**
	 * Copy from the screen to a buffer in a palette format for 8bpp and RGBA format for 32bpp.
	 * @param video The destination pointer (video-buffer).
	 * @param dst The buffer in which the data will be stored.
	 * @param width The width of the buffer.
	 * @param height The height of the buffer.
	 * @param dst_pitch The pitch (byte per line) of the destination buffer.
	 */
	void CopyImageToBuffer(const void *video, void *dst, int width, int height, int dst_pitch) { openttd_rust_blitter_copy_image_to_buffer(to_underlying(this->kind), video, dst, width, height, dst_pitch); }

	/**
	 * Scroll the videobuffer some 'x' and 'y' value.
	 * @param video The buffer to scroll into.
	 * @param left The left value of the screen to scroll.
	 * @param top The top value of the screen to scroll.
	 * @param width The width of the screen to scroll.
	 * @param height The height of the screen to scroll.
	 * @param scroll_x How much to scroll in X.
	 * @param scroll_y How much to scroll in Y.
	 */
	void ScrollBuffer(void *video, int &left, int &top, int &width, int &height, int scroll_x, int scroll_y)
	{
		OpenTTDBlitterScroll area{.left = left, .top = top, .width = width, .height = height};
		openttd_rust_blitter_scroll_buffer(to_underlying(this->kind), video, &area, scroll_x, scroll_y);
		left = area.left;
		top = area.top;
		width = area.width;
		height = area.height;
	}

	/**
	 * Calculate how much memory there is needed for an image of this size in the video-buffer.
	 * @param width The width of the buffer-to-be.
	 * @param height The height of the buffer-to-be.
	 * @return The size needed for the buffer.
	 */
	size_t BufferSize(uint width, uint height) { return openttd_rust_blitter_buffer_size(to_underlying(this->kind), width, height); }

	/**
	 * Called when the 8bpp palette is changed; you should redraw all pixels on the screen that
	 *  are equal to the 8bpp palette indexes 'first_dirty' to 'first_dirty + count_dirty'.
	 * @param palette The new palette.
	 */
	void PaletteAnimate(const Palette &palette) { openttd_rust_blitter_palette_animate(to_underlying(this->kind), &palette); }

	/**
	 * Check if the blitter uses palette animation at all.
	 * @return True if it uses palette animation.
	 */
	Blitter::PaletteAnimation UsePaletteAnimation() { return static_cast<Blitter::PaletteAnimation>(this->traits.palette_animation); }

	/**
	 * Does this blitter require a separate animation buffer from the video backend?
	 */
	bool NeedsAnimationBuffer() { return this->traits.needs_animation_buffer; }

	/**
	 * Get the name of the blitter, the same as the Factory-instance returns.
	 */
	std::string_view GetName() { return {reinterpret_cast<const char *>(this->traits.name), this->traits.name_size}; }

	/**
	 * Post resize event
	 */
	void PostResize() { openttd_rust_blitter_post_resize(to_underlying(this->kind)); }
};

#endif /* BLITTER_BASE_HPP */
