/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Playing music via the fluidsynth library (`music/fluidsynth.cpp`).
//!
//! The feature `fluidsynth` builds this module, and `CMake` sets it where it finds the library.
//!
//! # Contract
//!
//! [`MIDI`] guards the library's objects: a handle in it is null or a live object of the library,
//! and only the holder of the lock uses one. The mixer calls [`render_music_stream`] on the sound
//! driver's thread with its own lock held, while [`MusicDriver::start`] takes that lock with this
//! one held. This ends in no deadlock because the callback never waits for the lock.

use crate::base_media_music::MusicSongInfo;
use crate::debug::{Bytes, debug};
use crate::driver::{DriverFactory, get_driver_param};
use crate::fileio_func::scan::exists;
use crate::midifile::reader::get_smf_file;
use crate::mixer::mx_set_music_source;
use crate::music_driver::MusicDriver;
use crate::stdio::c_string;
use std::ffi::{CStr, OsStr, c_char, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::null_mut;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// `FLUID_OK`.
const FLUID_OK: c_int = 0;
/// `FLUID_FAILED`.
const FLUID_FAILED: c_int = -1;
/// `FLUID_PLAYER_PLAYING`.
const FLUID_PLAYER_PLAYING: c_int = 1;
/// `MAX_PATH`, which is `PATH_MAX`.
const MAX_PATH: usize = libc::PATH_MAX as usize;

/// The library's functions.
macro_rules! fluid_functions {
    ($($functions:tt)*) => {
        #[expect(unsafe_code, reason = "the FluidSynth library's C functions")]
        unsafe extern "C" {
            $($functions)*
        }
    };
}

fluid_functions! {
    fn delete_fluid_cmd_handler(handler: *mut c_void);
    fn delete_fluid_player(player: *mut c_void);
    fn delete_fluid_settings(settings: *mut c_void);
    fn delete_fluid_synth(synth: *mut c_void);
    fn fluid_free(ptr: *mut c_void);
    fn fluid_get_sysconf(buf: *mut c_char, len: c_int) -> *mut c_char;
    fn fluid_get_userconf(buf: *mut c_char, len: c_int) -> *mut c_char;
    fn fluid_is_soundfont(filename: *const c_char) -> c_int;
    fn fluid_player_add(player: *mut c_void, midifile: *const c_char) -> c_int;
    fn fluid_player_get_status(player: *mut c_void) -> c_int;
    fn fluid_player_play(player: *mut c_void) -> c_int;
    fn fluid_player_stop(player: *mut c_void) -> c_int;
    fn fluid_settings_dupstr(
        settings: *mut c_void,
        name: *const c_char,
        str: *mut *mut c_char,
    ) -> c_int;
    fn fluid_settings_setint(settings: *mut c_void, name: *const c_char, val: c_int) -> c_int;
    fn fluid_settings_setnum(settings: *mut c_void, name: *const c_char, val: f64) -> c_int;
    fn fluid_source(handler: *mut c_void, filename: *const c_char) -> c_int;
    fn fluid_synth_all_sounds_off(synth: *mut c_void, chan: c_int) -> c_int;
    fn fluid_synth_sfload(
        synth: *mut c_void,
        filename: *const c_char,
        reset_presets: c_int,
    ) -> c_int;
    fn fluid_synth_system_reset(synth: *mut c_void) -> c_int;
    fn fluid_synth_write_s16(
        synth: *mut c_void,
        len: c_int,
        lout: *mut c_void,
        loff: c_int,
        lincr: c_int,
        rout: *mut c_void,
        roff: c_int,
        rincr: c_int,
    ) -> c_int;
    fn new_fluid_cmd_handler2(
        settings: *mut c_void,
        synth: *mut c_void,
        router: *mut c_void,
        player: *mut c_void,
    ) -> *mut c_void;
    fn new_fluid_player(synth: *mut c_void) -> *mut c_void;
    fn new_fluid_settings() -> *mut c_void;
    fn new_fluid_synth(settings: *mut c_void) -> *mut c_void;
}

/// Metadata about the midi we're playing.
struct Midi {
    /// `FluidSynth` settings handle
    settings: *mut c_void,
    /// `FluidSynth` synthesizer handle
    synth: *mut c_void,
    /// `FluidSynth` MIDI player handle
    player: *mut c_void,
}
// SAFETY: The library's objects belong to no thread, and the lock around them lets one use them.
#[expect(unsafe_code, reason = "handles that a lock guards")]
unsafe impl Send for Midi {}

/// `_midi`, with `synth_mutex` around it.
static MIDI: Mutex<Midi> = Mutex::new(Midi {
    settings: null_mut(),
    synth: null_mut(),
    player: null_mut(),
});

/// `std::lock_guard` of `synth_mutex`. A panic aborts, so the lock is never poisoned.
fn lock_midi() -> MutexGuard<'static, Midi> {
    MIDI.lock().unwrap_or_else(PoisonError::into_inner)
}

