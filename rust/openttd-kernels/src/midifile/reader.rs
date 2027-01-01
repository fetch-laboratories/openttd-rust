/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The bodies of `music/midifile.cpp`. [`crate::midifile`] states the contract.
//!
//! The original does not check the songs of the DOS game, so a damaged CAT file makes it read
//! foreign memory. Here such a song is refused, as a broken standard MIDI file is.
//!
//! SMF reader based on description at: <http://www.somascape.org/midi/tech/mfile.html>

mod mps;
#[cfg(test)]
mod tests;

#[cfg(any(windows, test))]
use super::MidiFile;
use super::{DataBlock, MidiFileData, TempoChange};
use crate::base_media_music::MusicSongInfo;
#[cfg(any(unix, windows, test))]
use crate::base_media_music::MusicTrackType;
use crate::console::{IConsoleCmdProc, cmd_register};
use crate::console_func::iconsole_print;
use crate::console_type::{CC_ERROR, CC_HELP, CC_INFO, CC_WARNING};
use crate::debug::Bytes;
#[cfg(unix)]
use crate::debug::format;
#[cfg(unix)]
use crate::fileio_func::{
    PATHSEPCHAR, append_path_separator, file_exists, fio_create_directory, fio_find_full_path,
    fio_get_directory,
};
use crate::fileio_func::{fio_fopen_file, fios_get_screenshot_dir};
#[cfg(unix)]
use crate::fileio_type::Searchpath;
use crate::fileio_type::Subdirectory;
use crate::midi::MidiStatus;
#[cfg(any(windows, test))]
use crate::midi::SMFHeader;
use crate::music::get_music_cat_entry_data;
#[cfg(any(windows, test))]
use crate::services_assert::not_reached;
use crate::std_sort;
use crate::stdio::{FileHandle, SEEK_SET, position_to_size};
#[cfg(any(windows, test))]
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, Once, PoisonError};

/// Monotonic ID generator for [`MidiFile`] instances.
#[cfg(any(windows, test))]
static NEXT_MIDIFILE_ID: AtomicU64 = AtomicU64::new(1);

/// `_midifile_instance`: the published song snapshot, which `dumpsmf` writes.
static MIDIFILE_INSTANCE: Mutex<Option<(u64, Arc<MidiFileData>)>> = Mutex::new(None);

/// The lock of [`MIDIFILE_INSTANCE`]. A panic aborts, so it is never poisoned.
fn lock_instance() -> MutexGuard<'static, Option<(u64, Arc<MidiFileData>)>> {
    MIDIFILE_INSTANCE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

impl DataBlock {
    /// An empty block at the tick `ticktime`.
    const fn at(ticktime: u32) -> Self {
        Self {
            ticktime,
            realtime: 0,
            data: Vec::new(),
        }
    }

    /// Append `bytes` to the data.
    fn append(&mut self, bytes: &[u8]) {
        self.data.extend_from_slice(bytes);
    }
}

/// `ByteBuffer`: owning byte buffer readable as a stream.
#[cfg(any(windows, test))]
struct ByteBuffer {
    buf: Vec<u8>,
    pos: usize,
}

#[cfg(any(windows, test))]
impl ByteBuffer {
    /// Construct buffer from `len` bytes of a file at its current position. `None` if the file
    /// does not have sufficient bytes available, or if there are none to read.
    fn new(file: &mut FileHandle, len: usize) -> Option<Self> {
        let buf = file.read_text(len)?;
        Some(Self { buf, pos: 0 })
    }

    /// Return whether reading has reached the end of the buffer.
    fn is_end(&self) -> bool {
        self.pos >= self.buf.len()
    }

    /// Read a single byte from the buffer, if one is available for reading.
    fn read_byte(&mut self) -> Option<u8> {
        let b = *self.buf.get(self.pos)?;
        self.pos += 1;
        Some(b)
    }

