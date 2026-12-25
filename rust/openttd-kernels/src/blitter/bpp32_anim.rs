/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The optimized 32 bpp blitter with palette animation (`blitter/32bpp_anim.cpp`), and what the SSE
//! blitters with palette animation have from it.
//!
//! Beside the screen there is an animation buffer: for each pixel the palette index in the low
//! byte and its brightness in the high byte, or a value whose index is not animated. A palette
//! animation draws again only the pixels whose index is.
//!
//! Contract: beyond that of `blitter`, one blitter is the current one at a time, and it alone has
//! the [`State`], which belongs to the drawing thread. While the output is the screen,
//! [`Blitter::post_resize`] has run for its present size, and a pointer to draw at lies in it.
//! Then the buffer has an item for each of the screen's pixels. A giant screenshot draws elsewhere,
//! so `_screen_disable_anim` keeps every call off the buffer.
//!
//! The blitter draws on the screen with a palette of its own, which [`Blitter::palette_animate`]
//! sets. Its encoder and its parent class, which draws a giant screenshot, use the current one.

use super::bpp32_base::{
    Blitter32bppBase, PIXEL_SIZE, PaletteColours, Sprites32bpp, compose_colour,
    compose_colour_no_check, make_dark, make_grey, make_transparent,
};
use super::bpp32_optimized::{Optimized, Run, Target, for_each_run, remap_of};
use super::common::{copy_rows, count, draw_line_generic, pixel, scroll_buffer};
use super::{
    Blitter, BlitterMode, BlitterParams, Line, PaletteAnimation, ScrollArea, is_on_screen,
    screen_disable_anim, screen_dst_ptr, screen_pitch, services,
};
use crate::debug::debug;
use crate::game_state::GameState;
use crate::gfx_type::{Colour, PALETTE_ANIM_START, Palette, PaletteID, PixelColour, SpriteType};
use crate::palette::get_nearest_colour_index;
use crate::palette_func::{DEFAULT_BRIGHTNESS, adjust_brightness};
use crate::raw_field::read_field;
use crate::services_assert::{native_assert, not_reached};
use crate::spritecache_type::Sprite;
use crate::spriteloader::{SpriteAllocator, SpriteCollection, SpriteEncoder};
use crate::sprites::{PALETTE_NEWSPAPER, PALETTE_TO_TRANSPARENT};
use crate::zoom_type::ZoomLevel;
use std::ffi::c_void;

/// `Blitter_32bppAnim`: the optimised 32 bpp blitter with palette animation.
pub(super) static BLITTER: Blitter32bppAnim<ScalarAnim> = Blitter32bppAnim(ScalarAnim);

/// Eight items of the animation buffer, aligned to a 16 byte boundary.
#[repr(C, align(16))]
#[derive(Clone, Copy)]
struct AnimBlock([u16; Self::ITEMS]);
impl AnimBlock {
    const ITEMS: usize = 8;
}

/// The members of the blitter with an animation buffer that is the current one.
struct State {
    /// `anim_alloc`: the buffer. The original aligns a pointer in its allocation instead.
    anim_alloc: Vec<AnimBlock>,
    /// In this buffer we keep track of the 8bpp indexes so we can do palette animation. Null
    /// before the first resize.
    anim_buf: *mut u16,
    /// The width of the animation buffer.
    anim_buf_width: i32,
    /// The height of the animation buffer.
    anim_buf_height: i32,
    /// The pitch of the animation buffer (width rounded up to 16 byte boundary).
    anim_buf_pitch: i32,
    /// The current palette.
    palette: Palette,
}

static STATE: GameState<State> = GameState::new(State {
    anim_alloc: Vec::new(),
    anim_buf: std::ptr::null_mut(),
    anim_buf_width: 0,
    anim_buf_height: 0,
    anim_buf_pitch: 0,
    palette: Palette {
        palette: [Colour::from_data(0); 256],
        first_dirty: 0,
        count_dirty: 0,
    },
});

