/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Parser for standard MIDI files (`music/midifile.cpp`, `music/midifile.hpp`).
//!
//! [`reader`] decodes standard MIDI files and DOS `gm.cat` songs, writes standard MIDI files, and
//! owns the `dumpsmf` console command.
//!
//! # Contract
//!
//! Each [`MidiFile`] owns an immutable/copy-on-write `Arc<MidiFileData>` snapshot and a unique
//! monotonic ID. The published song for `dumpsmf` is stored in a process-wide mutex as
//! `Option<(u64, Arc<MidiFileData>)>`: `load_file`, `load_mps_data`, `move_from`, and `Drop` only
//! take that lock briefly to update or clear the snapshot, and `dumpsmf` clones the `Arc` and
//! releases the lock before writing to disk. A driver's own lock is always acquired before the
//! publication lock, never after.

pub(crate) mod reader;

#[cfg(any(windows, test))]
use std::sync::Arc;

/// `MidiFile::DataBlock`.
#[derive(Clone, Debug, Default)]
pub(crate) struct DataBlock {
    /// tick number since start of file this block should be triggered at
    pub(crate) ticktime: u32,
    /// real-time (microseconds) since start of file this block should be triggered at
    pub(crate) realtime: i64,
    /// raw midi data contained in block
    pub(crate) data: Vec<u8>,
}

/// `MidiFile::TempoChange`.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TempoChange {
    /// tick number since start of file this tempo change occurs at
    pub(crate) ticktime: u32,
    /// new tempo in microseconds per tick
    pub(crate) tempo: u32,
}

/// Decoded MIDI file contents: blocks, tempo changes, and tick division.
#[derive(Clone, Debug, Default)]
pub(crate) struct MidiFileData {
    /// sequential time-annotated data of file, merged to a single track
    pub(crate) blocks: Vec<DataBlock>,
    /// list of tempo changes in file
    pub(crate) tempos: Vec<TempoChange>,
    /// ticks per quarter note
    pub(crate) tickdiv: u16,
}

/// `MidiFile`: owns a loaded song's [`MidiFileData`] and publishes it to `dumpsmf`.
#[cfg(any(windows, test))]
#[derive(Debug)]
pub(crate) struct MidiFile {
    pub(super) id: u64,
    pub(super) data: Arc<MidiFileData>,
}
