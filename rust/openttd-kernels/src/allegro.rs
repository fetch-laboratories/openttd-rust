/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the video, sound and music drivers share of the Allegro library.
//!
//! The feature `allegro` builds this module, and `CMake` sets it where it finds the library.
//!
//! # Contract
//!
//! The main thread starts and stops the drivers while no game thread runs, and the game's side
//! makes every other call under the game-state mutex (except Allegro's X11 close-button callback
//! in [`crate::allegro_v`], which records its request in an atomic counter without touching
//! `GameState`), so one thread at a time calls the library and reaches the statics of the drivers'
//! modules.

use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use std::ffi::{CStr, c_char, c_int};
use std::ptr::null;

/// `SYSTEM_AUTODETECT`.
const SYSTEM_AUTODETECT: c_int = 0;
/// `DIGI_AUTODETECT`.
const DIGI_AUTODETECT: c_int = -1;
/// `MIDI_AUTODETECT`.
const MIDI_AUTODETECT: c_int = -1;
/// `MAKE_VERSION(ALLEGRO_VERSION, ALLEGRO_SUB_VERSION, ALLEGRO_WIP_VERSION)` of the header the
/// game is built with, which `CMake` reads. A check that links nothing has none.
const VERSION: c_int = match c_int::from_str_radix(env!("OPENTTD_ALLEGRO_VERSION"), 10) {
    Ok(version) => version,
    Err(_) => panic!("CMake passes a number"),
};

/// `atexit`, as the library takes it.
type AtExit = extern "C" fn(extern "C" fn()) -> c_int;

/// The library's functions and variables.
macro_rules! allegro_functions {
    ($($functions:tt)*) => {
        #[expect(unsafe_code, reason = "the Allegro library's C functions and variables")]
        unsafe extern "C" {
            $($functions)*
        }
    };
}
pub(crate) use allegro_functions;

allegro_functions! {
    static mut allegro_error: [c_char; 256];
    static allegro_id: c_char;
    fn _install_allegro_version_check(
        system_id: c_int,
        errno_ptr: *mut c_int,
        atexit_ptr: Option<AtExit>,
        version: c_int,
    ) -> c_int;
    fn allegro_exit();
    fn install_sound(digi: c_int, midi: c_int, cfg_path: *const c_char) -> c_int;
}

/// There are multiple modules that might be using Allegro and Allegro can only be initiated once.
static ALLEGRO_INSTANCE_COUNT: GameState<c_int> = GameState::new(0);

/// `allegro_id`: the name and version of the installed library.
#[expect(unsafe_code, reason = "a constant text of the library")]
pub(crate) fn version() -> &'static CStr {
    // SAFETY: The array holds a terminated text, whose first character this declares.
    unsafe { CStr::from_ptr(&raw const allegro_id) }
}

/// `allegro_error`.
#[expect(unsafe_code, reason = "reads the library's string")]
pub(crate) fn last_error() -> Vec<u8> {
    // SAFETY: The module's contract; the library terminates its message.
    unsafe { CStr::from_ptr((&raw const allegro_error).cast()) }
        .to_bytes()
        .to_vec()
}

/// Set up the Allegro core library (without initializing sound) and increment the active driver
/// count.
#[expect(unsafe_code, reason = "calls the Allegro library")]
pub(crate) fn install_core() -> Result<(), &'static str> {
    // SAFETY: The module's contract, and the C runtime's address of `errno`.
    unsafe {
        let instance_count = ALLEGRO_INSTANCE_COUNT.get();
        if *instance_count == 0
            && _install_allegro_version_check(
                SYSTEM_AUTODETECT,
                libc::__errno_location(),
                None,
                VERSION,
            ) != 0
        {
            debug!(
                driver,
                0,
                "allegro: install_allegro failed '{}'",
                Bytes(&last_error())
            );
            return Err("Failed to set up Allegro");
        }
        *instance_count += 1;
    }
    Ok(())
}

/// Set up the library for a driver of sound or music, which counts from then on, and its sound.
#[expect(unsafe_code, reason = "calls the Allegro library")]
pub(crate) fn install() -> Result<(), &'static str> {
    install_core()?;
    // SAFETY: The module's contract.
    unsafe {
        /* Initialise the sound */
        if install_sound(DIGI_AUTODETECT, MIDI_AUTODETECT, null()) != 0 {
            debug!(
                driver,
                0,
                "allegro: install_sound failed '{}'",
                Bytes(&last_error())
            );
            return Err("Failed to set up Allegro sound");
        }
    }
    Ok(())
}

/// Count a driver less, and leave the library with the last.
#[expect(unsafe_code, reason = "calls the Allegro library")]
pub(crate) fn uninstall() {
    // SAFETY: The module's contract.
    unsafe {
        let instance_count = ALLEGRO_INSTANCE_COUNT.get();
        *instance_count -= 1;
        if *instance_count == 0 {
            allegro_exit();
        }
    }
}