/// The state, for a call that changes it.
#[expect(unsafe_code, reason = "borrows the state for a change")]
fn with_state<R>(change: impl FnOnce(&mut State) -> R) -> R {
    // SAFETY: The module's contract: the drawing thread alone uses the state. No `change` calls a
    // blitter or a service that does.
    change(unsafe { &mut *STATE.get() })
}

/// The animation buffer and the palette, loaded once per call.
#[derive(Clone, Copy)]
pub(super) struct Anim {
    /// `anim_buf`.
    pub(super) buf: *mut u16,
    /// `anim_buf_width`.
    pub(super) width: i32,
    /// `anim_buf_height`.
    pub(super) height: i32,
    /// `anim_buf_pitch`.
    pub(super) pitch: i32,
    /// `palette`.
    pub(super) palette: PaletteColours,
}

impl Anim {
    /// Those of the blitter.
    #[expect(unsafe_code, reason = "field-sized loads of the state")]
    fn get() -> Self {
        let state = STATE.get();
        Self {
            buf: read_field!(state, anim_buf),
            width: read_field!(state, anim_buf_width),
            height: read_field!(state, anim_buf_height),
            pitch: read_field!(state, anim_buf_pitch),
            // SAFETY: The static's address; this forms no reference.
            palette: PaletteColours::of(unsafe { &raw const (*state).palette }),
        }
    }

    /// `ScreenToAnimOffset`: the place in the buffer of the screen's pixel at `video`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's `int` offset"
    )]
    fn at(self, video: *const c_void) -> *mut u16 {
        let bytes = video.addr().wrapping_sub(screen_dst_ptr().addr());
        let raw_offset = (bytes.cast_signed() / PIXEL_SIZE) as i32;
        let screen_pitch = screen_pitch();
        let offset = if screen_pitch == self.pitch {
            raw_offset
        } else {
            let lines = raw_offset.wrapping_div(screen_pitch);
            let across = raw_offset.wrapping_rem(screen_pitch);
            across.wrapping_add(lines.wrapping_mul(self.pitch))
        };
        self.buf.wrapping_offset(offset as isize)
    }

    /// The place in the buffer of the first pixel of the rectangle that `bp` draws.
    pub(super) fn at_sprite(self, bp: &BlitterParams) -> *mut u16 {
        self.at(bp.dst)
            .wrapping_offset(bp.top.wrapping_mul(self.pitch) as isize)
            .wrapping_offset(bp.left as isize)
    }

    /// Replace each pixel of a rectangle of the screen by what `change` makes of it, and set its
    /// item in the buffer to `index`. As in the original's `do ... while (--height)`, there is at
    /// least one row.
    #[expect(unsafe_code, reason = "writes the screen and the animation buffer")]
    #[inline]
    fn fill(
        self,
        video: *mut c_void,
        (width, height): (i32, i32),
        index: u16,
        change: impl Fn(Colour) -> Colour,
    ) {
        let mut dst = video.cast::<Colour>();
        let mut anim = self.at(video);
        let mut height = height;
        loop {
            for x in 0..count(width) {
                // SAFETY: The module's contract: the pixel is in both buffers.
                unsafe {
                    let dst = dst.add(x);
                    *dst = change(*dst);
                    *anim.add(x) = index;
                }
            }
            dst = dst.wrapping_offset(screen_pitch() as isize);
            anim = anim.wrapping_offset(self.pitch as isize);
            height = height.wrapping_sub(1);
            if height == 0 {
                break;
            }
        }
    }
}

/// The item of a pixel in the animation buffer.
#[inline]
fn anim_value(m: u8, v: u8) -> u16 {
    u16::from_le_bytes([m, v])
}

/// What a blitter adds to [`Blitter32bppAnim`]: its form of a sprite and its palette animation.
pub(super) trait AnimSprites: Sync {
    /// The class whose encoder this one has, and which draws while there is no animation.
    type Parent: Sprites32bpp;

    /// `Blitter::Draw` on the screen.
    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel, anim: Anim);

    /// Draw the animated pixels of the screen again. The answer is whether the backend has to
    /// redraw the screen.
    fn palette_animate(anim: Anim) -> bool;
}

