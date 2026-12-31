/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base for all music playback (`music/music_driver.hpp`).
//!
//! The state of a Rust driver is in statics of its module. The main thread starts and stops it,
//! and the game's side makes every other call, one at a time; a crash stops it on the thread that
//! crashed. The drivers of Windows are C++ objects until #1521 PR 2b, behind the table of
//! [`crate::driver`].

use crate::base_media_music::MusicSongInfo;
use crate::driver::{DriverFactory, DriverType, Maker, services};
use std::ffi::c_void;

/// `MusicDriver`: driver for all music playback.
pub(crate) trait MusicDriver: Sync {
    /// `Start`: start this driver with the parameters passed to it, or an error message.
    fn start(&self, parm: &[&[u8]]) -> Result<(), &'static str>;

    /// `Stop`: stop this driver.
    fn stop(&self);

    /// `PlaySong`: play a particular song.
    fn play_song(&self, song: &MusicSongInfo);

    /// `StopSong`: stop playing the current song.
    fn stop_song(&self);

    /// `IsSongPlaying`: are we currently playing a song? Returns true if a song is being played.
    fn is_song_playing(&self) -> bool;

    /// `SetVolume`: set the volume, if possible.
    fn set_volume(&self, vol: u8);
}

/// A factory of a music driver.
pub(crate) const fn factory(
    priority: i32,
    name: &'static str,
    description: &'static str,
    driver: &'static dyn MusicDriver,
) -> DriverFactory {
    DriverFactory {
        r#type: DriverType::DT_MUSIC,
        priority,
        name: name.as_bytes(),
        description: description.as_bytes(),
        maker: Maker::Music(driver),
    }
}

/// The factories of the music drivers of Rust that this build has.
pub(crate) fn factories() -> impl Iterator<Item = DriverFactory> {
    [
        #[cfg(feature = "allegro")]
        crate::allegro_m::factory(),
        #[cfg(all(unix, not(openttd_dedicated)))]
        crate::extmidi::factory(),
        #[cfg(feature = "fluidsynth")]
        crate::fluidsynth::factory(),
        crate::null_m::factory(),
    ]
    .into_iter()
}

/// The active music driver.
#[derive(Clone, Copy)]
pub(crate) enum Instance {
    /// One of Rust's.
    Rust(&'static dyn MusicDriver),
    /// A C++ `NativeMusicDriver`, by the address of its `Driver`.
    Native(*mut c_void),
}

impl Instance {
    /// `PlaySong`.
    fn play_song(self, song: &MusicSongInfo) {
        match self {
            Self::Rust(driver) => driver.play_song(song),
            Self::Native(driver) => (services().play_song)(driver, song),
        }
    }

    /// `StopSong`.
    fn stop_song(self) {
        match self {
            Self::Rust(driver) => driver.stop_song(),
            Self::Native(driver) => (services().stop_song)(driver),
        }
    }

    /// `IsSongPlaying`.
    fn is_song_playing(self) -> bool {
        match self {
            Self::Rust(driver) => driver.is_song_playing(),
            Self::Native(driver) => (services().is_song_playing)(driver) != 0,
        }
    }

    /// `SetVolume`.
    pub(crate) fn set_volume(self, vol: u8) {
        match self {
            Self::Rust(driver) => driver.set_volume(vol),
            Self::Native(driver) => (services().set_volume)(driver, vol),
        }
    }
}

/// `MusicDriver::GetInstance()`, where the original follows the pointer without a check.
pub(crate) fn instance() -> Instance {
    crate::driver::active_music_driver().expect("the start of the game selects a music driver")
}

/* Exports for `MusicDriver` of C++ (music_driver.hpp). They retire with its callers: the music
 * window (#1510) and the volume slider of the game options (#1517). */

/// `MusicDriver::PlaySong`.
///
/// # Safety
/// `song` is a live song, which nothing changes meanwhile.
#[expect(unsafe_code, reason = "an export over the caller's song")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_music_driver_play_song(song: *const MusicSongInfo) {
    // SAFETY: This function's contract.
    instance().play_song(unsafe { &*song });
}

/// `MusicDriver::StopSong`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_music_driver_stop_song() {
    instance().stop_song();
}

/// `MusicDriver::IsSongPlaying`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_music_driver_is_song_playing() -> u8 {
    instance().is_song_playing().into()
}

/// `MusicDriver::SetVolume`.
#[expect(unsafe_code, reason = "export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_music_driver_set_volume(vol: u8) {
    instance().set_volume(vol);
}
