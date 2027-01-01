/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! OpenGL backend of the SDL2 video driver (`video/sdl2_opengl_v.h`, `video/sdl2_opengl_v.cpp`).
//!
//! # Contract
//!
//! All SDL GL context and [`crate::opengl`] calls run on the main thread under the contract of
//! [`crate::sdl2_v`], [`crate::opengl`], and [`crate::video_driver`].

use crate::blitter::{PaletteAnimation, current_blitter};
use crate::debug::level;
use crate::driver::DriverFactory;
use crate::framerate_type::PerformanceMeasurer;
use crate::game_state::GameState;
use crate::geometry_type::Rect;
use crate::gfx_func::screen::{screen, screen_address};
use crate::opengl;
use crate::palette::copy_palette;
use crate::raw_field::write_field;
use crate::sdl2;
use crate::sdl2_v::{SdlBackend, SdlVideoState};
use crate::session::{Outcome, Session};
use crate::video_driver::{GuiTick, VideoDriver, video_vsync};
use std::borrow::Cow;
use std::cell::Cell;
use std::ffi::{c_char, c_void};
use std::mem::MaybeUninit;
use std::ptr::null_mut;

/// `VideoDriver_SDL_OpenGL`: the OpenGL video driver for SDL2.
struct VideoDriverSdlOpenGL;

/// Static thin-pointer slot for publishing the active driver atomically.
static DRIVER: &dyn VideoDriver = &VideoDriverSdlOpenGL;

/// Base state of `VideoDriver_SDL_OpenGL`.
static STATE: GameState<SdlVideoState> = GameState::new(SdlVideoState::new(true));

/// OpenGL-specific state of `VideoDriver_SDL_OpenGL`.
struct GlState {
    /// OpenGL context (`gl_context`).
    gl_context: Cell<*mut c_void>,
    /// Animation buffer from OpenGL back-end (`anim_buffer`).
    anim_buffer: Cell<*mut u8>,
}

static GL: GameState<GlState> = GameState::new(GlState {
    gl_context: Cell::new(null_mut()),
    anim_buffer: Cell::new(null_mut()),
});

/// `FVideoDriver_SDL_OpenGL`: the factory for SDL's OpenGL video driver.
pub(crate) const fn factory() -> DriverFactory {
    crate::video_driver::factory(8, "sdl-opengl", "SDL OpenGL Video Driver", &DRIVER, true)
}

/// Borrow [`STATE`].
#[expect(unsafe_code, reason = "borrows the driver's main-thread state")]
fn state() -> &'static SdlVideoState {
    // SAFETY: The module's contract.
    unsafe { &*STATE.get() }
}

/// Borrow [`GL`].
#[expect(unsafe_code, reason = "borrows the driver's main-thread OpenGL state")]
fn gl() -> &'static GlState {
    // SAFETY: The module's contract: every field is a `Cell` accessed on the main thread.
    unsafe { &*GL.get() }
}

/// Platform-specific callback to get an OpenGL function pointer (`GetOGLProcAddressCallback`).
#[expect(
    unsafe_code,
    reason = "calls SDL_GL_GetProcAddress and converts its function pointer to OGLProc"
)]
extern "C" fn get_ogl_proc_address_callback(proc: *const c_char) -> opengl::OGLProc {
    // SAFETY: `proc` is a NUL-terminated OpenGL function name; SDL returns either null or the
    // loaded C function pointer.
    unsafe {
        std::mem::transmute::<*mut c_void, opengl::OGLProc>(sdl2::SDL_GL_GetProcAddress(proc))
    }
}

impl VideoDriverSdlOpenGL {
    /// `VideoDriver_SDL_OpenGL::AllocateContext`.
    #[expect(
        unsafe_code,
        reason = "sets SDL GL attributes and creates the GL context"
    )]
    fn allocate_context(&self) -> Result<(), &'static str> {
        // SAFETY: Main thread with initialized SDL video subsystem and live `sdl_window`.
        let context = unsafe {
            sdl2::SDL_GL_SetAttribute(sdl2::SDL_GL_RED_SIZE, 8);
            sdl2::SDL_GL_SetAttribute(sdl2::SDL_GL_GREEN_SIZE, 8);
            sdl2::SDL_GL_SetAttribute(sdl2::SDL_GL_BLUE_SIZE, 8);
            sdl2::SDL_GL_SetAttribute(sdl2::SDL_GL_DEPTH_SIZE, 0);
            sdl2::SDL_GL_SetAttribute(sdl2::SDL_GL_ACCELERATED_VISUAL, 1);
            sdl2::SDL_GL_SetAttribute(
                sdl2::SDL_GL_CONTEXT_PROFILE_MASK,
                sdl2::SDL_GL_CONTEXT_PROFILE_CORE,
            );

            if level(|l| l.driver) >= 8 {
                sdl2::SDL_GL_SetAttribute(
                    sdl2::SDL_GL_CONTEXT_FLAGS,
                    sdl2::SDL_GL_CONTEXT_DEBUG_FLAG,
                );
            }

            sdl2::SDL_GL_CreateContext(state().sdl_window())
        };
        gl().gl_context.set(context);
        if context.is_null() {
            return Err("SDL2: Can't activate GL context");
        }

        self.toggle_vsync(video_vsync());

        opengl::create(get_ogl_proc_address_callback, state().get_screen_size())
    }

    /// `VideoDriver_SDL_OpenGL::DestroyContext`.
    #[expect(unsafe_code, reason = "destroys the SDL GL context")]
    fn destroy_context() {
        opengl::destroy();

        let context = gl().gl_context.replace(null_mut());
        if !context.is_null() {
            // SAFETY: `context` was created by `SDL_GL_CreateContext` and is no longer current.
            unsafe { sdl2::SDL_GL_DeleteContext(context) };
        }
    }
}

