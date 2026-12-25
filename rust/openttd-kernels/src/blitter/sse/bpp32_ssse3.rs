/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The SSSE3 32 bpp blitter (`blitter/32bpp_ssse3.cpp`), which is also the SSE4 one
//! (`blitter/32bpp_sse4.cpp`): on a 64-bit processor the original's differ in no instruction. The
//! SSE4 blitter with palette animation draws on the screen with the functions here too.

use super::super::bpp32_base::{Blitter32bppBase, PaletteColours, Sprites32bpp};
use super::super::{BlitterMode, BlitterParams};
use super::arch::{
    __m128i, _mm_and_si128, _mm_cvtsi32_si128, _mm_hadd_epi16, _mm_mullo_epi16, _mm_packus_epi16,
    _mm_setr_epi8, _mm_setr_epi16, _mm_setzero_si128, _mm_shuffle_epi8, _mm_srli_epi16,
};
use super::bpp32_sse2::{MapValue, SpriteFlag, Sse2, sprite_flags};
use super::{
    AnimTarget, MARGIN_REMAP_THRESHOLD, NoAnim, Pair, Row, Rows, adjust_brightness_sse,
    animated_colour, blend, brighten, darken, draw_functions, draw_plain, expand, from_colour,
    increment_alpha, load, load_pair, load_screen_pair, load_uint64, margin_normal_threshold,
    overbright_value_mask, remap_of, store_screen_pair, to_colour,
};
use crate::gfx_type::{Colour, PALETTE_ANIM_START, SpriteType};
use crate::palette_func::DEFAULT_BRIGHTNESS;
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection};
use crate::zoom_type::ZoomLevel;

/// `Blitter_32bppSSSE3` and `Blitter_32bppSSE4`: the SSSE3 32 bpp blitter (without palette
/// animation).
pub(in super::super) static BLITTER: Blitter32bppBase<Ssse3> = Blitter32bppBase(Ssse3);

/// The sprites of [`BLITTER`].
pub(in super::super) struct Ssse3;

/// `DistributeAlpha` with `ALPHA_CONTROL_MASK`: the alpha of each pixel in its colour channels,
/// and 0 in its alpha channel.
#[target_feature(enable = "ssse3")]
#[inline]
fn distribute_alpha(from: __m128i) -> __m128i {
    _mm_shuffle_epi8(
        from,
        _mm_setr_epi8(6, 7, 6, 7, 6, 7, -1, -1, 14, 15, 14, 15, 14, 15, -1, -1),
    )
}

/// `AlphaBlendTwoPixels`.
#[target_feature(enable = "ssse3")]
#[inline]
fn alpha_blend_two_pixels(src: __m128i, dst: __m128i) -> __m128i {
    let (src_ab, dst_ab) = (expand(src), expand(dst));
    let (alpha_mask_ab, alpha_ab) = increment_alpha(src_ab);
    let from = blend(src_ab, dst_ab, distribute_alpha(alpha_ab), alpha_mask_ab);
    // `PackUnsaturated` with `PACK_LOW_CONTROL_MASK`
    _mm_shuffle_epi8(
        from,
        _mm_setr_epi8(0, 2, 4, 6, 8, 10, 12, 14, -1, -1, -1, -1, -1, -1, -1, -1),
    )
}

/// `DarkenTwoPixels`.
#[target_feature(enable = "ssse3")]
#[inline]
fn darken_two_pixels(src: __m128i, dst: __m128i) -> __m128i {
    darken(expand(dst), distribute_alpha(expand(src)))
}

