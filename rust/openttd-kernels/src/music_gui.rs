/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Music playback state and playlist management (`MusicSystem`, `MusicLoop`, `ChangeMusicSet`,
//! `InitializeMusic` from `music_gui.cpp`).
//!
//! Safety contract: every entry runs under the game-state mutex or during single-threaded
//! startup, serializing access to `_music`. `RefCell` enforces same-thread non-reentrant
//! borrowing dynamically so safe callbacks cannot alias `&MusicSystem` with `&mut MusicSystem`.

use crate::base_media_base::{BaseSetKind, Set};
use crate::base_media_func::base_set;
use crate::base_media_music::{
    MusicSet, MusicSongInfo, MusicTrackType, NUM_SONGS_AVAILABLE, NUM_SONGS_CLASS,
    NUM_SONGS_PLAYLIST, set_ini_set,
};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::music_driver;
use crate::openttd::GameMode;
use crate::random_func::interactive_random;
use crate::services_assert::native_assert;
use crate::session::game_mode;
use crate::settings_type::{MusicSettings, settings_client};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber, WindowNumberEnum};
use std::cell::RefCell;

/// `MusicSystem::PlaylistChoices`: available music playlists.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct PlaylistChoices(u8);
crate::enum_type::impl_underlying!(PlaylistChoices, u8; to_underlying, from_underlying);
impl PlaylistChoices {
    /// All tracks (excluding theme).
    pub const PLCH_ALLMUSIC: Self = Self(0);
    /// Old style tracks.
    pub const PLCH_OLDSTYLE: Self = Self(1);
    /// New style tracks.
    pub const PLCH_NEWSTYLE: Self = Self(2);
    /// Ezy Street tracks.
    pub const PLCH_EZYSTREET: Self = Self(3);
    /// User-defined custom playlist 1.
    pub const PLCH_CUSTOM1: Self = Self(4);
    /// User-defined custom playlist 2.
    pub const PLCH_CUSTOM2: Self = Self(5);
    /// Intro menu theme song only.
    pub const PLCH_THEMEONLY: Self = Self(6);
    /// End sentinel (`PLCH_MAX`).
    pub const PLCH_MAX: Self = Self(7);
}

/// Number of entries in `MusicSystem::standard_playlists`.
const PLAYLIST_COUNT: usize = PlaylistChoices::PLCH_MAX.to_underlying() as usize;

/// `MusicSystem::PlaylistEntry`: a song entry in a playlist and its index in the music set.
#[derive(Debug)]
pub struct PlaylistEntry {
    /// Metadata about the music track.
    pub song: MusicSongInfo,
    /// Index of song in set (`set_index`).
    pub set_index: usize,
}

impl Clone for PlaylistEntry {
    fn clone(&self) -> Self {
        Self {
            song: self.song.clone(),
            set_index: self.set_index,
        }
    }

    fn clone_from(&mut self, source: &Self) {
        self.song.clone_from(&source.song);
        self.set_index = source.set_index;
    }
}

/// Scalar metadata preserved from a moved-from tail entry when `PlaylistRemove` leaves
/// `playlist_position == active_playlist.len()`, avoiding any string allocation on remove.
#[derive(Clone, Copy)]
struct StaleEntryMeta {
    cat_index: i32,
    override_start: i32,
    override_end: i32,
    tracknr: u8,
    filetype: MusicTrackType,
    r#loop: bool,
    set_index: usize,
}

impl StaleEntryMeta {
    /// Snapshot the scalar fields of `entry` without touching its string buffers.
    const fn from_entry(entry: &PlaylistEntry) -> Self {
        Self {
            cat_index: entry.song.cat_index,
            override_start: entry.song.override_start,
            override_end: entry.song.override_end,
            tracknr: entry.song.tracknr,
            filetype: entry.song.filetype,
            r#loop: entry.song.r#loop,
            set_index: entry.set_index,
        }
    }

    /// Reconstruct the moved-from display entry with empty string buffers.
    const fn into_entry(self) -> PlaylistEntry {
        PlaylistEntry {
            song: MusicSongInfo {
                songname: NativeVec::new(),
                filename: NativeVec::new(),
                cat_index: self.cat_index,
                override_start: self.override_start,
                override_end: self.override_end,
                tracknr: self.tracknr,
                filetype: self.filetype,
                r#loop: self.r#loop,
            },
            set_index: self.set_index,
        }
    }
}

impl PlaylistEntry {
    /// Construct a playlist entry from `set.songinfo[set_index]`.
    fn from_set(set: &MusicSet, set_index: usize) -> Self {
        Self {
            song: set.songinfo[set_index].clone(),
            set_index,
        }
    }

    /// `PlaylistEntry::IsValid`: whether the entry names a song.
    #[must_use]
    fn is_valid(&self) -> bool {
        !self.song.songname.is_empty()
    }
}

/// `MusicSystem`: playlists and playback state (`_music`).
struct MusicSystem {
    /// Current play order of songs, including any shuffle.
    active_playlist: Vec<PlaylistEntry>,
    /// All songs in current music set, in set order.
    music_set: Vec<PlaylistEntry>,
    /// Currently selected playlist.
    selected_playlist: PlaylistChoices,
    /// Current position in `active_playlist`.
    playlist_position: i32,
    /// Unshuffled song lists for each [`PlaylistChoices`] entry.
    standard_playlists: [Vec<PlaylistEntry>; PLAYLIST_COUNT],
    /// Moved-from tail slot exposed when `PlaylistRemove` leaves `playlist_position` at
    /// `active_playlist.len()`, preserving the pinned `std::vector::erase` display state safely.
    stale_current: Option<StaleEntryMeta>,
}

