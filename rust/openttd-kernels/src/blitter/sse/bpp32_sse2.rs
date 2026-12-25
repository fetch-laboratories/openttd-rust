/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The SSE2 32 bpp blitter (`blitter/32bpp_sse2.cpp`), and the form of a sprite that it shares with
//! the SSSE3 and SSE4 ones.
//!
//! A zoom level is its rows of colours, then the map values of all its pixels. A row of colours
//! starts with two `uint32_t`: the number of transparent pixels from the left and from the right.

use super::super::bpp32_base::{Blitter32bppBase, PaletteColours, Sprites32bpp};
use super::super::common::encoded_zoom_levels;
use super::super::{BlitterMode, BlitterParams};
use super::arch::{
    __m128i, _mm_and_si128, _mm_andnot_si128, _mm_packus_epi16, _mm_set1_epi16,
    _mm_shufflehi_epi16, _mm_shufflelo_epi16,
};
use super::{
    AnimTarget, MARGIN_REMAP_THRESHOLD, META_LENGTH, NoAnim, Pair, Row, Rows,
    adjust_brightness_sse, alpha_and_mask, animated_colour, blend, darken, draw_functions,
    draw_plain, expand, from_colour, increment_alpha, load, load_pair, load_screen_pair,
    load_uint64, margin_normal_threshold, remap_of, store_screen_pair, to_colour,
    transparent_nom_base,
};
use crate::gfx_type::{Colour, PALETTE_ANIM_START, SpriteType};
use crate::palette_func::{DEFAULT_BRIGHTNESS, get_colour_brightness};
use crate::raw_field::read_field;
use crate::spritecache_type::Sprite;
use crate::spriteloader::{self, SpriteAllocator, SpriteCollMap, SpriteCollection};
use crate::zoom_type::ZoomLevel;

/// `Blitter_32bppSSE2`: the SSE2 32 bpp blitter (without palette animation).
pub(in super::super) static BLITTER: Blitter32bppBase<Sse2> = Blitter32bppBase(Sse2);

/// The sprites of [`BLITTER`].
pub(in super::super) struct Sse2;

/// `MapValue`: the remap channel of a pixel and its brightness.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct MapValue {
    pub(super) m: u8,
    pub(super) v: u8,
}

impl MapValue {
    /// The map value at `src_mv`.
    #[expect(unsafe_code, reason = "reads the encoded sprite")]
    #[inline]
    pub(super) fn load(src_mv: *const Self) -> Self {
        // SAFETY: The contract of `blitter`.
        unsafe { *src_mv }
    }

    /// The two map values at `src_mv`, the first in the low half.
    #[expect(unsafe_code, reason = "reads the encoded sprite")]
    #[inline]
    pub(super) fn load_pair(src_mv: *const Self) -> u32 {
        // SAFETY: The contract of `blitter`.
        unsafe { src_mv.cast::<u32>().read_unaligned() }
    }

    /// `*(const uint16_t *)` of the map value, the form of an animation buffer.
    #[inline]
    pub(super) const fn value(self) -> u16 {
        u16::from_le_bytes([self.m, self.v])
    }
}

/// `SpriteFlag`: helper for using specialised functions designed to prevent whenever it's possible
/// things like:
///  - IO (reading video buffer),
///  - calculations (alpha blending),
///  - heavy branching (remap lookups and animation buffer handling).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct SpriteFlag(u8);
impl SpriteFlag {
    /// The sprite has at least 1 translucent pixel.
    pub(super) const Translucent: Self = Self(0);
    /// The sprite has no remappable colour pixel.
    pub(super) const NoRemap: Self = Self(1);
    /// The sprite has no palette animated pixel.
    pub(super) const NoAnim: Self = Self(2);
}

/// `SpriteFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct SpriteFlags(u8);
openttd_core::impl_enum_bitset!(SpriteFlags, SpriteFlag, u8; test, set);

