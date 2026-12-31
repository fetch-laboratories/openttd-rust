/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Playing sound via Allegro (`sound/allegro_s.cpp`).
//!
//! [`crate::allegro`] states the contract. The game's side runs the driver's main loop. A stream
//! is live from `play_audio_stream` to `stop_audio_stream`.

use crate::allegro::allegro_functions;
use crate::debug::debug;
use crate::driver::{DriverFactory, get_driver_param_int};
use crate::game_state::GameState;
use crate::mixer::{mx_initialize, mx_mix_samples};
use crate::sound_driver::{SoundDriver, error};
use std::borrow::Cow;
use std::ffi::{c_int, c_void};
use std::ptr::null_mut;

/// `DIGI_NONE`.
const DIGI_NONE: c_int = 0;

allegro_functions! {
    static mut digi_card: c_int;
    fn free_audio_stream_buffer(stream: *mut c_void);
    fn get_audio_stream_buffer(stream: *mut c_void) -> *mut c_void;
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

/// The stream we are writing too
static STREAM: GameState<*mut c_void> = GameState::new(null_mut());
/// The number of samples in the buffer
static BUFFER_SIZE: GameState<c_int> = GameState::new(0);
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

impl SoundDriver for SoundDriverAllegro {
    #[expect(unsafe_code, reason = "fills the buffer that the library lends")]
    fn main_loop(&self) {
        // SAFETY: The contract. The buffer holds `BUFFER_SIZE` samples of two channels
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
        crate::allegro::install().map_err(error)?;

        // SAFETY: The contract.
        unsafe {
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
        // SAFETY: The contract.
        unsafe {
            let stream = STREAM.get();
            if !(*stream).is_null() {
                stop_audio_stream(*stream);
                *stream = null_mut();
            }
            remove_sound();
        }
        crate::allegro::uninstall();
    }
}
