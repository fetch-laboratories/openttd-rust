/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The optimized 40 bpp blitter (`blitter/40bpp_anim.cpp`) for the OpenGL video driver: 32bpp
//! colours on the screen, and for each pixel the palette index in the driver's animation buffer,
//! or 0 for a pixel whose colour is the screen's.
//!
//! Contract: beyond that of `blitter`, while the output is the screen a pointer to draw at lies
//! in it, and the driver's animation buffer has a byte for each of the screen's pixels. The driver
//! maps the buffer anew for each frame, so each call here asks for it and none keeps it.

use super::bpp32_base::{
    CurrentPalette, PIXEL_SIZE, compose_colour_no_check, make_dark, make_grey, make_transparent,
};
use super::bpp32_optimized::{self, BLITTER as PARENT, Run, for_each_run};
use super::common::{copy_rows, count, draw_line_generic, for_each_pixel, pixel, scroll_buffer};
use super::{
    Blitter, BlitterMode, BlitterParams, Line, PaletteAnimation, ScrollArea, screen_pitch, services,
};
use crate::gfx_type::{Colour, Palette, PaletteID, PixelColour, SpriteType};
use crate::palette::get_nearest_colour_index;
use crate::palette_func::{adjust_brightness, get_colour_brightness};
use crate::raw_field::read_field;
use crate::services_assert::{native_assert, not_reached};
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection, SpriteEncoder};
use crate::sprites::{PALETTE_NEWSPAPER, PALETTE_TO_TRANSPARENT};
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

/// `Blitter_40bppAnim`: the optimized 40 bpp blitter (for OpenGL video driver).
pub(super) struct Bpp40Anim;

/// `_black_colour`: cached black value.
const BLACK_COLOUR: Colour = Colour::new(0, 0, 0, 0xFF);

/// `_screen_disable_anim`: whether the output is not to the screen, so that there can't be any
/// animation stuff and the parent class draws.
#[expect(unsafe_code, reason = "loads a native flag")]
fn screen_disable_anim() -> bool {
    // SAFETY: The contract of `blitter`: the flag lives for the process.
    unsafe { services().screen_disable_anim.read() }
}

/// `_screen.dst_ptr`.
#[expect(unsafe_code, reason = "a field-sized load of the native screen")]
fn screen_dst_ptr() -> *mut c_void {
    read_field!(services().screen, dst_ptr)
}

/// `VideoDriver::GetInstance()->GetAnimBuffer()`.
fn anim_buffer() -> *mut u8 {
    (services().get_anim_buffer)()
}

/// The place in `anim_buf` of the screen's pixel at `video`.
fn anim_at(anim_buf: *mut u8, video: *const c_void) -> *mut u8 {
    let bytes = video.addr().wrapping_sub(screen_dst_ptr().addr());
    anim_buf.wrapping_offset(bytes.cast_signed() / PIXEL_SIZE)
}

/// Whether `video` lies in the screen, or at its end.
#[expect(unsafe_code, reason = "field-sized loads of the native screen")]
fn is_on_screen(video: *const c_void) -> bool {
    let screen = services().screen;
    let (width, height) = (read_field!(screen, width), read_field!(screen, height));
    let end = pixel::<Colour>(screen_dst_ptr(), width, height, screen_pitch());
    video >= screen_dst_ptr().cast_const() && video <= end.cast_const().cast()
}

/// `RealizeBlendedColour`: the colour that the pixel has on the screen.
#[inline]
fn realize_blended_colour(palette: CurrentPalette, anim: u8, c: Colour) -> Colour {
    if anim == 0 {
        c
    } else {
        adjust_brightness(palette.lookup(anim), get_colour_brightness(c))
    }
}

/// What to darken for a pixel that has `anim` in the animation buffer.
///
/// If the anim buffer contains a colour value, the image composition will only look at the RGB
/// brightness value. As such, we can simply darken the RGB value to darken the anim colour.
#[inline]
fn colour_to_darken(anim: u8, c: Colour) -> Colour {
    if anim == 0 {
        c
    } else {
        Colour::new(get_colour_brightness(c), 0, 0, 0xFF)
    }
}

/// What to store for a pixel in the video buffer and in the animation buffer, if anything.
type Change = (Option<Colour>, Option<u8>);

/// A place in the video buffer and in the animation buffer.
#[derive(Clone, Copy)]
struct Target {
    dst: *mut Colour,
    anim: *mut u8,
}