/// `SpriteInfo`: where a zoom level is in the data.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct SpriteInfo {
    /// The offset to the sprite data.
    pub(super) sprite_offset: u32,
    /// The offset to the map value data.
    pub(super) mv_offset: u32,
    /// The size of a single line (pitch).
    pub(super) sprite_line_size: u16,
    /// The width of the sprite.
    pub(super) sprite_width: u16,
}

/// `SpriteData`: data stored about a (single) sprite. The data of all zoomlevels follows it.
#[repr(C)]
#[derive(Default)]
pub(super) struct SpriteData {
    pub(super) flags: SpriteFlags,
    /// The original leaves these bytes undefined.
    padding: [u8; 3],
    pub(super) infos: SpriteCollMap<SpriteInfo>,
}

/// The flags of the sprite that is drawn.
#[expect(unsafe_code, reason = "reads the encoded sprite")]
pub(super) fn sprite_flags(bp: &BlitterParams) -> SpriteFlags {
    read_field!(bp.sprite.cast::<SpriteData>(), flags)
}

/// `Blitter_32bppSSE_Base::Encode`.
#[target_feature(enable = "sse2")]
#[expect(unsafe_code, reason = "stores the sprite in the allocator's memory")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's `uint16_t` size of a line"
)]
fn encode(
    sprite_type: SpriteType,
    sprite: &SpriteCollection,
    allocator: &mut SpriteAllocator,
) -> *mut Sprite {
    let (zoom_min, zoom_max) = encoded_zoom_levels(sprite_type);
    let zoom_levels = || ZoomLevel::range_inclusive(zoom_min, zoom_max);

    // Calculate sizes and allocate.
    let mut sd = SpriteData::default();
    let mut all_sprites_size = 0u32;
    for z in zoom_levels() {
        let src_sprite = &sprite[z];
        let (width, height) = (u32::from(src_sprite.width), u32::from(src_sprite.height));
        let line_size = size_of::<Colour>() * (width as usize + META_LENGTH);
        let info = &mut sd.infos[z];
        info.sprite_width = src_sprite.width;
        info.sprite_offset = all_sprites_size;
        info.sprite_line_size = line_size as u16;

        let rgba_size = u32::from(info.sprite_line_size).wrapping_mul(height);
        info.mv_offset = all_sprites_size.wrapping_add(rgba_size);

        let mv_size = (size_of::<MapValue>() as u32)
            .wrapping_mul(width)
            .wrapping_mul(height);
        all_sprites_size = info.mv_offset.wrapping_add(mv_size);
    }

    let data_size = size_of::<SpriteData>() + all_sprites_size as usize;
    let dst_sprite = allocator.allocate_sprite(sprite.root(), data_size);
    let dst_sd = Sprite::data(dst_sprite);
    let data = dst_sd.wrapping_add(size_of::<SpriteData>());

    // Copy colours and determine flags.
    let mut seen = Seen::default();
    let palette = PaletteColours::current();
    for z in zoom_levels() {
        let src_sprite = &sprite[z];
        let info = sd.infos[z];
        let mut dst_rgba_line = data.wrapping_add(info.sprite_offset as usize);
        let mut dst_mv = data.wrapping_add(info.mv_offset as usize);
        let width = usize::from(src_sprite.width);
        let pixels = src_sprite.pixels();
        for y in 0..usize::from(src_sprite.height) {
            let row = &pixels[y * width..][..width];
            // Count the number of transparent pixels from the left, and from the right.
            let transparent = |pixel: &&spriteloader::CommonPixel| pixel.a == 0;
            let left = row.iter().take_while(transparent).count();
            let right = row.iter().rev().take_while(transparent).count();
            let dst_rgba = dst_rgba_line.wrapping_add(META_LENGTH * size_of::<Colour>());
            // SAFETY: The contract of `spriteloader`: the memory has room for the sizes above.
            unsafe {
                dst_rgba_line
                    .cast::<[u32; META_LENGTH]>()
                    .write_unaligned([left as u32, right as u32]);
                // A transparent pixel is stored as 0. Most are at the two ends of a row.
                dst_rgba.write_bytes(0, width * size_of::<Colour>());
                dst_mv.write_bytes(0, width * size_of::<MapValue>());
            }

            // An empty row has all of its pixels at both ends.
            let visible = row.get(left..width.saturating_sub(right)).unwrap_or(&[]);
            let mut dst_rgba = dst_rgba.wrapping_add(left * size_of::<Colour>());
            let mut dst_visible_mv = dst_mv.wrapping_add(left * size_of::<MapValue>());
            for src in visible {
                if src.a != 0 {
                    let (colour, mapping) = seen.encode_pixel(*src, palette);
                    // SAFETY: As above.
                    unsafe {
                        dst_rgba.cast::<Colour>().write_unaligned(colour);
                        dst_visible_mv.cast::<MapValue>().write(mapping);
                    }
                }
                dst_rgba = dst_rgba.wrapping_add(size_of::<Colour>());
                dst_visible_mv = dst_visible_mv.wrapping_add(size_of::<MapValue>());
            }
            dst_mv = dst_mv.wrapping_add(width * size_of::<MapValue>());
            dst_rgba_line = dst_rgba_line.wrapping_add(info.sprite_line_size.into());
        }
    }

    // Store sprite flags.
    sd.flags = seen.flags();
    // SAFETY: As above; the flags and the offsets come first.
    unsafe {
        let sd = (&raw const sd).cast::<u8>();
        std::ptr::copy_nonoverlapping(sd, dst_sd, size_of::<SpriteData>());
    }

    dst_sprite
}

