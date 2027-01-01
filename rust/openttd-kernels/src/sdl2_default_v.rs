/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Default backend of the SDL2 video driver (`video/sdl2_default_v.h`, `video/sdl2_default_v.cpp`).
//!
//! # Contract
//!
//! All SDL surface and palette calls run on the main thread under the contract of
//! [`crate::sdl2_v`] and [`crate::video_driver`].

use crate::blitter::{PaletteAnimation, current_blitter};
use crate::debug::{Bytes, format};
use crate::driver::DriverFactory;
use crate::error_func::user_error;
use crate::framerate_type::PerformanceMeasurer;
use crate::game_state::GameState;
use crate::geometry_func::is_empty_rect;
use crate::geometry_type::Rect;
use crate::gfx_func::screen::screen_address;
use crate::palette::copy_palette;
use crate::raw_field::write_field;
use crate::sdl2;
use crate::sdl2_v::{SdlBackend, SdlVideoState};
use crate::session::{Outcome, Session};
use crate::video_driver::{GuiTick, VideoDriver};
use std::borrow::Cow;
use std::cell::Cell;
use std::ffi::c_void;
use std::mem::MaybeUninit;
use std::ptr::null_mut;

/// `VideoDriver_SDL_Default`: the SDL video driver using default SDL backend.
struct VideoDriverSdlDefault;

/// Static thin-pointer slot for publishing the active driver atomically.
static DRIVER: &dyn VideoDriver = &VideoDriverSdlDefault;

/// Base state of `VideoDriver_SDL_Default`.
static STATE: GameState<SdlVideoState> = GameState::new(SdlVideoState::new(false));

/// `_sdl_surface`, `_sdl_rgb_surface`, `_sdl_real_surface`, `_sdl_palette`.
struct SdlSurfaces {
    surface: Cell<*mut sdl2::Surface>,
    rgb_surface: Cell<*mut sdl2::Surface>,
    real_surface: Cell<*mut sdl2::Surface>,
    palette: Cell<*mut sdl2::Palette>,
}

/// Process-wide SDL surfaces matching the original file-scope statics in `sdl2_default_v.cpp`.
static SURFACES: GameState<SdlSurfaces> = GameState::new(SdlSurfaces {
    surface: Cell::new(null_mut()),
    rgb_surface: Cell::new(null_mut()),
    real_surface: Cell::new(null_mut()),
    palette: Cell::new(null_mut()),
});

/// `FVideoDriver_SDL_Default`: factory for the SDL video driver.
pub(crate) const fn factory() -> DriverFactory {
    crate::video_driver::factory(5, "sdl", "SDL Video Driver", &DRIVER, false)
}

/// Borrow [`STATE`].
#[expect(unsafe_code, reason = "borrows the driver's main-thread state")]
fn state() -> &'static SdlVideoState {
    // SAFETY: The module's contract.
    unsafe { &*STATE.get() }
}

/// Borrow [`SURFACES`].
#[expect(
    unsafe_code,
    reason = "borrows the driver's main-thread SDL surface pointers"
)]
fn surfaces() -> &'static SdlSurfaces {
    // SAFETY: The module's contract: every field is a `Cell` accessed on the main thread.
    unsafe { &*SURFACES.get() }
}

impl VideoDriverSdlDefault {
    /// `VideoDriver_SDL_Default::UpdatePalette`.
    #[expect(unsafe_code, reason = "updates the SDL palette and surface palette")]
    fn update_palette() {
        let mut pal = [sdl2::Color::default(); 256];
        let (first_dirty, count_dirty) = state().with_local_palette_ref(|local| {
            let first = local.first_dirty.cast_unsigned() as usize;
            let count = local.count_dirty.cast_unsigned() as usize;
            for (dst, c) in pal.iter_mut().zip(&local.palette[first..first + count]) {
                *dst = sdl2::Color {
                    r: c.r,
                    g: c.g,
                    b: c.b,
                    a: 0,
                };
            }
            (local.first_dirty, local.count_dirty)
        });

        let surfaces = surfaces();
        // SAFETY: `palette` and `surface` are live SDL handles on the main thread; `pal` holds at
        // least `count_dirty` entries.
        unsafe {
            sdl2::SDL_SetPaletteColors(
                surfaces.palette.get(),
                pal.as_ptr(),
                first_dirty,
                count_dirty,
            );
            sdl2::SDL_SetSurfacePalette(surfaces.surface.get(), surfaces.palette.get());
        }
    }