impl Target {
    /// Replace the pixel at `at` by what `change` makes of it.
    #[expect(unsafe_code, reason = "writes the screen and the animation buffer")]
    #[inline]
    fn change(self, at: isize, change: impl FnOnce(Colour, u8) -> Change) {
        let (dst, anim) = (self.dst.wrapping_offset(at), self.anim.wrapping_offset(at));
        // SAFETY: The module's contract: the pixel is in both buffers.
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
    /// channel, and the pixel's present colour and animation index.
    #[inline]
    fn draw(self, run: &Run, change: impl Fn(Colour, u8, Colour, u8) -> Change) {
        for (at, src, m, _) in run.pixels() {
            self.change(at, |current, anim| change(src, m, current, anim));
        }
    }

    /// `Draw` for `ColourRemap` and, with `CRASH`, for `CrashRemap`.
    fn draw_remapped<const CRASH: bool>(self, bp: &BlitterParams, zoom: ZoomLevel) {
        let palette = CurrentPalette::get();
        let remap = remap_of(bp);
        // In case the m-channel is zero, only apply the crash remap by darkening the RGB colour.
        let unmapped = |src: Colour| if CRASH { make_dark(src) } else { src };
        for_each_run(bp, zoom, |run| {
            if run.solid {
                self.draw(run, |src, m, _, _| {
                    if m == 0 {
                        return (Some(unmapped(src)), Some(0));
                    }
                    match remap(m) {
                        0 => (None, None),
                        r => (Some(src), Some(r)),
                    }
                });
            } else {
                self.draw(run, |src, m, current, anim| {
                    let colour = if m == 0 {
                        unmapped(src)
                    } else {
                        match remap(m) {
                            0 => return (None, None),
                            r => palette.lookup(r),
                        }
                    };
                    let b = realize_blended_colour(palette, anim, current);
                    // Animation colours don't work with alpha-blending.
                    (Some(compose_colour_no_check(colour, src.a, b)), Some(0))
                });
            }
        });
    }
}

/// The remap of `bp`, for the modes that have one.
#[expect(unsafe_code, reason = "reads the remap")]
fn remap_of(bp: &BlitterParams) -> impl Fn(u8) -> u8 + Copy + use<> {
    // store so we don't have to access it via bp every time (compiler assumes pointer aliasing)
    let remap = bp.remap;
    // SAFETY: The contract of `blitter`: the modes that call this have a remap of 256 bytes.
    move |index| unsafe { *remap.add(usize::from(index)) }
}

/// The recolour sprite of `pal`.
#[expect(unsafe_code, reason = "reads a recolour sprite")]
fn recolour_sprite(pal: PaletteID) -> impl Fn(u8) -> u8 {
    let remap = (services().get_non_sprite)(pal, SpriteType::Recolour).wrapping_add(1);
    // SAFETY: The contract of `blitter`: a recolour sprite has 256 colours after its first byte.
    move |index| unsafe { *remap.add(usize::from(index)) }
}

impl SpriteEncoder for Bpp40Anim {
    fn is_32bpp_supported(&self) -> bool {
        PARENT.is_32bpp_supported()
    }
    fn encode(
        &self,
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        bpp32_optimized::encode(sprite_type, sprite, allocator, None)
    }
}

impl Blitter for Bpp40Anim {
    fn screen_depth(&self) -> u8 {
        PARENT.screen_depth()
    }

