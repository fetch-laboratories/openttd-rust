/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Decoder for "MPS MIDI" format data.
//! This format for MIDI music is also used in a few other Microprose games contemporary with Transport Tycoon.
//!
//! The song data are usually packed inside a CAT file, with one CAT chunk per song. The song titles are used as names for the CAT chunks.
//!
//! Unlike the Standard MIDI File format, which is based on the IFF structure, the MPS MIDI format is best described as two linked lists of sub-tracks,
//! the first list contains a number of reusable "segments", and the second list contains the "master tracks". Each list is prefixed with a byte
//! giving the number of elements in the list, and the actual list is just a byte count (LE16 format) for the segment/track followed by the actual data,
//! there is no index as such, so the entire data must be seeked through to build an index.
//!
//! The actual MIDI data inside each track is almost standard MIDI, prefixing every event with a delay, encoded using the same variable-length format
//! used in SMF. A few status codes have changed meaning in MPS MIDI: 0xFE changes control from master track to a segment, 0xFD returns from a segment
//! to the master track, and 0xFF is used to end the song. (In Standard MIDI all those values must only occur in real-time data.)
//!
//! As implemented in the original decoder, there is no support for recursively calling segments from segments, i.e. code 0xFE must only occur in
//! a master track, and code 0xFD must only occur in a segment. There are no checks made for this, it's assumed that the only input data will ever
//! be the original game music, not music from other games, or new productions.
//!
//! Additionally, some program change and controller events are given special meaning, see comments in the code.
//!
//! A step that would read outside the data gives `None`, with which the song is refused. The one
//! exception is the applause that ends a song, which may lack the delay after it.

use crate::midi::{MidiController, MidiStatus};
use crate::midifile::{DataBlock, MidiFileData, TempoChange};

/// Starting parameter and playback status for one channel/track
#[derive(Clone, Copy)]
struct Channel {
    /// program selected, used for velocity scaling (lookup into programvelocities array)
    cur_program: u8,
    /// last midi status code seen
    running_status: MidiStatus,
    /// frames until next command
    delay: u16,
    /// next byte to play this channel from
    playpos: u32,
    /// start position of master track
    startpos: u32,
    /// next return position after playing a segment
    returnpos: u32,
}

/// `MpsMidiStatus`: overridden MIDI status codes used in the data format
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct MpsMidiStatus(u8);
impl MpsMidiStatus {
    /// resume playing master track from stored position
    const MPSMIDIST_SEGMENT_RETURN: Self = Self(0xFD);
    /// store current position of master track playback, and begin playback of a segment
    const MPSMIDIST_SEGMENT_CALL: Self = Self(0xFE);
    /// immediately end the song
    const MPSMIDIST_ENDSONG: Self = Self(0xFF);
}

/// `MpsMachine`.
pub(super) struct MpsMachine<'a> {
    /// playback status for each MIDI channel
    channels: [Channel; 16],
    /// pointers into songdata to repeatable data segments
    segments: Vec<u32>,
    /// ticker that increments when playing a frame, decrements before playing a frame
    tempo_ticks: i16,
    /// threshold for actually playing a frame
    current_tempo: i16,
    /// starting tempo of song
    initial_tempo: i16,
    /// not-end-of-song flag
    shouldplayflag: bool,

    /// raw data array
    songdata: &'a [u8],
    /// recipient of data
    target: &'a mut MidiFileData,
}

/// Frames/ticks per second for music playback
const TEMPO_RATE: i16 = 148;
/// Base note velocities for various GM programs
#[rustfmt::skip]
const PROGRAMVELOCITIES: [u8; 128] = [
    100, 100, 100, 100, 100,  90, 100, 100, 100, 100, 100,  90, 100, 100, 100, 100,
    100, 100,  85, 100, 100, 100, 100, 100, 100, 100, 100, 100,  90,  90, 110,  80,
    100, 100, 100,  90,  70, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100,
    100, 100,  90, 100, 100, 100, 100, 100, 100, 120, 100, 100, 100, 120, 100, 127,
    100, 100,  90, 100, 100, 100, 100, 100, 100,  95, 100, 100, 100, 100, 100, 100,
    100, 100, 100, 100, 100, 100, 100, 115, 100, 100, 100, 100, 100, 100, 100, 100,
    100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100,
    100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100, 100,
];
/// The velocity of a program that the table lacks, such as the one before the first change of the
/// program: that of most programs.
const OTHER_VELOCITY: u8 = 100;

/// Read a byte of `songdata` at `pos` and move on to the next.
fn read_byte(songdata: &[u8], pos: &mut u32) -> Option<u8> {
    let b = *songdata.get(*pos as usize)?;
    *pos = pos.wrapping_add(1);
    Some(b)
}

/// The position after the segment or track at `pos`, which starts with an offset to the next.
fn next_part(songdata: &[u8], mut pos: u32) -> Option<u32> {
    let start = pos;
    let offset = [
        read_byte(songdata, &mut pos)?,
        read_byte(songdata, &mut pos)?,
    ];
    Some(start.wrapping_add(u16::from_le_bytes(offset).into()))
}