/// List of sound fonts to try by default.
const DEFAULT_SOUNDFONTS: [&CStr; 6] = [
    /* FluidSynth preferred */
    /* See: https://www.fluidsynth.org/api/settings_synth.html#settings_synth_default-soundfont */
    c"/usr/share/soundfonts/default.sf2",
    /* Debian/Ubuntu preferred */
    /* See: https://bugs.debian.org/cgi-bin/bugreport.cgi?bug=929185 */
    c"/usr/share/sounds/sf3/default-GM.sf3",
    /* OpenSUSE preferred */
    c"/usr/share/sounds/sf2/FluidR3_GM.sf2",
    /* RedHat/Fedora/Arch preferred */
    c"/usr/share/soundfonts/FluidR3_GM.sf2",
    /* Debian/Ubuntu/OpenSUSE alternatives */
    c"/usr/share/sounds/sf2/TimGM6mb.sf2",
    c"/usr/share/sounds/sf2/FluidR3_GS.sf2",
];

/// `MusicDriver_FluidSynth`: music driver making use of `FluidSynth`.
struct MusicDriverFluidSynth;

/// `FMusicDriver_FluidSynth`: factory for the fluidsynth driver.
pub(crate) fn factory() -> DriverFactory {
    crate::music_driver::factory(
        5,
        "fluidsynth",
        "FluidSynth MIDI Driver",
        &MusicDriverFluidSynth,
    )
}

/// `RenderMusicStream`: the mixer's source of music.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original passes the size_t of samples as int"
)]
#[expect(unsafe_code, reason = "has the library fill the mixer's buffer")]
extern "C" fn render_music_stream(buffer: *mut i16, samples: usize) {
    let Ok(midi) = MIDI.try_lock() else {
        return;
    };
    if midi.synth.is_null() || midi.player.is_null() {
        return;
    }
    let buffer = buffer.cast();
    // SAFETY: The contract; the mixer's buffer holds `samples` samples of two channels.
    unsafe {
        fluid_synth_write_s16(midi.synth, samples as c_int, buffer, 0, 2, buffer, 1, 2);
    }
}

/// The text of a string that the library lends, up to the caller's next use of its buffer; `None`
/// where it gives none.
///
/// # Safety
/// `text` is null, or a terminated string that lives as long as the result.
#[expect(unsafe_code, reason = "views a string of the library")]
unsafe fn text<'a>(text: *const c_char) -> Option<&'a CStr> {
    // SAFETY: This function's contract.
    (!text.is_null()).then(|| unsafe { CStr::from_ptr(text) })
}

/// `load_and_execute_config_file`. The library knows no file of a user without a home folder, on
/// which the original crashes; here such a file does not exist.
#[expect(unsafe_code, reason = "calls the FluidSynth library")]
fn load_and_execute_config_file(cmd_handler: *mut c_void, config_file: Option<&CStr>) {
    let name = config_file.unwrap_or_default().to_bytes();
    match config_file {
        Some(config_file) if exists(Path::new(OsStr::from_bytes(name))) => {
            debug!(
                driver,
                2,
                "Fluidsynth: Attempting to load config file '{}'",
                Bytes(name)
            );
            // SAFETY: The caller's live handler, and a terminated name.
            if unsafe { fluid_source(cmd_handler, config_file.as_ptr()) } < 0 {
                debug!(
                    driver,
                    0,
                    "Fluidsynth: Failed to execute command configuration file '{}'",
                    Bytes(name)
                );
            }
        }
        _ => debug!(
            driver,
            1,
            "Fluidsynth: Failed to load config file '{}' - file doesn't exist",
            Bytes(name)
        ),
    }
}

