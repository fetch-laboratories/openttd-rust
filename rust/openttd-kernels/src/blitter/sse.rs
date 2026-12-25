/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions and types related to the SSE 32 bpp blitters (`blitter/32bpp_sse_func.hpp`,
//! `blitter/32bpp_sse_type.h`), whose sprites are not compressed.
//!
//! Contract: beyond that of `blitter`, the registry offers a blitter only where the processor has
//! the instructions it is named after. A processor with SSE4.1 has SSSE3, and one with that SSE2.
//!
//! A sprite's colours and map values follow each other without padding, so a zoom level can start
//! between two multiples of 4 bytes: each load from a sprite is an unaligned one.

mod bpp32_anim_sse2;
mod bpp32_anim_sse4;
mod bpp32_sse2;
mod bpp32_ssse3;

pub(super) use bpp32_anim_sse2::BLITTER as SSE2_ANIM;
pub(super) use bpp32_anim_sse4::BLITTER as SSE4_ANIM;
pub(super) use bpp32_sse2::BLITTER as SSE2;
pub(super) use bpp32_ssse3::BLITTER as SSSE3;

use super::bpp32_base::{PaletteColours, compose_colour, compose_colour_no_check, make_dark};
use super::bpp32_optimized::remap_of;
use super::{BlitterMode, BlitterParams};
use crate::gfx_type::{Colour, PALETTE_ANIM_START};
use crate::palette::get_nearest_colour_index;
use crate::palette_func::{DEFAULT_BRIGHTNESS, adjust_brightness};
use crate::raw_field::read_field;
use crate::zoom_type::ZoomLevel;
#[cfg(target_arch = "x86")]
use std::arch::x86 as arch;
#[cfg(target_arch = "x86_64")]
use std::arch::x86_64 as arch;

use arch::{
    __m128i, _mm_add_epi16, _mm_and_si128, _mm_cmpgt_epi16, _mm_cvtsi32_si128, _mm_cvtsi128_si32,
    _mm_loadl_epi64, _mm_mullo_epi16, _mm_or_si128, _mm_packus_epi16, _mm_set_epi64x,
    _mm_set1_epi16, _mm_setr_epi16, _mm_setzero_si128, _mm_shufflelo_epi16, _mm_srli_epi16,
    _mm_storel_epi64, _mm_sub_epi16, _mm_subs_epu16, _mm_unpacklo_epi8,
};
use bpp32_sse2::{MapValue, SpriteData, SpriteInfo};

/// `META_LENGTH`: number of `uint32_t` inserted before each line of pixels in a sprite.
const META_LENGTH: usize = 2;
/// `MARGIN_REMAP_THRESHOLD`: minimum width to use margins with `BlitterMode::ColourRemap`.
const MARGIN_REMAP_THRESHOLD: i32 = 4;

/// `MARGIN_NORMAL_THRESHOLD`: minimum width to use margins with `BlitterMode::Normal`.
fn margin_normal_threshold(zoom: ZoomLevel) -> i32 {
    if zoom == ZoomLevel::Out8x { 8 } else { 4 }
}

/// The colours of the sprite's pixel at `src`.
#[expect(unsafe_code, reason = "reads the encoded sprite")]
#[inline]
fn load(src: *const Colour) -> Colour {
    // SAFETY: The contract of `blitter`.
    unsafe { src.read_unaligned() }
}

/// The data of the two pixels at `src`, the first in the low half.
#[expect(unsafe_code, reason = "reads the encoded sprite")]
#[inline]
fn load_pair(src: *const Colour) -> u64 {
    // SAFETY: The contract of `blitter`.
    unsafe { src.cast::<u64>().read_unaligned() }
}

/// The two pixels on the screen at `dst`.
#[target_feature(enable = "sse2")]
#[expect(unsafe_code, reason = "reads the screen")]
#[inline]
fn load_screen_pair(dst: *const Colour) -> __m128i {
    // SAFETY: The contract of `blitter`; the load needs no alignment.
    unsafe { _mm_loadl_epi64(dst.cast()) }
}

/// Store the low two pixels of `colours` on the screen.
#[target_feature(enable = "sse2")]
#[expect(unsafe_code, reason = "writes the screen")]
#[inline]
fn store_screen_pair(dst: *mut Colour, colours: __m128i) {
    // SAFETY: The contract of `blitter`; the store needs no alignment.
    unsafe { _mm_storel_epi64(dst.cast(), colours) };
}

/// `LoadUint64`.
#[target_feature(enable = "sse2")]
#[inline]
fn load_uint64(value: u64) -> __m128i {
    _mm_set_epi64x(0, value.cast_signed())
}

/// `_mm_cvtsi32_si128` of a colour's data.
#[target_feature(enable = "sse2")]
#[inline]
fn from_colour(colour: Colour) -> __m128i {
    _mm_cvtsi32_si128(colour.data().cast_signed())
}

/// The first pixel of `colours`.
#[target_feature(enable = "sse2")]
#[inline]
fn to_colour(colours: __m128i) -> Colour {
    Colour::from_data(_mm_cvtsi128_si32(colours).cast_unsigned())
}

/// Two pixels with each `uint8_t` expanded into a `uint16_t`.
#[target_feature(enable = "sse2")]
#[inline]
fn expand(colours: __m128i) -> __m128i {
    _mm_unpacklo_epi8(colours, _mm_setzero_si128())
}

/// The part of `AlphaBlendTwoPixels` before `DistributeAlpha`: from the expanded sources, a mask
/// of the channels above 0, and the channels with 1 added to those.
#[target_feature(enable = "sse2")]
#[inline]
fn increment_alpha(src_ab: __m128i) -> (__m128i, __m128i) {
    let alpha_mask_ab = _mm_cmpgt_epi16(src_ab, _mm_setzero_si128()); // PCMPGTW (alpha > 0) ? 0xFFFF : 0
    (alpha_mask_ab, _mm_sub_epi16(src_ab, alpha_mask_ab)) // if (alpha > 0) a++;
}

/// The part of `AlphaBlendTwoPixels` between `DistributeAlpha` and `PackUnsaturated`.
#[target_feature(enable = "sse2")]
#[inline]
fn blend(src_ab: __m128i, dst_ab: __m128i, alpha_ab: __m128i, alpha_mask_ab: __m128i) -> __m128i {
    let src_ab = _mm_sub_epi16(src_ab, dst_ab); // PSUBW,    (r - Cr)
    let src_ab = _mm_mullo_epi16(src_ab, alpha_ab); // PMULLW, a*(r - Cr)
    let src_ab = _mm_srli_epi16::<8>(src_ab); // PSRLW,  a*(r - Cr)/256
    let src_ab = _mm_add_epi16(src_ab, dst_ab); // PADDW,  a*(r - Cr)/256 + Cr

    let alpha_mask_ab = _mm_and_si128(alpha_mask_ab, alpha_and_mask()); // PAND, set non alpha fields to 0
    _mm_or_si128(src_ab, alpha_mask_ab) // POR, set alpha fields to 0xFFFF is src alpha was > 0
}

/// `ALPHA_AND_MASK`.
#[target_feature(enable = "sse2")]
#[inline]
fn alpha_and_mask() -> __m128i {
    _mm_setr_epi16(0, 0, 0, -1, 0, 0, 0, -1)
}

/// `DarkenTwoPixels` after `DistributeAlpha`.
///
/// Darken 2 pixels.
/// rgb = rgb * ((256/4) * 4 - (alpha/4)) / ((256/4) * 4)
#[target_feature(enable = "sse2")]
#[inline]
fn darken(dst_ab: __m128i, alpha_ab: __m128i) -> __m128i {
    let alpha_ab = _mm_srli_epi16::<2>(alpha_ab); // Reduce to 64 levels of shades so the max value fits in 16 bits.
    let nom = _mm_sub_epi16(transparent_nom_base(), alpha_ab);
    let dst_ab = _mm_mullo_epi16(dst_ab, nom);
    let dst_ab = _mm_srli_epi16::<8>(dst_ab);
    _mm_packus_epi16(dst_ab, dst_ab)
}

/// `TRANSPARENT_NOM_BASE`.
#[target_feature(enable = "sse2")]
#[inline]
fn transparent_nom_base() -> __m128i {
    _mm_set1_epi16(256)
}

/// `OVERBRIGHT_VALUE_MASK`, which is also white.
#[target_feature(enable = "sse2")]
#[inline]
fn overbright_value_mask() -> __m128i {
    _mm_setr_epi16(255, 255, 255, 0, 255, 255, 255, 0)
}

/// `ReallyAdjustBrightness` of the SSE blitters. It takes 256 where that of `palette.cpp` takes
/// 255 from an overbright channel.
///
/// This is not called that often. Inlining this function implies a far jump, which has a huge
/// latency.
#[target_feature(enable = "sse2")]
#[inline(never)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's `(uint16_t)` of the overbright channels"
)]
fn really_adjust_brightness_sse(colour: Colour, brightness: u8) -> Colour {
    let c16 = u64::from(colour.b) | u64::from(colour.g) << 16 | u64::from(colour.r) << 32;
    let c16_ob = c16.wrapping_mul(brightness.into());
    let c16 = (c16_ob / u64::from(DEFAULT_BRIGHTNESS)) & 0x01FF_01FF_01FF;

    // Sum overbright (maximum for each rgb is 508, 9 bits, -255 is changed in -256 so we just have to take the 8 lower bits into account).
    let c16_ob = ((c16_ob >> (8 + 7)) & 0x0001_0001_0001).wrapping_mul(0xFF) & c16;
    let channel = |shift: u32| u32::from((c16_ob >> shift) as u16);
    let ob = channel(0)
        .wrapping_add(channel(16))
        .wrapping_add(channel(32))
        / 2;

    let mut ret = load_uint64(c16);
    if ob != 0 {
        let ob128 = _mm_shufflelo_epi16::<0xC0>(_mm_cvtsi32_si128(ob.cast_signed()));
        ret = brighten(ret, ob128);
    }

    // PACKUSWB, saturate and pack.
    Colour {
        a: colour.a,
        ..to_colour(_mm_packus_epi16(ret, ret))
    }
}

