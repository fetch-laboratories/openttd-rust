/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Generic functions for replacing base music data (`base_media_music.h`). The bodies are in
//! [`crate::music`]; [`crate::base_media_base`] states the contract.

use crate::base_media_base::BaseSet;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;

/// Maximum number of songs in the 'class' playlists.
pub const NUM_SONGS_CLASS: usize = 10;
/// Number of classes for songs
const NUM_SONG_CLASSES: usize = 3;
/// Maximum number of songs in the full playlist; theme song + the classes
pub const NUM_SONGS_AVAILABLE: usize = 1 + NUM_SONG_CLASSES * NUM_SONGS_CLASS;
/// Maximum number of songs in the (custom) playlist
pub const NUM_SONGS_PLAYLIST: usize = 32;

/// `MusicTrackType`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MusicTrackType(u8);
impl MusicTrackType {
    /// Standard MIDI file
    pub const MTT_STANDARDMIDI: Self = Self(0);
    /// MPS GM driver MIDI format (contained in a CAT file)
    pub const MTT_MPSMIDI: Self = Self(1);
}

/// `BaseMusic::ini_set`: the set as saved in the config file.
pub(crate) static BASE_MUSIC_INI_SET: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// `BaseMusic::ini_set = name`.
#[expect(
    unsafe_code,
    reason = "assigns the serialized static under the module contract"
)]
pub(crate) fn set_ini_set(name: &[u8]) {
    // SAFETY: The static's contract, and `name` is live for the call.
    unsafe { NativeVec::assign(BASE_MUSIC_INI_SET.get(), name.as_ptr(), name.len()) };
}

crate::abi::shared_records! {
    fn abi_record;
    /// `MusicSongInfo`: metadata about a music track. C++ copies one with its views of the
    /// texts, which live as long as the set does.
    #[derive(Debug)]
    "MusicSongInfo" ["base_media_music"] => pub struct MusicSongInfo {
        /// name of song displayed in UI
        pub songname: NativeVec<u8> => "RustVector<uint8_t>",
        /// file on disk containing song (when used in `MusicSet` class)
        pub filename: NativeVec<u8> => "RustVector<uint8_t>",
        /// entry index in CAT file, for `filetype == MTT_MPSMIDI`
        pub cat_index: i32,
        /// MIDI ticks to skip over in beginning
        pub override_start: i32,
        /// MIDI tick to end the song at (0 if no override)
        pub override_end: i32,
        /// track number of song displayed in UI
        pub tracknr: u8,
        /// decoder required for song file
        pub filetype: MusicTrackType => "MusicTrackType",
        /// song should play in a tight loop if possible, never ending
        pub r#loop: bool,
    }
    /// `MusicSet`: all data of a music set.
    #[derive(Debug)]
    "OpenTTDMusicSet" ["base_media_music"] => pub struct MusicSet {
        /// `BaseSet<MusicSet>`.
        pub base: BaseSet => "OpenTTDBaseSet",
        /// Data about individual songs in set.
        pub songinfo: [MusicSongInfo; NUM_SONGS_AVAILABLE],
        /// Number of valid songs in set.
        pub num_available: u8,
    }
}

impl Clone for MusicSongInfo {
    fn clone(&self) -> Self {
        Self {
            songname: self.songname.clone(),
            filename: self.filename.clone(),
            cat_index: self.cat_index,
            override_start: self.override_start,
            override_end: self.override_end,
            tracknr: self.tracknr,
            filetype: self.filetype,
            r#loop: self.r#loop,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.songname.clone_from(&source.songname);
        self.filename.clone_from(&source.filename);
        self.cat_index = source.cat_index;
        self.override_start = source.override_start;
        self.override_end = source.override_end;
        self.tracknr = source.tracknr;
        self.filetype = source.filetype;
        self.r#loop = source.r#loop;
    }
}

impl MusicSongInfo {
    /// A song about which nothing is known yet.
    pub(crate) const fn new() -> Self {
        Self {
            songname: NativeVec::new(),
            filename: NativeVec::new(),
            cat_index: 0,
            override_start: 0,
            override_end: 0,
            tracknr: 0,
            filetype: MusicTrackType::MTT_STANDARDMIDI,
            r#loop: false,
        }
    }
}