/// Whether the file is there and is a sound font.
#[expect(unsafe_code, reason = "calls the FluidSynth library")]
fn is_soundfont(name: &CStr) -> bool {
    let path = Path::new(OsStr::from_bytes(name.to_bytes()));
    // SAFETY: A terminated name.
    exists(path) && unsafe { fluid_is_soundfont(name.as_ptr()) } != 0
}

/// Load the sound font that the library or, failing that, our own list names. Returns its
/// identifier, or `FLUID_FAILED`.
#[expect(unsafe_code, reason = "calls the FluidSynth library")]
fn load_default_soundfont(midi: &Midi) -> c_int {
    let mut sfont_id = FLUID_FAILED;

    /* Try loading the default soundfont registered with FluidSynth. */
    let mut default_soundfont = null_mut();
    // SAFETY: The contract; the library gives a string that is the caller's to free, or none.
    unsafe {
        fluid_settings_dupstr(
            midi.settings,
            c"synth.default-soundfont".as_ptr(),
            &raw mut default_soundfont,
        );
        if text(default_soundfont).is_some_and(is_soundfont) {
            sfont_id = fluid_synth_sfload(midi.synth, default_soundfont, 1);
        }
        fluid_free(default_soundfont.cast());
    }

    /* If no default soundfont found, try our own list. */
    if sfont_id == FLUID_FAILED {
        for soundfont in DEFAULT_SOUNDFONTS {
            if !is_soundfont(soundfont) {
                continue;
            }
            // SAFETY: The contract, and a terminated name.
            sfont_id = unsafe { fluid_synth_sfload(midi.synth, soundfont.as_ptr(), 1) };
            if sfont_id != FLUID_FAILED {
                break;
            }
        }
    }
    sfont_id
}

impl MusicDriver for MusicDriverFluidSynth {
    #[expect(unsafe_code, reason = "calls the FluidSynth library")]
    fn start(&self, parm: &[&[u8]]) -> Result<(), &'static str> {
        let mut midi = lock_midi();

        let sfont_name = get_driver_param(parm, b"soundfont");

        debug!(
            driver,
            1,
            "Fluidsynth: sf {}",
            Bytes(sfont_name.unwrap_or(b"(null)"))
        );

        // SAFETY: The contract; each handle is used once it is known not to be null, and the
        // buffer outlives the names in it.
        unsafe {
            /* Create the settings. */
            midi.settings = new_fluid_settings();
            if midi.settings.is_null() {
                return Err("Could not create midi settings");
            }

            /* Read config file(s) */
            let cmd_handler =
                new_fluid_cmd_handler2(midi.settings, null_mut(), null_mut(), null_mut());
            if cmd_handler.is_null() {
                return Err("Failed to create the early command handler");
            }

            let mut buf: [c_char; MAX_PATH] = [0; MAX_PATH];
            let config_file = fluid_get_sysconf(buf.as_mut_ptr(), libc::PATH_MAX); // system-wide config file
            load_and_execute_config_file(cmd_handler, text(config_file));
            let config_file = fluid_get_userconf(buf.as_mut_ptr(), libc::PATH_MAX); // user config file (potentially overrides system)
            load_and_execute_config_file(cmd_handler, text(config_file));

            delete_fluid_cmd_handler(cmd_handler);

            /* Don't try to lock sample data in memory, OTTD usually does not run with privileges allowing that */
            fluid_settings_setint(midi.settings, c"synth.lock-memory".as_ptr(), 0);

            /* Install the music render routine and set up the samplerate */
            let samplerate = mx_set_music_source(Some(render_music_stream));
            fluid_settings_setnum(
                midi.settings,
                c"synth.sample-rate".as_ptr(),
                samplerate.into(),
            );
            debug!(driver, 1, "Fluidsynth: samplerate {samplerate}");

            /* Create the synthesizer. */
            midi.synth = new_fluid_synth(midi.settings);
            if midi.synth.is_null() {
                return Err("Could not open synth");
            }

            /* Load a SoundFont and reset presets (so that new instruments
             * get used from the SoundFont) */
            if let Some(name) = sfont_name {
                let name = c_string(name);
                if fluid_synth_sfload(midi.synth, name.as_ptr(), 1) == FLUID_FAILED {
                    return Err("Could not open sound font");
                }
            } else if load_default_soundfont(&midi) == FLUID_FAILED {
                return Err("Could not open any sound font");
            }
        }

