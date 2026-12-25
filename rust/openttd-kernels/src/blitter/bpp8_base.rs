/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base for all 8 bpp blitters (`blitter/8bpp_base.cpp`): everything but drawing and encoding a
//! sprite.

use super::common::{copy_rows, count, draw_line_generic, pixel, scroll_buffer};
use super::{
    Blitter, BlitterMode, BlitterParams, Line, PaletteAnimation, ScrollArea, screen_pitch, services,
};
use crate::gfx_type::{Palette, PaletteID, PixelColour, SpriteType};
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection, SpriteEncoder};
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

/// What an 8bpp blitter adds to [`Blitter8bppBase`]: its form of a sprite.
pub(super) trait Sprites8bpp: Sync {
    /// `Blitter::Draw`.
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel);
    /// `Blitter::Encode`.
    fn encode(
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite;
}

/// `Blitter_8bppBase`: base for all 8bpp blitters.
pub(super) struct Blitter8bppBase<T>(pub(super) T);

impl<T: Sprites8bpp> SpriteEncoder for Blitter8bppBase<T> {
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

impl<T: Sprites8bpp> Blitter for Blitter8bppBase<T> {
    fn screen_depth(&self) -> u8 {
        8
    }

    fn draw(&self, bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        T::draw(bp, mode, zoom);
    }

    #[expect(unsafe_code, reason = "recolours the screen in place")]
    fn draw_colour_mapping_rect(
        &self,
        dst: *mut c_void,
        width: i32,
        mut height: i32,
        pal: PaletteID,
    ) {
        let ctab = (services().get_non_sprite)(pal, SpriteType::Recolour).wrapping_add(1);
        let pitch = screen_pitch() as isize;

        let mut dst = dst.cast::<u8>();
        loop {
            let mut i = 0;
            while i != width {
                let pixel = dst.wrapping_offset(i as isize);
                // SAFETY: The contract of `blitter`: the pixel is on the screen, and a recolour
                // sprite has 256 colours after its first byte.
                unsafe { *pixel = *ctab.add(usize::from(*pixel)) };
                i = i.wrapping_add(1);
            }
            dst = dst.wrapping_offset(pitch);
            height = height.wrapping_sub(1);
            if height == 0 {
                break;
            }
        }
    }

    fn move_to(&self, video: *mut c_void, x: i32, y: i32) -> *mut c_void {
        pixel::<u8>(video, x, y, screen_pitch()).cast()
    }

    #[expect(unsafe_code, reason = "writes the screen in place")]
    fn set_pixel(&self, video: *mut c_void, x: i32, y: i32, colour: PixelColour) {
        // SAFETY: The contract of `blitter`.
        unsafe { *pixel(video, x, y, screen_pitch()) = colour.p };
    }

    #[expect(unsafe_code, reason = "writes the screen in place")]
    fn draw_line(&self, line: &Line) {
        let pitch = screen_pitch();
        draw_line_generic(line, |x, y| {
            // SAFETY: The contract of `blitter`: the line names the size of the screen, which
            // holds every pixel that `draw_line_generic` sets.
            unsafe { *pixel(line.video, x, y, pitch) = line.colour };
        });
    }

    #[expect(unsafe_code, reason = "writes the screen in place")]
    fn draw_rect(&self, video: *mut c_void, width: i32, mut height: i32, colour: PixelColour) {
        let pitch = screen_pitch() as isize;
        let mut p = video.cast::<u8>();
        loop {
            // SAFETY: The contract of `blitter`.
            unsafe { p.write_bytes(colour.p, count(width)) };
            p = p.wrapping_offset(pitch);
            height = height.wrapping_sub(1);
            if height == 0 {
                break;
            }
        }
    }

    fn copy_from_buffer(&self, video: *mut c_void, src: *const c_void, width: i32, height: i32) {
        let dst = (video.cast(), screen_pitch() as isize);
        copy_rows((src.cast(), width as isize), dst, count(width), height);
    }

    fn copy_to_buffer(&self, video: *const c_void, dst: *mut c_void, width: i32, height: i32) {
        let src = (video.cast(), screen_pitch() as isize);
        copy_rows(src, (dst.cast(), width as isize), count(width), height);
    }

    fn copy_image_to_buffer(
        &self,
        video: *const c_void,
        dst: *mut c_void,
        width: i32,
        height: i32,
        dst_pitch: i32,
    ) {
        let src = (video.cast(), screen_pitch() as isize);
        copy_rows(src, (dst.cast(), dst_pitch as isize), count(width), height);
    }

    fn scroll_buffer(
        &self,
        video: *mut c_void,
        area: &mut ScrollArea,
        scroll_x: i32,
        scroll_y: i32,
    ) {
        scroll_buffer::<u8>(video, area, (scroll_x, scroll_y), screen_pitch());
    }

    fn buffer_size(&self, width: u32, height: u32) -> usize {
        (width as usize).wrapping_mul(height as usize)
    }

    fn palette_animate(&self, _: &Palette) {
        // Video backend takes care of the palette animation
    }

    fn use_palette_animation(&self) -> PaletteAnimation {
        PaletteAnimation::VideoBackend
    }
}
