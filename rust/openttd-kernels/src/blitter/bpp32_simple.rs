/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The simple 32 bpp blitter (`blitter/32bpp_simple.cpp`), whose sprites are the pixels of the
//! root sprite.

use super::bpp32_base::{
    Blitter32bppBase, PaletteColours, Sprites32bpp, compose_colour, make_dark, make_grey,
    make_transparent,
};
use super::common::for_each_pixel;
use super::{BlitterMode, BlitterParams, screen_pitch};
use crate::debug::debug;
use crate::gfx_type::{Colour, PaletteID, SpriteType};
use crate::palette::get_nearest_colour_index;
use crate::palette_func::{adjust_brightness, get_colour_brightness};
use crate::raw_field::record_accessors;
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

/// A pixel of the rectangle that is drawn: its places in the sprite and on the screen.
///
/// Each channel is loaded where it is needed. Most pixels of a sprite are transparent, and for
/// those the original reads the alpha channel alone.
#[derive(Clone, Copy)]
struct Place {
    src: *const Pixel,
    dst: *mut Colour,
}

impl Place {
    record_accessors! {
        self => self.src;
        @private get a: u8;
        @private get m: u8;
        @private get v: u8;
        @private get r: u8;
        @private get g: u8;
        @private get b: u8;
    }

    /// The colour of the sprite's pixel.
    #[inline]
    fn colour(self) -> Colour {
        Colour::new(self.r(), self.g(), self.b(), self.a())
    }

    /// Replace the colour on the screen by what `colour` makes of it.
    #[expect(unsafe_code, reason = "writes the screen")]
    #[inline]
    fn change(self, colour: impl FnOnce(Colour) -> Colour) {
        // SAFETY: The contract of `blitter`: the rectangle lies in the destination.
        unsafe { *self.dst = colour(*self.dst) };
    }

    /// Compose `colour` with the colour on the screen, by the alpha channel of the sprite.
    #[inline]
    fn compose(self, colour: Colour) {
        self.change(|current| compose_colour(colour, self.a(), current));
    }
}

/// Call `draw` for each pixel of the rectangle.
#[inline]
fn for_each_place(bp: &BlitterParams, zoom: ZoomLevel, draw: impl Fn(Place)) {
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

    for _ in 0..bp.height {
        let mut dst = dst_line;
        dst_line = dst_line.wrapping_offset(bp.pitch as isize);

        let mut src = src_line;
        src_line = src_line.wrapping_offset(bp.sprite_width.wrapping_mul(step) as isize);

        for _ in 0..bp.width {
            draw(Place { src, dst });
            dst = dst.wrapping_add(1);
            src = src.wrapping_offset(step as isize);
        }
    }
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
    #[expect(unsafe_code, reason = "reads the remap")]
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        let palette = PaletteColours::current();
        let remap = bp.remap;
        let remap = |index: u8| {
            // SAFETY: The contract of `blitter`: the modes that call this have a remap of 256
            // bytes.
            unsafe { *remap.add(usize::from(index)) }
        };
        let draw_remapped = |at: Place| {
            let colour = remap(at.m());
            if colour != 0 {
                at.compose(adjust_brightness(palette.lookup(colour), at.v()));
            }
        };

        match mode {
            BlitterMode::ColourRemap => for_each_place(bp, zoom, |at| {
                // In case the m-channel is zero, do not remap this pixel in any way
                if at.m() != 0 {
                    draw_remapped(at);
                } else if at.a() != 0 {
                    at.compose(at.colour());
                }
            }),
            BlitterMode::CrashRemap => for_each_place(bp, zoom, |at| {
                if at.m() != 0 {
                    draw_remapped(at);
                } else if at.a() != 0 {
                    at.compose(make_dark(at.colour()));
                }
            }),
            BlitterMode::BlackRemap => for_each_place(bp, zoom, |at| {
                if at.a() != 0 {
                    at.change(|_| Colour::new(0, 0, 0, 0xFF));
                }
            }),
            BlitterMode::Transparent => for_each_place(bp, zoom, |at| {
                // Make the current colour a bit more black, so it looks like this image is
                // transparent
                if at.a() != 0 {
                    at.change(|current| make_transparent(current, 192, 256));
                }
            }),
            BlitterMode::TransparentRemap => for_each_place(bp, zoom, |at| {
                // Apply custom transparency remap.
                if at.a() != 0 {
                    at.change(|current| {
                        let nearest = get_nearest_colour_index(current.r, current.g, current.b);
                        palette.lookup(remap(nearest))
                    });
                }
            }),
            _ => for_each_place(bp, zoom, |at| {
                if at.a() != 0 {
                    at.compose(at.colour());
                }
            }),
        }
    }

    #[expect(unsafe_code, reason = "stores the sprite in the allocator's memory")]
    fn encode(
        _: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        let palette = PaletteColours::current();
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
