/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base for all 32 bpp blitters (`blitter/32bpp_base.cpp`): everything but drawing and encoding
//! a sprite, and the colour functions of `blitter/32bpp_base.hpp`.

use super::bpp32_simple;
use super::common::{copy_rows, count, draw_line_generic, for_each_pixel, pixel, scroll_buffer};
use super::{
    Blitter, BlitterMode, BlitterParams, Line, PaletteAnimation, ScrollArea, screen_pitch, services,
};
use crate::gfx_type::{Colour, Palette, PaletteID, PixelColour, SpriteType};
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection, SpriteEncoder};
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

/// Bytes of a pixel.
pub(super) const PIXEL_SIZE: isize = size_of::<Colour>().cast_signed();

/// The colours of a palette, resolved once per call: those of `_cur_palette`, or of the own palette
/// of a blitter with an animation buffer. Each lookup loads the entry anew, as the original's does.
#[derive(Clone, Copy)]
pub(super) struct PaletteColours(*const Colour);

impl PaletteColours {
    /// The colours of `_cur_palette`.
    pub(super) fn current() -> Self {
        Self::of(services().cur_palette)
    }

    /// The colours of `palette`, which lives for the process.
    pub(super) const fn of(palette: *const Palette) -> Self {
        // `palette` is the record's first field.
        Self(palette.cast())
    }

    /// `LookupColourInPalette`: look up the colour in the palette.
    #[expect(unsafe_code, reason = "loads a colour of the palette")]
    #[inline]
    pub(super) fn lookup(self, index: u8) -> Colour {
        // SAFETY: The contract of `blitter`: the palette lives for the process, and it has
        // 256 colours.
        unsafe { self.0.add(usize::from(index)).read() }
    }
}

/// `Colour(r, g, b)` of three `uint`s: an opaque colour of their low bytes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original passes `uint` as the constructor's `uint8_t`"
)]
#[inline]
const fn opaque(r: u32, g: u32, b: u32) -> Colour {
    Colour::new(r as u8, g as u8, b as u8, 0xFF)
}

/// `ComposeColourRGBANoCheck` and `ComposeColourPANoCheck`: compose a colour based on Pixel
/// value, alpha value, and the current pixel value.
///
/// The arithmetic is unsigned: a negative difference wraps, and the division rounds it down.
#[inline]
pub(super) fn compose_colour_no_check(colour: Colour, a: u8, current: Colour) -> Colour {
    let compose = |channel: u8, current: u8| {
        let current = u32::from(current);
        // The 256 is wrong, it should be 255, but 256 is much faster...
        let difference = u32::from(channel).wrapping_sub(current);
        (difference.wrapping_mul(u32::from(a)) / 256).wrapping_add(current)
    };
    opaque(
        compose(colour.r, current.r),
        compose(colour.g, current.g),
        compose(colour.b, current.b),
    )
}

/// `ComposeColourRGBA` and `ComposeColourPA`: compose a colour based on Pixel value, alpha
/// value, and the current pixel value. Handles fully transparent and solid pixels in a special
/// (faster) way.
#[inline]
pub(super) fn compose_colour(colour: Colour, a: u8, current: Colour) -> Colour {
    match a {
        0 => current,
        255 => Colour { a: 255, ..colour },
        _ => compose_colour_no_check(colour, a, current),
    }
}

/// `MakeTransparent`: make a pixel looks like it is transparent. `nom`, the amount of
/// transparency, makes the colour lighter, and `denom` makes it darker.
#[inline]
pub(super) fn make_transparent(colour: Colour, nom: u32, denom: u32) -> Colour {
    let scale = |channel: u8| u32::from(channel).wrapping_mul(nom) / denom;
    opaque(scale(colour.r), scale(colour.g), scale(colour.b))
}

/// `MakeDark`: make a colour dark grey, for specialized 32bpp remapping.
#[inline]
pub(super) fn make_dark(colour: Colour) -> Colour {
    // Magic-numbers are ~66% of those used in MakeGrey()
    weigh(colour, [13063, 25647, 4981])
}

/// `MakeGrey`: make a colour grey - based.
#[inline]
pub(super) fn make_grey(colour: Colour) -> Colour {
    // To avoid doubles and stuff, multiple it with a total of 65536 (16bits), then
    // divide by it to normalize the value to a byte again. See heightmap.cpp for
    // information about the formula.
    weigh(colour, [19595, 38470, 7471])
}