/// `AdjustBrightnessOfTwoPixels`, with the brightnesses in the high bytes of the two halves of
/// `brightness`.
#[target_feature(enable = "ssse3")]
#[inline]
fn adjust_brightness_of_two_pixels(from: __m128i, brightness: u32) -> __m128i {
    // The following dataflow differs from the one of AdjustBrightness() only for alpha.
    // In order to keep alpha in colAB, insert a 1 in a unused brightness byte (a*1->a).
    // OK, not a 1 but DEFAULT_BRIGHTNESS to compensate the div.
    let brightness = (brightness & 0xFF00_FF00) | u32::from(DEFAULT_BRIGHTNESS);

    let col_ab = expand(from);
    let bri_ab = _mm_cvtsi32_si128(brightness.cast_signed());
    // `BRIGHTNESS_LOW_CONTROL_MASK`: DEFAULT_BRIGHTNESS in 0, 0x00 in 2.
    let bri_ab = _mm_shuffle_epi8(
        bri_ab,
        _mm_setr_epi8(1, 2, 1, 2, 1, 2, 0, 2, 3, 2, 3, 2, 3, 2, 0, 2),
    );
    let col_ab = _mm_mullo_epi16(col_ab, bri_ab);
    let col_ab_ob = _mm_srli_epi16::<{ 8 + 7 }>(col_ab);
    let col_ab = _mm_srli_epi16::<7>(col_ab);

    // Sum overbright.
    // Maximum for each rgb is 508 => 9 bits. The highest bit tells if there is overbright.
    // -255 is changed in -256 so we just have to take the 8 lower bits into account.
    // The masks are `BRIGHTNESS_DIV_CLEANER` and `OVERBRIGHT_PRESENCE_MASK`.
    let div_cleaner = _mm_setr_epi16(0x1FF, 0x1FF, 0x1FF, 0xFF, 0x1FF, 0x1FF, 0x1FF, 0xFF);
    let col_ab = _mm_and_si128(col_ab, div_cleaner);
    let col_ab_ob = _mm_and_si128(col_ab_ob, _mm_setr_epi16(1, 1, 1, 0, 1, 1, 1, 0));
    let col_ab_ob = _mm_mullo_epi16(col_ab_ob, overbright_value_mask());
    let col_ab_ob = _mm_and_si128(col_ab_ob, col_ab);
    let zero = _mm_setzero_si128();
    let ob_ab = _mm_hadd_epi16(_mm_hadd_epi16(col_ab_ob, zero), zero);

    let ob_ab = _mm_srli_epi16::<1>(ob_ab); // Reduce overbright strength.
    // `OVERBRIGHT_CONTROL_MASK`
    let ob_ab = _mm_shuffle_epi8(
        ob_ab,
        _mm_setr_epi8(0, 1, 0, 1, 0, 1, 7, 7, 2, 3, 2, 3, 2, 3, 7, 7),
    );
    let ret_ab = brighten(col_ab, ob_ab);

    _mm_packus_epi16(ret_ab, ret_ab)
}

draw_functions! {
    #[target_feature(enable = "ssse3")]
}