/// Read an SMF-style variable length value (note duration) from `songdata` at `pos`, which moves
/// on to the next byte after the value read.
fn read_variable_length(songdata: &[u8], pos: &mut u32) -> Option<u16> {
    let mut res = 0_u16;
    loop {
        let b = read_byte(songdata, pos)?;
        res = (res << 7) + u16::from(b & 0x7F);
        if b & 0x80 == 0 {
            return Some(res);
        }
    }
}

impl<'a> MpsMachine<'a> {
    /// Construct a TTD DOS music format decoder of the song `songdata` from a CAT file, which adds
    /// the decoded data to `target`.
    pub(super) fn new(songdata: &'a [u8], target: &'a mut MidiFileData) -> Option<Self> {
        let mut pos = 0;

        /* First byte is the initial "tempo" */
        let initial_tempo = read_byte(songdata, &mut pos)?.into();

        /* Next byte is a count of callable segments */
        let loopmax = read_byte(songdata, &mut pos)?;
        let mut segments = Vec::with_capacity(loopmax.into());
        for _ in 0..loopmax {
            /* Segments form a linked list in the stream,
             * first two bytes in each is an offset to the next.
             * Two bytes between offset to next and start of data
             * are unaccounted for. */
            segments.push(pos.wrapping_add(4));
            pos = next_part(songdata, pos)?;
        }

        /* After segments follows list of master tracks for each channel,
         * also prefixed with a byte counting actual tracks. */
        let mut channels = [Channel {
            cur_program: 0xFF,
            running_status: MidiStatus(0),
            delay: 0,
            playpos: 0,
            startpos: 0,
            returnpos: 0,
        }; 16];
        let loopmax = read_byte(songdata, &mut pos)?;
        for _ in 0..loopmax {
            /* Similar structure to segments list, but also has
             * the MIDI channel number as a byte before the offset
             * to next track. */
            let ch = read_byte(songdata, &mut pos)?;
            channels.get_mut(usize::from(ch))?.startpos = pos.wrapping_add(4);
            pos = next_part(songdata, pos)?;
        }

        Some(Self {
            channels,
            segments,
            tempo_ticks: 0,
            current_tempo: 0,
            initial_tempo,
            shouldplayflag: false,
            songdata,
            target,
        })
    }

    /// Prepare for playback from the beginning. Resets the song pointer for every track to the beginning.
    fn restart_song(&mut self) -> Option<()> {
        for chandata in &mut self.channels {
            if chandata.startpos != 0 {
                /* Active track, set position to beginning */
                chandata.playpos = chandata.startpos;
                chandata.delay = read_variable_length(self.songdata, &mut chandata.playpos)?;
            } else {
                /* Inactive track, mark as such */
                chandata.playpos = 0;
                chandata.delay = 0;
            }
        }
        Some(())
    }

