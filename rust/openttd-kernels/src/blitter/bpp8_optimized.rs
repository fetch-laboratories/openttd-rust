/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The optimized 8 bpp blitter (`blitter/8bpp_optimized.cpp`), whose sprites are compressed for
//! each zoom level.
//!
//! A row of a sprite is a sequence of runs, each a count of transparent pixels, a count of
//! coloured ones and those pixels' colours. Two zero bytes end it.

use super::bpp8_base::{Blitter8bppBase, Sprites8bpp};
use super::{BlitterMode, BlitterParams, settings};
use crate::game_state::GameState;
use crate::gfx_type::SpriteType;
use crate::raw_field::read_field;
use crate::services_assert::native_assert;
use crate::spritecache_type::Sprite;
use crate::spriteloader::{self, SpriteAllocator, SpriteCollMap, SpriteCollection};
use crate::zoom_type::ZoomLevel;

/// `Blitter_8bppOptimized`: 8bpp blitter optimised for speed.
pub(super) static BLITTER: Blitter8bppBase<Optimized> = Blitter8bppBase(Optimized);

/// The sprites of [`BLITTER`].
pub(super) struct Optimized;

/// `SpriteData`: data stored about a (single) sprite. The data of all zoomlevels follows it.
#[repr(C)]
struct SpriteData {
    /// Offsets (from .data) to streams for different zoom levels.
    offset: SpriteCollMap<u32>,
}

/// Don't allocate memory each time, but just keep some memory around as this function is called
/// quite often and the memory usage is quite low. `Encode`'s static `temp_buffer`.
static TEMP_BUFFER: GameState<Vec<u8>> = GameState::new(Vec::new());

/// The two bytes at `src`: the counts of a run's transparent and coloured pixels.
///
/// # Safety
/// `src` is the start of a run of an encoded sprite.
#[expect(unsafe_code, reason = "reads the encoded sprite")]
const unsafe fn run(src: *const u8) -> (u32, u32) {
    // SAFETY: This function's contract.
    unsafe { (*src as u32, *src.add(1) as u32) }
}

/// Draw a run of `pixels` (at least one) coloured pixels from `src` to `dst`.
///
/// # Safety
/// The contract of `blitter`: the run lies in the sprite and in the destination.
#[expect(unsafe_code, reason = "reads the encoded sprite and writes the screen")]
#[inline]
unsafe fn draw_run(
    mode: BlitterMode,
    remap: *const u8,
    src: *const u8,
    dst: *mut u8,
    pixels: usize,
) {
    // SAFETY: This function's contract; the modes that read `remap` have its 256 bytes.
    unsafe {
        match mode {
            BlitterMode::ColourRemap | BlitterMode::CrashRemap => {
                for i in 0..pixels {
                    let m = *remap.add(usize::from(*src.add(i)));
                    if m != 0 {
                        *dst.add(i) = m;
                    }
                }
            }
            BlitterMode::BlackRemap => dst.write_bytes(0, pixels),
            BlitterMode::Transparent | BlitterMode::TransparentRemap => {
                for i in 0..pixels {
                    let dst = dst.add(i);
                    *dst = *remap.add(usize::from(*dst));
                }
            }
            _ => std::ptr::copy_nonoverlapping(src, dst, pixels),
        }
    }
}

/// Append the runs of one row of `pixels` to `dst`.
fn encode_row(dst: &mut Vec<u8>, pixels: &[spriteloader::CommonPixel]) {
    let mut trans = 0u8;
    let mut count = 0u8;
    let mut last_colour = 0;
    // Where the byte for the pixel counter of the open run is.
    let mut count_dst = None;

    for pixel in pixels {
        let colour = pixel.m;

        if last_colour == 0 || colour == 0 || count == 255 {
            if let Some(at) = count_dst.take() {
                // Write how many non-transparent bytes we get
                dst[at] = count;
                count = 0;
            }
            // As long as we find transparency bytes, keep counting
            if colour == 0 && trans != 255 {
                last_colour = 0;
                trans += 1;
                continue;
            }
            // No longer transparency, so write the amount of transparent bytes
            dst.push(trans);
            trans = 0;
            // Reserve a byte for the pixel counter
            count_dst = Some(dst.len());
            dst.push(0);
        }
        last_colour = colour;
        if colour == 0 {
            trans += 1;
        } else {
            count += 1;
            dst.push(colour);
        }
    }

    if let Some(at) = count_dst {
        dst[at] = count;
    }

    // Write line-ending
    dst.extend_from_slice(&[0, 0]);
}