/// Bring each channel of `rgb` nearer to white by its overbright strength `ob`.
#[target_feature(enable = "sse2")]
#[inline]
fn brighten(rgb: __m128i, ob: __m128i) -> __m128i {
    let ret = _mm_subs_epu16(overbright_value_mask(), rgb); // PSUBUSW,   (255 - rgb)
    let ret = _mm_mullo_epi16(ret, ob); // PMULLW, ob*(255 - rgb)
    let ret = _mm_srli_epi16::<8>(ret); // PSRLW,  ob*(255 - rgb)/256
    _mm_add_epi16(ret, rgb) // PADDW,  ob*(255 - rgb)/256 + rgb
}

/// `AdjustBrightneSSE`.
#[target_feature(enable = "sse2")]
#[inline]
fn adjust_brightness_sse(colour: Colour, brightness: u8) -> Colour {
    // Shortcut for normal brightness.
    if brightness == DEFAULT_BRIGHTNESS {
        return colour;
    }

    really_adjust_brightness_sse(colour, brightness)
}

/// The colour of a pixel in `BlitterMode::Normal`: the present one of an animated palette entry.
#[target_feature(enable = "sse2")]
#[inline]
fn animated_colour(colour: Colour, mapping: MapValue, palette: PaletteColours) -> Colour {
    if mapping.m >= PALETTE_ANIM_START {
        adjust_brightness_sse(palette.lookup(mapping.m), mapping.v)
    } else {
        colour
    }
}