/// `Draw<BlitterMode::ColourRemap>`.
#[target_feature(enable = "ssse3")]
#[expect(unsafe_code, reason = "reads the screen")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "takes the channels of a pair apart"
)]
fn draw_colour_remap<A: AnimTarget, const MARGIN: bool>(
    bp: &BlitterParams,
    zoom: ZoomLevel,
    palette: PaletteColours,
    target: A,
) {
    let remap = remap_of(bp);
    for row in Rows::<MARGIN>::new(bp, zoom) {
        let mut anim = target.at_row(&row);
        let Row {
            mut src,
            mut src_mv,
            mut dst,
            width,
            ..
        } = row;
        for _ in 0..width / 2 {
            let srcs = load_pair(src);
            let mv_x2 = MapValue::load_pair(src_mv);
            let mut src_abcd = load_uint64(srcs);

            // Remap colours.
            let [m0, _, m1, _] = mv_x2.to_le_bytes();
            let (r0, r1) = (remap(m0), remap(m1));
            if mv_x2 & 0x00FF_00FF != 0 {
                // Written so the compiler uses CMOV.
                let cmov_remap = |init: u32, src: u32, m: u8, r: u8| {
                    let cmap = (palette.lookup(r).data() & 0x00FF_FFFF) | (src & 0xFF00_0000);
                    let colour = if r == 0 { init } else { cmap };
                    u64::from(if m == 0 { src } else { colour })
                };
                // A pixel that the remap leaves out keeps the colour of the screen.
                let dsts = if A::ANIMATED {
                    // SAFETY: The contract of `blitter`.
                    unsafe { dst.cast::<u64>().read_unaligned() }
                } else {
                    0
                };
                let c0 = cmov_remap(dsts as u32, srcs as u32, m0, r0);
                let c1 = cmov_remap((dsts >> 32) as u32, (srcs >> 32) as u32, m1, r1);
                src_abcd = load_uint64(c0 | c1 << 32);

                if mv_x2 & 0xFF00_FF00 != 0x8000_8000 {
                    src_abcd = adjust_brightness_of_two_pixels(src_abcd, mv_x2);
                }
            }

            // Update anim buffer. A pixel that is not opaque keeps the brightness alone.
            let alphas = [(srcs >> 24) as u8, (srcs >> 56) as u8];
            let brightness = mv_x2 & 0xFF00_FF00;
            let remapped = brightness | u32::from(r0) | u32::from(r1) << 16;
            match anim.update_pair(alphas, remapped, brightness) {
                Pair::Transparent => {}
                Pair::Opaque => store_screen_pair(dst, src_abcd),
                // Blend colours.
                Pair::Blend => {
                    let dst_abcd = load_screen_pair(dst);
                    store_screen_pair(dst, alpha_blend_two_pixels(src_abcd, dst_abcd));
                }
            }
            anim = anim.advance(2);
            dst = dst.wrapping_add(2);
            src = src.wrapping_add(2);
            src_mv = src_mv.wrapping_add(2);
        }

        if width & 1 != 0 {
            remap_pixel((src, src_mv, dst), anim, palette, remap);
        }
    }
}

/// `Draw`: calls the function for the mode and the sprite. `has_margin` is whether `Normal` uses
/// the margins that the sprite has at the sides.
#[target_feature(enable = "ssse3")]
pub(super) fn draw<A: AnimTarget>(
    bp: &BlitterParams,
    mode: BlitterMode,
    zoom: ZoomLevel,
    palette: PaletteColours,
    (target, has_margin): (A, bool),
) {
    let flags = sprite_flags(bp);
    match mode {
        BlitterMode::ColourRemap if !flags.test(SpriteFlag::NoRemap) => {
            if bp.skip_left != 0 || bp.width <= MARGIN_REMAP_THRESHOLD {
                draw_colour_remap::<_, false>(bp, zoom, palette, target);
            } else {
                draw_colour_remap::<_, true>(bp, zoom, palette, target);
            }
        }
        BlitterMode::Transparent => draw_transparent(bp, zoom, target),
        BlitterMode::TransparentRemap | BlitterMode::CrashRemap | BlitterMode::BlackRemap => {
            draw_plain(bp, mode, zoom, palette, target);
        }
        _ => {
            if !has_margin {
                draw_normal::<_, false, true>(bp, zoom, palette, target);
            } else if flags.test(SpriteFlag::Translucent) {
                draw_normal::<_, true, true>(bp, zoom, palette, target);
            } else {
                draw_normal::<_, true, false>(bp, zoom, palette, target);
            }
        }
    }
}

impl Sprites32bpp for Ssse3 {
    #[expect(unsafe_code, reason = "calls a function with SSSE3 instructions")]
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        let has_margin = mode != BlitterMode::ColourRemap
            && bp.skip_left == 0
            && bp.width > margin_normal_threshold(zoom);
        // SAFETY: The contract of `sse`: the processor has the instructions.
        unsafe {
            draw(
                bp,
                mode,
                zoom,
                PaletteColours::current(),
                (NoAnim, has_margin),
            );
        };
    }

    fn encode(
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        Sse2::encode(sprite_type, sprite, allocator)
    }
}
