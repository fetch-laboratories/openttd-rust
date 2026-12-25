/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The optimized 32 bpp blitter (`blitter/32bpp_optimized.cpp`), whose sprites are compressed
//! for each zoom level. `40bpp-anim` draws and encodes the same form of a sprite.
//!
//! A zoom level is two streams. Each row of either begins with a `uint32_t`, the number of bytes
//! of the row. A row is a sequence of runs of pixels with the same alpha channel class, of which
//! there are three: 0, 255 and the others.
//!
//! - The pixel stream has a colour for each pixel of a run, and one for all of a transparent run.
//! - The other stream has the number of pixels of a run, then a `uint16_t` for each colour: the
//!   remap channel `m` in the low byte and, if that is not 0, the brightness in the high byte.

use super::bpp32_base::{
    Blitter32bppBase, PaletteColours, Sprites32bpp, compose_colour, compose_colour_no_check,
    make_dark, make_transparent,
};
use super::common::encoded_zoom_levels;
use super::{BlitterMode, BlitterParams};
use crate::gfx_type::{Colour, SpriteType};
use crate::palette::get_nearest_colour_index;
use crate::palette_func::{adjust_brightness, get_colour_brightness};
use crate::raw_field::read_field;
use crate::services_assert::not_reached;
use crate::spritecache_type::Sprite;
use crate::spriteloader::{self, SpriteAllocator, SpriteCollMap, SpriteCollection};
use crate::zoom_type::ZoomLevel;

/// `Blitter_32bppOptimized`: the optimised 32 bpp blitter (without palette animation).
pub(super) static BLITTER: Blitter32bppBase<Optimized> = Blitter32bppBase(Optimized);

/// The sprites of [`BLITTER`].
pub(super) struct Optimized;

/// `SpriteData`: data stored about a (single) sprite. The data of all zoomlevels follows it.
#[repr(C)]
#[derive(Default)]
struct SpriteData {
    /// Offsets (from .data) to streams for different zoom levels, and the normal and remap image
    /// information. Those of a zoom level that was not encoded are 0.
    offset: [SpriteCollMap<u32>; 2],
}

/// The visible pixels of one run of a sprite that is not transparent.
pub(super) struct Run {
    /// Where the first one goes, in pixels from [`BlitterParams::dst`].
    pub(super) at: isize,
    /// The row and the pixel of the drawn rectangle that the first one is.
    pub(super) place: (i32, i32),
    /// Their colours.
    src_px: *const Colour,
    /// Their remap and brightness channels.
    src_n: *const u16,
    /// How many there are.
    n: usize,
    /// Whether they are opaque: whether their alpha is 255.
    pub(super) solid: bool,
}

impl Run {
    /// Each pixel: where it goes, its colour, its remap channel and its brightness.
    #[expect(unsafe_code, reason = "reads the encoded sprite")]
    #[inline]
    pub(super) fn pixels(&self) -> impl Iterator<Item = (isize, Colour, u8, u8)> {
        let Self {
            at,
            src_px,
            src_n,
            n,
            ..
        } = *self;
        (0..n).map(move |i| {
            // SAFETY: The contract of `blitter`: the encoder stored `n` pixels in both streams.
            let (colour, mapping) = unsafe { (*src_px.add(i), *src_n.add(i)) };
            let [m, v] = mapping.to_le_bytes();
            (at.wrapping_add_unsigned(i), colour, m, v)
        })
    }

    /// Replace the colour at each pixel of `dst` by what `recolour` makes of the sprite's colour,
    /// its remap channel, its brightness and the colour on the screen, if anything.
    #[expect(unsafe_code, reason = "writes the screen")]
    #[inline]
    fn draw(&self, dst: *mut Colour, recolour: impl Fn(Colour, u8, u8, Colour) -> Option<Colour>) {
        for (at, src, m, v) in self.pixels() {
            let dst = dst.wrapping_offset(at);
            // SAFETY: The contract of `blitter`: a run is cut to the rectangle that is drawn.
            unsafe {
                if let Some(colour) = recolour(src, m, v, *dst) {
                    *dst = colour;
                }
            }
        }
    }
}

/// What to store for a pixel in the video buffer and in the animation buffer, if anything.
pub(super) type Change<I> = (Option<Colour>, Option<I>);

/// A place in the video buffer, and in an animation buffer whose items are `I`.
#[derive(Clone, Copy)]
pub(super) struct Target<I> {
    pub(super) dst: *mut Colour,
    pub(super) anim: *mut I,
}

