/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base for all 8 bpp blitters (`blitter/8bpp_base.cpp`): everything but drawing and encoding a
//! sprite.

use super::common::{draw_line_generic, move_pixels};
use super::{
    Blitter, BlitterMode, BlitterParams, Line, PaletteAnimation, ScrollArea, screen_pitch, services,
};
use crate::gfx_type::{Palette, PaletteID, PixelColour, SpriteType};
use crate::services_assert::native_assert;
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

/// The number of items that `std::fill_n` or `std::copy_n` handles for a count of `n`.
fn count(n: i32) -> usize {
    usize::try_from(n).unwrap_or(0)
}

/// The rows that `for (; height > 0; height--)` copies, `width` pixels each: `src_pitch` and
/// `dst_pitch` apart.
#[expect(unsafe_code, reason = "copies pixels between the screen and a buffer")]
fn copy_rows(
    (mut src, src_pitch): (*const u8, i32),
    (mut dst, dst_pitch): (*mut u8, i32),
    width: i32,
    height: i32,
) {
    for _ in 0..height {
        // SAFETY: The contract of `blitter`: both rows are live, and a buffer is not part of
        // the screen.
        unsafe { std::ptr::copy_nonoverlapping(src, dst, count(width)) };
        src = src.wrapping_offset(src_pitch as isize);
        dst = dst.wrapping_offset(dst_pitch as isize);
    }
}

/// The screen's pixel `(x, y)` from `video`.
fn pixel(video: *mut c_void, x: i32, y: i32, pitch: i32) -> *mut u8 {
    video
        .cast::<u8>()
        .wrapping_offset(x as isize)
        .wrapping_offset(y.wrapping_mul(pitch) as isize)
}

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
        pixel(video, x, y, screen_pitch()).cast()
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
        let dst = (video.cast(), screen_pitch());
        copy_rows((src.cast(), width), dst, width, height);
    }

    fn copy_to_buffer(&self, video: *const c_void, dst: *mut c_void, width: i32, height: i32) {
        let src = (video.cast(), screen_pitch());
        copy_rows(src, (dst.cast(), width), width, height);
    }

    fn copy_image_to_buffer(
        &self,
        video: *const c_void,
        dst: *mut c_void,
        width: i32,
        height: i32,
        dst_pitch: i32,
    ) {
        let src = (video.cast(), screen_pitch());
        copy_rows(src, (dst.cast(), dst_pitch), width, height);
    }

    #[expect(unsafe_code, reason = "moves the screen's pixels")]
    #[expect(
        clippy::cast_sign_loss,
        reason = "`MovePixels` takes the `int` sizes as `size_t`"
    )]
    fn scroll_buffer(
        &self,
        video: *mut c_void,
        area: &mut ScrollArea,
        scroll_x: i32,
        scroll_y: i32,
    ) {
        let pitch = screen_pitch();
        let (mut dst, row_pitch) = if scroll_y > 0 {
            // Calculate pointers
            let bottom = area.top.wrapping_add(area.height).wrapping_sub(1);
            let dst = pixel(video, area.left, bottom, pitch);

            // Decrease height and increase top
            area.top = area.top.wrapping_add(scroll_y);
            area.height = area.height.wrapping_sub(scroll_y);
            (dst, pitch.wrapping_neg())
        } else {
            // Calculate pointers
            let dst = pixel(video, area.left, area.top, pitch);

            // Decrease height. (scroll_y is <=0).
            area.height = area.height.wrapping_add(scroll_y);
            (dst, pitch)
        };
        let mut src = dst.wrapping_offset(scroll_y.wrapping_mul(pitch).wrapping_neg() as isize);
        let height = area.height;
        native_assert!(height > 0);

        // Adjust left & width
        if scroll_x >= 0 {
            dst = dst.wrapping_offset(scroll_x as isize);
            area.left = area.left.wrapping_add(scroll_x);
            area.width = area.width.wrapping_sub(scroll_x);
        } else {
            src = src.wrapping_offset((scroll_x as isize).wrapping_neg());
            area.width = area.width.wrapping_add(scroll_x);
        }

        // SAFETY: The contract of `blitter`: the area is on the screen, and so is what is left
        // of it after the scroll.
        unsafe {
            move_pixels(
                src,
                dst,
                area.width as usize,
                height as usize,
                row_pitch as isize,
            );
        }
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