    /// Play one frame of data from one channel
    fn play_channel_frame(&mut self, outblock: &mut DataBlock, channel: u8) -> Option<u16> {
        let songdata = self.songdata;
        let chandata = &mut self.channels[usize::from(channel)];

        loop {
            /* Read command/status byte */
            let mut b1 = read_byte(songdata, &mut chandata.playpos)?;

            let mut applauded = false;
            match MpsMidiStatus(b1) {
                /* Command 0xFE, call segment from master track */
                MpsMidiStatus::MPSMIDIST_SEGMENT_CALL => {
                    let segment = read_byte(songdata, &mut chandata.playpos)?;
                    chandata.returnpos = chandata.playpos;
                    chandata.playpos = *self.segments.get(usize::from(segment))?;
                }
                /* Command 0xFD, return from segment to master track */
                MpsMidiStatus::MPSMIDIST_SEGMENT_RETURN => {
                    chandata.playpos = chandata.returnpos;
                    chandata.returnpos = 0;
                }
                /* Command 0xFF, end of song */
                MpsMidiStatus::MPSMIDIST_ENDSONG => {
                    self.shouldplayflag = false;
                    return Some(0);
                }
                _ => {
                    /* Regular MIDI channel message status byte */
                    if b1 >= 0x80 {
                        /* Save the status byte as running status for the channel
                         * and read another byte for first parameter to command */
                        chandata.running_status = MidiStatus(b1);
                        b1 = read_byte(songdata, &mut chandata.playpos)?;
                    }
                    match chandata.running_status.message() {
                        MidiStatus::MIDIST_NOTEOFF | MidiStatus::MIDIST_NOTEON => {
                            /* Note on, read velocity and scale according to rules; 0 is a note off */
                            let b2 = read_byte(songdata, &mut chandata.playpos)?;
                            let scale = if channel == 9 {
                                /* Percussion channel, fixed velocity scaling not in the table */
                                0x50
                            } else {
                                /* Regular channel, use scaling from table */
                                let program = usize::from(chandata.cur_program);
                                *PROGRAMVELOCITIES.get(program).unwrap_or(&OTHER_VELOCITY)
                            };
                            let velocity = u16::from(b2) * u16::from(scale);
                            let [b2, _] = (velocity / 128).to_le_bytes();
                            outblock.append(&[MidiStatus::MIDIST_NOTEON.on(channel), b1, b2]);
                        }
                        MidiStatus::MIDIST_CONTROLLER => {
                            let mut b2 = read_byte(songdata, &mut chandata.playpos)?;
                            if MidiController(b1) == MidiController::MIDICT_MODE_MONO {
                                /* Unknown what the purpose of this is.
                                 * Occurs in "Can't get There from Here" and in "Aliens Ate my Railway" a few times each.
                                 * Possibly intended to give hints to other (non-GM) music drivers decoding the song.
                                 */
                            } else if b1 == 0 {
                                /* Standard MIDI controller 0 is "bank select", override meaning to change tempo.
                                 * This is not actually used in any of the original songs. */
                                if b2 != 0 {
                                    self.current_tempo = i16::from(b2) * 48 / 60;
                                }
                            } else {
                                if MidiController(b1) == MidiController::MIDICT_EFFECTS1 {
                                    /* Override value of this controller, default mapping is Reverb Send Level according to MMA RP-023.
                                     * Unknown what the purpose of this particular value is. */
                                    b2 = 30;
                                }
                                let status = MidiStatus::MIDIST_CONTROLLER.on(channel);
                                outblock.append(&[status, b1, b2]);
                            }
                        }
                        MidiStatus::MIDIST_PROGCHG => {
                            if b1 == 0x7E {
                                /* Program change to "Applause" is originally used
                                 * to cause the song to loop, but that gets handled
                                 * separately in the output driver here.
                                 * Just end the song. */
                                self.shouldplayflag = false;
                                applauded = true;
                            } else {
                                /* Used for note velocity scaling lookup */
                                chandata.cur_program = b1;
                                /* Two programs translated to a third, this is likely to
                                 * provide three different velocity scalings of "brass". */
                                if b1 == 0x57 || b1 == 0x3F {
                                    b1 = 0x3E;
                                }
                                outblock.append(&[MidiStatus::MIDIST_PROGCHG.on(channel), b1]);
                            }
                        }
                        MidiStatus::MIDIST_PITCHBEND => {
                            let b2 = read_byte(songdata, &mut chandata.playpos)?;
                            outblock.append(&[MidiStatus::MIDIST_PITCHBEND.on(channel), b1, b2]);
                        }
                        _ => {}
                    }
                }
            }

            let newdelay = match read_variable_length(songdata, &mut chandata.playpos) {
                None if applauded => return Some(0),
                newdelay => newdelay?,
            };
            if newdelay != 0 {
                return Some(newdelay);
            }
        }
    }

    /// Play one frame of data into a block. Returns whether the song goes on.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the sixteen channels are below 256"
    )]
    fn play_frame(&mut self, block: &mut DataBlock) -> Option<bool> {
        /* Update tempo/ticks counter */
        self.tempo_ticks = self.tempo_ticks.wrapping_sub(self.current_tempo);
        if self.tempo_ticks > 0 {
            return Some(true);
        }
        self.tempo_ticks += TEMPO_RATE;

        /* Look over all channels, play those active */
        for ch in 0..self.channels.len() {
            if self.channels[ch].playpos != 0 {
                if self.channels[ch].delay == 0 {
                    self.channels[ch].delay = self.play_channel_frame(block, ch as u8)?;
                }
                let delay = &mut self.channels[ch].delay;
                *delay = delay.wrapping_sub(1);
            }
        }

        Some(self.shouldplayflag)
    }

    /// Perform playback of whole song.
    pub(super) fn play_into(mut self) -> Option<()> {
        /* Tempo seems to be handled as TEMPO_RATE = 148 ticks per second.
         * Use this as the tickdiv, and define the tempo to be somewhat less than one second (1M microseconds) per quarter note.
         * This value was found experimentally to give a very close approximation of the correct playback speed.
         * MIDI software loading exported files will show a bogus tempo, but playback will be correct. */
        self.target.tickdiv = TEMPO_RATE.unsigned_abs();
        self.target.tempos.push(TempoChange {
            ticktime: 0,
            tempo: 980_500,
        });

        /* Initialize playback simulation */
        self.restart_song()?;
        self.shouldplayflag = true;
        self.current_tempo = self.initial_tempo * 24 / 60;
        self.tempo_ticks = self.current_tempo;

        /* Always reset percussion channel to program 0 */
        let mut data_block = DataBlock::at(0);
        data_block.append(&[MidiStatus::MIDIST_PROGCHG.on(9), 0x00]);
        self.target.blocks.push(data_block);

        /* Technically should be an endless loop, but having
         * a maximum (about 10 minutes) avoids getting stuck,
         * in case of corrupted data. */
        for tick in 0..100_000 {
            let mut block = DataBlock::at(tick);
            let goes_on = self.play_frame(&mut block)?;
            self.target.blocks.push(block);
            if !goes_on {
                break;
            }
        }
        Some(())
    }
}