    /// Read a MIDI file variable length value, if there is data available.
    /// Each byte encodes 7 bits of the value, most-significant bits are encoded first.
    /// If the most significant bit in a byte is set, there are further bytes encoding the value.
    fn read_variable_length(&mut self) -> Option<u32> {
        let mut res = 0;
        loop {
            let b = self.read_byte()?;
            res = (res << 7) | u32::from(b & 0x7F);
            if b & 0x80 == 0 {
                return Some(res);
            }
        }
    }

    /// `ReadBuffer`, `ReadDataBlock` and `Skip`: the next `length` bytes, if they are available.
    /// At the end of the buffer not even none are.
    fn read(&mut self, length: usize) -> Option<&[u8]> {
        if self.is_end() {
            return None;
        }
        let bytes = self.buf[self.pos..].get(..length)?;
        self.pos += length;
        Some(bytes)
    }

    /// `Rewind(1)`: go a byte back to re-read, after one had been read.
    fn rewind(&mut self) {
        self.pos -= 1;
    }
}

/// Read a track of a standard MIDI file into `target`. `None` where the file breaks the format.
#[cfg(any(windows, test))]
fn read_track_chunk(file: &mut FileHandle, target: &mut MidiFileData) -> Option<()> {
    let mut buf = [0; 4];

    if file.read(&mut buf) != buf.len() || buf != *b"MTrk" {
        return None;
    }

    /* Read chunk length and then the whole chunk */
    if file.read(&mut buf) != buf.len() {
        return None;
    }
    let chunk_length = u32::from_be_bytes(buf);

    /* Limit chunk size to 1 MiB. */
    if chunk_length > 1024 * 1024 {
        return None;
    }

    let mut chunk = ByteBuffer::new(file, chunk_length as usize)?;

    target.blocks.push(DataBlock::at(0));
    read_events(&mut chunk, &mut target.blocks, &mut target.tempos)
}

/// Read the events of a track into the last of `blocks` and new ones after it.
#[cfg(any(windows, test))]
fn read_events(
    chunk: &mut ByteBuffer,
    blocks: &mut Vec<DataBlock>,
    tempos: &mut Vec<TempoChange>,
) -> Option<()> {
    let mut last_status = 0;
    let mut running_sysex = false;
    while !chunk.is_end() {
        /* Read deltatime for event, start new block */
        let deltatime = chunk.read_variable_length()?;
        if deltatime > 0 {
            let ticktime = blocks.last().map_or(0, |block| block.ticktime);
            blocks.push(DataBlock::at(ticktime.wrapping_add(deltatime)));
        }
        let block = blocks.last_mut()?;

        /* Read status byte */
        let status = chunk.read_byte()?;
        if status & 0x80 == 0 {
            /* High bit not set means running status message, status is same as last
             * convert to explicit status */
            chunk.rewind();
            read_channel_message(chunk, block, last_status)?;
        } else if status & 0xF0 != 0xF0 {
            /* Regular channel message */
            last_status = status;
            read_channel_message(chunk, block, status)?;
        } else if status == MidiStatus::MIDIST_SMF_META.0 {
            /* Meta event, read event type byte and data length */
            let kind = chunk.read_byte()?;
            let length = chunk.read_variable_length()?;
            match kind {
                /* end of track, no more data (length != 0 is illegal) */
                0x2F => return (length == 0).then_some(()),
                0x51 => {
                    /* tempo change */
                    if length != 3 {
                        return None;
                    }
                    let tempo = chunk.read(3)?;
                    tempos.push(TempoChange {
                        ticktime: block.ticktime,
                        tempo: u32::from_be_bytes([0, tempo[0], tempo[1], tempo[2]]),
                    });
                }
                /* unimportant meta event, skip over it */
                _ => {
                    chunk.read(length as usize)?;
                }
            }
        } else if status == MidiStatus::MIDIST_SYSEX.0
            || (status == MidiStatus::MIDIST_SMF_ESCAPE.0 && running_sysex)
        {
            /* System exclusive message */
            let length = chunk.read_variable_length()?;
            block.append(&[MidiStatus::MIDIST_SYSEX.0]);
            block.append(chunk.read(length as usize)?);
            /* Engage Casio weirdo mode - convert to normal sysex */
            running_sysex = block.data.last() != Some(&MidiStatus::MIDIST_ENDSYSEX.0);
            if running_sysex {
                block.append(&[MidiStatus::MIDIST_ENDSYSEX.0]);
            }
        } else if status == MidiStatus::MIDIST_SMF_ESCAPE.0 {
            /* Escape sequence */
            let length = chunk.read_variable_length()?;
            block.append(chunk.read(length as usize)?);
        } else {
            /* Messages undefined in standard midi files:
             * 0xF1 - MIDI time code quarter frame
             * 0xF2 - Song position pointer
             * 0xF3 - Song select
             * 0xF4 - undefined/reserved
             * 0xF5 - undefined/reserved
             * 0xF6 - Tune request for analog synths
             * 0xF8..0xFE - System real-time messages
             */
            return None;
        }
    }

    not_reached()
}