impl MusicSystem {
    /// Initial empty music system (`MusicSystem _music;`).
    const fn new() -> Self {
        Self {
            active_playlist: Vec::new(),
            music_set: Vec::new(),
            selected_playlist: PlaylistChoices::PLCH_ALLMUSIC,
            playlist_position: 0,
            standard_playlists: [const { Vec::new() }; PLAYLIST_COUNT],
            stale_current: None,
        }
    }

    /// `MusicSystem::BuildPlaylists`: rebuild all playlists for the given music set and settings.
    fn build_playlists(&mut self, set: &MusicSet, settings: &MusicSettings) {
        // Clear current playlists
        for playlist in &mut self.standard_playlists {
            playlist.clear();
        }
        self.music_set.clear();
        self.stale_current = None;

        // Build standard playlists, and a list of available music
        for i in 0..NUM_SONGS_AVAILABLE {
            let entry = PlaylistEntry::from_set(set, i);
            if !entry.is_valid() {
                continue;
            }

            self.music_set.push(entry.clone());

            // Add theme song to theme-only playlist
            if i == 0 {
                self.standard_playlists
                    [usize::from(PlaylistChoices::PLCH_THEMEONLY.to_underlying())]
                .push(entry);
            } else {
                // Don't add the theme song to standard playlists
                self.standard_playlists
                    [usize::from(PlaylistChoices::PLCH_ALLMUSIC.to_underlying())]
                .push(entry.clone());
                let theme = (i - 1) / NUM_SONGS_CLASS;
                self.standard_playlists
                    [usize::from(PlaylistChoices::PLCH_OLDSTYLE.to_underlying()) + theme]
                    .push(entry);
            }
        }

        // Load custom playlists
        // Song index offsets are 1-based, zero indicates invalid/end-of-list value
        for i in 0..NUM_SONGS_PLAYLIST {
            let custom1 = usize::from(settings.custom_1[i].get());
            if custom1 > 0 && custom1 <= NUM_SONGS_AVAILABLE {
                let entry = PlaylistEntry::from_set(set, custom1 - 1);
                if entry.is_valid() {
                    self.standard_playlists
                        [usize::from(PlaylistChoices::PLCH_CUSTOM1.to_underlying())]
                    .push(entry);
                }
            }
            let custom2 = usize::from(settings.custom_2[i].get());
            if custom2 > 0 && custom2 <= NUM_SONGS_AVAILABLE {
                let entry = PlaylistEntry::from_set(set, custom2 - 1);
                if entry.is_valid() {
                    self.standard_playlists
                        [usize::from(PlaylistChoices::PLCH_CUSTOM2.to_underlying())]
                    .push(entry);
                }
            }
        }
    }

