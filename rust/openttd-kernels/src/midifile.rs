/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Parser for standard MIDI files (`music/midifile.cpp`, `music/midifile.hpp`).
//!
//! The records are in every build. The reader, which a dedicated server lacks, is in [`reader`]:
//! it also decodes the songs of the DOS game, writes files and holds the command `dumpsmf`.
//!
//! # Contract
//!
//! The music drivers of Windows are C++ (#1521 PR 2b) and hold `MidiFile` objects, which start
//! with [`MidiFile`] and call the exports of [`reader`] with their address. An object is live from
//! its constructor to its destructor, and one thread at a time uses it: a driver guards the
//! objects that its playback thread shares by a lock of its own. The one other reader is
//! `dumpsmf`, on the game's side: it reads the object that is published as the current song.
//! Therefore the lock of the published address is held for each change of an object, for its
//! destruction, and for the whole of a dump. A driver's lock is taken before it, never after.

use crate::industrytype::NativeVec;

#[cfg(not(openttd_dedicated))]
pub(crate) mod reader;

crate::abi::shared_records! {
    fn abi_record;
    /// `MidiFile::DataBlock`.
    #[derive(Debug, Default)]
    "OpenTTDMidiDataBlock" ["midifile"] => pub struct DataBlock {
        /// tick number since start of file this block should be triggered at
        pub ticktime: u32,
        /// real-time (microseconds) since start of file this block should be triggered at
        pub realtime: i64,
        /// raw midi data contained in block
        pub data: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// `MidiFile::TempoChange`.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDMidiTempoChange" ["midifile"] => pub struct TempoChange {
        /// tick number since start of file this tempo change occurs at
        pub ticktime: u32,
        /// new tempo in microseconds per tick
        pub tempo: u32,
    }
    /// `MidiFile`.
    #[derive(Debug, Default)]
    "OpenTTDMidiFile" ["midifile"] => pub struct MidiFile {
        /// sequential time-annotated data of file, merged to a single track
        pub blocks: NativeVec<DataBlock> => "RustVector<OpenTTDMidiDataBlock>",
        /// list of tempo changes in file
        pub tempos: NativeVec<TempoChange> => "RustVector<OpenTTDMidiTempoChange>",
        /// ticks per quarter note
        pub tickdiv: u16,
    }
}
