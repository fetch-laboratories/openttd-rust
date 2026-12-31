/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Playing music via Allegro (`music/allegro_m.cpp`). [`crate::allegro`] states the contract.

use crate::allegro::allegro_functions;
use crate::base_media_music::MusicSongInfo;
use crate::debug::debug;
use crate::driver::DriverFactory;
use crate::game_state::GameState;
use crate::midifile::reader::get_smf_file;
use crate::music_driver::MusicDriver;
use crate::stdio::c_string;
use std::ffi::{c_char, c_int, c_long, c_void};
use std::ptr::null_mut;

/// `MIDI_NONE`.
const MIDI_NONE: c_int = 0;

allegro_functions! {
    static mut midi_card: c_int;
    /// A `volatile long`, which the library's timer changes.
    static mut midi_pos: c_long;
    fn destroy_midi(midi: *mut c_void);
    fn load_midi(filename: *const c_char) -> *mut c_void;
    fn play_midi(midi: *mut c_void, r#loop: c_int) -> c_int;
    fn set_volume(digi_volume: c_int, midi_volume: c_int);
    fn stop_midi();
}

/// `_midi`: the loaded song.
static MIDI: GameState<*mut c_void> = GameState::new(null_mut());

/// `MusicDriver_Allegro`: Allegro's music player.
struct MusicDriverAllegro;

/// `FMusicDriver_Allegro`: factory for allegro's music player.
pub(crate) fn factory() -> DriverFactory {
    /* If SDL is not compiled in but Allegro is, chances are quite big
     * that Allegro is going to be used. Then favour this sound driver
     * over extmidi because with extmidi we get crashes. */
    let priority = if cfg!(feature = "sdl2") { 2 } else { 9 };
    crate::music_driver::factory(
        priority,
        "allegro",
        "Allegro MIDI Driver",
        &MusicDriverAllegro,
    )
}

/// Destroy the loaded song, if any.
#[expect(unsafe_code, reason = "calls the Allegro library")]
fn destroy_loaded() {
    // SAFETY: The contract; the static holds a song that `load_midi` gave, or null.
    unsafe {
        let midi = *MIDI.get();
        if !midi.is_null() {
            destroy_midi(midi);
        }
    }
}

impl MusicDriver for MusicDriverAllegro {
    #[expect(unsafe_code, reason = "reads a variable of the Allegro library")]
    fn start(&self, _: &[&[u8]]) -> Result<(), &'static str> {
        crate::allegro::install()?;

        /* Okay, there's no soundcard */
        // SAFETY: The contract.
        if unsafe { midi_card } == MIDI_NONE {
            debug!(driver, 0, "allegro: no midi card found");
            return Err("No sound card found");
        }

        Ok(())
    }

    fn stop(&self) {
        destroy_loaded();
        MIDI.put(null_mut());

        crate::allegro::uninstall();
    }

    #[expect(unsafe_code, reason = "calls the Allegro library")]
    fn play_song(&self, song: &MusicSongInfo) {
        let filename = get_smf_file(song);

        destroy_loaded();
        let Some(filename) = filename else {
            MIDI.put(null_mut());
            return;
        };
        let filename = c_string(&filename);
        // SAFETY: The contract; the name is terminated. A song that does not load is null, with
        // which the library stops the music.
        unsafe {
            let midi = load_midi(filename.as_ptr());
            MIDI.put(midi);
            play_midi(midi, 0);
        }
    }

    #[expect(unsafe_code, reason = "calls the Allegro library")]
    fn stop_song(&self) {
        // SAFETY: The contract.
        unsafe { stop_midi() };
    }

    #[expect(unsafe_code, reason = "reads a variable of the Allegro library")]
    fn is_song_playing(&self) -> bool {
        // SAFETY: The library's variable, which its header declares volatile for this use: its timer
        // thread stores the aligned word whole, and offers nothing to synchronize with. Of the reads
        // that Rust has, the compiler leaves the outcome of this one to the machine, as C does.
        unsafe { (&raw const midi_pos).read_volatile() >= 0 }
    }

    #[expect(unsafe_code, reason = "calls the Allegro library")]
    fn set_volume(&self, vol: u8) {
        // SAFETY: The contract.
        unsafe { set_volume(-1, vol.into()) };
    }
}