impl SdlBackend for VideoDriverSdlOpenGL {
    fn name(&self) -> &'static str {
        "sdl-opengl"
    }

    #[expect(
        unsafe_code,
        reason = "calls SDL_GL_SwapWindow during backing store resize"
    )]
    fn allocate_backing_store(&self, w: i32, h: i32, force: bool) -> bool {
        if gl().gl_context.get().is_null() {
            return false;
        }

        if !screen().dst_ptr.is_null() {
            self.release_video_pointer();
        }

        let w = w.max(64);
        let h = h.max(64);
        state().set_dirty_rect(Rect::default());

        let res = opengl::resize(w, h, force);
        // SAFETY: `sdl_window` has the active OpenGL context on the main thread.
        unsafe { sdl2::SDL_GL_SwapWindow(state().sdl_window()) };
        write_field!(screen_address(), dst_ptr, self.get_video_pointer());

        state().with_local_palette(|local| copy_palette(local, true));

        res
    }

    fn get_video_pointer(&self) -> *mut c_void {
        if current_blitter().needs_animation_buffer() {
            gl().anim_buffer.set(opengl::get_anim_buffer().cast());
        }
        opengl::get_video_buffer()
    }

    fn release_video_pointer(&self) {
        let dirty = state().dirty_rect();
        if !gl().anim_buffer.get().is_null() {
            opengl::release_anim_buffer(&dirty);
        }
        opengl::release_video_buffer(&dirty);
        state().set_dirty_rect(Rect::default());
        gl().anim_buffer.set(null_mut());
    }

    fn create_main_window(&self, w: u32, h: u32, flags: u32) -> bool {
        state().create_main_window(w, h, flags | sdl2::SDL_WINDOW_OPENGL)
    }
}

impl GuiTick for VideoDriverSdlOpenGL {
    fn lock_video_buffer(&self) -> bool {
        state().lock_video_buffer(self)
    }

    fn poll_event(&self) -> bool {
        state().poll_event(self)
    }

    fn input_loop(&self) {
        state().input_loop();
    }

    fn populate_system_sprites(&self) {
        opengl::populate_cursor_cache();
    }

    fn check_palette_anim(&self) {
        state().check_palette_anim();
    }

    #[expect(
        unsafe_code,
        reason = "records PFE_VIDEO measurement and swaps the OpenGL window buffer"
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

        let count_dirty = state().with_local_palette(|local| local.count_dirty);
        if count_dirty != 0 {
            let blitter = current_blitter();
            let local_copy = state().with_local_palette(|local| local.clone());
            let first = local_copy.first_dirty.cast_unsigned();
            let count = local_copy.count_dirty.cast_unsigned();

            // Always push a changed palette to OpenGL.
            opengl::update_palette(
                &local_copy.palette[first as usize..(first + count) as usize],
                first,
            );
            if blitter.use_palette_animation() == PaletteAnimation::Blitter {
                blitter.palette_animate(&local_copy);
            }

            state().with_local_palette(|local| local.count_dirty = 0);
        }

        opengl::paint();
        opengl::draw_mouse_cursor();

        // SAFETY: `sdl_window` has the active OpenGL context on the main thread.
        unsafe { sdl2::SDL_GL_SwapWindow(state().sdl_window()) };
    }

    fn unlock_video_buffer(&self) {
        state().unlock_video_buffer(self);
    }
}

impl VideoDriver for VideoDriverSdlOpenGL {
    #[expect(
        unsafe_code,
        reason = "queries SDL window size after creating the GL context"
    )]
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        gl().gl_context.set(null_mut());
        gl().anim_buffer.set(null_mut());

        state().start(self, parm)?;

        if let Err(error) = self.allocate_context() {
            self.stop();
            return Err(Cow::Borrowed(error.as_bytes()));
        }

        opengl::get_driver_name(|renderer, version| {
            let s = state();
            s.push_driver_info(b" (");
            s.push_driver_info(renderer);
            s.push_driver_info(b", ");
            s.push_driver_info(version);
            s.push_driver_info(b")");
        });

        // Now we have a OpenGL context, force a client-size-changed event,
        // so all buffers are allocated correctly.
        let (mut w, mut h) = (0, 0);
        // SAFETY: `sdl_window` is live and `w`, `h` are writable.
        unsafe { sdl2::SDL_GetWindowSize(state().sdl_window(), &raw mut w, &raw mut h) };
        state().client_size_changed(self, w, h, true);
        // We should have a valid screen buffer now. If not, something went wrong and we should abort.
        if screen().dst_ptr.is_null() {
            self.stop();
            return Err(Cow::Borrowed(b"Can't get pointer to screen buffer"));
        }
        // Main loop expects to start with the buffer unmapped.
        self.release_video_pointer();

        Ok(())
    }

    fn stop(&self) {
        Self::destroy_context();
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

    #[expect(unsafe_code, reason = "calls SDL_GL_SetSwapInterval")]
    fn toggle_vsync(&self, vsync: bool) {
        // SAFETY: Active OpenGL context on the main thread.
        unsafe { sdl2::SDL_GL_SetSwapInterval(i32::from(vsync)) };
    }

    fn after_blitter_change(&self) -> bool {
        state().after_blitter_change(self)
    }

    fn claim_mouse_pointer(&self) -> bool {
        SdlVideoState::claim_mouse_pointer()
    }

    fn use_system_cursor(&self) -> bool {
        true
    }

    fn has_anim_buffer(&self) -> bool {
        true
    }

    fn get_anim_buffer(&self) -> *mut u8 {
        gl().anim_buffer.get()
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
        "sdl-opengl"
    }

    fn get_info_string(&self) -> Cow<'_, [u8]> {
        state().driver_info()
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
