/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The simple 8 bpp blitter (`blitter/8bpp_simple.cpp`), whose sprites are the remap channel of
//! the root sprite.

use super::bpp8_base::{Blitter8bppBase, Sprites8bpp};
use super::{BlitterMode, BlitterParams};
use crate::gfx_type::SpriteType;
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection};
use crate::zoom_func::scale_by_zoom;
use crate::zoom_type::ZoomLevel;

/// `Blitter_8bppSimple`: most trivial 8bpp blitter.
pub(super) static BLITTER: Blitter8bppBase<Simple> = Blitter8bppBase(Simple);

/// The sprites of [`BLITTER`].
pub(super) struct Simple;

impl Sprites8bpp for Simple {
    #[expect(unsafe_code, reason = "reads the encoded sprite and writes the screen")]
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        let step = scale_by_zoom(1, zoom);
        // Find where to start reading in the source sprite
        let skipped = bp.skip_top.wrapping_mul(bp.sprite_width);
        let start = skipped.wrapping_add(bp.skip_left).wrapping_mul(step);
        let mut src_line = bp.sprite.cast::<u8>().wrapping_offset(start as isize);
        let mut dst_line = bp
            .dst
            .cast::<u8>()
            .wrapping_offset(bp.top.wrapping_mul(bp.pitch) as isize)
            .wrapping_offset(bp.left as isize);
        let remap = |index: u8| {
            // SAFETY: The contract of `blitter`: the modes that call this have a remap of 256
            // bytes.
            unsafe { *bp.remap.add(usize::from(index)) }
        };

        for _ in 0..bp.height {
            let mut dst = dst_line;
            dst_line = dst_line.wrapping_offset(bp.pitch as isize);

            let mut src = src_line;
            src_line = src_line.wrapping_offset(bp.sprite_width.wrapping_mul(step) as isize);

            for _ in 0..bp.width {
                // SAFETY: The contract of `blitter`: the rectangle lies in the sprite and in the
                // destination.
                unsafe {
                    let mut colour = 0;

                    match mode {
                        BlitterMode::ColourRemap | BlitterMode::CrashRemap => colour = remap(*src),
                        BlitterMode::Transparent | BlitterMode::TransparentRemap => {
                            if *src != 0 {
                                colour = remap(*dst);
                            }
                        }
                        BlitterMode::BlackRemap => {
                            if *src != 0 {
                                *dst = 0;
                            }
                        }
                        _ => colour = *src,
                    }
                    if colour != 0 {
                        *dst = colour;
                    }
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
        let root_sprite = sprite.root();
        let pixels = root_sprite.pixels();
        let dest_sprite = allocator.allocate_sprite(root_sprite, pixels.len());

        // Copy over only the 'remap' channel, as that is what we care about in 8bpp
        let dst = Sprite::data(dest_sprite);
        for (i, pixel) in pixels.iter().enumerate() {
            // SAFETY: The contract of `spriteloader`: the memory has a byte for each pixel.
            unsafe { dst.add(i).write(pixel.m) };
        }

        dest_sprite
    }
}
