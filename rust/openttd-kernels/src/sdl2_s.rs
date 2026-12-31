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
use crate::sound_driver::SoundDriver;
use std::borrow::Cow;
use std::ffi::{CStr, c_char, c_int, c_void};
use std::ptr::{null, null_mut};

/// `SDL_INIT_AUDIO`.
const SDL_INIT_AUDIO: u32 = 0x10;
/// `SDL_INIT_EVERYTHING`.
const SDL_INIT_EVERYTHING: u32 = 0xF231;
/// `AUDIO_S16SYS`.
const AUDIO_S16SYS: u16 = if cfg!(target_endian = "little") {
    0x8010
} else {
    0x9010
};
/// `SDL_AUDIO_ALLOW_FREQUENCY_CHANGE`.
const SDL_AUDIO_ALLOW_FREQUENCY_CHANGE: c_int = 1;

/// `SDL_AudioCallback`.
type AudioCallback = unsafe extern "C" fn(*mut c_void, *mut u8, c_int);

/// `SDL_AudioSpec`.
#[repr(C)]
#[derive(Clone, Copy)]
struct AudioSpec {
    freq: c_int,
    format: u16,
    channels: u8,
    silence: u8,
    samples: u16,
    padding: u16,
    size: u32,
    callback: Option<AudioCallback>,
    userdata: *mut c_void,
}

// `services_constants.cpp` checks the same numbers against the library's header.
#[cfg(target_pointer_width = "64")]
const _: [(); 1] = [(); (size_of::<AudioSpec>() == 32
    && std::mem::offset_of!(AudioSpec, freq) == 0
    && std::mem::offset_of!(AudioSpec, format) == 4
    && std::mem::offset_of!(AudioSpec, channels) == 6
    && std::mem::offset_of!(AudioSpec, samples) == 8
    && std::mem::offset_of!(AudioSpec, size) == 12
    && std::mem::offset_of!(AudioSpec, callback) == 16
    && std::mem::offset_of!(AudioSpec, userdata) == 24) as usize];

/// The library's functions.
macro_rules! sdl_functions {
    ($($functions:tt)*) => {
        #[expect(unsafe_code, reason = "the SDL library's C functions")]
        unsafe extern "C" {
            $($functions)*
        }
    };
}

sdl_functions! {
    fn SDL_CloseAudio();
    fn SDL_GetError() -> *const c_char;
    fn SDL_GetVersion(ver: *mut [u8; 3]);
    fn SDL_Init(flags: u32) -> c_int;
    fn SDL_InitSubSystem(flags: u32) -> c_int;
    fn SDL_OpenAudioDevice(
        device: *const c_char,
        iscapture: c_int,
        desired: *const AudioSpec,
        obtained: *mut AudioSpec,
        allowed_changes: c_int,
    ) -> u32;
    fn SDL_PauseAudioDevice(dev: u32, pause_on: c_int);
    fn SDL_Quit();
    fn SDL_QuitSubSystem(flags: u32);
    fn SDL_WasInit(flags: u32) -> u32;
}

/// `SDL_GetVersion`: the version of the installed library, the members of `SDL_version`.
#[expect(unsafe_code, reason = "an SDL call over a local record")]
pub(crate) fn version() -> [u8; 3] {
    let mut sdl2_v = [0; 3];
    // SAFETY: The record is three bytes, which the call fills.
    unsafe { SDL_GetVersion(&raw mut sdl2_v) };
    sdl2_v
}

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
                let error = CStr::from_ptr(SDL_GetError());
                return Err(Cow::Owned(error.to_bytes().to_vec()));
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

    fn get_name(&self) -> &'static str {
        "sdl"
    }
}