/// The sprites and the palette animation of [`BLITTER`].
pub(super) struct ScalarAnim;

impl AnimSprites for ScalarAnim {
    type Parent = Optimized;

    fn draw(bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel, anim: Anim) {
        let palette = anim.palette;
        let (first, pitch) = (anim.at_sprite(bp), anim.pitch);
        // The run's place in both buffers. A run counts its pixels from `bp.dst`.
        let target = |run: &Run| {
            let (y, x) = run.place;
            let anim = first
                .wrapping_offset(y.wrapping_mul(pitch) as isize)
                .wrapping_offset(x as isize)
                .wrapping_offset(run.at.wrapping_neg());
            Target {
                dst: bp.dst.cast::<Colour>(),
                anim,
            }
        };
        let remap = remap_of(bp);
        let remapped = |r: u8, v: u8| (r != 0).then(|| adjust_brightness(palette.lookup(r), v));

        match mode {
            BlitterMode::Normal => for_each_run(bp, zoom, |run| {
                // Above PALETTE_ANIM_START is palette animation
                let colour = |src: Colour, m: u8, v: u8| {
                    if m >= PALETTE_ANIM_START {
                        adjust_brightness(palette.lookup(m), v)
                    } else {
                        src
                    }
                };
                if run.solid {
                    target(run).draw(run, |src, m, v, _, _| {
                        (Some(colour(src, m, v)), Some(anim_value(m, v)))
                    });
                } else {
                    target(run).draw(run, |src, m, v, current, _| {
                        let colour = compose_colour_no_check(colour(src, m, v), src.a, current);
                        (Some(colour), Some(0))
                    });
                }
            }),
            BlitterMode::ColourRemap => for_each_run(bp, zoom, |run| {
                // In case the m-channel is zero, do not remap this pixel in any way
                if run.solid {
                    target(run).draw(run, |src, m, v, _, _| {
                        if m == 0 {
                            return (Some(src), Some(0));
                        }
                        let r = remap(m);
                        (remapped(r, v), Some(anim_value(r, v)))
                    });
                } else {
                    target(run).draw(run, |src, m, v, current, _| {
                        let colour = if m == 0 {
                            Some(src)
                        } else {
                            remapped(remap(m), v)
                        };
                        let compose = |colour| compose_colour_no_check(colour, src.a, current);
                        (colour.map(compose), Some(0))
                    });
                }
            }),
            BlitterMode::CrashRemap => for_each_run(bp, zoom, |run| {
                if run.solid {
                    target(run).draw(run, |src, m, v, _, _| {
                        if m == 0 {
                            return (Some(make_dark(src)), Some(0));
                        }
                        let r = remap(m);
                        (remapped(r, v), Some(anim_value(r, v)))
                    });
                } else {
                    target(run).draw(run, |src, m, v, current, _| {
                        let colour = if m == 0 {
                            Some(compose_colour(make_dark(src), src.a, current))
                        } else {
                            remapped(remap(m), v)
                                .map(|colour| compose_colour_no_check(colour, src.a, current))
                        };
                        (colour, Some(0))
                    });
                }
            }),
            BlitterMode::BlackRemap => for_each_run(bp, zoom, |run| {
                let black = Colour::new(0, 0, 0, 0xFF);
                target(run).draw(run, |_, _, _, _, _| (Some(black), Some(0)));
            }),
            // Make the current colour a bit more black, so it looks like this image is transparent
            BlitterMode::Transparent => for_each_run(bp, zoom, |run| {
                if run.solid {
                    target(run).draw(run, |_, _, _, current, _| {
                        (Some(make_transparent(current, 3, 4)), Some(0))
                    });
                } else {
                    target(run).draw(run, |src, _, _, current, _| {
                        let nom = 256 * 4 - u32::from(src.a);
                        (Some(make_transparent(current, nom, 256 * 4)), Some(0))
                    });
                }
            }),
            // Apply custom transparency remap.
            BlitterMode::TransparentRemap => for_each_run(bp, zoom, |run| {
                target(run).draw(run, |_, _, _, current, _| {
                    let nearest = get_nearest_colour_index(current.r, current.g, current.b);
                    (Some(palette.lookup(remap(nearest))), Some(0))
                });
            }),
            _ => not_reached(),
        }
    }