    /// `VideoDriver_SDL_Default::MakePalette`.
    #[expect(unsafe_code, reason = "allocates and assigns the SDL palette")]
    fn make_palette() {
        let surfaces = surfaces();
        if surfaces.palette.get().is_null() {
            // SAFETY: Allocates a 256-entry SDL palette on the main thread.
            let palette = unsafe { sdl2::SDL_AllocPalette(256) };
            surfaces.palette.set(palette);
            if palette.is_null() {
                user_error(&format(format_args!(
                    "SDL2: Couldn't allocate palette: {}",
                    Bytes(&sdl2::get_error())
                )));
            }
        }

        state().with_local_palette(|local| copy_palette(local, true));
        Self::update_palette();

        if surfaces.surface.get() != surfaces.real_surface.get() {
            // When using a shadow surface, also set our palette on the real screen. This lets SDL
            // allocate as many colours (or approximations) as
            // possible, instead of using only the default SDL
            // palette. This allows us to get more colours exactly
            // right and might allow using better approximations for
            // other colours.
            //
            // Note that colours allocations are tried in-order, so
            // this favors colours further up into the palette. Also
            // note that if two colours from the same animation
            // sequence are approximated using the same colour, that
            // animation will stop working.
            //
            // Since changing the system palette causes the colours
            // to change right away, and allocations might
            // drastically change, we can't use this for animation,
            // since that could cause weird colouring between the
            // palette change and the blitting below, so we only set
            // the real palette during initialisation.
            // SAFETY: Both `real_surface` and `palette` are live SDL handles on the main thread.
            unsafe {
                sdl2::SDL_SetSurfacePalette(surfaces.real_surface.get(), surfaces.palette.get());
            }
        }
    }
}

impl SdlBackend for VideoDriverSdlDefault {
    #[expect(
        unsafe_code,
        reason = "allocates SDL surfaces and reads their dimensions"
    )]
    fn allocate_backing_store(&self, w: i32, h: i32, force: bool) -> bool {
        let bpp = i32::from(current_blitter().screen_depth());
        let surfaces = surfaces();

        // SAFETY: `sdl_window` is live on the main thread.
        let real_surface = unsafe { sdl2::SDL_GetWindowSurface(state().sdl_window()) };
        surfaces.real_surface.set(real_surface);
        if real_surface.is_null() {
            user_error(&format(format_args!(
                "SDL2: Couldn't get window surface: {}",
                Bytes(&sdl2::get_error())
            )));
        }

        // SAFETY: `real_surface` is non-null.
        if !force && unsafe { w == (*real_surface).w && h == (*real_surface).h } {
            return false;
        }

        // Free any previously allocated rgb surface.
        let old_rgb = surfaces.rgb_surface.get();
        if !old_rgb.is_null() {
            // SAFETY: `old_rgb` was allocated by `SDL_CreateRGBSurface` and is no longer used.
            unsafe { sdl2::SDL_FreeSurface(old_rgb) };
            surfaces.rgb_surface.set(null_mut());
        }

        let surface = if bpp == 8 {
            // SAFETY: Main thread with initialized SDL video subsystem.
            let rgb = unsafe { sdl2::SDL_CreateRGBSurface(0, w, h, 8, 0, 0, 0, 0) };
            surfaces.rgb_surface.set(rgb);
            if rgb.is_null() {
                user_error(&format(format_args!(
                    "SDL2: Couldn't allocate shadow surface: {}",
                    Bytes(&sdl2::get_error())
                )));
            }
            rgb
        } else {
            real_surface
        };
        surfaces.surface.set(surface);

        // X11 doesn't appreciate it if we invalidate areas outside the window
        // if shared memory is enabled (read: it crashes). So, as we might have
        // gotten smaller, reset our dirty rects. GameSizeChanged() a bit lower
        // will mark the whole screen dirty again anyway, but this time with the
        // new dimensions.
        state().set_dirty_rect(Rect::default());

        // SAFETY: `surface` is non-null.
        let (sw, sh, spitch) = unsafe { ((*surface).w, (*surface).h, (*surface).pitch) };
        let screen = screen_address();
        write_field!(screen, width, sw);
        write_field!(screen, height, sh);
        write_field!(screen, pitch, spitch / (bpp / 8));
        write_field!(screen, dst_ptr, self.get_video_pointer());

        Self::make_palette();

        true
    }

    #[expect(
        unsafe_code,
        reason = "reads the pixels pointer of the live SDL_Surface"
    )]
    fn get_video_pointer(&self) -> *mut c_void {
        // SAFETY: `surface` is live after `allocate_backing_store`.
        unsafe { (*surfaces().surface.get()).pixels }
    }

    fn release_video_pointer(&self) {}

    fn create_main_window(&self, w: u32, h: u32, flags: u32) -> bool {
        state().create_main_window(w, h, flags)
    }
}

