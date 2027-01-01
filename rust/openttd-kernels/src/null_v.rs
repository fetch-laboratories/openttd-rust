/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The video driver that doesn't blit (`video/null_v.h`, `video/null_v.cpp`).
//!
//! # Contract
//!
//! Single-threaded: all methods run on the main thread under the driver lifecycle contract of
//! [`crate::driver`].

use crate::debug::debug;
use crate::driver::{
    DriverFactory, cur_resolution_height, cur_resolution_width, get_driver_param_int,
};
use crate::game_state::GameState;
use crate::gfx_func::screen::{screen_address, screen_size_changed};
use crate::raw_field::write_field;
use crate::session::{Outcome, Session};
use crate::settings_type::settings_client;
use crate::video_driver::{DEFAULT_SCREEN_SIZE, VideoDriver, update_auto_resolution};
use std::cell::Cell;

/// The null video driver (`VideoDriver_Null`).
struct VideoDriverNull;

/// `VideoDriver_Null::ticks`: amount of ticks to run.
static TICKS: GameState<Cell<u32>> = GameState::new(Cell::new(0));

/// Static thin-pointer slot for publishing the active driver atomically.
static DRIVER: &dyn VideoDriver = &VideoDriverNull;

/// `FVideoDriver_Null`: factory for the null video driver.
pub(crate) const fn factory() -> DriverFactory {
    crate::video_driver::factory(0, "null", "Null Video Driver", &DRIVER, false)
}

/// The null video driver instance, for fixture wrappers (`native_test_support.rs`).
#[cfg(feature = "native-test-support")]
pub(crate) fn driver() -> &'static dyn VideoDriver {
    &VideoDriverNull
}

/// Access `TICKS`.
#[expect(unsafe_code, reason = "reads the module's serialized tick count")]
fn ticks() -> &'static Cell<u32> {
    // SAFETY: The module's contract: `Cell` permits shared access on the main thread.
    unsafe { &*TICKS.get() }
}

impl VideoDriver for VideoDriverNull {
    #[expect(
        unsafe_code,
        clippy::cast_possible_wrap,
        reason = "stores to `_screen`; the original assigns uint resolution to int screen dimensions"
    )]
    fn start(&self, parm: &[&[u8]]) -> Result<(), std::borrow::Cow<'static, [u8]>> {
        #[cfg(windows)]
        crate::video_driver::disable_msvc_assert_dialog();

        update_auto_resolution(|| DEFAULT_SCREEN_SIZE);

        ticks().set(get_driver_param_int(parm, b"ticks", 1000).cast_unsigned());
        let (width, height) = (cur_resolution_width(), cur_resolution_height());
        let screen = screen_address();
        write_field!(screen, width, width as i32);
        write_field!(screen, pitch, width as i32);
        write_field!(screen, height, height as i32);
        write_field!(screen, dst_ptr, std::ptr::null_mut());
        screen_size_changed();

        // Do not render, nor blit
        debug!(misc, 1, "Forcing blitter 'null'...");
        let _ = crate::blitter::select_blitter(b"null");
        Ok(())
    }

    fn stop(&self) {}

    fn make_dirty(&self, _left: i32, _top: i32, _width: i32, _height: i32) {}

    fn main_loop(&self, session: &Session<'_>) -> Outcome {
        let count = ticks().get();
        for _ in 0..count {
            session.game_loop()?;
            crate::window::mouse::input_loop();
            crate::window::update::update_windows();
        }

        // If requested, make a save just before exit. The normal exit-flow is
        // not triggered from this driver, so we have to do this manually.
        if settings_client().gui.autosave_on_exit.get() {
            crate::saveload::control::do_exit_save();
        }
        Ok(())
    }

    fn change_resolution(&self, _w: i32, _h: i32) -> bool {
        false
    }

    fn toggle_fullscreen(&self, _fullscreen: bool) -> bool {
        false
    }

    fn get_name(&self) -> &'static str {
        "null"
    }

    fn has_gui(&self) -> bool {
        false
    }
}