    fn palette_animate(anim: Anim) -> bool {
        // Let's walk the anim buffer and try to find the pixels
        let screen_pitch = screen_pitch() as isize;
        let mut dst = screen_dst_ptr().cast::<Colour>();
        let mut anim_line = anim.buf;
        for _ in 0..anim.height {
            animate_row(dst, anim_line, anim.width, anim.palette);
            dst = dst.wrapping_offset(screen_pitch);
            anim_line = anim_line.wrapping_offset(anim.pitch as isize);
        }
        true
    }
}

/// Look the animated pixels of a row up in the palette again.
#[expect(
    unsafe_code,
    reason = "reads the animation buffer and writes the screen"
)]
fn animate_row(dst: *mut Colour, anim: *const u16, width: i32, palette: PaletteColours) {
    for x in 0..count(width) {
        // SAFETY: The module's contract: the pixel is in both buffers.
        let [colour, brightness] = unsafe { *anim.add(x) }.to_le_bytes();
        if colour >= PALETTE_ANIM_START {
            // Update this pixel
            // SAFETY: As above.
            unsafe { *dst.add(x) = adjust_brightness(palette.lookup(colour), brightness) };
        }
    }
}

/// `Blitter_32bppAnim`, for the sprites and the palette animation of `T`.
pub(super) struct Blitter32bppAnim<T>(pub(super) T);

impl<T: AnimSprites> Blitter32bppAnim<T> {
    /// The parent class.
    const PARENT: Blitter32bppBase<Optimized> = Blitter32bppBase(Optimized);
}

impl<T: AnimSprites> SpriteEncoder for Blitter32bppAnim<T> {
    fn is_32bpp_supported(&self) -> bool {
        Self::PARENT.is_32bpp_supported()
    }
    fn encode(
        &self,
        sprite_type: SpriteType,
        sprite: &SpriteCollection,
        allocator: &mut SpriteAllocator,
    ) -> *mut Sprite {
        T::Parent::encode(sprite_type, sprite, allocator)
    }
}

impl<T: AnimSprites> Blitter for Blitter32bppAnim<T> {
    fn constructed(&self) {
        let palette = current_palette();
        with_state(|state| {
            *state = State {
                anim_alloc: Vec::new(),
                anim_buf: std::ptr::null_mut(),
                anim_buf_width: 0,
                anim_buf_height: 0,
                anim_buf_pitch: 0,
                palette,
            };
        });
    }

    fn destroyed(&self) {
        with_state(|state| {
            state.anim_buf = std::ptr::null_mut();
            state.anim_alloc = Vec::new();
        });
    }

    fn screen_depth(&self) -> u8 {
        Self::PARENT.screen_depth()
    }

    fn draw(&self, bp: &BlitterParams, mode: BlitterMode, zoom: ZoomLevel) {
        if screen_disable_anim() {
            // This means our output is not to the screen, so we can't be doing any animation stuff, so use our parent Draw()
            T::Parent::draw(bp, mode, zoom);
            return;
        }
        T::draw(bp, mode, zoom, Anim::get());
    }

    fn draw_colour_mapping_rect(&self, dst: *mut c_void, width: i32, height: i32, pal: PaletteID) {
        if screen_disable_anim() {
            // This means our output is not to the screen, so we can't be doing any animation stuff, so use our parent DrawColourMappingRect()
            Self::PARENT.draw_colour_mapping_rect(dst, width, height, pal);
            return;
        }

        let anim = Anim::get();
        match pal {
            PALETTE_TO_TRANSPARENT => anim.fill(dst, (width, height), 0, |colour| {
                make_transparent(colour, 154, 256)
            }),
            PALETTE_NEWSPAPER => anim.fill(dst, (width, height), 0, make_grey),
            _ => debug!(
                misc,
                0, "32bpp blitter doesn't know how to draw this colour table ('{pal}')"
            ),
        }
    }