impl GuiTick for VideoDriverSdlDefault {
    fn lock_video_buffer(&self) -> bool {
        state().lock_video_buffer(self)
    }

    fn poll_event(&self) -> bool {
        state().poll_event(self)
    }

    fn input_loop(&self) {
        state().input_loop();
    }

    fn populate_system_sprites(&self) {}

    fn check_palette_anim(&self) {
        state().check_palette_anim();
    }

    #[expect(
        unsafe_code,
        reason = "records PFE_VIDEO measurement and blits/updates the SDL window surface"
    )]
    fn paint(&self) {
        let mut measurer_storage = MaybeUninit::uninit();
        // SAFETY: Running on the main thread; when `is_game_threaded` is true, `new_video` defers
        // publication to the next draw tick under the game-state mutex.
        let _framerate = unsafe {
            PerformanceMeasurer::new_video(
                &mut measurer_storage,
                state().base().is_game_threaded.get(),
            )
        };

        let count_dirty = state().with_local_palette_ref(|local| local.count_dirty);
        if is_empty_rect(&state().dirty_rect()) && count_dirty == 0 {
            return;
        }

        if count_dirty != 0 {
            let blitter = current_blitter();
            match blitter.use_palette_animation() {
                PaletteAnimation::VideoBackend => Self::update_palette(),
                PaletteAnimation::Blitter => {
                    state().with_local_palette_ref(|local| blitter.palette_animate(local));
                }
                PaletteAnimation::None => {}
                _ => crate::services_assert::not_reached(),
            }
            state().with_local_palette(|local| local.count_dirty = 0);
        }

        // Check if we need to redraw the screen (re-read after palette animation, which may
        // expand `dirty_rect` via `make_dirty`).
        let dirty = state().dirty_rect();
        if is_empty_rect(&dirty) {
            return;
        }

        let mut r = sdl2::Rect {
            x: dirty.left,
            y: dirty.top,
            w: dirty.right.wrapping_sub(dirty.left),
            h: dirty.bottom.wrapping_sub(dirty.top),
        };

        let surfaces = surfaces();
        if surfaces.surface.get() != surfaces.real_surface.get() {
            let r_ptr = &raw mut r;
            // SAFETY: Both surfaces are live on the main thread; passing raw pointers avoids
            // aliasing Rust references to `r` while preserving C++'s `SDL_BlitSurface(..., &r, ..., &r)`.
            unsafe {
                sdl2::SDL_UpperBlit(
                    surfaces.surface.get(),
                    r_ptr.cast_const(),
                    surfaces.real_surface.get(),
                    r_ptr,
                );
            }
        }
        // SAFETY: `sdl_window` is live and `r` is a valid `SDL_Rect`.
        unsafe { sdl2::SDL_UpdateWindowSurfaceRects(state().sdl_window(), &raw const r, 1) };

        state().set_dirty_rect(Rect::default());
    }

    fn unlock_video_buffer(&self) {
        state().unlock_video_buffer(self);
    }
}

impl VideoDriver for VideoDriverSdlDefault {
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        state().start(self, parm)
    }

    fn stop(&self) {
        SdlVideoState::stop();
    }

    fn make_dirty(&self, left: i32, top: i32, width: i32, height: i32) {
        state().make_dirty(left, top, width, height);
    }

    fn main_loop(&self, session: &Session<'_>) -> Outcome {
        state().main_loop(session, self)
    }

    fn change_resolution(&self, w: i32, h: i32) -> bool {
        state().change_resolution(self, w, h)
    }

    fn toggle_fullscreen(&self, fullscreen: bool) -> bool {
        state().toggle_fullscreen(fullscreen)
    }

    fn after_blitter_change(&self) -> bool {
        state().after_blitter_change(self)
    }

    fn claim_mouse_pointer(&self) -> bool {
        SdlVideoState::claim_mouse_pointer()
    }

    fn edit_box_gained_focus(&self) {
        state().edit_box_gained_focus();
    }

    fn edit_box_lost_focus(&self) {
        state().edit_box_lost_focus();
    }

    fn get_list_of_monitor_refresh_rates(&self) -> Vec<i32> {
        SdlVideoState::get_list_of_monitor_refresh_rates()
    }

    fn get_name(&self) -> &'static str {
        "sdl"
    }

    fn with_info_string(&self, sink: &mut dyn FnMut(&[u8])) {
        state().with_driver_info(sink);
    }

    fn game_loop_pause(&self) {
        state().base().game_loop_pause();
    }

    fn lock_video_buffer(&self) -> bool {
        state().lock_video_buffer(self)
    }

    fn unlock_video_buffer(&self) {
        state().unlock_video_buffer(self);
    }
}
