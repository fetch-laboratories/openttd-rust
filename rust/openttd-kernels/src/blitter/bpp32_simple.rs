/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The simple 32 bpp blitter (`blitter/32bpp_simple.cpp`), whose sprites are the pixels of the
//! root sprite.

use super::bpp32_base::{
    Blitter32bppBase, CurrentPalette, Sprites32bpp, compose_colour, make_dark, make_grey,
    make_transparent,
};
use super::common::for_each_pixel;
use super::{BlitterMode, BlitterParams, screen_pitch};
use crate::debug::debug;
use crate::gfx_type::{Colour, PaletteID, SpriteType};
use crate::palette::get_nearest_colour_index;
use crate::palette_func::{adjust_brightness, get_colour_brightness};
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection};
use crate::sprites::{PALETTE_NEWSPAPER, PALETTE_TO_TRANSPARENT};
use crate::zoom_func::scale_by_zoom;
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

/// `Blitter_32bppSimple`: the most trivial 32 bpp blitter (without palette animation).
pub(super) static BLITTER: Blitter32bppBase<Simple> = Blitter32bppBase(Simple);

/// The sprites of [`BLITTER`].
pub(super) struct Simple;

/// `Blitter_32bppSimple::Pixel`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Pixel {
    /// Red-channel
    r: u8,
    /// Green-channel
    g: u8,
    /// Blue-channel
    b: u8,
    /// Alpha-channel
    a: u8,
    /// Remap-channel
    m: u8,
    /// Brightness-channel
    v: u8,
}

/// `Blitter_32bppSimple::DrawColourMappingRect`.
#[expect(unsafe_code, reason = "recolours the screen in place")]
pub(super) fn draw_colour_mapping_rect(dst: *mut c_void, width: i32, height: i32, pal: PaletteID) {
    let recolour = |colour: fn(Colour) -> Colour| {
        let udst = dst.cast::<Colour>();
        for_each_pixel(width, height, screen_pitch(), |at| {
            let udst = udst.wrapping_offset(at);
            // SAFETY: The contract of `blitter`.
            unsafe { *udst = colour(*udst) };
        });
    };
    match pal {
        PALETTE_TO_TRANSPARENT => recolour(|colour| make_transparent(colour, 154, 256)),
        PALETTE_NEWSPAPER => recolour(make_grey),
        _ => debug!(
            misc,
            0, "32bpp blitter doesn't know how to draw this colour table ('{pal}')"
        ),
    }
}

impl Sprites32bpp for Simple {
    #[expect(unsafe_code, reason = "reads the encoded sprite and writes the screen")]
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        let palette = CurrentPalette::get();
        let step = scale_by_zoom(1, zoom);
        // Find where to start reading in the source sprite
        let skipped = bp.skip_top.wrapping_mul(bp.sprite_width);
        let start = skipped.wrapping_add(bp.skip_left).wrapping_mul(step);
        let mut src_line = bp.sprite.cast::<Pixel>().wrapping_offset(start as isize);
        let mut dst_line = bp
            .dst
            .cast::<Colour>()
            .wrapping_offset(bp.top.wrapping_mul(bp.pitch) as isize)
            .wrapping_offset(bp.left as isize);
        let remap = |index: u8| {
            // SAFETY: The contract of `blitter`: the modes that call this have a remap of 256
            // bytes.
            unsafe { *bp.remap.add(usize::from(index)) }
        };
        // The colour of a pixel with a mapping, `None` where the remap leaves it out.
        let remapped = |src: Pixel, current: Colour| {
            let colour = remap(src.m);
            (colour != 0).then(|| {
                let colour = adjust_brightness(palette.lookup(colour), src.v);
                compose_colour(colour, src.a, current)
            })
        };

        for _ in 0..bp.height {
            let mut dst = dst_line;
            dst_line = dst_line.wrapping_offset(bp.pitch as isize);

            let mut src = src_line;
            src_line = src_line.wrapping_offset(bp.sprite_width.wrapping_mul(step) as isize);

            for _ in 0..bp.width {
                // SAFETY: The contract of `blitter`: the rectangle lies in the sprite and in the
                // destination.
                let (pixel, current) = unsafe { (*src, *dst) };
                let rgb = Colour::new(pixel.r, pixel.g, pixel.b, pixel.a);
                let visible = pixel.a != 0;

                let colour = match mode {
                    // In case the m-channel is zero, do not remap this pixel in any way
                    BlitterMode::ColourRemap | BlitterMode::CrashRemap if pixel.m != 0 => {
                        remapped(pixel, current)
                    }
                    BlitterMode::CrashRemap => {
                        visible.then(|| compose_colour(make_dark(rgb), pixel.a, current))
                    }
                    BlitterMode::BlackRemap => visible.then_some(Colour::new(0, 0, 0, 0xFF)),
                    // Make the current colour a bit more black, so it looks like this image is
                    // transparent
                    BlitterMode::Transparent => {
                        visible.then(|| make_transparent(current, 192, 256))
                    }
                    // Apply custom transparency remap.
                    BlitterMode::TransparentRemap => visible.then(|| {
                        let nearest = get_nearest_colour_index(current.r, current.g, current.b);
                        palette.lookup(remap(nearest))
                    }),
                    _ => visible.then(|| compose_colour(rgb, pixel.a, current)),
                };
                if let Some(colour) = colour {
                    // SAFETY: As above.
                    unsafe { *dst = colour };
                }
                dst = dst.wrapping_add(1);
                src = src.wrapping_offset(step as isize);
            }
        }
    }

    #[expect(unsafe_code, reason = "stores the sprite in the allocator's memory")]
    fn encode(
        _: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        let palette = CurrentPalette::get();
        let root_sprite = sprite.root();
        let pixels = root_sprite.pixels();
        let dest_sprite = allocator.allocate_sprite(root_sprite, pixels.len() * size_of::<Pixel>());

        let dst = Sprite::data(dest_sprite).cast::<Pixel>();
        for (i, src) in pixels.iter().enumerate() {
            let mut colour = Colour::new(src.r, src.g, src.b, src.a);
            let mut v = 0;
            if src.m != 0 {
                // Get brightest value
                v = get_colour_brightness(colour);

                // Pre-convert the mapping channel to a RGB value
                colour = adjust_brightness(palette.lookup(src.m), v);
            }
            let pixel = Pixel {
                r: colour.r,
                g: colour.g,
                b: colour.b,
                a: src.a,
                m: src.m,
                v,
            };
            // SAFETY: The contract of `spriteloader`: the memory has room for each pixel.
            unsafe { dst.add(i).write(pixel) };
        }

        dest_sprite
    }
}