    fn move_to(&self, video: *mut c_void, x: i32, y: i32) -> *mut c_void {
        Self::PARENT.move_to(video, x, y)
    }

    #[expect(unsafe_code, reason = "writes the screen and the animation buffer")]
    fn set_pixel(&self, video: *mut c_void, x: i32, y: i32, colour: PixelColour) {
        let anim = Anim::get();
        // SAFETY: The contract of `blitter`.
        unsafe { *pixel(video, x, y, screen_pitch()) = anim.palette.lookup(colour.p) };

        // Set the colour in the anim-buffer too, if we are rendering to the screen
        if screen_disable_anim() {
            return;
        }

        // SAFETY: The module's contract.
        unsafe {
            *pixel(anim.at(video).cast(), x, y, anim.pitch) =
                anim_value(colour.p, DEFAULT_BRIGHTNESS);
        }
    }

    #[expect(unsafe_code, reason = "writes the screen and the animation buffer")]
    fn draw_line(&self, line: &Line) {
        let anim = Anim::get();
        let c = anim.palette.lookup(line.colour);
        let pitch = screen_pitch();
        if screen_disable_anim() {
            draw_line_generic(line, |x, y| {
                // SAFETY: The contract of `blitter`: the line names the size of the screen.
                unsafe { *pixel(line.video, x, y, pitch) = c };
            });
        } else {
            let offset_anim_buf = anim.at(line.video).cast();
            let anim_colour = anim_value(line.colour, DEFAULT_BRIGHTNESS);
            draw_line_generic(line, |x, y| {
                // SAFETY: As above, and the module's contract.
                unsafe {
                    *pixel(line.video, x, y, pitch) = c;
                    *pixel(offset_anim_buf, x, y, anim.pitch) = anim_colour;
                }
            });
        }
    }

    fn draw_rect(&self, video: *mut c_void, width: i32, height: i32, colour: PixelColour) {
        if screen_disable_anim() {
            // This means our output is not to the screen, so we can't be doing any animation stuff, so use our parent DrawRect()
            Self::PARENT.draw_rect(video, width, height, colour);
            return;
        }

        let anim = Anim::get();
        let colour32 = anim.palette.lookup(colour.p);
        // Set the colour in the anim-buffer too
        let index = anim_value(colour.p, DEFAULT_BRIGHTNESS);
        anim.fill(video, (width, height), index, |_| colour32);
    }

    /// Each row of the buffer has the colours, then the items of the animation buffer.
    fn copy_from_buffer(&self, video: *mut c_void, src: *const c_void, width: i32, height: i32) {
        native_assert!(!screen_disable_anim());
        native_assert!(is_on_screen(video));

        let anim = Anim::get();
        let colours = count(width) * size_of::<Colour>();
        let (screen_row, anim_row, row) = row_sizes(anim, width);
        let src = src.cast::<u8>();
        copy_rows((src, row), (video.cast(), screen_row), colours, height);
        // Copy back the anim-buffer
        let anim_line = anim.at(video);
        let indices = count(width) * size_of::<u16>();
        copy_rows(
            (src.wrapping_add(colours), row),
            (anim_line.cast(), anim_row),
            indices,
            height,
        );

        // Okay, it is *very* likely that the image we stored is using
        // the wrong palette animated colours. There are two things we
        // can do to fix this. The first is simply reviewing the whole
        // screen after we copied the buffer, i.e. run PaletteAnimate,
        // however that forces a full screen redraw which is expensive
        // for just the cursor. This just copies the implementation of
        // palette animation, much cheaper though slightly nastier.
        let (mut dst, mut anim_line) = (video.cast::<Colour>(), anim_line);
        for _ in 0..height {
            animate_row(dst, anim_line, width, anim.palette);
            dst = dst.wrapping_byte_offset(screen_row);
            anim_line = anim_line.wrapping_byte_offset(anim_row);
        }
    }

