/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Playing sound via Allegro (`sound/allegro_s.cpp`).
//!
//! The feature `allegro` builds this module, and `CMake` sets it where it finds the library.
//!
//! Safety contract: the main thread starts and stops the driver while no game thread runs, and
//! the game's side runs its main loop under the game-state mutex, so one thread at a time calls
//! the library and reaches the statics here. A stream is live from `play_audio_stream` to
//! `stop_audio_stream`.

use crate::debug::{Bytes, debug};
use crate::driver::{DriverFactory, get_driver_param_int};
use crate::game_state::GameState;
use crate::mixer::{mx_initialize, mx_mix_samples};
use crate::sound_driver::{SoundDriver, error};
use std::borrow::Cow;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::{null, null_mut};

/// `SYSTEM_AUTODETECT`.
const SYSTEM_AUTODETECT: c_int = 0;
/// `DIGI_AUTODETECT`.
const DIGI_AUTODETECT: c_int = -1;
/// `DIGI_NONE`.
const DIGI_NONE: c_int = 0;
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

allegro_functions! {
    static mut allegro_error: [c_char; 256];
    static allegro_id: c_char;
    static mut digi_card: c_int;
    fn _install_allegro_version_check(
        system_id: c_int,
        errno_ptr: *mut c_int,
        atexit_ptr: Option<AtExit>,
        version: c_int,
    ) -> c_int;
    fn allegro_exit();
    fn free_audio_stream_buffer(stream: *mut c_void);
    fn get_audio_stream_buffer(stream: *mut c_void) -> *mut c_void;
    fn install_sound(digi: c_int, midi: c_int, cfg_path: *const c_char) -> c_int;
    fn play_audio_stream(
        len: c_int,
        bits: c_int,
        stereo: c_int,
        freq: c_int,
        vol: c_int,
        pan: c_int,
    ) -> *mut c_void;
    fn remove_sound();
    fn stop_audio_stream(stream: *mut c_void);
}

/// `allegro_id`: the name and version of the installed library.
#[expect(unsafe_code, reason = "a constant text of the library")]
pub(crate) fn version() -> &'static CStr {
    // SAFETY: The array holds a terminated text, whose first character this declares.
    unsafe { CStr::from_ptr(&raw const allegro_id) }
}

/// The stream we are writing too
static STREAM: GameState<*mut c_void> = GameState::new(null_mut());
/// The number of samples in the buffer
static BUFFER_SIZE: GameState<c_int> = GameState::new(0);
/// There are multiple modules that might be using Allegro and Allegro can only be initiated once.
/// The C++ video and music drivers count here too.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_allegro_instance_count")]
static ALLEGRO_INSTANCE_COUNT: GameState<c_int> = GameState::new(0);

/// `SoundDriver_Allegro`: implementation of the allegro sound driver.
struct SoundDriverAllegro;

/// `FSoundDriver_Allegro`: factory for the allegro sound driver.
pub(crate) fn factory() -> DriverFactory {
    crate::sound_driver::factory(
        4,
        "allegro",
        "Allegro Sound Driver (param hz,samples)",
        &SoundDriverAllegro,
    )
}

/// `allegro_error`.
#[expect(unsafe_code, reason = "reads the library's string")]
fn last_error() -> Vec<u8> {
    // SAFETY: The module's contract; the library terminates its message.
    unsafe { CStr::from_ptr((&raw const allegro_error).cast()) }
        .to_bytes()
        .to_vec()
}

impl SoundDriver for SoundDriverAllegro {
    #[expect(unsafe_code, reason = "fills the buffer that the library lends")]
    fn main_loop(&self) {
        // SAFETY: The module's contract. The buffer holds `BUFFER_SIZE` samples of two channels
        // with 16 bits, and no other thread mixes.
        unsafe {
            let stream = *STREAM.get();
            /* We haven't opened a stream yet */
            if stream.is_null() {
                return;
            }

            let data = get_audio_stream_buffer(stream);
            /* We don't have to fill the stream yet */
            if data.is_null() {
                return;
            }

            /* Mix the samples */
            let buffer_size = *BUFFER_SIZE.get();
            mx_mix_samples(data.cast(), buffer_size.cast_unsigned());

            /* Allegro sound is always unsigned, so we need to correct that */
            let snd = data.cast::<u16>();
            for i in 0..usize::try_from(buffer_size.wrapping_mul(2)).unwrap_or(0) {
                *snd.add(i) ^= 0x8000;
            }

            /* Tell we've filled the stream */
            free_audio_stream_buffer(stream);
        }
    }

    #[expect(unsafe_code, reason = "calls the Allegro library")]
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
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
                return Err(error("Failed to set up Allegro"));
            }
            *instance_count += 1;

            /* Initialise the sound */
            if install_sound(DIGI_AUTODETECT, MIDI_AUTODETECT, null()) != 0 {
                debug!(
                    driver,
                    0,
                    "allegro: install_sound failed '{}'",
                    Bytes(&last_error())
                );
                return Err(error("Failed to set up Allegro sound"));
            }

            /* Okay, there's no soundcard */
            if digi_card == DIGI_NONE {
                debug!(driver, 0, "allegro: no sound card found");
                return Err(error("No sound card found"));
            }

            let hz = get_driver_param_int(parm, b"hz", 44100);
            let buffer_size = get_driver_param_int(parm, b"samples", 1024).wrapping_mul(hz) / 11025;
            *BUFFER_SIZE.get() = buffer_size;
            *STREAM.get() = play_audio_stream(buffer_size, 16, 1, hz, 255, 128);
            mx_initialize(hz.cast_unsigned());
        }
        Ok(())
    }

    #[expect(unsafe_code, reason = "calls the Allegro library")]
    fn stop(&self) {
        // SAFETY: The module's contract.
        unsafe {
            let stream = STREAM.get();
            if !(*stream).is_null() {
                stop_audio_stream(*stream);
                *stream = null_mut();
            }
            remove_sound();

            let instance_count = ALLEGRO_INSTANCE_COUNT.get();
            *instance_count -= 1;
            if *instance_count == 0 {
                allegro_exit();
            }
        }
    }

    fn get_name(&self) -> &'static str {
        "allegro"
    }
}
