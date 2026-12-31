/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file music_driver.hpp Base for all music playback. */

#ifndef MUSIC_MUSIC_DRIVER_HPP
#define MUSIC_MUSIC_DRIVER_HPP

#include "../driver.h"

struct MusicSongInfo;

/** Base of the music drivers that are C++ objects, those of Windows. Rust (music_driver.rs) calls them. */
class NativeMusicDriver : public Driver {
public:
	/**
	 * Play a particular song.
	 * @param song The information for the song to play.
	 */
	virtual void PlaySong(const MusicSongInfo &song) = 0;

	/**
	 * Stop playing the current song.
	 */
	virtual void StopSong() = 0;

	/**
	 * Are we currently playing a song?
	 * @return True if a song is being played.
	 */
	virtual bool IsSongPlaying() = 0;

	/**
	 * Set the volume, if possible.
	 * @param vol The new volume.
	 */
	virtual void SetVolume(uint8_t vol) = 0;
};

/** The active music driver, whose calls Rust passes on. */
class MusicDriver {
public:
	/**
	 * Play a particular song.
	 * @param song The information for the song to play.
	 */
	void PlaySong(const MusicSongInfo &song) { openttd_rust_music_driver_play_song(&song); }

	/**
	 * Stop playing the current song.
	 */
	void StopSong() { openttd_rust_music_driver_stop_song(); }

	/**
	 * Are we currently playing a song?
	 * @return True if a song is being played.
	 */
	bool IsSongPlaying() { return openttd_rust_music_driver_is_song_playing() != 0; }

	/**
	 * Set the volume, if possible.
	 * @param vol The new volume.
	 */
	void SetVolume(uint8_t vol) { openttd_rust_music_driver_set_volume(vol); }

	/**
	 * Get the currently active instance of the music driver.
	 */
	static MusicDriver *GetInstance()
	{
		static MusicDriver instance;
		return &instance;
	}
};

#endif /* MUSIC_MUSIC_DRIVER_HPP */