/// Read the data of the channel message `status` into `block`.
#[cfg(any(windows, test))]
fn read_channel_message(chunk: &mut ByteBuffer, block: &mut DataBlock, status: u8) -> Option<()> {
    let length = match MidiStatus(status).message() {
        /* 3 byte messages */
        MidiStatus::MIDIST_NOTEOFF
        | MidiStatus::MIDIST_NOTEON
        | MidiStatus::MIDIST_POLYPRESS
        | MidiStatus::MIDIST_CONTROLLER
        | MidiStatus::MIDIST_PITCHBEND => 2,
        /* 2 byte messages */
        MidiStatus::MIDIST_PROGCHG | MidiStatus::MIDIST_CHANPRESS => 1,
        _ => not_reached(),
    };
    block.append(&[status]);
    block.append(chunk.read(length)?);
    Some(())
}

/// Sort the blocks by their tick times alone, as `std::sort` with `TicktimeAscending` does. The
/// shared sort moves only values without an owner, so it sorts their places, and each block then
/// swaps its way to its own.
fn sort_blocks(blocks: &mut [DataBlock]) {
    let ticktimes = blocks.iter().map(|block| block.ticktime);
    let mut order: Vec<(u32, usize)> = ticktimes.zip(0..).collect();
    std_sort::sort(&mut order, |a, b| a.0 < b.0);
    for start in 0..order.len() {
        let mut current = start;
        loop {
            let source = std::mem::replace(&mut order[current].1, current);
            if source == start {
                break;
            }
            blocks.swap(current, source);
            current = source;
        }
    }
}

/// `FixupMidiData`: sort, merge and time the events that a file or a song gave.
fn fixup_midi_data(target: &mut MidiFileData) {
    /* Sort all tempo changes and events */
    std_sort::sort(&mut target.tempos, |a, b| a.ticktime < b.ticktime);
    sort_blocks(&mut target.blocks);

    if target.tempos.is_empty() {
        /* No tempo information, assume 120 bpm (500,000 microseconds per beat */
        target.tempos.push(TempoChange {
            ticktime: 0,
            tempo: 500_000,
        });
    }
    /* Add sentinel tempo at end */
    target.tempos.push(TempoChange {
        ticktime: u32::MAX,
        tempo: 0,
    });

    /* Merge blocks with identical tick times */
    let mut merged_blocks: Vec<DataBlock> = Vec::new();
    for block in std::mem::take(&mut target.blocks) {
        if block.data.is_empty() {
            continue;
        }
        match merged_blocks.last_mut() {
            Some(last) if block.ticktime <= last.ticktime => last.append(&block.data),
            _ => merged_blocks.push(block),
        }
    }

    /* Annotate blocks with real time */
    let tickdiv = i64::from(target.tickdiv);
    let mut last_ticktime = 0_u32;
    let mut last_realtime = 0_i64;
    let mut cur_tempo = 0;
    for block in &mut merged_blocks {
        loop {
            let tempo = target.tempos[cur_tempo];
            let next_tempo = target.tempos[cur_tempo + 1];
            /* block is within the current tempo */
            let is_within = block.ticktime <= next_tempo.ticktime;
            let ticktime = block.ticktime.min(next_tempo.ticktime);
            let tickdiff = i64::from(ticktime.wrapping_sub(last_ticktime));
            last_ticktime = ticktime;
            last_realtime += tickdiff * i64::from(tempo.tempo) / tickdiv; // current tempo until the tempo change
            if is_within {
                break;
            }
            /* tempo change occurs before this block */
            cur_tempo += 1;
        }
        block.realtime = last_realtime;
    }
    target.blocks = merged_blocks;
}