impl Sprites8bpp for Optimized {
    #[expect(unsafe_code, reason = "reads the encoded sprite and writes the screen")]
    #[expect(
        clippy::cast_sign_loss,
        clippy::cast_possible_wrap,
        reason = "the original mixes `uint` run lengths with the `int` width"
    )]
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        // Find the offset of this zoom-level
        let sprite_src = bp.sprite.cast::<SpriteData>();
        let offset = read_field!(sprite_src, offset)[zoom];

        // Find where to start reading in the source sprite
        let mut src_next = sprite_src
            .wrapping_add(1)
            .cast::<u8>()
            .wrapping_add(offset as usize);
        let mut dst_line = bp
            .dst
            .cast::<u8>()
            .wrapping_offset(bp.top.wrapping_mul(bp.pitch) as isize)
            .wrapping_offset(bp.left as isize);

        // Skip over the top lines in the source image
        for _ in 0..bp.skip_top {
            loop {
                // SAFETY: The contract of `blitter`: the encoder ended each row of the sprite.
                let (trans, pixels) = unsafe { run(src_next) };
                src_next = src_next.wrapping_add(2);
                if trans == 0 && pixels == 0 {
                    break;
                }
                src_next = src_next.wrapping_add(pixels as usize);
            }
        }

        for _ in 0..bp.height {
            let mut dst = dst_line;
            dst_line = dst_line.wrapping_offset(bp.pitch as isize);

            let mut skip_left = bp.skip_left as u32;
            let mut width = bp.width;

            loop {
                // SAFETY: As above.
                let (mut trans, mut pixels) = unsafe { run(src_next) };
                let mut src = src_next.wrapping_add(2);
                src_next = src.wrapping_add(pixels as usize);
                if trans == 0 && pixels == 0 {
                    break;
                }
                if width <= 0 {
                    continue;
                }

                if skip_left != 0 {
                    if skip_left < trans {
                        trans -= skip_left;
                        skip_left = 0;
                    } else {
                        skip_left -= trans;
                        trans = 0;
                    }
                    if skip_left < pixels {
                        src = src.wrapping_add(skip_left as usize);
                        pixels -= skip_left;
                        skip_left = 0;
                    } else {
                        skip_left -= pixels;
                        pixels = 0;
                    }
                }
                if skip_left != 0 {
                    continue;
                }

                // Skip transparent pixels
                dst = dst.wrapping_add(trans as usize);
                width = width.wrapping_sub(trans as i32);
                if width <= 0 || pixels == 0 {
                    continue;
                }
                pixels = pixels.min(width as u32);
                width = width.wrapping_sub(pixels as i32);

                // SAFETY: The contract of `blitter`: `width` had room for the run.
                unsafe { draw_run(mode, bp.remap, src, dst, pixels as usize) };
                dst = dst.wrapping_add(pixels as usize);
            }
        }
    }

    #[expect(
        unsafe_code,
        reason = "uses the static buffer, and stores the sprite in the allocator's memory"
    )]
    fn encode(
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        // Make memory for all zoom-levels
        let (zoom_min, zoom_max) = if sprite_type == SpriteType::Font {
            (ZoomLevel::Min, ZoomLevel::Min)
        } else {
            let (zoom_min, zoom_max) = (settings().zoom_min(), settings().zoom_max());
            if zoom_max == zoom_min {
                (zoom_min, ZoomLevel::Max)
            } else {
                (zoom_min, zoom_max)
            }
        };

        // We have no idea how much memory we really need, so just guess something
        let memory = ZoomLevel::range_inclusive(zoom_min, zoom_max)
            .fold(size_of::<SpriteData>(), |memory, i| {
                memory + sprite[i].pixels().len()
            })
            * 5;

        let size = {
            // SAFETY: Encoding holds the game-state mutex, and the borrow ends before the
            // allocator is called.
            let temp_dst = unsafe { &mut *TEMP_BUFFER.get() };
            temp_dst.clear();
            temp_dst.reserve(memory);
            temp_dst.resize(size_of::<SpriteData>(), 0);

            // Make the sprites per zoom-level
            for i in ZoomLevel::range_inclusive(zoom_min, zoom_max) {
                let src_orig = &sprite[i];
                // Store the index table
                store_offset(temp_dst, i);

                let (width, pixels) = (usize::from(src_orig.width), src_orig.pixels());
                for y in 0..usize::from(src_orig.height) {
                    encode_row(temp_dst, &pixels[y * width..][..width]);
                }
            }
            temp_dst.len()
        };

        // Safety check, to make sure we guessed the size correctly
        native_assert!(size < memory);

        // Allocate the exact amount of memory we need
        let dest_sprite = allocator.allocate_sprite(sprite.root(), size);
        // SAFETY: The contract of `spriteloader`: the memory has `size` bytes after the sprite's
        // header. The buffer still holds the `size` bytes, as the allocator does not encode.
        unsafe {
            let temp_dst = (*TEMP_BUFFER.get()).as_ptr();
            std::ptr::copy_nonoverlapping(temp_dst, Sprite::data(dest_sprite), size);
        }

        dest_sprite
    }
}

/// `temp_dst->offset[zoom] = dst - temp_dst->data`: the next stream, at the end of `temp_dst`,
/// is that of `zoom`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`uint offset = dst - temp_dst->data`, indexed by `to_underlying(zoom)`"
)]
fn store_offset(temp_dst: &mut [u8], zoom: ZoomLevel) {
    let offset = (temp_dst.len() - size_of::<SpriteData>()) as u32;
    let entry = zoom.to_underlying() as usize * size_of::<u32>();
    temp_dst[entry..][..size_of::<u32>()].copy_from_slice(&offset.to_ne_bytes());
}