        midi.player = null_mut();

        Ok(())
    }

    #[expect(unsafe_code, reason = "calls the FluidSynth library")]
    fn stop(&self) {
        mx_set_music_source(None);

        let mut midi = lock_midi();

        // SAFETY: The contract; each handle is taken out as its object goes.
        unsafe {
            if !midi.player.is_null() {
                delete_fluid_player(midi.player);
            }
            midi.player = null_mut();

            if !midi.synth.is_null() {
                delete_fluid_synth(midi.synth);
            }
            midi.synth = null_mut();

            if !midi.settings.is_null() {
                delete_fluid_settings(midi.settings);
            }
            midi.settings = null_mut();
        }
    }

    #[expect(unsafe_code, reason = "calls the FluidSynth library")]
    fn play_song(&self, song: &MusicSongInfo) {
        let filename = get_smf_file(song);

        self.stop_song();

        let Some(filename) = filename else {
            return;
        };
        let filename = c_string(&filename);

        let mut midi = lock_midi();

        // SAFETY: The contract, and a terminated name.
        unsafe {
            midi.player = new_fluid_player(midi.synth);
            if midi.player.is_null() {
                debug!(driver, 0, "Could not create midi player");
                return;
            }

            if fluid_player_add(midi.player, filename.as_ptr()) != FLUID_OK {
                debug!(driver, 0, "Could not open music file");
                delete_fluid_player(midi.player);
                midi.player = null_mut();
                return;
            }
            if fluid_player_play(midi.player) != FLUID_OK {
                debug!(driver, 0, "Could not start midi player");
                delete_fluid_player(midi.player);
                midi.player = null_mut();
            }
        }
    }

    #[expect(unsafe_code, reason = "calls the FluidSynth library")]
    fn stop_song(&self) {
        let mut midi = lock_midi();

        if midi.player.is_null() {
            return;
        }

        // SAFETY: The contract; a player is made of a synthesizer.
        unsafe {
            fluid_player_stop(midi.player);
            /* No fluid_player_join needed */
            delete_fluid_player(midi.player);
            fluid_synth_system_reset(midi.synth);
            fluid_synth_all_sounds_off(midi.synth, -1);
        }
        midi.player = null_mut();
    }

    #[expect(unsafe_code, reason = "calls the FluidSynth library")]
    fn is_song_playing(&self) -> bool {
        let midi = lock_midi();
        if midi.player.is_null() {
            return false;
        }

        // SAFETY: The contract.
        unsafe { fluid_player_get_status(midi.player) == FLUID_PLAYER_PLAYING }
    }

    #[expect(unsafe_code, reason = "calls the FluidSynth library")]
    fn set_volume(&self, vol: u8) {
        let midi = lock_midi();
        if midi.settings.is_null() {
            return;
        }

        /* Allowed range of synth.gain is 0.0 to 10.0 */
        /* fluidsynth's default gain is 0.2, so use this as "full
         * volume". Set gain using OpenTTD's volume, as a number between 0
         * and 0.2. */
        let gain = f64::from(vol) / (128.0 * 5.0);
        // SAFETY: The contract, and a terminated name.
        if unsafe { fluid_settings_setnum(midi.settings, c"synth.gain".as_ptr(), gain) } != FLUID_OK
        {
            debug!(driver, 0, "Could not set volume");
        }
    }
}