    /// `MusicSystem::SetPositionBySetIndex`: set playlist position by set index.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "active_playlist holds at most NUM_SONGS_PLAYLIST (32) songs"
    )]
    fn set_position_by_set_index(&mut self, set_index: usize) {
        if let Some(pos) = self
            .active_playlist
            .iter()
            .position(|entry| entry.set_index == set_index)
        {
            self.playlist_position = pos as i32;
        }
    }

    /// `MusicSystem::GetSetIndex`: get set index from current playlist position, or `usize::MAX`
    /// if nothing is selected.
    fn get_set_index(&self) -> usize {
        usize::try_from(self.playlist_position)
            .ok()
            .and_then(|pos| self.active_playlist.get(pos))
            .map_or(usize::MAX, |entry| entry.set_index)
    }

    /// `MusicSystem::Shuffle` state mutation (without settings/window side effects).
    fn shuffle_with(&mut self, mut next_random: impl FnMut() -> u32) {
        let set_index = self.get_set_index();
        self.active_playlist.clone_from(
            &self.standard_playlists[usize::from(self.selected_playlist.to_underlying())],
        );
        let len = self.active_playlist.len();
        for i in 0..len {
            let shuffle_index = (next_random() as usize) % (len - i);
            self.active_playlist.swap(i, i + shuffle_index);
        }
        self.set_position_by_set_index(set_index);
    }

    /// `MusicSystem::Unshuffle` state mutation (without settings/window side effects).
    fn unshuffle_inner(&mut self) {
        let set_index = self.get_set_index();
        self.active_playlist.clone_from(
            &self.standard_playlists[usize::from(self.selected_playlist.to_underlying())],
        );
        self.set_position_by_set_index(set_index);
    }

    /// `MusicSystem::IsCustomPlaylist`: is one of the custom playlists selected?
    fn is_custom_playlist(&self) -> bool {
        self.selected_playlist == PlaylistChoices::PLCH_CUSTOM1
            || self.selected_playlist == PlaylistChoices::PLCH_CUSTOM2
    }

    /// `MusicSystem::PlaylistAdd` state mutation.
    ///
    /// Returns `Some(should_play)` if a song was added, or `None` if nothing changed.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "active_playlist holds at most NUM_SONGS_PLAYLIST (32) songs"
    )]
    fn playlist_add_with(
        &mut self,
        song_index: usize,
        playing: bool,
        shuffle: bool,
        mut next_random: impl FnMut() -> u32,
    ) -> Option<bool> {
        if !self.is_custom_playlist() {
            return None;
        }

        // Pick out song from the music set
        let entry = self.music_set.get(song_index)?.clone();

        // Check for maximum length
        let pl = usize::from(self.selected_playlist.to_underlying());
        if self.standard_playlists[pl].len() >= NUM_SONGS_PLAYLIST {
            return None;
        }

        // Add it to the appropriate playlist, and the display
        self.standard_playlists[pl].push(entry.clone());

        // Add it to the active playlist, if playback is shuffled select a random position to add at
        let mut should_play = false;
        if self.active_playlist.is_empty() {
            self.active_playlist.push(entry);
            should_play = playing && !self.active_playlist.is_empty();
        } else if shuffle {
            // Generate a random position between 0 and n (inclusive, new length) to insert at
            let maxpos = self.active_playlist.len() + 1;
            let newpos = (next_random() as usize) % maxpos;
            self.active_playlist.insert(newpos, entry);
            // Make sure to shift up the current playback position if the song was inserted before it
            if (newpos as i32) <= self.playlist_position {
                self.playlist_position += 1;
            }
        } else {
            self.active_playlist.push(entry);
        }

        if usize::try_from(self.playlist_position).is_ok_and(|pos| pos < self.active_playlist.len())
        {
            self.stale_current = None;
        }

        Some(should_play)
    }

    /// `MusicSystem::PlaylistRemove` state mutation.
    ///
    /// Returns `Some(should_play)` if the song was removed from both playlists, or `None` on
    /// early return.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "standard_playlists holds at most NUM_SONGS_PLAYLIST (32) songs"
    )]
    fn playlist_remove_inner(
        &mut self,
        song_index: usize,
        playing: bool,
        shuffle: bool,
    ) -> Option<bool> {
        if !self.is_custom_playlist() {
            return None;
        }

        if song_index >= self.active_playlist.len() {
            return None;
        }

        // Capture only the scalar tail metadata before removal (zero string clones) so that if
        // `playlist_position` stays at the old last index (`active_playlist.len()`),
        // `current_song` safely matches pinned 15.3's moved-from slot.
        let tail_meta = self.active_playlist.last().map(StaleEntryMeta::from_entry);
        let song = self.active_playlist.remove(song_index);
        if self.active_playlist.is_empty()
            || usize::try_from(self.playlist_position)
                .is_ok_and(|pos| pos < self.active_playlist.len())
        {
            self.stale_current = None;
        } else if usize::try_from(self.playlist_position)
            .is_ok_and(|pos| pos == self.active_playlist.len())
        {
            self.stale_current = tail_meta;
        }

        let pl = usize::from(self.selected_playlist.to_underlying());
        let playlist = &mut self.standard_playlists[pl];
        let pos = if shuffle {
            // Playlist is shuffled, so remove the first instance.
            playlist.iter().position(|s| {
                s.song.filename.as_slice() == song.song.filename.as_slice()
                    && s.song.cat_index == song.song.cat_index
            })
        } else if song_index < playlist.len() {
            // Not shuffled, we can remove the entry directly.
            Some(song_index)
        } else {
            None
        }?;

        playlist.remove(pos);

        // If it's the current song restart playback.
        let is_playing = playing && !self.active_playlist.is_empty();
        Some(is_playing && (pos as i32) == self.playlist_position)
    }

    /// `MusicSystem::ChangePlaylistPosition`: change playlist position pointer by the given
    /// offset, making sure to keep it within valid range. If the playlist is empty, position is
    /// always set to 0.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "active_playlist holds at most NUM_SONGS_PLAYLIST (32) songs"
    )]
    fn change_playlist_position(&mut self, ofs: i32) {
        self.stale_current = None;
        if self.active_playlist.is_empty() {
            self.playlist_position = 0;
        } else {
            let len = self.active_playlist.len() as i32;
            self.playlist_position = self.playlist_position.wrapping_add(ofs);
            while self.playlist_position >= len {
                self.playlist_position -= len;
            }
            while self.playlist_position < 0 {
                self.playlist_position += len;
            }
        }
    }

    /// `MusicSystem::SaveCustomPlaylist`: save a custom playlist to settings after modification.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "set_index is in 0..NUM_SONGS_AVAILABLE (31), so set_index + 1 fits in u8"
    )]
    fn save_custom_playlist(&self, pl: PlaylistChoices, settings: &MusicSettings) {
        let settings_pl = if pl == PlaylistChoices::PLCH_CUSTOM1 {
            &settings.custom_1
        } else if pl == PlaylistChoices::PLCH_CUSTOM2 {
            &settings.custom_2
        } else {
            return;
        };

        for slot in &settings_pl[..NUM_SONGS_PLAYLIST] {
            slot.set(0);
        }

        for (num, song) in self.standard_playlists[usize::from(pl.to_underlying())]
            .iter()
            .enumerate()
        {
            // Music set indices in the settings playlist are 1-based, 0 means unused slot
            settings_pl[num].set((song.set_index as u8) + 1);
        }
    }
    /// Safe lookup for `MusicSystem::GetCurrentSong` when playing.
    fn current_entry(&self) -> Option<PlaylistEntry> {
        usize::try_from(self.playlist_position)
            .ok()
            .and_then(|pos| self.active_playlist.get(pos))
            .cloned()
            .or_else(|| self.stale_current.map(StaleEntryMeta::into_entry))
    }
}