/// `MidiFile::ReadSMFHeader`: read the header of a standard MIDI file.
/// The function will consume 14 bytes from the current file pointer position.
/// `None` where no header in correct format could be read from the file.
#[cfg(any(windows, test))]
fn read_smf_header(file: &mut FileHandle) -> Option<SMFHeader> {
    /* Try to read header, fixed size */
    let mut buffer = [0; 14];
    if file.read(&mut buffer) != buffer.len() {
        return None;
    }

    /* Check magic, 'MThd' followed by 4 byte length indicator (always = 6 in SMF) */
    let parameters = buffer.strip_prefix(b"MThd\x00\x00\x00\x06")?;

    /* Read the parameters of the file */
    let parameter = |index| u16::from_be_bytes([parameters[index], parameters[index + 1]]);
    Some(SMFHeader {
        format: parameter(0),
        tracks: parameter(2),
        tickdiv: parameter(4),
    })
}

/// The low 32 bits of a length.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the lengths in a written file in uint32_t"
)]
const fn size_to_u32(size: usize) -> u32 {
    size as u32
}

/// Write a number of seven bits in each byte, the highest first; one of more than four bytes is
/// left out.
fn write_variable_len(f: &mut FileHandle, value: u32) {
    let [b3, b2, b1, b0] = [21, 14, 7, 0].map(|shift| (value >> shift).to_le_bytes()[0] & 0x7F);
    let tb = [b3 | 0x80, b2 | 0x80, b1 | 0x80, b0];
    let length = match value {
        0..=0x7F => 1,
        0x80..=0x3FFF => 2,
        0x4000..=0x001F_FFFF => 3,
        0x0020_0000..=0x0FFF_FFFF => 4,
        _ => return,
    };
    f.write(&tb[tb.len() - length..]);
}

impl MidiFileData {
    /// `MidiFile::LoadFile`: load a standard MIDI file. `None` where it cannot be opened or breaks
    /// the format.
    #[cfg(any(windows, test))]
    pub(crate) fn load_file(&mut self, filename: &[u8]) -> Option<()> {
        self.blocks.clear();
        self.tempos.clear();
        self.tickdiv = 0;

        let mut file = fio_fopen_file(filename, b"rb", Subdirectory::BASESET_DIR, None)?;
        let header = read_smf_header(&mut file)?;

        /* Only format 0 (single-track) and format 1 (multi-track single-song) are accepted for now */
        if header.format != 0 && header.format != 1 {
            return None;
        }
        /* Doesn't support SMPTE timecode files */
        if header.tickdiv & 0x8000 != 0 {
            return None;
        }
        /* Ticks per beat / parts per quarter note should not be zero. */
        if header.tickdiv == 0 {
            return None;
        }

        self.tickdiv = header.tickdiv;

        for _ in 0..header.tracks {
            read_track_chunk(&mut file, self)?;
        }

        fixup_midi_data(self);
        Some(())
    }

    /// `MidiFile::LoadMpsData`: create MIDI data from song data for the original Microprose music
    /// drivers. Appends into `self` without clearing, matching `midifile.cpp:830`. `None` where
    /// the data is damaged.
    pub(crate) fn load_mps_data(&mut self, data: &[u8]) -> Option<()> {
        mps::MpsMachine::new(data, self)?.play_into()?;
        fixup_midi_data(self);
        Some(())
    }

    /// `MidiFile::WriteSMF`: write a Standard MIDI File containing the decoded music to the file
    /// `filename`. Returns true if the file was written to completion.
    pub(crate) fn write_smf(&self, filename: &[u8]) -> bool {
        let of = fio_fopen_file(filename, b"wb", Subdirectory::NO_DIRECTORY, None);
        of.and_then(|mut f| self.write_smf_to(&mut f)).is_some()
    }

