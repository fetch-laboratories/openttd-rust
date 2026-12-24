/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The blitter that doesn't blit (`blitter/null.cpp`).

use super::{Blitter, BlitterMode, BlitterParams, Line, PaletteAnimation, ScrollArea};
use crate::gfx_type::{Palette, PaletteID, PixelColour, SpriteType};
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection, SpriteEncoder};
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

/// `Blitter_Null`: blitter that does nothing.
#[derive(Debug)]
pub(super) struct Null;

impl SpriteEncoder for Null {
    fn is_32bpp_supported(&self) -> bool {
        self.screen_depth() > 8
    }
    fn encode(
        &self,
        _: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        allocator.allocate_sprite(sprite.root(), 0)
    }
}

impl Blitter for Null {
    fn screen_depth(&self) -> u8 {
        0
    }
    fn draw(&self, _: &BlitterParams, _: BlitterMode, _: ZoomLevel) {}
    fn draw_colour_mapping_rect(&self, _: *mut c_void, _: i32, _: i32, _: PaletteID) {}
    fn move_to(&self, _: *mut c_void, _: i32, _: i32) -> *mut c_void {
        std::ptr::null_mut()
    }
    fn set_pixel(&self, _: *mut c_void, _: i32, _: i32, _: PixelColour) {}
    fn draw_rect(&self, _: *mut c_void, _: i32, _: i32, _: PixelColour) {}
    fn draw_line(&self, _: &Line) {}
    fn copy_from_buffer(&self, _: *mut c_void, _: *const c_void, _: i32, _: i32) {}
    fn copy_to_buffer(&self, _: *const c_void, _: *mut c_void, _: i32, _: i32) {}
    fn copy_image_to_buffer(&self, _: *const c_void, _: *mut c_void, _: i32, _: i32, _: i32) {}
    fn scroll_buffer(&self, _: *mut c_void, _: &mut ScrollArea, _: i32, _: i32) {}
    fn buffer_size(&self, _: u32, _: u32) -> usize {
        0
    }
    fn palette_animate(&self, _: &Palette) {}
    fn use_palette_animation(&self) -> PaletteAnimation {
        PaletteAnimation::None
    }
}