/// The grey whose brightness is the weighed sum of the channels, in 65536ths.
#[inline]
fn weigh(colour: Colour, [r, g, b]: [u32; 3]) -> Colour {
    let sum = (u32::from(colour.r).wrapping_mul(r))
        .wrapping_add(u32::from(colour.g).wrapping_mul(g))
        .wrapping_add(u32::from(colour.b).wrapping_mul(b));
    let grey = sum / 65536;
    opaque(grey, grey, grey)
}

/// What a blitter adds to [`Blitter32bppBase`]: its form of a sprite.
pub(super) trait Sprites32bpp: Sync {
    /// `Blitter::Draw`.
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel);
    /// `Blitter::Encode`.
    fn encode(
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite;
}

/// `Blitter_32bppBase`: base for all 32bpp blitters, with the `DrawColourMappingRect` that all
/// of them have from `Blitter_32bppSimple`.
pub(super) struct Blitter32bppBase<T>(pub(super) T);

impl<T: Sprites32bpp> SpriteEncoder for Blitter32bppBase<T> {
    fn is_32bpp_supported(&self) -> bool {
        self.screen_depth() > 8
    }
    fn encode(
        &self,
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        T::encode(sprite_type, sprite, allocator)
    }
}

impl<T: Sprites32bpp> Blitter for Blitter32bppBase<T> {
    fn screen_depth(&self) -> u8 {
        32
    }

    fn draw(&self, bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        T::draw(bp, mode, zoom);
    }

    fn draw_colour_mapping_rect(&self, dst: *mut c_void, width: i32, height: i32, pal: PaletteID) {
        bpp32_simple::draw_colour_mapping_rect(dst, width, height, pal);
    }

    fn move_to(&self, video: *mut c_void, x: i32, y: i32) -> *mut c_void {
        pixel::<Colour>(video, x, y, screen_pitch()).cast()
    }

    #[expect(unsafe_code, reason = "writes the screen in place")]
    fn set_pixel(&self, video: *mut c_void, x: i32, y: i32, colour: PixelColour) {
        let colour = PaletteColours::current().lookup(colour.p);
        // SAFETY: The contract of `blitter`.
        unsafe { *pixel(video, x, y, screen_pitch()) = colour };
    }

    #[expect(unsafe_code, reason = "writes the screen in place")]
    fn draw_line(&self, line: &Line) {
        let c = PaletteColours::current().lookup(line.colour);
        let pitch = screen_pitch();
        draw_line_generic(line, |x, y| {
            // SAFETY: The contract of `blitter`: the line names the size of the screen, which
            // holds every pixel that `draw_line_generic` sets.
            unsafe { *pixel(line.video, x, y, pitch) = c };
        });
    }

    #[expect(unsafe_code, reason = "writes the screen in place")]
    fn draw_rect(&self, video: *mut c_void, width: i32, height: i32, colour: PixelColour) {
        let colour32 = PaletteColours::current().lookup(colour.p);
        let dst = video.cast::<Colour>();
        for_each_pixel(width, height, screen_pitch(), |at| {
            // SAFETY: The contract of `blitter`.
            unsafe { *dst.wrapping_offset(at) = colour32 };
        });
    }

    fn copy_from_buffer(&self, video: *mut c_void, src: *const c_void, width: i32, height: i32) {
        let dst = (video.cast(), screen_pitch() as isize * PIXEL_SIZE);
        let src = (src.cast(), width as isize * PIXEL_SIZE);
        copy_rows(src, dst, count(width) * size_of::<Colour>(), height);
    }

    fn copy_to_buffer(&self, video: *const c_void, dst: *mut c_void, width: i32, height: i32) {
        self.copy_image_to_buffer(video, dst, width, height, width);
    }

    fn copy_image_to_buffer(
        &self,
        video: *const c_void,
        dst: *mut c_void,
        width: i32,
        height: i32,
        dst_pitch: i32,
    ) {
        let src = (video.cast(), screen_pitch() as isize * PIXEL_SIZE);
        let dst = (dst.cast(), dst_pitch as isize * PIXEL_SIZE);
        copy_rows(src, dst, count(width) * size_of::<Colour>(), height);
    }

    fn scroll_buffer(
        &self,
        video: *mut c_void,
        area: &mut ScrollArea,
        scroll_x: i32,
        scroll_y: i32,
    ) {
        scroll_buffer::<Colour>(video, area, (scroll_x, scroll_y), screen_pitch());
    }

    fn buffer_size(&self, width: u32, height: u32) -> usize {
        size_of::<u32>()
            .wrapping_mul(width as usize)
            .wrapping_mul(height as usize)
    }

    fn palette_animate(&self, _: &Palette) {
        // By default, 32bpp doesn't have palette animation
    }

    fn use_palette_animation(&self) -> PaletteAnimation {
        PaletteAnimation::None
    }
}
