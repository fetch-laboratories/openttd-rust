/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Playing sound via SDL2 (`sound/sdl2_s.cpp`).
//!
//! The feature `sdl2` builds this module, and `CMake` sets it where it finds the library.
//!
//! Safety contract: the calls of the library take no memory of ours but the two records of
//! [`SoundDriver::start`], which they use for the call alone.

use crate::driver::{DriverFactory, get_driver_param_int};
use crate::mixer::{mx_initialize, mx_mix_samples};
use crate::sdl2::{
    AUDIO_S16SYS, AudioSpec, SDL_AUDIO_ALLOW_FREQUENCY_CHANGE, SDL_CloseAudio, SDL_INIT_AUDIO,
    SDL_INIT_EVERYTHING, SDL_Init, SDL_InitSubSystem, SDL_OpenAudioDevice, SDL_PauseAudioDevice,
    SDL_Quit, SDL_QuitSubSystem, SDL_WasInit, get_error,
};
use crate::sound_driver::SoundDriver;
use std::borrow::Cow;
use std::ffi::{c_int, c_void};
use std::ptr::{null, null_mut};

/// `SoundDriver_SDL`: implementation of the SDL sound driver.
struct SoundDriverSdl;

/// `FSoundDriver_SDL`: factory for the SDL sound driver.
pub(crate) fn factory() -> DriverFactory {
    crate::sound_driver::factory(
        5,
        "sdl",
        "SDL Sound Driver (param hz,samples)",
        &SoundDriverSdl,
    )
}

/// Callback that fills the sound buffer. `stream` is the stream to put data into and `len` the
/// length of the stream in bytes.
///
/// # Safety
/// The library calls this on its one audio thread, with a stream of `len` bytes for samples of 16
/// bits.
#[expect(unsafe_code, reason = "fills the buffer that the library lends")]
unsafe extern "C" fn fill_sound_buffer(_: *mut c_void, stream: *mut u8, len: c_int) {
    // SAFETY: This function's contract.
    unsafe { mx_mix_samples(stream.cast(), (len / 4).cast_unsigned()) };
}

impl SoundDriver for SoundDriverSdl {
    #[expect(unsafe_code, reason = "calls the SDL library")]
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "spec.samples, a Uint16, takes an int (sdl2_s.cpp)"
    )]
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        // SAFETY: The module's contract; the error is the library's own string, which lives until
        // its next error.
        unsafe {
            /* Only initialise SDL if the video driver hasn't done it already */
            let mut ret_code = 0;
            if SDL_WasInit(SDL_INIT_EVERYTHING) == 0 {
                ret_code = SDL_Init(SDL_INIT_AUDIO);
            } else if SDL_WasInit(SDL_INIT_AUDIO) == 0 {
                ret_code = SDL_InitSubSystem(SDL_INIT_AUDIO);
            }
            if ret_code == -1 {
                return Err(Cow::Owned(get_error()));
            }
        }

        let spec = AudioSpec {
            freq: get_driver_param_int(parm, b"hz", 44100),
            format: AUDIO_S16SYS,
            channels: 2,
            silence: 0,
            samples: get_driver_param_int(parm, b"samples", 1024) as u16,
            padding: 0,
            size: 0,
            callback: Some(fill_sound_buffer),
            userdata: null_mut(),
        };
        // The library copies the wanted values here before it opens a device. Nothing checks
        // whether one opened, so they also stand where it fails before that.
        let mut spec_actual = spec;
        // SAFETY: The module's contract: two live records, and the default device.
        let dev = unsafe {
            SDL_OpenAudioDevice(
                null(),
                0,
                &raw const spec,
                &raw mut spec_actual,
                SDL_AUDIO_ALLOW_FREQUENCY_CHANGE,
            )
        };
        mx_initialize(spec_actual.freq.cast_unsigned());
        // SAFETY: The module's contract; the library refuses a device that did not open.
        unsafe { SDL_PauseAudioDevice(dev, 0) };
        Ok(())
    }

    #[expect(unsafe_code, reason = "calls the SDL library")]
    fn stop(&self) {
        // SAFETY: The module's contract.
        unsafe {
            SDL_CloseAudio();
            SDL_QuitSubSystem(SDL_INIT_AUDIO);
            if SDL_WasInit(SDL_INIT_EVERYTHING) == 0 {
                SDL_Quit(); // If there's nothing left, quit SDL
            }
        }
    }
}