/// The kinds of pixels that the encoder has seen in a sprite.
#[derive(Default)]
struct Seen {
    remap: bool,
    anim: bool,
    translucency: bool,
}

impl Seen {
    /// The stored colour and map value of a pixel that is not transparent.
    #[target_feature(enable = "sse2")]
    #[inline]
    fn encode_pixel(
        &mut self,
        src: spriteloader::CommonPixel,
        palette: PaletteColours,
    ) -> (Colour, MapValue) {
        if src.a != 255 {
            self.translucency = true;
        }
        let mut colour = Colour::new(src.r, src.g, src.b, src.a);
        let mut v = DEFAULT_BRIGHTNESS;
        if src.m != 0 {
            // Do some accounting for flags.
            self.remap = true;
            if src.m >= PALETTE_ANIM_START {
                self.anim = true;
            }

            // Get brightest value (or default brightness if it's a black pixel).
            v = get_colour_brightness(colour);

            // Pre-convert the mapping channel to a RGB value.
            let mapped = palette.lookup(src.m);
            colour = Colour {
                a: src.a,
                ..adjust_brightness_sse(mapped, v)
            };
        }
        (colour, MapValue { m: src.m, v })
    }

    /// The flags of the sprite.
    fn flags(&self) -> SpriteFlags {
        [
            (self.translucency, SpriteFlag::Translucent),
            (!self.remap, SpriteFlag::NoRemap),
            (!self.anim, SpriteFlag::NoAnim),
        ]
        .into_iter()
        .filter(|(is_set, _)| *is_set)
        .fold(SpriteFlags::default(), |flags, (_, flag)| flags.set(flag))
    }
}

/// `DistributeAlpha`: the alpha of each pixel in its colour channels. The alpha channel itself
/// gets the pixel's blue, without the bits of `mask`.
#[target_feature(enable = "sse2")]
#[inline]
fn distribute_alpha(from: __m128i, mask: __m128i) -> __m128i {
    let alpha_ab = _mm_shufflelo_epi16::<0x3F>(from); // PSHUFLW, put alpha1 in front of each rgb1
    let alpha_ab = _mm_shufflehi_epi16::<0x3F>(alpha_ab); // PSHUFHW, put alpha2 in front of each rgb2
    _mm_andnot_si128(mask, alpha_ab) // PANDN, set alpha fields to 0
}