/// Process-wide music playback state (`_music`). `RefCell` enforces non-reentrant borrowing on
/// the game thread so safe closures cannot alias `&MusicSystem` with `&mut MusicSystem`.
static MUSIC: GameState<RefCell<MusicSystem>> = GameState::new(RefCell::new(MusicSystem::new()));

/// Borrow [`MUSIC`] for reading. Panics if a closure re-enters a writer on the same thread.
#[expect(unsafe_code, reason = "borrows the serialized music state via RefCell")]
fn with_music<R>(f: impl FnOnce(&MusicSystem) -> R) -> R {
    // SAFETY: Accesses are serialized by the game-state mutex or single-threaded startup;
    // `RefCell` enforces same-thread aliasing rules dynamically across callbacks.
    f(&unsafe { &*MUSIC.get() }.borrow())
}

/// Borrow [`MUSIC`] for mutation. Panics if a closure re-enters any borrow on the same thread.
#[expect(
    unsafe_code,
    reason = "borrows the serialized music state mutably via RefCell"
)]
fn with_music_mut<R>(f: impl FnOnce(&mut MusicSystem) -> R) -> R {
    // SAFETY: As in `with_music`.
    f(&mut unsafe { &*MUSIC.get() }.borrow_mut())
}

/// `BaseMusic::GetUsedSet()`: the active music set.
#[expect(
    unsafe_code,
    reason = "dereferences the process-lifetime base music set"
)]
fn used_music_set() -> &'static MusicSet {
    // SAFETY: `BaseMedia::GetUsedSet` returns a process-lifetime set once initialized.
    unsafe { &*MusicSet::media().get_used_set() }
}

/// `BaseMusic::GetUsedSet()->num_available`: number of valid songs in the active music set.
#[must_use]
pub fn used_music_set_num_available() -> u8 {
    used_music_set().num_available
}

/// Borrow `_music.music_set` for measuring or drawing (enters no window or driver).
pub fn with_music_set<R>(f: impl FnOnce(&[PlaylistEntry]) -> R) -> R {
    with_music(|m| f(&m.music_set))
}

/// Borrow `_music.active_playlist` for drawing (enters no window or driver).
pub fn with_active_playlist<R>(f: impl FnOnce(&[PlaylistEntry]) -> R) -> R {
    with_music(|m| f(&m.active_playlist))
}

