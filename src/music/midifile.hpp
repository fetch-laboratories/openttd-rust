/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/* @file midifile.hpp Parser for standard MIDI files, which is Rust's (midifile.rs) */

#ifndef MUSIC_MIDIFILE_HPP
#define MUSIC_MIDIFILE_HPP

#include "../rust/midifile_ffi.h"
#include "midi.h"

/** A MIDI file whose data Rust reads, moves and frees, for the music drivers of Windows. */
struct MidiFile : OpenTTDMidiFile {
	using DataBlock = OpenTTDMidiDataBlock;

	MidiFile() { openttd_rust_midi_file_construct(this); }
	~MidiFile() { openttd_rust_midi_file_destroy(this); }
	MidiFile(const MidiFile &) = delete;
	MidiFile &operator=(const MidiFile &) = delete;

	bool LoadSong(const MusicSongInfo &song) { return openttd_rust_midi_file_load_song(this, &song) != 0; }

	/**
	 * Move data from other to this, and clears other.
	 * @param other object containing loaded data to take over
	 */
	void MoveFrom(MidiFile &other) { openttd_rust_midi_file_move_from(this, &other); }
};

#endif /* MUSIC_MIDIFILE_HPP */