/// One row of the rectangle, from its first pixel that is drawn.
struct Row {
    /// The sprite's colours.
    src: *const Colour,
    /// The sprite's map values.
    src_mv: *const MapValue,
    /// The screen.
    dst: *mut Colour,
    /// The number of pixels to draw, above 0.
    width: i32,
    /// The number of this row, and of its first pixel, in the rectangle.
    place: (i32, isize),
}

/// The rows of a sprite that a blitter draws.
///
/// With `MARGIN`, the original's `RM_WITH_MARGIN`, the cached number of empty pixels at begin and
/// end of line shortens each row, and leaves out one that is empty. The rectangle then starts at
/// the sprite's left side.
struct Rows<const MARGIN: bool> {
    src_rgba_line: *const Colour,
    src_mv_line: *const MapValue,
    dst_line: *mut Colour,
    info: SpriteInfo,
    width: i32,
    height: i32,
    pitch: i32,
    y: i32,
}

impl<const MARGIN: bool> Rows<MARGIN> {
    #[inline]
    #[expect(
        unsafe_code,
        reason = "reads the offsets and the size of the encoded sprite"
    )]
    fn new(bp: &BlitterParams, zoom: ZoomLevel) -> Self {
        // Find where to start reading in the source sprite.
        let sd = bp.sprite.cast::<SpriteData>();
        let info = read_field!(sd, infos)[zoom];
        let data = sd.wrapping_add(1);
        let skipped = |size: u16| bp.skip_top.wrapping_mul(size.into()) as isize;
        let mut src_rgba_line = data
            .cast::<Colour>()
            .wrapping_byte_add(info.sprite_offset as usize)
            .wrapping_byte_offset(skipped(info.sprite_line_size));
        let mut src_mv_line = data
            .cast::<MapValue>()
            .wrapping_byte_add(info.mv_offset as usize)
            .wrapping_offset(skipped(info.sprite_width));
        if !MARGIN {
            src_rgba_line = src_rgba_line.wrapping_offset(bp.skip_left as isize);
            src_mv_line = src_mv_line.wrapping_offset(bp.skip_left as isize);
        }
        Self {
            src_rgba_line,
            src_mv_line,
            dst_line: bp
                .dst
                .cast::<Colour>()
                .wrapping_offset(bp.top.wrapping_mul(bp.pitch) as isize)
                .wrapping_offset(bp.left as isize),
            info,
            width: bp.width,
            height: bp.height,
            pitch: bp.pitch,
            y: 0,
        }
    }
}

