/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The music playback that is silent (`music/null_m.cpp`).

use crate::base_media_music::MusicSongInfo;
use crate::driver::DriverFactory;
use crate::music_driver::MusicDriver;

/// `MusicDriver_Null`: the music player that does nothing.
struct MusicDriverNull;

/// `FMusicDriver_Null`: factory for the null music player.
pub(crate) fn factory() -> DriverFactory {
    crate::music_driver::factory(1, "null", "Null Music Driver", &MusicDriverNull)
}

impl MusicDriver for MusicDriverNull {
    fn start(&self, _: &[&[u8]]) -> Result<(), &'static str> {
        Ok(())
    }

    fn stop(&self) {}

    fn play_song(&self, _: &MusicSongInfo) {}

    fn stop_song(&self) {}

    fn is_song_playing(&self) -> bool {
        true
    }

    fn set_volume(&self, _: u8) {}
}