/// `MusicSystem::ChangePlaylist`: switch to another playlist, or reload the current one.
pub fn change_playlist(pl: PlaylistChoices) {
    native_assert!(pl < PlaylistChoices::PLCH_MAX);

    if pl != PlaylistChoices::PLCH_THEMEONLY {
        settings_client().music.playlist.set(pl.to_underlying());
    }

    if game_mode() != GameMode::GM_MENU || pl == PlaylistChoices::PLCH_THEMEONLY {
        with_music_mut(|m| {
            m.selected_playlist = pl;
            m.active_playlist
                .clone_from(&m.standard_playlists[usize::from(pl.to_underlying())]);
            m.playlist_position = 0;
            m.stale_current = None;
        });

        if settings_client().music.shuffle.get() {
            shuffle();
        }
        if settings_client().music.playing.get() {
            play();
        }
    }

    invalidate_window_data(
        WindowClass::WC_MUSIC_TRACK_SELECTION,
        WindowNumber::from_base(0),
        0,
        false,
    );
    invalidate_window_data(
        WindowClass::WC_MUSIC_WINDOW,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::ChangeMusicSet`: change to named music set, and reset playback.
fn change_music_set_by_name(set_name: &[u8]) {
    let _ = MusicSet::media().set_set_by_name(set_name);
    set_ini_set(set_name);

    initialize_music();
    let selected = with_music(|m| m.selected_playlist);
    change_playlist(selected);

    invalidate_window_data(
        WindowClass::WC_GAME_OPTIONS,
        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_GAME_OPTIONS),
        0,
        true,
    );
    invalidate_window_data(
        WindowClass::WC_MUSIC_TRACK_SELECTION,
        WindowNumber::from_base(0),
        1,
        true,
    );
    invalidate_window_data(
        WindowClass::WC_MUSIC_WINDOW,
        WindowNumber::from_base(0),
        1,
        true,
    );
}

/// `MusicSystem::Shuffle`: enable shuffle mode.
pub fn shuffle() {
    settings_client().music.shuffle.set(true);

    with_music_mut(|m| m.shuffle_with(interactive_random));

    invalidate_window_data(
        WindowClass::WC_MUSIC_TRACK_SELECTION,
        WindowNumber::from_base(0),
        0,
        false,
    );
    invalidate_window_data(
        WindowClass::WC_MUSIC_WINDOW,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::Unshuffle`: disable shuffle mode.
pub fn unshuffle() {
    settings_client().music.shuffle.set(false);

    with_music_mut(MusicSystem::unshuffle_inner);

    invalidate_window_data(
        WindowClass::WC_MUSIC_TRACK_SELECTION,
        WindowNumber::from_base(0),
        0,
        false,
    );
    invalidate_window_data(
        WindowClass::WC_MUSIC_WINDOW,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::Play`: start/restart playback at current song.
#[expect(
    clippy::cast_sign_loss,
    reason = "change_playlist_position(0) guarantees playlist_position is in 0..active_playlist.len()"
)]
pub fn play() {
    // Always set the playing flag, even if there is no music
    settings_client().music.playing.set(true);
    music_driver::instance().stop_song();

    let song = with_music_mut(|m| {
        // Make sure playlist_position is a valid index, if playlist has changed etc.
        m.change_playlist_position(0);

        // If there is no music, don't try to play it
        if m.active_playlist.is_empty() {
            return None;
        }

        let mut song = m.active_playlist[m.playlist_position as usize].song.clone();
        if game_mode() == GameMode::GM_MENU
            && m.selected_playlist == PlaylistChoices::PLCH_THEMEONLY
        {
            song.r#loop = true;
        }
        Some(song)
    });

    let Some(song) = song else {
        return;
    };

    music_driver::instance().play_song(&song);

    invalidate_window_data(
        WindowClass::WC_MUSIC_WINDOW,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::Stop`: stop playback and set flag that we don't intend to play music.
pub fn stop() {
    music_driver::instance().stop_song();
    settings_client().music.playing.set(false);

    invalidate_window_data(
        WindowClass::WC_MUSIC_WINDOW,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::Next`: skip to next track.
pub fn next() {
    with_music_mut(|m| m.change_playlist_position(1));
    if settings_client().music.playing.get() {
        play();
    }

    invalidate_window_data(
        WindowClass::WC_MUSIC_WINDOW,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::Prev`: skip to previous track.
pub fn prev() {
    with_music_mut(|m| m.change_playlist_position(-1));
    if settings_client().music.playing.get() {
        play();
    }

    invalidate_window_data(
        WindowClass::WC_MUSIC_WINDOW,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::IsPlaying`: is the player getting music right now?
#[must_use]
pub fn is_playing() -> bool {
    settings_client().music.playing.get() && with_music(|m| !m.active_playlist.is_empty())
}

/// `MusicSystem::IsShuffle`: is shuffle mode enabled?
#[must_use]
pub fn is_shuffle() -> bool {
    settings_client().music.shuffle.get()
}

/// `MusicSystem::GetCurrentSong`: return the current song, or a dummy if none.
#[must_use]
pub fn current_song() -> PlaylistEntry {
    if !is_playing() {
        return PlaylistEntry::from_set(used_music_set(), 0);
    }
    with_music(MusicSystem::current_entry)
        .unwrap_or_else(|| PlaylistEntry::from_set(used_music_set(), 0))
}

/// `MusicSystem::PlaylistAdd`: append a song to a custom playlist. Always adds to the currently
/// active playlist.
pub fn playlist_add(song_index: usize) {
    let playing = settings_client().music.playing.get();
    let shuffle = settings_client().music.shuffle.get();
    let Some(should_play) =
        with_music_mut(|m| m.playlist_add_with(song_index, playing, shuffle, interactive_random))
    else {
        return;
    };

    if should_play {
        play();
    }

    with_music(|m| m.save_custom_playlist(m.selected_playlist, &settings_client().music));

    invalidate_window_data(
        WindowClass::WC_MUSIC_TRACK_SELECTION,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::PlaylistRemove`: remove a song from a custom playlist.
pub fn playlist_remove(song_index: usize) {
    let playing = settings_client().music.playing.get();
    let shuffle = settings_client().music.shuffle.get();
    let Some(should_play) =
        with_music_mut(|m| m.playlist_remove_inner(song_index, playing, shuffle))
    else {
        return;
    };

    if should_play {
        play();
    }

    with_music(|m| m.save_custom_playlist(m.selected_playlist, &settings_client().music));

    invalidate_window_data(
        WindowClass::WC_MUSIC_TRACK_SELECTION,
        WindowNumber::from_base(0),
        0,
        false,
    );
}

/// `MusicSystem::PlaylistClear`: remove all songs from the current custom playlist. Effectively
/// stops playback too.
pub fn playlist_clear() {
    let Some(pl) = with_music_mut(|m| {
        if !m.is_custom_playlist() {
            return None;
        }
        m.standard_playlists[usize::from(m.selected_playlist.to_underlying())].clear();
        Some(m.selected_playlist)
    }) else {
        return;
    };

    change_playlist(pl);

    with_music(|m| m.save_custom_playlist(pl, &settings_client().music));
}

/// `MusicLoop`: check music playback status and start/stop/song-finished. Called from main loop.
pub(crate) fn music_loop() {
    let selected_is_theme = with_music(|m| m.selected_playlist == PlaylistChoices::PLCH_THEMEONLY);
    if (game_mode() == GameMode::GM_MENU) != selected_is_theme {
        // Make sure the theme-only playlist is active when on the title screen, and not during gameplay
        let pl = if game_mode() == GameMode::GM_MENU {
            PlaylistChoices::PLCH_THEMEONLY
        } else {
            PlaylistChoices::from_underlying(settings_client().music.playlist.get())
        };
        change_playlist(pl);
    }
    if with_music(|m| m.active_playlist.is_empty()) {
        return;
    }
    // If we were supposed to be playing, but music has stopped, move to next song
    if is_playing() && !music_driver::instance().is_song_playing() {
        next();
    }
}

/// `ChangeMusicSet`: change the configured music set and reset playback.
pub fn change_music_set(index: i32) {
    if MusicSet::media().get_index_of_used_set() == index {
        return;
    }
    change_music_set_by_name(base_set(BaseSetKind::MUSIC, index).name());
}

/// `InitializeMusic`: prepare the music system for use. Called from `InitializeGame`.
pub(crate) fn initialize_music() {
    let set = used_music_set();
    with_music_mut(|m| m.build_playlists(set, &settings_client().music));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn make_test_music_set(songs: &[(usize, &str, &str, i32)]) -> MusicSet {
        let mut set = MusicSet::new();
        for &(idx, name, file, cat_index) in songs {
            let entry = &mut set.songinfo[idx];
            entry.songname = NativeVec::from_vec(name.as_bytes().to_vec());
            entry.filename = NativeVec::from_vec(file.as_bytes().to_vec());
            entry.cat_index = cat_index;
            entry.tracknr = u8::try_from(idx + 1).expect("track index fits in u8");
            set.num_available += 1;
        }
        set
    }

    fn empty_music_settings() -> MusicSettings {
        MusicSettings {
            playlist: Cell::new(0),
            music_vol: Cell::new(127),
            effect_vol: Cell::new(127),
            custom_1: [const { Cell::new(0) }; 33],
            custom_2: [const { Cell::new(0) }; 33],
            playing: Cell::new(false),
            shuffle: Cell::new(false),
        }
    }

    #[test]
    fn build_playlists_partitions_theme_classes_and_skips_invalid() {
        let set = make_test_music_set(&[
            (0, "Theme", "theme.mid", 0),
            (1, "Old 1", "old1.mid", 0),
            (10, "Old 10", "old10.mid", 0),
            (11, "New 1", "new1.mid", 0),
            (21, "Ezy 1", "ezy1.mid", 0),
        ]);
        let settings = empty_music_settings();
        // 1-based indices: 1 -> theme (idx 0), 2 -> Old 1 (idx 1), 3 -> invalid (empty), 99 -> out of bounds.
        settings.custom_1[0].set(1);
        settings.custom_1[1].set(2);
        settings.custom_1[2].set(3);
        settings.custom_1[3].set(99);
        // Trailing byte 33 (index 32) is never loaded by NUM_SONGS_PLAYLIST = 32.
        settings.custom_1[32].set(2);

        let mut music = MusicSystem::new();
        music.build_playlists(&set, &settings);

        let indices = |pl: PlaylistChoices| -> Vec<usize> {
            music.standard_playlists[usize::from(pl.to_underlying())]
                .iter()
                .map(|e| e.set_index)
                .collect()
        };

        assert_eq!(
            music
                .music_set
                .iter()
                .map(|e| e.set_index)
                .collect::<Vec<_>>(),
            vec![0, 1, 10, 11, 21]
        );
        assert_eq!(indices(PlaylistChoices::PLCH_THEMEONLY), vec![0]);
        assert_eq!(indices(PlaylistChoices::PLCH_ALLMUSIC), vec![1, 10, 11, 21]);
        assert_eq!(indices(PlaylistChoices::PLCH_OLDSTYLE), vec![1, 10]);
        assert_eq!(indices(PlaylistChoices::PLCH_NEWSTYLE), vec![11]);
        assert_eq!(indices(PlaylistChoices::PLCH_EZYSTREET), vec![21]);
        assert_eq!(indices(PlaylistChoices::PLCH_CUSTOM1), vec![0, 1]);
        assert_eq!(indices(PlaylistChoices::PLCH_CUSTOM2), Vec::<usize>::new());
    }

    #[test]
    fn shuffle_draws_exact_count_including_final_element_and_tracks_current_song() {
        let set = make_test_music_set(&[
            (1, "A", "a.mid", 0),
            (2, "B", "b.mid", 0),
            (3, "C", "c.mid", 0),
            (4, "D", "d.mid", 0),
        ]);
        let settings = empty_music_settings();
        let mut music = MusicSystem::new();
        music.build_playlists(&set, &settings);
        music.selected_playlist = PlaylistChoices::PLCH_ALLMUSIC;
        music.active_playlist = music.standard_playlists
            [usize::from(PlaylistChoices::PLCH_ALLMUSIC.to_underlying())]
        .clone();
        // Currently on set_index 3 ("C", position 2).
        music.playlist_position = 2;

        // Provide 4 RNG outputs: i=0 -> 2%4=2 (swap 0,2 -> C,B,A,D);
        // i=1 -> 1%3=1 (swap 1,2 -> C,A,B,D);
        // i=2 -> 1%2=1 (swap 2,3 -> C,A,D,B);
        // i=3 -> 7%1=0 (final draw still consumed!).
        let draws = [2_u32, 1, 1, 7];
        let mut draw_count = 0_usize;
        music.shuffle_with(|| {
            let val = draws[draw_count];
            draw_count += 1;
            val
        });

        assert_eq!(draw_count, 4);
        assert_eq!(
            music
                .active_playlist
                .iter()
                .map(|e| e.set_index)
                .collect::<Vec<_>>(),
            vec![3, 1, 4, 2]
        );
        // Current song ("C", set_index 3) moved to position 0.
        assert_eq!(music.playlist_position, 0);

        music.unshuffle_inner();
        assert_eq!(
            music
                .active_playlist
                .iter()
                .map(|e| e.set_index)
                .collect::<Vec<_>>(),
            vec![1, 2, 3, 4]
        );
        assert_eq!(music.playlist_position, 2);
    }

    #[test]
    fn playlist_add_shuffled_draws_and_shifts_playlist_position() {
        let set = make_test_music_set(&[
            (1, "A", "a.mid", 0),
            (2, "B", "b.mid", 0),
            (3, "C", "c.mid", 0),
        ]);
        let settings = empty_music_settings();
        let mut music = MusicSystem::new();
        music.build_playlists(&set, &settings);
        music.selected_playlist = PlaylistChoices::PLCH_CUSTOM1;

        // First add into empty playlist: does not draw RNG, requests play when playing=true.
        let mut draws = 0_usize;
        let should_play = music.playlist_add_with(0, true, true, || {
            draws += 1;
            0
        });
        assert_eq!(should_play, Some(true));
        assert_eq!(draws, 0);
        assert_eq!(music.playlist_position, 0);

        // Second add while shuffled: maxpos = 2, rng = 0 -> inserts at 0 <= playlist_position (0),
        // shifting playlist_position to 1.
        let should_play = music.playlist_add_with(1, true, true, || {
            draws += 1;
            0
        });
        assert_eq!(should_play, Some(false));
        assert_eq!(draws, 1);
        assert_eq!(music.playlist_position, 1);
        assert_eq!(
            music
                .active_playlist
                .iter()
                .map(|e| e.set_index)
                .collect::<Vec<_>>(),
            vec![2, 1]
        );

        // Third add while shuffled: maxpos = 3, rng = 2 -> inserts at 2 > playlist_position (1),
        // keeping playlist_position at 1.
        let should_play = music.playlist_add_with(2, true, true, || {
            draws += 1;
            2
        });
        assert_eq!(should_play, Some(false));
        assert_eq!(draws, 2);
        assert_eq!(music.playlist_position, 1);
        assert_eq!(
            music
                .active_playlist
                .iter()
                .map(|e| e.set_index)
                .collect::<Vec<_>>(),
            vec![2, 1, 3]
        );
    }

    #[test]
    fn playlist_remove_shuffled_and_unshuffled_matches_original_distance_check() {
        let set = make_test_music_set(&[
            (1, "A", "a.mid", 0),
            (2, "B", "b.mid", 0),
            (3, "C", "c.mid", 0),
        ]);
        let settings = empty_music_settings();
        let mut music = MusicSystem::new();
        music.build_playlists(&set, &settings);
        music.selected_playlist = PlaylistChoices::PLCH_CUSTOM1;

        for idx in 0..3 {
            let _ = music.playlist_add_with(idx, false, false, || 0);
        }
        // Standard playlist is [1, 2, 3]. Shuffled active_playlist is [3, 1, 2].
        music.active_playlist.swap(0, 2);
        music.active_playlist.swap(1, 2);
        // Set playlist_position = 1 (which points to standard_playlist index 1 == set_index 2).
        music.playlist_position = 1;

        // Remove active_playlist[2] (set_index 2, "B") while shuffled: in standard_playlist it
        // lives at index 1 == playlist_position, so original returns should_play = true.
        assert_eq!(music.playlist_remove_inner(2, true, true), Some(true));
        assert_eq!(
            music.standard_playlists[usize::from(PlaylistChoices::PLCH_CUSTOM1.to_underlying())]
                .iter()
                .map(|e| e.set_index)
                .collect::<Vec<_>>(),
            vec![1, 3]
        );

        // Unshuffled remove of index 0 when playlist_position = 1 -> should_play = false.
        assert_eq!(music.playlist_remove_inner(0, true, false), Some(false));

        // Removing an entry absent from standard_playlist returns None early (it == end).
        music.standard_playlists[usize::from(PlaylistChoices::PLCH_CUSTOM1.to_underlying())]
            .clear();
        assert_eq!(music.playlist_remove_inner(0, true, true), None);
    }

    #[test]
    fn save_custom_playlist_preserves_trailing_byte_33() {
        let mut songs = Vec::new();
        for i in 0..NUM_SONGS_AVAILABLE {
            songs.push((i, "Track", "track.mid", 0));
        }
        let set = make_test_music_set(&songs);
        let settings = empty_music_settings();
        // Sentinel in trailing byte 33 (index 32) must remain untouched.
        settings.custom_1[32].set(0xA5);

        let mut music = MusicSystem::new();
        music.build_playlists(&set, &settings);
        music.selected_playlist = PlaylistChoices::PLCH_CUSTOM1;

        // Fill all 32 slots; 33rd add must be rejected.
        for i in 0..NUM_SONGS_PLAYLIST {
            assert!(
                music
                    .playlist_add_with(i % NUM_SONGS_AVAILABLE, false, false, || 0)
                    .is_some()
            );
        }
        assert!(music.playlist_add_with(0, false, false, || 0).is_none());

        music.save_custom_playlist(PlaylistChoices::PLCH_CUSTOM1, &settings);

        for i in 0..NUM_SONGS_PLAYLIST {
            assert_eq!(
                settings.custom_1[i].get(),
                u8::try_from(i % NUM_SONGS_AVAILABLE).expect("song index fits in u8") + 1
            );
        }
        assert_eq!(settings.custom_1[32].get(), 0xA5);
    }

    #[test]
    fn change_playlist_position_wraps_positive_negative_and_empty() {
        let mut music = MusicSystem::new();
        music.playlist_position = 5;
        music.change_playlist_position(1);
        assert_eq!(music.playlist_position, 0);

        let set = make_test_music_set(&[
            (1, "A", "a.mid", 0),
            (2, "B", "b.mid", 0),
            (3, "C", "c.mid", 0),
        ]);
        let settings = empty_music_settings();
        music.build_playlists(&set, &settings);
        music.active_playlist = music.standard_playlists
            [usize::from(PlaylistChoices::PLCH_ALLMUSIC.to_underlying())]
        .clone();
        music.playlist_position = 0;

        music.change_playlist_position(-1);
        assert_eq!(music.playlist_position, 2);

        music.change_playlist_position(1);
        assert_eq!(music.playlist_position, 0);

        music.change_playlist_position(-7);
        assert_eq!(music.playlist_position, 2);

        music.change_playlist_position(8);
        assert_eq!(music.playlist_position, 1);
    }

    #[test]
    fn playlist_remove_earlier_track_preserves_stale_display_slot_until_transport() {
        let set = make_test_music_set(&[
            (1, "Ragtime One", "rag1.mid", 0),
            (2, "Ragtime Two", "rag2.mid", 0),
        ]);
        let settings = empty_music_settings();
        let mut music = MusicSystem::new();
        music.build_playlists(&set, &settings);
        music.selected_playlist = PlaylistChoices::PLCH_CUSTOM1;

        assert_eq!(music.playlist_add_with(0, true, false, || 0), Some(true));
        assert_eq!(music.playlist_add_with(1, true, false, || 0), Some(false));
        // Advance to the second track (index 1, tracknr 3, "Ragtime Two").
        music.change_playlist_position(1);
        assert_eq!(music.playlist_position, 1);

        // Remove the first track (index 0) while unshuffled: pos (0) != playlist_position (1),
        // so playback does not restart and playlist_position remains 1 == active_playlist.len().
        assert_eq!(music.playlist_remove_inner(0, true, false), Some(false));
        assert_eq!(music.active_playlist.len(), 1);
        assert_eq!(music.playlist_position, 1);

        // Reading the current song does not panic and preserves the moved-from track number with
        // an empty title/filename, matching pinned 15.3.
        let stale = music.current_entry().expect("stale slot present");
        assert_eq!(stale.song.tracknr, 3);
        assert!(stale.song.songname.is_empty());
        assert!(stale.song.filename.is_empty());

        // Subsequent transport wraps back into the live playlist and clears the stale slot.
        music.change_playlist_position(1);
        assert_eq!(music.playlist_position, 0);
        assert!(music.stale_current.is_none());
        let resumed = music.current_entry().expect("live entry");
        assert_eq!(resumed.song.tracknr, 3);
        assert_eq!(resumed.song.songname.as_slice(), b"Ragtime Two");
    }

    #[test]
    fn shuffle_and_unshuffle_reuse_entry_string_buffers_in_place() {
        let set = make_test_music_set(&[
            (1, "Track Alpha", "alpha.mid", 0),
            (2, "Track Beta!", "beta_.mid", 0),
        ]);
        let settings = empty_music_settings();
        let mut music = MusicSystem::new();
        music.build_playlists(&set, &settings);
        music.selected_playlist = PlaylistChoices::PLCH_ALLMUSIC;
        music.active_playlist.clone_from(
            &music.standard_playlists[usize::from(PlaylistChoices::PLCH_ALLMUSIC.to_underlying())],
        );

        let outer_ptr = music.active_playlist.as_ptr();
        let name_ptrs: Vec<*const u8> = music
            .active_playlist
            .iter()
            .map(|e| e.song.songname.as_slice().as_ptr())
            .collect();
        let file_ptrs: Vec<*const u8> = music
            .active_playlist
            .iter()
            .map(|e| e.song.filename.as_slice().as_ptr())
            .collect();

        music.shuffle_with(|| 0);
        assert_eq!(music.active_playlist.as_ptr(), outer_ptr);
        for (i, entry) in music.active_playlist.iter().enumerate() {
            assert_eq!(entry.song.songname.as_slice().as_ptr(), name_ptrs[i]);
            assert_eq!(entry.song.filename.as_slice().as_ptr(), file_ptrs[i]);
        }

        music.unshuffle_inner();
        assert_eq!(music.active_playlist.as_ptr(), outer_ptr);
        for (i, entry) in music.active_playlist.iter().enumerate() {
            assert_eq!(entry.song.songname.as_slice().as_ptr(), name_ptrs[i]);
            assert_eq!(entry.song.filename.as_slice().as_ptr(), file_ptrs[i]);
        }
    }
}
