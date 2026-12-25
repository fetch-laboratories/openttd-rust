/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The SSE4 32 bpp blitter with palette animation (`blitter/32bpp_anim_sse4.cpp`): the sprites and
//! the drawing of the SSE4 blitter, and everything else from the SSE2 one with palette animation.

use super::super::bpp32_anim::{Anim, AnimSprites, Blitter32bppAnim};
use super::super::{BlitterMode, BlitterParams};
use super::AnimBuffer;
use super::bpp32_anim_sse2::Sse2Anim;
use super::bpp32_sse2::{SpriteFlag, sprite_flags};
use super::bpp32_ssse3::{self, Ssse3};
use crate::zoom_type::ZoomLevel;

/// `Blitter_32bppSSE4_Anim`: the SSE4 32 bpp blitter with palette animation.
pub(in super::super) static BLITTER: Blitter32bppAnim<Sse4Anim> = Blitter32bppAnim(Sse4Anim);

/// The sprites of [`BLITTER`].
pub(in super::super) struct Sse4Anim;

/// `MARGIN_NORMAL_THRESHOLD`, which this blitter has alike for each zoom level.
const MARGIN_NORMAL_THRESHOLD: i32 = 4;

impl AnimSprites for Sse4Anim {
    type Parent = Ssse3;

    #[expect(unsafe_code, reason = "calls functions with SSSE3 instructions")]
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel, anim: Anim) {
        let has_margin = bp.skip_left == 0 && bp.width > MARGIN_NORMAL_THRESHOLD;
        let (palette, pitch) = (anim.palette, anim.pitch);
        let anim = anim.at_sprite(bp);
        let is_animated = !sprite_flags(bp).test(SpriteFlag::NoAnim);
        // SAFETY: The contract of `sse`: a processor with SSE4.1 has the instructions.
        unsafe {
            if is_animated {
                let target = AnimBuffer::<true> { anim, pitch };
                bpp32_ssse3::draw(bp, mode, zoom, palette, (target, has_margin));
            } else {
                let target = AnimBuffer::<false> { anim, pitch };
                bpp32_ssse3::draw(bp, mode, zoom, palette, (target, has_margin));
            }
        }
    }

    fn palette_animate(anim: Anim) -> bool {
        Sse2Anim::palette_animate(anim)
    }
}