    /// The buffer is as [`Self::copy_from_buffer`] reads it.
    fn copy_to_buffer(&self, video: *const c_void, dst: *mut c_void, width: i32, height: i32) {
        native_assert!(!screen_disable_anim());
        native_assert!(is_on_screen(video));

        let anim = Anim::get();
        if anim.buf.is_null() {
            return;
        }
        let colours = count(width) * size_of::<Colour>();
        let (screen_row, anim_row, row) = row_sizes(anim, width);
        let dst = dst.cast::<u8>();
        copy_rows((video.cast(), screen_row), (dst, row), colours, height);
        // Copy the anim-buffer
        copy_rows(
            (anim.at(video).cast_const().cast(), anim_row),
            (dst.wrapping_add(colours), row),
            count(width) * size_of::<u16>(),
            height,
        );
    }

    fn copy_image_to_buffer(
        &self,
        video: *const c_void,
        dst: *mut c_void,
        width: i32,
        height: i32,
        dst_pitch: i32,
    ) {
        Self::PARENT.copy_image_to_buffer(video, dst, width, height, dst_pitch);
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
        let anim = Anim::get();
        let scroll = (scroll_x, scroll_y);
        scroll_buffer::<u16>(anim.buf.cast(), &mut area.clone(), scroll, anim.pitch);
        Self::PARENT.scroll_buffer(video, area, scroll_x, scroll_y);
    }

    fn buffer_size(&self, width: u32, height: u32) -> usize {
        (size_of::<u32>() + size_of::<u16>())
            .wrapping_mul(width as usize)
            .wrapping_mul(height as usize)
    }

    #[expect(unsafe_code, reason = "field-sized loads of the native screen")]
    fn palette_animate(&self, palette: &Palette) {
        native_assert!(!screen_disable_anim());

        with_state(|state| state.palette.clone_from(palette));
        // If first_dirty is 0, it is for 8bpp indication to send the new
        //  palette. However, only the animation colours might possibly change.
        //  Especially when going between toyland and non-toyland.
        native_assert!(
            palette.first_dirty == i32::from(PALETTE_ANIM_START) || palette.first_dirty == 0
        );

        if T::palette_animate(Anim::get()) {
            // Make sure the backend redraws the whole screen
            let screen = services().screen;
            let (width, height) = (read_field!(screen, width), read_field!(screen, height));
            (services().make_dirty)(0, 0, width, height);
        }
    }

    fn use_palette_animation(&self) -> PaletteAnimation {
        PaletteAnimation::Blitter
    }

    #[expect(unsafe_code, reason = "field-sized loads of the native screen")]
    fn post_resize(&self) {
        let screen = services().screen;
        let (width, height) = (read_field!(screen, width), read_field!(screen, height));
        let pitch = screen_pitch();
        with_state(|state| {
            if width != state.anim_buf_width
                || height != state.anim_buf_height
                || pitch != state.anim_buf_pitch
            {
                // The size of the screen changed; we can assume we can wipe all data from our buffer
                state.anim_buf_width = width;
                state.anim_buf_height = height;
                state.anim_buf_pitch = width.wrapping_add(7) & !7;
                let items = count(state.anim_buf_pitch.wrapping_mul(height));
                let blocks = items / AnimBlock::ITEMS;
                state.anim_alloc = vec![AnimBlock([0; AnimBlock::ITEMS]); blocks];
                state.anim_buf = state.anim_alloc.as_mut_ptr().cast();
            }
        });
    }
}

/// `_cur_palette`.
#[expect(unsafe_code, reason = "copies the native palette")]
fn current_palette() -> Palette {
    // SAFETY: The contract of `blitter`: the palette lives for the process, and nothing changes it
    // while a blitter is made.
    unsafe { (*services().cur_palette).clone() }
}

/// The bytes from row to row of the screen, of the animation buffer, and of a buffer that holds
/// `width` pixels of both.
fn row_sizes(anim: Anim, width: i32) -> (isize, isize, isize) {
    let item = size_of::<u16>().cast_signed();
    (
        screen_pitch() as isize * PIXEL_SIZE,
        anim.pitch as isize * item,
        width as isize * (PIXEL_SIZE + item),
    )
}