    /// The part of [`Self::write_smf`] behind the opened file. `None` at a command that no file
    /// can hold, and where the tempos or a command lack their end, past which the original reads.
    fn write_smf_to(&self, f: &mut FileHandle) -> Option<()> {
        /* SMF header */
        f.write(b"MThd"); // block name
        f.write(&[0x00, 0x00, 0x00, 0x06]); // BE32 block length, always 6 bytes
        f.write(&[0x00, 0x00]); // writing format 0 (all in one track)
        f.write(&[0x00, 0x01]); // containing 1 track (BE16)
        f.write(&self.tickdiv.to_be_bytes()); // tickdiv in BE16

        /* Track header */
        f.write(b"MTrk"); // block name
        f.write(&[0; 4]); // BE32 block length, unknown at this time

        /* Determine position to write the actual track block length at */
        let tracksizepos = position_to_size(f.tell()).wrapping_sub(4);

        /* Write blocks in sequence */
        let mut lasttime = 0_u32;
        let mut tempos = self.tempos.iter();
        let mut nexttempo = tempos.next();
        for block in &self.blocks {
            let mut needtime;
            /* If a tempo change occurred between two blocks, rather than
             * at start of this one, start over with delta time for the block. */
            loop {
                let tempo = nexttempo?;

                /* Check if there is a tempo change before this block */
                let time = block.ticktime.min(tempo.ticktime);

                /* Write delta time for block */
                write_variable_len(f, time.wrapping_sub(lasttime));
                lasttime = time;
                needtime = false;

                /* Write tempo change if there is one */
                if tempo.ticktime <= block.ticktime {
                    let [_, t2, t1, t0] = tempo.tempo.to_be_bytes();
                    f.write(&[MidiStatus::MIDIST_SMF_META.0, 0x51, 0x03, t2, t1, t0]);
                    nexttempo = tempos.next();
                    needtime = true;
                }
                if tempo.ticktime >= block.ticktime {
                    break;
                }
                /* Start loop over at same index */
            }

            /* Write each block data command */
            let mut dp = block.data.as_slice();
            while let Some(&command) = dp.first() {
                /* Always zero delta time inside blocks */
                if needtime {
                    f.write(&[0]);
                }
                needtime = true;

                /* Check message type and write appropriate number of bytes */
                let length = match MidiStatus(command).message() {
                    MidiStatus::MIDIST_NOTEOFF
                    | MidiStatus::MIDIST_NOTEON
                    | MidiStatus::MIDIST_POLYPRESS
                    | MidiStatus::MIDIST_CONTROLLER
                    | MidiStatus::MIDIST_PITCHBEND => 3,
                    MidiStatus::MIDIST_PROGCHG | MidiStatus::MIDIST_CHANPRESS => 2,
                    /* Sysex needs to measure length and write that as well */
                    _ if command == MidiStatus::MIDIST_SYSEX.0 => {
                        f.write(&[command]);
                        let end = MidiStatus::MIDIST_ENDSYSEX.0;
                        let sysexlen = dp[1..].iter().position(|&byte| byte == end)?;
                        write_variable_len(f, size_to_u32(sysexlen));
                        f.write(&dp[1..][..sysexlen]);
                        dp = &dp[sysexlen + 2..];
                        continue;
                    }
                    /* Fail for any other commands */
                    _ => return None,
                };
                let (message, rest) = dp.split_at_checked(length)?;
                f.write(message);
                dp = rest;
            }
        }

        /* End of track marker */
        f.write(&[0x00, MidiStatus::MIDIST_SMF_META.0, 0x2F, 0x00]);

        /* Fill out the RIFF block length */
        let trackendpos = position_to_size(f.tell());
        f.seek(tracksizepos, SEEK_SET);
        // blindly assume we never produce files larger than 2 GB
        let tracksize = trackendpos.wrapping_sub(tracksizepos).wrapping_sub(4);
        f.write(&size_to_u32(tracksize).to_be_bytes());

        Some(())
    }
}