impl<const MARGIN: bool> Iterator for Rows<MARGIN> {
    type Item = Row;

    #[inline]
    fn next(&mut self) -> Option<Row> {
        while self.y < self.height {
            let mut row = Row {
                src: self.src_rgba_line.wrapping_add(META_LENGTH),
                src_mv: self.src_mv_line,
                dst: self.dst_line,
                width: self.width,
                place: (self.y, 0),
            };
            let meta = self.src_rgba_line;
            self.src_rgba_line = meta.wrapping_byte_add(self.info.sprite_line_size.into());
            self.src_mv_line = self.src_mv_line.wrapping_add(self.info.sprite_width.into());
            self.dst_line = self.dst_line.wrapping_offset(self.pitch as isize);
            self.y += 1;

            if MARGIN {
                let left = load(meta).data().cast_signed();
                let right = load(meta.wrapping_add(1)).data().cast_signed();
                let at = left as isize;
                row.src = row.src.wrapping_offset(at);
                row.dst = row.dst.wrapping_offset(at);
                row.src_mv = row.src_mv.wrapping_offset(at);
                row.place.1 = at;
                let width_diff = i32::from(self.info.sprite_width).wrapping_sub(self.width);
                let delta_diff = right.wrapping_sub(width_diff);
                row.width = self.width.wrapping_sub(left);
                if delta_diff > 0 {
                    row.width = row.width.wrapping_sub(delta_diff);
                }
                if row.width <= 0 {
                    continue;
                }
            }
            return Some(row);
        }
        None
    }
}

/// What a pair of pixels needs after its animation buffer is up to date.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pair {
    /// Complete transparency: nothing.
    Transparent,
    /// Full opacity: the sprite's colours.
    Opaque,
    /// The sprite's colours, blended by their alpha channels.
    Blend,
}

/// Where a blitter keeps the palette index and brightness of the pixels it draws.
trait AnimTarget: Copy {
    /// Whether there is a buffer.
    const PRESENT: bool;
    /// Whether the sprite can have palette animated pixels: the original's `animated`.
    const ANIMATED: bool;
    /// The place of the first pixel of `row`.
    fn at_row(self, row: &Row) -> Self;
    /// The place `n` pixels further.
    fn advance(self, n: usize) -> Self;
    /// Store the value of the pixel here.
    fn set(self, value: u16);
    /// Update the two pixels here for a sprite with the alpha channels `a`. `opaque` has the
    /// values of the two if they are opaque, and `other` those of a pixel beside an opaque or
    /// translucent first one that is not opaque itself.
    fn update_pair(self, a: [u8; 2], opaque: u32, other: u32) -> Pair;
}

/// No animation buffer.
#[derive(Clone, Copy)]
struct NoAnim;