/// `AlphaBlendTwoPixels`.
#[target_feature(enable = "sse2")]
#[inline]
fn alpha_blend_two_pixels(src: __m128i, dst: __m128i) -> __m128i {
    let (src_ab, dst_ab) = (expand(src), expand(dst));
    let (alpha_mask_ab, alpha_ab) = increment_alpha(src_ab);
    let alpha_ab = distribute_alpha(alpha_ab, alpha_and_mask());
    let from = blend(src_ab, dst_ab, alpha_ab, alpha_mask_ab);
    // `PackUnsaturated`
    let from = _mm_and_si128(from, _mm_set1_epi16(0xFF)); // PAND, wipe high bytes to keep low bytes when packing
    _mm_packus_epi16(from, from) // PACKUSWB, pack 2 colours (with saturation)
}

/// `DarkenTwoPixels`. The original gives `DistributeAlpha` a mask that clears nothing, so the
/// blue of the sprite scales the alpha channel of the screen.
#[target_feature(enable = "sse2")]
#[inline]
fn darken_two_pixels(src: __m128i, dst: __m128i) -> __m128i {
    darken(
        expand(dst),
        distribute_alpha(expand(src), transparent_nom_base()),
    )
}

draw_functions! {
    #[target_feature(enable = "sse2")]
}

/// `Draw<BlitterMode::ColourRemap>`.
#[target_feature(enable = "sse2")]
fn draw_colour_remap<const MARGIN: bool>(bp: &BlitterParams, zoom: ZoomLevel) {
    let palette = PaletteColours::current();
    let remap = remap_of(bp);
    for row in Rows::<MARGIN>::new(bp, zoom) {
        let Row {
            mut src,
            mut src_mv,
            mut dst,
            width,
            ..
        } = row;
        for _ in 0..width {
            remap_pixel((src, src_mv, dst), NoAnim, palette, remap);
            src_mv = src_mv.wrapping_add(1);
            dst = dst.wrapping_add(1);
            src = src.wrapping_add(1);
        }
    }
}

/// `Draw`: calls the function for the mode and the sprite.
#[target_feature(enable = "sse2")]
fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
    let palette = PaletteColours::current();
    let flags = sprite_flags(bp);
    match mode {
        BlitterMode::ColourRemap if !flags.test(SpriteFlag::NoRemap) => {
            if bp.skip_left != 0 || bp.width <= MARGIN_REMAP_THRESHOLD {
                draw_colour_remap::<false>(bp, zoom);
            } else {
                draw_colour_remap::<true>(bp, zoom);
            }
        }
        BlitterMode::Transparent => draw_transparent(bp, zoom, NoAnim),
        BlitterMode::TransparentRemap | BlitterMode::CrashRemap | BlitterMode::BlackRemap => {
            draw_plain(bp, mode, zoom, palette, NoAnim);
        }
        _ => {
            if mode == BlitterMode::ColourRemap
                || bp.skip_left != 0
                || bp.width <= margin_normal_threshold(zoom)
            {
                draw_normal::<_, false, true>(bp, zoom, palette, NoAnim);
            } else if flags.test(SpriteFlag::Translucent) {
                draw_normal::<_, true, true>(bp, zoom, palette, NoAnim);
            } else {
                draw_normal::<_, true, false>(bp, zoom, palette, NoAnim);
            }
        }
    }
}

impl Sprites32bpp for Sse2 {
    #[expect(unsafe_code, reason = "calls a function with SSE2 instructions")]
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        // SAFETY: The contract of `sse`: the processor has the instructions.
        unsafe { draw(bp, mode, zoom) };
    }

    #[expect(unsafe_code, reason = "calls a function with SSE2 instructions")]
    fn encode(
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        // SAFETY: The contract of `sse`: the processor has the instructions.
        unsafe { encode(sprite_type, sprite, allocator) }
    }
}