/// Shared empty [`MidiFileData`] snapshot so [`MidiFile::new`] and [`MidiFile::move_from`] perform
/// no heap allocation on song handoff.
#[cfg(any(windows, test))]
fn empty_data() -> Arc<MidiFileData> {
    static EMPTY: std::sync::LazyLock<Arc<MidiFileData>> =
        std::sync::LazyLock::new(|| Arc::new(MidiFileData::default()));
    Arc::clone(&EMPTY)
}

#[cfg(any(windows, test))]
impl MidiFile {
    /// Construct an empty `MidiFile`. Does not touch the console registry so worker threads can
    /// safely construct instances.
    pub(crate) fn new() -> Self {
        Self {
            id: NEXT_MIDIFILE_ID.fetch_add(1, Ordering::Relaxed),
            data: empty_data(),
        }
    }

    /// Construct a `MidiFile` from pre-built [`MidiFileData`] for playback oracle tests.
    #[cfg(test)]
    pub(crate) fn from_data_for_test(data: MidiFileData) -> Self {
        Self {
            id: NEXT_MIDIFILE_ID.fetch_add(1, Ordering::Relaxed),
            data: Arc::new(data),
        }
    }

    /// The current decoded song data snapshot.
    pub(crate) const fn data(&self) -> &Arc<MidiFileData> {
        &self.data
    }

    /// Publish this `MidiFile`'s current snapshot at load entry (`midifile.cpp:454,832`).
    fn publish_entry(&self) {
        *lock_instance() = Some((self.id, Arc::clone(&self.data)));
    }

    /// Refresh the published snapshot on load completion only if this instance is still published.
    fn refresh_published(&self) {
        let mut instance = lock_instance();
        if instance.as_ref().is_some_and(|(id, _)| *id == self.id) {
            *instance = Some((self.id, Arc::clone(&self.data)));
        }
    }

    /// `MidiFile::LoadFile`: clear, publish at entry, load outside the lock, and refresh if still
    /// published.
    pub(crate) fn load_file(&mut self, filename: &[u8]) -> bool {
        self.load_file_with(filename, || {})
    }

    /// Core of [`Self::load_file`] with a zero-cost hook between entry publication and file I/O
    /// so tests can deterministically interleave a superseding [`Self::move_from`].
    fn load_file_with(&mut self, filename: &[u8], after_publish: impl FnOnce()) -> bool {
        self.data = empty_data();
        self.publish_entry();
        after_publish();
        let mut working = MidiFileData::default();
        let loaded = working.load_file(filename).is_some();
        self.data = Arc::new(working);
        self.refresh_published();
        loaded
    }

    /// `MidiFile::LoadMpsData`: publish at entry, append outside the lock (without clearing,
    /// matching `midifile.cpp:830`), and refresh if still published.
    pub(crate) fn load_mps_data(&mut self, data: &[u8]) -> bool {
        self.publish_entry();
        let loaded = Arc::make_mut(&mut self.data).load_mps_data(data).is_some();
        self.refresh_published();
        loaded
    }

    /// `MidiFile::LoadSong`. A song whose CAT entry is missing returns `false` without touching
    /// `self` or the published song.
    pub(crate) fn load_song(&mut self, song: &MusicSongInfo) -> bool {
        match song.filetype {
            MusicTrackType::MTT_STANDARDMIDI => self.load_file(&song.filename),
            MusicTrackType::MTT_MPSMIDI => match song_data(song) {
                Some(songdata) => self.load_mps_data(&songdata),
                None => false,
            },
            _ => not_reached(),
        }
    }

    /// `MidiFile::MoveFrom`: move data from `other` to `self`, clear `other`, and publish `self`.
    pub(crate) fn move_from(&mut self, other: &mut Self) {
        self.data = std::mem::replace(&mut other.data, empty_data());
        *lock_instance() = Some((self.id, Arc::clone(&self.data)));
    }
}