impl<I: Copy> Target<I> {
    /// Replace the pixel at `at` by what `change` makes of it.
    #[expect(unsafe_code, reason = "writes the screen and the animation buffer")]
    #[inline]
    pub(super) fn change(self, at: isize, change: impl FnOnce(Colour, I) -> Change<I>) {
        let (dst, anim) = (self.dst.wrapping_offset(at), self.anim.wrapping_offset(at));
        // SAFETY: The contract of `blitter`, and of the blitter whose animation buffer it is: the
        // pixel is in both buffers.
        unsafe {
            let (colour, index) = change(*dst, *anim);
            if let Some(colour) = colour {
                *dst = colour;
            }
            if let Some(index) = index {
                *anim = index;
            }
        }
    }

    /// Replace each pixel of `run` by what `change` makes of the sprite's colour, its remap
    /// channel and its brightness, and of the pixel's present colour and animation index.
    #[inline]
    pub(super) fn draw(self, run: &Run, change: impl Fn(Colour, u8, u8, Colour, I) -> Change<I>) {
        for (at, src, m, v) in run.pixels() {
            self.change(at, |current, anim| change(src, m, v, current, anim));
        }
    }
}

/// The remap of `bp`, for the modes that have one.
#[expect(unsafe_code, reason = "reads the remap")]
pub(super) fn remap_of(bp: &BlitterParams) -> impl Fn(u8) -> u8 + Copy + use<> {
    // store so we don't have to access it via bp every time (compiler assumes pointer aliasing)
    let remap = bp.remap;
    // SAFETY: The contract of `blitter`: the modes that call this have a remap of 256 bytes.
    move |index| unsafe { *remap.add(usize::from(index)) }
}

/// Call `draw` for the visible part of each run of the sprite that is not transparent.
#[expect(unsafe_code, reason = "reads the encoded sprite")]
#[inline]
pub(super) fn for_each_run(bp: &BlitterParams, zoom: ZoomLevel, mut draw: impl FnMut(&Run)) {
    let src = bp.sprite.cast::<SpriteData>();
    let offset = read_field!(src, offset);
    // The rows of a stream, which start at a multiple of 4 bytes.
    let stream = |i: usize| {
        let data = src.wrapping_add(1).cast::<u32>();
        data.wrapping_byte_add(offset[i][zoom] as usize)
    };
    let (mut px_line, mut n_line) = (stream(0), stream(1));
    let next = |line: *const u32| {
        // SAFETY: The contract of `blitter`: each row begins with its size.
        line.wrapping_byte_add(unsafe { *line } as usize)
    };

    // skip upper lines in src_px and src_n
    for _ in 0..bp.skip_top {
        (px_line, n_line) = (next(px_line), next(n_line));
    }

    let mut line = (bp.top.wrapping_mul(bp.pitch) as isize).wrapping_add(bp.left as isize);
    let width = bp.width;
    for y in 0..bp.height {
        let mut src_px = px_line.wrapping_add(1).cast::<Colour>();
        let mut src_n = n_line.wrapping_add(1).cast::<u16>();

        // The first pixel of the run, from the left of the rectangle.
        let mut x = bp.skip_left.wrapping_neg();
        while x < width {
            // SAFETY: The contract of `blitter`: the runs of a row are as long as the sprite is
            // wide, so another one follows.
            let (n, alpha) = unsafe { (i32::from(*src_n), (*src_px).a) };
            src_n = src_n.wrapping_add(1);
            let end = x.wrapping_add(n);

            if alpha == 0 {
                src_px = src_px.wrapping_add(1);
                src_n = src_n.wrapping_add(1);
                x = end;
                continue;
            }

            if end > 0 {
                let (first, last) = (x.max(0), end.min(width));
                let skipped = first.wrapping_sub(x) as isize;
                draw(&Run {
                    at: line.wrapping_add(first as isize),
                    place: (y, first),
                    src_px: src_px.wrapping_offset(skipped),
                    src_n: src_n.wrapping_offset(skipped),
                    n: last.wrapping_sub(first).unsigned_abs() as usize,
                    solid: alpha == 255,
                });
            }
            src_px = src_px.wrapping_offset(n as isize);
            src_n = src_n.wrapping_offset(n as isize);
            x = end;
        }

        line = line.wrapping_add(bp.pitch as isize);
        (px_line, n_line) = (next(px_line), next(n_line));
    }
}