impl AnimTarget for NoAnim {
    const PRESENT: bool = false;
    const ANIMATED: bool = false;
    #[inline]
    fn at_row(self, _: &Row) -> Self {
        self
    }
    #[inline]
    fn advance(self, _: usize) -> Self {
        self
    }
    #[inline]
    fn set(self, _: u16) {}
    #[inline]
    fn update_pair(self, _: [u8; 2], _: u32, _: u32) -> Pair {
        Pair::Blend
    }
}

/// A place in the animation buffer of the blitter. A sprite that is not `ANIMATED` only clears it.
#[derive(Clone, Copy)]
struct AnimBuffer<const ANIMATED: bool> {
    anim: *mut u16,
    pitch: i32,
}

impl<const ANIMATED: bool> AnimTarget for AnimBuffer<ANIMATED> {
    const PRESENT: bool = true;
    const ANIMATED: bool = ANIMATED;

    #[inline]
    fn at_row(self, row: &Row) -> Self {
        let (y, x) = row.place;
        let line = self
            .anim
            .wrapping_offset(y.wrapping_mul(self.pitch) as isize);
        Self {
            anim: line.wrapping_offset(x),
            ..self
        }
    }

    #[inline]
    fn advance(self, n: usize) -> Self {
        Self {
            anim: self.anim.wrapping_add(n),
            ..self
        }
    }

    #[expect(unsafe_code, reason = "writes the animation buffer")]
    #[inline]
    fn set(self, value: u16) {
        // SAFETY: The contract of `bpp32_anim`.
        unsafe { *self.anim = value };
    }

    #[expect(unsafe_code, reason = "writes the animation buffer")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original stores a half of the pair as `uint16_t`"
    )]
    #[inline]
    fn update_pair(self, a: [u8; 2], opaque: u32, other: u32) -> Pair {
        let second = self.advance(1);
        if !ANIMATED {
            if a[0] != 0 {
                self.set(0);
            }
            if a[1] != 0 {
                second.set(0);
            }
            return Pair::Blend;
        }

        // SAFETY: The contract of `bpp32_anim`: both pixels are in the buffer.
        let set_both = |value: u32| unsafe { self.anim.cast::<u32>().write_unaligned(value) };
        let first = match a {
            [255, 255] => {
                set_both(opaque);
                return Pair::Opaque;
            }
            [0, 0] => return Pair::Transparent,
            [0, a1] => {
                // A translucent second pixel keeps its value here.
                if a1 == 255 {
                    second.set((opaque >> 16) as u16);
                }
                return Pair::Blend;
            }
            [255, _] => opaque & 0xFFFF,
            _ => other & 0xFFFF,
        };
        match a[1] {
            0 => self.set(first as u16),
            255 => set_both(first | (opaque & 0xFFFF_0000)),
            _ => set_both(first | (other & 0xFFFF_0000)),
        }
        Pair::Blend
    }
}