    fn draw(&self, bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        native_assert!(!screen_dst_ptr().is_null());

        let anim_buf = if screen_disable_anim() {
            std::ptr::null_mut()
        } else {
            anim_buffer()
        };
        if anim_buf.is_null() {
            // This means our output is not to the screen, so we can't be doing any animation
            // stuff, so use our parent Draw()
            bpp32_optimized::draw::<true>(bp, mode, zoom);
            return;
        }

        let target = Target {
            dst: bp.dst.cast(),
            anim: anim_at(anim_buf, bp.dst),
        };
        let palette = CurrentPalette::get();
        match mode {
            BlitterMode::Normal => for_each_run(bp, zoom, |run| {
                if run.solid {
                    target.draw(run, |src, m, _, _| (Some(src), Some(m)));
                } else {
                    target.draw(run, |src, m, current, anim| {
                        let b = realize_blended_colour(palette, anim, current);
                        let colour = if m == 0 { src } else { palette.lookup(m) };
                        (Some(compose_colour_no_check(colour, src.a, b)), Some(m))
                    });
                }
            }),
            BlitterMode::ColourRemap => target.draw_remapped::<false>(bp, zoom),
            BlitterMode::CrashRemap => target.draw_remapped::<true>(bp, zoom),
            BlitterMode::BlackRemap => for_each_run(bp, zoom, |run| {
                target.draw(run, |_, _, _, _| (Some(BLACK_COLOUR), Some(0)));
            }),
            // Make the current colour a bit more black, so it looks like this image is
            // transparent
            BlitterMode::Transparent => for_each_run(bp, zoom, |run| {
                if run.solid {
                    target.draw(run, |_, _, current, anim| {
                        let b = colour_to_darken(anim, current);
                        (Some(make_transparent(b, 3, 4)), None)
                    });
                } else {
                    target.draw(run, |src, _, current, anim| {
                        let b = realize_blended_colour(palette, anim, current);
                        let nom = 256 * 4 - u32::from(src.a);
                        // Animation colours don't work with alpha-blending.
                        (Some(make_transparent(b, nom, 256 * 4)), Some(0))
                    });
                }
            }),
            // Apply custom transparency remap.
            BlitterMode::TransparentRemap => {
                let remap = remap_of(bp);
                for_each_run(bp, zoom, |run| {
                    target.draw(run, |_, _, current, anim| {
                        if anim != 0 {
                            return (None, Some(remap(anim)));
                        }
                        let nearest = get_nearest_colour_index(current.r, current.g, current.b);
                        (Some(palette.lookup(remap(nearest))), Some(0))
                    });
                });
            }
            _ => not_reached(),
        }
    }

    fn draw_colour_mapping_rect(&self, dst: *mut c_void, width: i32, height: i32, pal: PaletteID) {
        if screen_disable_anim() {
            // This means our output is not to the screen, so we can't be doing any animation
            // stuff, so use our parent DrawColourMappingRect()
            PARENT.draw_colour_mapping_rect(dst, width, height, pal);
            return;
        }

        let target = Target {
            dst: dst.cast(),
            anim: anim_at(anim_buffer(), dst),
        };
        let pitch = screen_pitch();
        if pal == PALETTE_TO_TRANSPARENT {
            for_each_pixel(width, height, pitch, |at| {
                target.change(at, |current, anim| {
                    let b = colour_to_darken(anim, current);
                    (Some(make_transparent(b, 154, 256)), None)
                });
            });
        } else if pal == PALETTE_NEWSPAPER {
            let remap = recolour_sprite(pal);
            for_each_pixel(width, height, pitch, |at| {
                target.change(at, |current, anim| match anim {
                    0 => (Some(make_grey(current)), None),
                    _ => (None, Some(remap(anim))),
                });
            });
        } else {
            let remap = recolour_sprite(pal);
            for_each_pixel(width, height, pitch, |at| {
                target.change(at, |_, anim| (None, (anim != 0).then(|| remap(anim))));
            });
        }
    }

    fn move_to(&self, video: *mut c_void, x: i32, y: i32) -> *mut c_void {
        PARENT.move_to(video, x, y)
    }

    #[expect(unsafe_code, reason = "writes the screen and the animation buffer")]
    fn set_pixel(&self, video: *mut c_void, x: i32, y: i32, colour: PixelColour) {
        if screen_disable_anim() {
            PARENT.set_pixel(video, x, y, colour);
            return;
        }
        let dst = pixel::<Colour>(video, x, y, screen_pitch());
        // SAFETY: The module's contract.
        unsafe {
            *dst = BLACK_COLOUR;
            *anim_at(anim_buffer(), dst.cast()) = colour.p;
        }
    }

    fn draw_rect(&self, video: *mut c_void, width: i32, height: i32, colour: PixelColour) {
        if screen_disable_anim() {
            // This means our output is not to the screen, so we can't be doing any animation
            // stuff, so use our parent DrawRect()
            PARENT.draw_rect(video, width, height, colour);
            return;
        }

        let anim_buf = anim_buffer();
        native_assert!(!anim_buf.is_null());
        let target = Target {
            dst: video.cast(),
            anim: anim_at(anim_buf, video),
        };
        for_each_pixel(width, height, screen_pitch(), |at| {
            target.change(at, |_, _| (Some(BLACK_COLOUR), Some(colour.p)));
        });
    }