/// `Blitter_32bppOptimized::Draw`: draws a sprite to a (screen) buffer.
///
/// `PAL_TO_RGB` is the original's `Tpal_to_rgb`: whether `Normal` looks up the colour of a pixel
/// with a remap channel, which [`encode`] did not do for the sprite.
pub(super) fn draw<const PAL_TO_RGB: bool>(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
    let dst = bp.dst.cast::<Colour>();
    let palette = PaletteColours::current();
    let remap = remap_of(bp);
    let remapped = |m: u8, v: u8| {
        let r = remap(m);
        (r != 0).then(|| adjust_brightness(palette.lookup(r), v))
    };

    match mode {
        BlitterMode::Normal => for_each_run(bp, zoom, |run| {
            // Convert the mapping channel to a RGB value
            let colour = |src: Colour, m: u8, v: u8| {
                if PAL_TO_RGB && m != 0 {
                    adjust_brightness(palette.lookup(m), v)
                } else {
                    src
                }
            };
            if run.solid {
                run.draw(dst, |src, m, v, _| Some(colour(src, m, v)));
            } else {
                run.draw(dst, |src, m, v, current| {
                    Some(compose_colour_no_check(colour(src, m, v), src.a, current))
                });
            }
        }),
        BlitterMode::ColourRemap => for_each_run(bp, zoom, |run| {
            // In case the m-channel is zero, do not remap this pixel in any way
            if run.solid {
                run.draw(dst, |src, m, v, _| match m {
                    0 => Some(src),
                    _ => remapped(m, v),
                });
            } else {
                run.draw(dst, |src, m, v, current| {
                    let colour = if m == 0 { Some(src) } else { remapped(m, v) };
                    colour.map(|colour| compose_colour_no_check(colour, src.a, current))
                });
            }
        }),
        BlitterMode::CrashRemap => for_each_run(bp, zoom, |run| {
            if run.solid {
                run.draw(dst, |src, m, v, _| match m {
                    0 => Some(make_dark(src)),
                    _ => remapped(m, v),
                });
            } else {
                run.draw(dst, |src, m, v, current| match m {
                    0 => Some(compose_colour(make_dark(src), src.a, current)),
                    _ => {
                        remapped(m, v).map(|colour| compose_colour_no_check(colour, src.a, current))
                    }
                });
            }
        }),
        BlitterMode::BlackRemap => for_each_run(bp, zoom, |run| {
            run.draw(dst, |_, _, _, _| Some(Colour::new(0, 0, 0, 0xFF)));
        }),
        // Make the current colour a bit more black, so it looks like this image is transparent
        BlitterMode::Transparent => for_each_run(bp, zoom, |run| {
            if run.solid {
                run.draw(dst, |_, _, _, current| {
                    Some(make_transparent(current, 3, 4))
                });
            } else {
                run.draw(dst, |src, _, _, current| {
                    let nom = 256 * 4 - u32::from(src.a);
                    Some(make_transparent(current, nom, 256 * 4))
                });
            }
        }),
        // Apply custom transparency remap.
        BlitterMode::TransparentRemap => for_each_run(bp, zoom, |run| {
            run.draw(dst, |_, _, _, current| {
                let nearest = get_nearest_colour_index(current.r, current.g, current.b);
                Some(palette.lookup(remap(nearest)))
            });
        }),
        _ => not_reached(),
    }
}

/// The two streams of one zoom level. The original allocates both for each level it encodes, too.
struct Streams {
    /// streams of pixels (a, r, g, b channels), and the sizes of the rows
    px: Vec<u32>,
    /// interleaved stream of 'm' channel and 'n' channel: 'n' is number of following pixels with
    /// the same alpha channel class
    n: Vec<u16>,
}

impl Streams {
    /// The streams of `sprite`. With a `palette`, a pixel with a remap channel gets the colour
    /// that has there; without one it keeps the loaded colour.
    fn new(sprite: &spriteloader::Sprite, palette: Option<PaletteColours>) -> Self {
        let (width, height) = (usize::from(sprite.width), usize::from(sprite.height));
        let size = height * width;
        let mut streams = Self {
            px: Vec::with_capacity(size + height * 2),
            n: Vec::with_capacity(size * 2 + height * 4 * 2),
        };
        let pixels = sprite.pixels();
        for y in 0..height {
            streams.push_row(&pixels[y * width..][..width], palette);
        }
        streams
    }

