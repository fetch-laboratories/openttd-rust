/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The partially SSE2 32 bpp blitter with palette animation (`blitter/32bpp_anim_sse2.cpp`): the
//! animation blitter, with a palette animation that skips eight pixels at a time.

use super::super::bpp32_anim::{Anim, AnimSprites, Blitter32bppAnim, ScalarAnim};
use super::super::{BlitterMode, BlitterParams, screen_dst_ptr, screen_pitch};
use super::adjust_brightness_sse;
use super::arch::{
    __m128i, _mm_and_si128, _mm_cmpeq_epi16, _mm_cmpgt_epi16, _mm_load_si128, _mm_movemask_epi8,
    _mm_set1_epi16, _mm_srli_epi16,
};
use crate::gfx_type::{Colour, PALETTE_ANIM_START};
use crate::palette_func::DEFAULT_BRIGHTNESS;
use crate::zoom_type::ZoomLevel;

/// `Blitter_32bppSSE2_Anim`: a partially 32 bpp blitter with palette animation.
pub(in super::super) static BLITTER: Blitter32bppAnim<Sse2Anim> = Blitter32bppAnim(Sse2Anim);

/// The sprites of [`BLITTER`].
pub(in super::super) struct Sse2Anim;

impl AnimSprites for Sse2Anim {
    type Parent = <ScalarAnim as AnimSprites>::Parent;

    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel, anim: Anim) {
        ScalarAnim::draw(bp, mode, zoom, anim);
    }

    #[expect(unsafe_code, reason = "calls a function with SSE2 instructions")]
    fn palette_animate(anim: Anim) -> bool {
        // SAFETY: The contract of `sse`: the processor has the instructions.
        unsafe { palette_animate(anim) }
    }
}

/// The pixels that one step of [`palette_animate`] looks at.
const STEP: usize = 8;

/// `Blitter_32bppSSE2_Anim::PaletteAnimate` after it took the palette. The answer is whether the
/// screen changed.
#[target_feature(enable = "sse2")]
#[expect(
    unsafe_code,
    reason = "reads the animation buffer and writes the screen"
)]
fn palette_animate(anim: Anim) -> bool {
    let mut screen_dirty = false;

    // Let's walk the anim buffer and try to find the pixels
    let anim_cmp = _mm_set1_epi16(i16::from(PALETTE_ANIM_START) - 1);
    let brightness_cmp = _mm_set1_epi16(DEFAULT_BRIGHTNESS.into());
    let colour_mask = _mm_set1_epi16(0xFF);
    let screen_pitch = screen_pitch() as isize;
    let mut dst_ln = screen_dst_ptr().cast::<Colour>();
    let mut anim_ln = anim.buf.cast_const();
    for _ in 0..anim.height {
        for x in (0..anim.width).step_by(STEP) {
            let dst = dst_ln.wrapping_offset(x as isize);
            let anim_at = anim_ln.wrapping_offset(x as isize);
            // SAFETY: The contract of `bpp32_anim`: a row starts at a multiple of 16 bytes, and
            // it has a multiple of 16 bytes.
            let data = unsafe { _mm_load_si128(anim_at.cast::<__m128i>()) };

            // low bytes only, shifted into high positions
            let colour_data = _mm_and_si128(data, colour_mask);

            // test if any colour >= PALETTE_ANIM_START
            let colour_cmp_result = _mm_movemask_epi8(_mm_cmpgt_epi16(colour_data, anim_cmp));
            if colour_cmp_result == 0 {
                // fast path, no animation
                continue;
            }

            // test if any brightness is unexpected
            let brightness = _mm_cmpeq_epi16(_mm_srli_epi16::<8>(data), brightness_cmp);
            let left = (anim.width - x).unsigned_abs() as usize;
            let is_plain = left >= STEP
                && colour_cmp_result == 0xFFFF
                && _mm_movemask_epi8(brightness) == 0xFFFF;
            for z in 0..left.min(STEP) {
                // SAFETY: The contract of `bpp32_anim`: the pixel is in both buffers.
                let (dst, value) = unsafe { (dst.add(z), *anim_at.add(z)) };
                let [colour, brightness] = value.to_le_bytes();
                let colour = if is_plain {
                    // medium path: 8 pixels to animate all of expected brightnesses
                    anim.palette.lookup(colour)
                } else if colour >= PALETTE_ANIM_START {
                    // slow path: < 8 pixels left or unexpected brightnesses
                    adjust_brightness_sse(anim.palette.lookup(colour), brightness)
                } else {
                    continue;
                };
                // Update this pixel
                // SAFETY: As above.
                unsafe { *dst = colour };
                screen_dirty = true;
            }
        }
        dst_ln = dst_ln.wrapping_offset(screen_pitch);
        anim_ln = anim_ln.wrapping_offset(anim.pitch as isize);
    }
    screen_dirty
}