    fn draw_line(&self, line: &Line) {
        if screen_disable_anim() {
            // This means our output is not to the screen, so we can't be doing any animation
            // stuff, so use our parent DrawLine()
            PARENT.draw_line(line);
            return;
        }

        let anim_buf = anim_buffer();
        native_assert!(!anim_buf.is_null());
        let target = Target {
            dst: line.video.cast(),
            anim: anim_at(anim_buf, line.video),
        };
        let pitch = screen_pitch();
        draw_line_generic(line, |x, y| {
            let at = (x as isize).wrapping_add(y.wrapping_mul(pitch) as isize);
            target.change(at, |_, _| (Some(BLACK_COLOUR), Some(line.colour)));
        });
    }

    /// Each row of the buffer has the colours, then the animation indices.
    fn copy_from_buffer(&self, video: *mut c_void, src: *const c_void, width: i32, height: i32) {
        native_assert!(!screen_disable_anim());
        native_assert!(is_on_screen(video));

        let anim_buf = anim_buffer();
        if anim_buf.is_null() {
            return;
        }
        let pitch = screen_pitch() as isize;
        let (colours, indices) = (count(width) * size_of::<Colour>(), count(width));
        let row = width as isize * (PIXEL_SIZE + 1);
        let src = src.cast::<u8>();
        copy_rows(
            (src, row),
            (video.cast(), pitch * PIXEL_SIZE),
            colours,
            height,
        );
        // Copy back the anim-buffer
        let anim = (anim_at(anim_buf, video), pitch);
        copy_rows((src.wrapping_add(colours), row), anim, indices, height);
    }

    /// The buffer is as [`Self::copy_from_buffer`] reads it.
    fn copy_to_buffer(&self, video: *const c_void, dst: *mut c_void, width: i32, height: i32) {
        native_assert!(!screen_disable_anim());
        native_assert!(is_on_screen(video));

        let anim_buf = anim_buffer();
        if anim_buf.is_null() {
            return;
        }
        let pitch = screen_pitch() as isize;
        let (colours, indices) = (count(width) * size_of::<Colour>(), count(width));
        let row = width as isize * (PIXEL_SIZE + 1);
        let dst = dst.cast::<u8>();
        copy_rows(
            (video.cast(), pitch * PIXEL_SIZE),
            (dst, row),
            colours,
            height,
        );
        // Copy the anim-buffer
        let anim = (anim_at(anim_buf, video).cast_const(), pitch);
        copy_rows(anim, (dst.wrapping_add(colours), row), indices, height);
    }

    #[expect(
        unsafe_code,
        reason = "reads the screen and writes the caller's buffer"
    )]
    fn copy_image_to_buffer(
        &self,
        video: *const c_void,
        dst: *mut c_void,
        width: i32,
        height: i32,
        dst_pitch: i32,
    ) {
        let anim_buf = anim_buffer();
        if anim_buf.is_null() {
            PARENT.copy_image_to_buffer(video, dst, width, height, dst_pitch);
            return;
        }

        let palette = CurrentPalette::get();
        let pitch = screen_pitch();
        let mut udst = dst.cast::<Colour>();
        let mut src = video.cast::<Colour>();
        let mut anim_line = anim_at(anim_buf, video);
        for _ in 0..height {
            for x in 0..count(width) {
                // SAFETY: The module's contract, and the caller's buffer has room for the image.
                unsafe {
                    let colour = realize_blended_colour(palette, *anim_line.add(x), *src.add(x));
                    *udst.add(x) = colour;
                }
            }
            src = src.wrapping_offset(pitch as isize);
            anim_line = anim_line.wrapping_offset(pitch as isize);
            udst = udst.wrapping_offset(dst_pitch as isize);
        }
    }

    fn scroll_buffer(
        &self,
        video: *mut c_void,
        area: &mut ScrollArea,
        scroll_x: i32,
        scroll_y: i32,
    ) {
        native_assert!(!screen_disable_anim());
        native_assert!(is_on_screen(video));

        // We need to scroll the anim-buffer too. As in the original, the area is taken from the
        // start of the buffer, wherever `video` is.
        scroll_buffer::<u8>(anim_buffer().cast(), &mut area.clone(), scroll_x, scroll_y);
        PARENT.scroll_buffer(video, area, scroll_x, scroll_y);
    }

    fn buffer_size(&self, width: u32, height: u32) -> usize {
        (size_of::<u32>() + size_of::<u8>())
            .wrapping_mul(width as usize)
            .wrapping_mul(height as usize)
    }

    fn palette_animate(&self, palette: &Palette) {
        PARENT.palette_animate(palette);
    }

    fn use_palette_animation(&self) -> PaletteAnimation {
        PaletteAnimation::VideoBackend
    }

    fn needs_animation_buffer(&self) -> bool {
        true
    }
}