/// Declare the drawing functions that the SSE2 and the SSSE3 blitters have alike, from the using
/// module's `alpha_blend_two_pixels` and `darken_two_pixels`. The attributes given enable the
/// instructions of those.
macro_rules! draw_functions {
    ($(#[$feature:meta])*) => {
        /// `Draw<BlitterMode::Normal>`. With `TRANSLUCENT` the sprite can have pixels that need
        /// blending. The original also has instances for an odd and an even width.
        $(#[$feature])*
        #[expect(unsafe_code, reason = "reads the encoded sprite and draws on the screen")]
        #[expect(clippy::cast_possible_truncation, reason = "takes the channels of a pair apart")]
        fn draw_normal<A: AnimTarget, const MARGIN: bool, const TRANSLUCENT: bool>(
            bp: &BlitterParams,
            zoom: ZoomLevel,
            palette: PaletteColours,
            target: A,
        ) {
            for row in Rows::<MARGIN>::new(bp, zoom) {
                let mut anim = target.at_row(&row);
                let Row { mut src, mut src_mv, mut dst, width, .. } = row;

                if !TRANSLUCENT {
                    for _ in 0..width {
                        let mut colour = load(src);
                        if colour.a != 0 {
                            if A::ANIMATED {
                                let mapping = MapValue::load(src_mv);
                                anim.set(mapping.value());
                                colour = animated_colour(colour, mapping, palette);
                            } else {
                                anim.set(0);
                            }
                            // SAFETY: The contract of `blitter`.
                            unsafe { *dst = colour };
                        }
                        anim = anim.advance(1);
                        src = src.wrapping_add(1);
                        src_mv = src_mv.wrapping_add(1);
                        dst = dst.wrapping_add(1);
                    }
                    continue;
                }

                for _ in 0..width / 2 {
                    let mut colours = load_pair(src);
                    let mut mv_x2 = 0;
                    if A::ANIMATED {
                        mv_x2 = MapValue::load_pair(src_mv);
                        // Remap colours.
                        let [m0, v0, m1, v1] = mv_x2.to_le_bytes();
                        let animated = |src: u32, m: u8, v: u8| {
                            let [.., a] = src.to_le_bytes();
                            let colour = Colour { a, ..palette.lookup(m) };
                            u64::from(adjust_brightness_sse(colour, v).data())
                        };
                        if m0 >= PALETTE_ANIM_START {
                            colours = (colours & !0xFFFF_FFFF) | animated(colours as u32, m0, v0);
                        }
                        if m1 >= PALETTE_ANIM_START {
                            colours = (colours & 0xFFFF_FFFF)
                                | animated((colours >> 32) as u32, m1, v1) << 32;
                        }
                    }

                    // Update anim buffer.
                    let alphas = [(colours >> 24) as u8, (colours >> 56) as u8];
                    match anim.update_pair(alphas, mv_x2, 0) {
                        Pair::Transparent => {}
                        Pair::Opaque => store_screen_pair(dst, load_uint64(colours)),
                        // Blend colours.
                        Pair::Blend => {
                            let src_abcd = load_uint64(colours);
                            let dst_abcd = load_screen_pair(dst);
                            store_screen_pair(dst, alpha_blend_two_pixels(src_abcd, dst_abcd));
                        }
                    }
                    anim = anim.advance(2);
                    src = src.wrapping_add(2);
                    src_mv = src_mv.wrapping_add(2);
                    dst = dst.wrapping_add(2);
                }

                if width & 1 != 0 {
                    let colour = load(src);
                    if !A::PRESENT {
                        blend_pixel(colour, dst);
                    } else if colour.a != 0 {
                        // The last pixel keeps its map value even in a sprite without animation.
                        let mapping = MapValue::load(src_mv);
                        let animated = animated_colour(colour, mapping, palette);
                        if colour.a == 255 {
                            anim.set(mapping.value());
                            // SAFETY: The contract of `blitter`.
                            unsafe { *dst = animated };
                        } else {
                            anim.set(0);
                            blend_pixel(Colour { a: colour.a, ..animated }, dst);
                        }
                    }
                }
            }
        }

        /// `Draw<BlitterMode::Transparent>`.
        $(#[$feature])*
        #[expect(unsafe_code, reason = "darkens the screen")]
        #[expect(clippy::cast_possible_truncation, reason = "takes the channels of a pair apart")]
        fn draw_transparent<A: AnimTarget>(bp: &BlitterParams, zoom: ZoomLevel, target: A) {
            // Make the current colour a bit more black, so it looks like this image is transparent.
            for row in Rows::<false>::new(bp, zoom) {
                let mut anim = target.at_row(&row);
                let Row { mut src, mut dst, width, .. } = row;
                for _ in 0..width / 2 {
                    let colours = load_pair(src);
                    let src_abcd = load_uint64(colours);
                    store_screen_pair(dst, darken_two_pixels(src_abcd, load_screen_pair(dst)));
                    if A::PRESENT {
                        if (colours >> 24) as u8 != 0 {
                            anim.set(0);
                        }
                        if (colours >> 56) as u8 != 0 {
                            anim.advance(1).set(0);
                        }
                    }
                    anim = anim.advance(2);
                    src = src.wrapping_add(2);
                    dst = dst.wrapping_add(2);
                }

                if width & 1 != 0 {
                    let colour = load(src);
                    // SAFETY: The contract of `blitter`.
                    unsafe {
                        *dst = to_colour(darken_two_pixels(from_colour(colour), from_colour(*dst)));
                    }
                    if colour.a != 0 {
                        anim.set(0);
                    }
                }
            }
        }

        /// One pixel of `BlitterMode::ColourRemap`.
        $(#[$feature])*
        #[inline]
        #[expect(unsafe_code, reason = "draws on the screen")]
        fn remap_pixel<A: AnimTarget>(
            (src, src_mv, dst): (*const Colour, *const MapValue, *mut Colour),
            anim: A,
            palette: PaletteColours,
            remap: impl Fn(u8) -> u8,
        ) {
            let colour = load(src);
            let a = colour.a;
            // Blending leaves the screen as it is.
            if a == 0 {
                return;
            }
            let MapValue { m, v } = MapValue::load(src_mv);
            // In case the m-channel is zero, do not remap this pixel in any way.
            let colour = if m == 0 {
                anim.set(0);
                colour
            } else {
                let r = remap(m);
                let stays = A::ANIMATED && a == 255;
                anim.set(if stays { MapValue { m: r, v }.value() } else { 0 });
                if r == 0 {
                    return;
                }
                adjust_brightness_sse(palette.lookup(r), v)
            };
            if a == 255 {
                // SAFETY: The contract of `blitter`.
                unsafe { *dst = colour };
            } else {
                blend_pixel(Colour { a, ..colour }, dst);
            }
        }

        /// `AlphaBlendTwoPixels` of one pixel with the screen.
        $(#[$feature])*
        #[inline]
        #[expect(unsafe_code, reason = "draws on the screen")]
        fn blend_pixel(colour: Colour, dst: *mut Colour) {
            // SAFETY: The contract of `blitter`.
            unsafe {
                *dst = to_colour(alpha_blend_two_pixels(from_colour(colour), from_colour(*dst)));
            }
        }
    };
}
use draw_functions;

/// `Draw` in the modes that use no SSE instructions: `TransparentRemap`, `CrashRemap` and
/// `BlackRemap`.
#[expect(unsafe_code, reason = "draws on the screen")]
fn draw_plain<A: AnimTarget>(
    bp: &BlitterParams,
    mode: BlitterMode,
    zoom: ZoomLevel,
    palette: PaletteColours,
    target: A,
) {
    let remap = remap_of(bp);
    match mode {
        // Apply custom transparency remap.
        BlitterMode::TransparentRemap => for_each_drawn(bp, zoom, target, |_, _, dst, anim| {
            // SAFETY: The contract of `blitter`.
            let current = unsafe { *dst };
            let nearest = get_nearest_colour_index(current.r, current.g, current.b);
            // SAFETY: As above.
            unsafe { *dst = palette.lookup(remap(nearest)) };
            anim.set(0);
        }),
        BlitterMode::CrashRemap => for_each_drawn(bp, zoom, target, |src, mapping, dst, anim| {
            // SAFETY: The contract of `blitter`.
            let current = unsafe { *dst };
            let colour = if mapping.m == 0 {
                anim.set(0);
                compose_colour(make_dark(src), src.a, current)
            } else {
                // The animation buffer keeps its value.
                let r = remap(mapping.m);
                if r == 0 {
                    return;
                }
                let colour = adjust_brightness(palette.lookup(r), mapping.v);
                compose_colour_no_check(colour, src.a, current)
            };
            // SAFETY: As above.
            unsafe { *dst = colour };
        }),
        _ => for_each_drawn(bp, zoom, target, |_, _, dst, anim| {
            // SAFETY: The contract of `blitter`.
            unsafe { *dst = Colour::new(0, 0, 0, 0xFF) };
            anim.set(0);
        }),
    }
}

/// Call `draw` for each pixel of the sprite that is not transparent, with its colour, its map
/// value and its places on the screen and in the animation buffer. A transparent pixel has the
/// map value 0, so no mode does anything for it.
#[inline]
fn for_each_drawn<A: AnimTarget>(
    bp: &BlitterParams,
    zoom: ZoomLevel,
    target: A,
    draw: impl Fn(Colour, MapValue, *mut Colour, A),
) {
    for row in Rows::<false>::new(bp, zoom) {
        let mut anim = target.at_row(&row);
        let Row {
            mut src,
            mut src_mv,
            mut dst,
            width,
            ..
        } = row;
        for _ in 0..width {
            let colour = load(src);
            if colour.a != 0 {
                draw(colour, MapValue::load(src_mv), dst, anim);
            }
            anim = anim.advance(1);
            src = src.wrapping_add(1);
            src_mv = src_mv.wrapping_add(1);
            dst = dst.wrapping_add(1);
        }
    }
}