#[cfg(any(windows, test))]
impl Default for MidiFile {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(any(windows, test))]
impl Drop for MidiFile {
    fn drop(&mut self) {
        let mut instance = lock_instance();
        if instance.as_ref().is_some_and(|(id, _)| *id == self.id) {
            *instance = None;
        }
    }
}

/// The data of a song in a CAT file.
#[expect(
    clippy::cast_sign_loss,
    reason = "the original passes the int cat_index as size_t"
)]
fn song_data(song: &MusicSongInfo) -> Option<Vec<u8>> {
    get_music_cat_entry_data(&song.filename, song.cat_index as usize)
}

/// `MidiFile::GetSMFFile`: get the name of a Standard MIDI File for a given song.
/// For songs already in SMF format, just returns the original.
/// Otherwise the song is converted, written to a temporary-ish file, and the written filename is
/// returned. Returns the full filename, `None` if failed.
///
/// The original has the song that it converts published as the current one meanwhile, which
/// nobody sees: the console runs on the game's side, as this does.
#[cfg(unix)]
pub(crate) fn get_smf_file(song: &MusicSongInfo) -> Option<Vec<u8>> {
    if song.filetype == MusicTrackType::MTT_STANDARDMIDI {
        return [Subdirectory::BASESET_DIR, Subdirectory::OLD_GM_DIR]
            .into_iter()
            .map(|subdir| fio_find_full_path(subdir, &song.filename))
            .find(|filename| !filename.is_empty());
    }

    if song.filetype != MusicTrackType::MTT_MPSMIDI {
        return None;
    }

    let mut tempdirname =
        fio_get_directory(Searchpath::SP_AUTODOWNLOAD_DIR, Subdirectory::BASESET_DIR);
    let basename = song.filename.rsplit(|&c| c == PATHSEPCHAR).next()?;
    /* Remove all '.' characters from filename */
    tempdirname.extend(basename.iter().filter(|&&c| c != b'.'));

    append_path_separator(&mut tempdirname);
    fio_create_directory(&tempdirname);

    let output_filename = format(format_args!(
        "{}{}.mid",
        Bytes(&tempdirname),
        song.cat_index
    ));

    if file_exists(&output_filename) {
        /* If the file already exists, assume it's the correct decoded data */
        return Some(output_filename);
    }

    let songdata = song_data(song)?;

    register_console_midi_commands();
    let mut midifile = MidiFileData::default();
    midifile.load_mps_data(&songdata)?;
    midifile
        .write_smf(&output_filename)
        .then_some(output_filename)
}

/// `CmdDumpSMF`: write the current song to a file.
fn cmd_dump_smf(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        iconsole_print(
            CC_HELP,
            b"Write the current song to a Standard MIDI File. Usage: 'dumpsmf <filename>'.",
        );
        return true;
    }
    let &[_, name] = argv else {
        iconsole_print(
            CC_WARNING,
            b"You must specify a filename to write MIDI data to.",
        );
        return false;
    };

    let Some(midifile) = lock_instance().as_ref().map(|(_, data)| Arc::clone(data)) else {
        iconsole_print(
            CC_ERROR,
            b"There is no MIDI file loaded currently, make sure music is playing, \
              and you're using a driver that works with raw MIDI.",
        );
        return false;
    };

    let filename = [fios_get_screenshot_dir(), name].concat();
    iconsole_print!(CC_INFO, "Dumping MIDI to '{}'.", Bytes(&filename));

    if midifile.write_smf(&filename) {
        iconsole_print(CC_INFO, b"File written successfully.");
        true
    } else {
        iconsole_print(CC_ERROR, b"An error occurred writing MIDI file.");
        false
    }
}

/// `RegisterConsoleMidiCommands`: register `dumpsmf` once. On Windows this runs during console
/// startup (`console_cmds::iconsole_std_lib_register`), matching the original's pre-`main` static
/// `MidiFile` objects; on Unix it runs lazily on the first `get_smf_file` conversion.
pub(crate) fn register_console_midi_commands() {
    static REGISTERED: Once = Once::new();
    REGISTERED.call_once(|| cmd_register(b"dumpsmf", IConsoleCmdProc::Rust(cmd_dump_smf), None));
}
