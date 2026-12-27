/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file base_media_music.h Generic functions for replacing base music data. */

#ifndef BASE_MEDIA_MUSIC_H
#define BASE_MEDIA_MUSIC_H

#include "base_media_base.h"

/** Maximum number of songs in the 'class' playlists. */
static const uint NUM_SONGS_CLASS     = 10;
/** Number of classes for songs */
static const uint NUM_SONG_CLASSES    = 3;
/** Maximum number of songs in the full playlist; theme song + the classes */
static const uint NUM_SONGS_AVAILABLE = 1 + NUM_SONG_CLASSES * NUM_SONGS_CLASS;

/** Maximum number of songs in the (custom) playlist */
static const uint NUM_SONGS_PLAYLIST  = 32;

enum MusicTrackType : uint8_t {
	MTT_STANDARDMIDI, ///< Standard MIDI file
	MTT_MPSMIDI,      ///< MPS GM driver MIDI format (contained in a CAT file)
};

#include "rust/owned_bytes.h"
#include "abi-record-base_media_music.h"

/**
 * Read the full data of a music CAT file entry.
 * @param filename Name of CAT file to read from.
 * @param entrynum Index of entry to read
 * @return Data of CAT file entry.
 */
inline std::optional<std::vector<uint8_t>> GetMusicCatEntryData(std::string_view filename, size_t entrynum)
{
	std::vector<uint8_t> data;
	auto sink = [](void *target, const uint8_t *bytes, size_t length) noexcept { static_cast<std::vector<uint8_t> *>(target)->assign(bytes, bytes + length); };
	if (openttd_rust_get_music_cat_entry_data(RustByteSpan(filename), entrynum, sink, &data) == 0) return std::nullopt;
	return data;
}

/** All data of a music set. */
struct MusicSet : BaseSet<OpenTTDMusicSet> {};

/** All data/functions related with replacing the base music */
class BaseMusic : public BaseMedia<MusicSet, OpenTTDBaseSetKind::Music> {};

/** The set as saved in the config file: Rust's static (base_media_music.rs), read and written in place. */
extern "C" RustVector<uint8_t> _base_music_ini_set;

#endif /* BASE_MEDIA_MUSIC_H */