    /// Append one row.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`*dst_px_ln` and `*dst_n_ln` are the `uint32_t` sizes of a row"
    )]
    fn push_row(&mut self, row: &[spriteloader::CommonPixel], palette: Option<PaletteColours>) {
        // Leave space to save the length of the row to be filled later.
        let px_line = self.px.len();
        self.px.push(0);
        let n_line = self.n.len();
        self.n.extend([0, 0]);

        // Where the number of pixels of the open run goes.
        let mut dst_len = self.n.len();
        self.n.push(0);

        // The alpha channel class of the open run.
        let mut last = None;
        let mut len = 0u16;

        for src in row {
            let t = if src.a > 0 && src.a < 255 { 1 } else { src.a };

            if last != Some(t) || len == 65535 {
                if last.is_some() {
                    self.n[dst_len] = len;
                    dst_len = self.n.len();
                    self.n.push(0);
                }
                len = 0;
            }

            last = Some(t);
            len += 1;

            if src.a != 0 {
                let mut colour = Colour::new(src.r, src.g, src.b, src.a);
                let mut v = 0;
                if src.m != 0 {
                    // Get brightest value
                    v = get_colour_brightness(colour);

                    if let Some(palette) = palette {
                        // Pre-convert the mapping channel to a RGB value
                        colour = Colour {
                            a: src.a,
                            ..adjust_brightness(palette.lookup(src.m), v)
                        };
                    }
                }
                self.px.push(colour.data());
                self.n.push(u16::from_le_bytes([src.m, v]));
            } else if len == 1 {
                self.px.push(0);
                self.n.push(src.m.into());
            }
        }

        if last.is_some() {
            self.n[dst_len] = len;
        }

        // The next row starts at a multiple of 4 bytes.
        if !self.n.len().is_multiple_of(2) {
            self.n.push(0);
        }

        let size = |items: usize, item: usize| (items * item) as u32;
        self.px[px_line] = size(self.px.len() - px_line, size_of::<u32>());
        let n_size = size(self.n.len() - n_line, size_of::<u16>()).to_ne_bytes();
        self.n[n_line] = u16::from_ne_bytes([n_size[0], n_size[1]]);
        self.n[n_line + 1] = u16::from_ne_bytes([n_size[2], n_size[3]]);
    }
}

/// `Blitter_32bppOptimized::EncodeInternal`, whose `Tpal_to_rgb` is that there is a `palette`: see
/// [`Streams::new`].
#[expect(unsafe_code, reason = "stores the sprite in the allocator's memory")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's `uint32_t` offsets and lengths"
)]
pub(super) fn encode(
    sprite_type: SpriteType,
    sprite: &SpriteCollection,
    allocator: &mut SpriteAllocator,
    palette: Option<PaletteColours>,
) -> *mut Sprite {
    let (zoom_min, zoom_max) = encoded_zoom_levels(sprite_type);
    let zoom_levels = || ZoomLevel::range_inclusive(zoom_min, zoom_max);

    let mut streams = SpriteCollMap::<Option<Streams>>::default();
    // total length of data
    let mut len = 0;
    for z in zoom_levels() {
        let level = Streams::new(&sprite[z], palette);
        len += size_of_val(&*level.px) + size_of_val(&*level.n);
        streams[z] = Some(level);
    }

    let dest_sprite = allocator.allocate_sprite(sprite.root(), size_of::<SpriteData>() + len);

    let mut dst = SpriteData::default();
    let data = Sprite::data(dest_sprite);
    let mut offset = 0;
    for z in zoom_levels() {
        let Some(Streams { px, n }) = &streams[z] else {
            continue;
        };
        let level = [
            (px.as_ptr().cast::<u8>(), size_of_val(&**px)),
            (n.as_ptr().cast::<u8>(), size_of_val(&**n)),
        ];
        for (stream, (bytes, length)) in level.into_iter().enumerate() {
            dst.offset[stream][z] = offset as u32;
            // SAFETY: The contract of `spriteloader`: the memory has room for `len` bytes after
            // the offsets.
            unsafe {
                let dst = data.add(size_of::<SpriteData>() + offset);
                std::ptr::copy_nonoverlapping(bytes, dst, length);
            }
            offset += length;
        }
    }
    // SAFETY: As above; the offsets come first.
    unsafe {
        let dst = (&raw const dst).cast::<u8>();
        std::ptr::copy_nonoverlapping(dst, data, size_of::<SpriteData>());
    }

    dest_sprite
}

impl Sprites32bpp for Optimized {
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        draw::<false>(bp, mode, zoom);
    }

    fn encode(
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        encode(
            sprite_type,
            sprite,
            allocator,
            Some(PaletteColours::current()),
        )
    }
}
