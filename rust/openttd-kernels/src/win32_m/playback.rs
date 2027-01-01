/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Cross-platform timer playback core of `music/win32_m.cpp`.
//!
//! Owns the state machine of `TimerCallback` over [`Win32MidiOutput`] so it compiles and is
//! compared against the pinned original on Linux as well as running against `WinMM` on Windows.

use crate::debug::debug;
use crate::midi::{
    MidiController, MidiEvent, MidiStatus, MidiSysexMessage, PlaybackSegment, dispatch_block,
    midi_get_standard_sysex_message, scale_volume,
};
use crate::midifile::{MidiFile, MidiFileData};
use std::sync::Arc;

/// `SysEx` payload whose backing memory is guaranteed to outlive asynchronous `WinMM` submission.
pub(crate) enum OwnedSysex {
    /// Static standard `SysEx` message (e.g. `RESET_GM`, `ROLAND_SET_REVERB`).
    Static(&'static [u8]),
    /// Byte range within a retained `MidiFileData` block (`blocks[block_index].data[range]`).
    SongBlock {
        file: Arc<MidiFileData>,
        block_index: usize,
        range: std::ops::Range<usize>,
    },
}

#[cfg(test)]
impl OwnedSysex {
    /// View the underlying `SysEx` bytes in tests.
    pub(crate) fn as_bytes(&self) -> &[u8] {
        match self {
            Self::Static(bytes) => bytes,
            Self::SongBlock {
                file,
                block_index,
                range,
            } => &file.blocks[*block_index].data[range.clone()],
        }
    }
}

/// Output and clock interface for [`Win32MidiCore`].
pub(crate) trait Win32MidiOutput {
    /// `timeGetTime()`.
    fn time_get_time(&mut self) -> u32;
    /// `midiOutReset`.
    fn reset(&mut self);
    /// `midiOutShortMsg`.
    fn short_msg(&mut self, msg: u32);
    /// `TransmitSysex` for an owned static or song-backed `SysEx` payload.
    fn sysex(&mut self, msg: OwnedSysex);
    /// `timeKillEvent`.
    fn kill_timer(&mut self, timer_id: u32);
}

/// Playback state driven by `TimerCallback` (`_midi` fields in `win32_m.cpp`).
pub(crate) struct Win32MidiCore {
    /// obtained timer precision value
    pub(crate) time_period: u32,
    /// ID of active multimedia timer
    pub(crate) timer_id: u32,

    /// flag indicating that playback is active
    pub(crate) playing: bool,
    /// flag for starting playback of `next_file` at next opportunity
    pub(crate) do_start: i32,
    /// flag for stopping playback at next opportunity
    pub(crate) do_stop: bool,
    /// current effective volume setting
    pub(crate) current_volume: u8,
    /// volume setting to change to
    pub(crate) new_volume: u8,
    /// ticks remaining before the next volume update (`static int volume_throttle` in `TimerCallback`)
    pub(crate) volume_throttle: i32,

    /// file currently being played from
    pub(crate) current_file: MidiFile,
    /// segment info for current playback
    pub(crate) current_segment: PlaybackSegment,
    /// timestamp current file began playback
    pub(crate) playback_start_time: u32,
    /// next block index to send
    pub(crate) current_block: usize,
    /// upcoming file to play
    pub(crate) next_file: MidiFile,
    /// segment info for upcoming file
    pub(crate) next_segment: PlaybackSegment,

    /// last seen volume controller values in raw data
    pub(crate) channel_volumes: [u8; 16],
}

impl Win32MidiCore {
    /// Create a zeroed playback core.
    pub(crate) fn new() -> Self {
        Self {
            time_period: 0,
            timer_id: 0,
            playing: false,
            do_start: 0,
            do_stop: false,
            current_volume: 0,
            new_volume: 0,
            volume_throttle: 0,
            current_file: MidiFile::new(),
            current_segment: PlaybackSegment::default(),
            playback_start_time: 0,
            current_block: 0,
            next_file: MidiFile::new(),
            next_segment: PlaybackSegment::default(),
            channel_volumes: [0; 16],
        }
    }

    /// Advance the 4-step song startup state machine (`win32_m.cpp:150–194`).
    /// Returns `true` if `timer_tick` should return early (waiting for the next step).
    fn step_start_sequence(&mut self, out: &mut impl Win32MidiOutput) -> bool {
        /* Have a delay between playback start steps, prevents jumbled-together notes at the start of song */
        if out.time_get_time().wrapping_sub(self.playback_start_time) < 50 {
            return true;
        }
        debug!(
            driver,
            2, "Win32-MIDI: timer: do_start step {}", self.do_start
        );

        if self.do_start == 1 {
            /* Send "all notes off" */
            out.reset();
            self.playback_start_time = out.time_get_time();
            self.do_start = 2;

            return true;
        } else if self.do_start == 2 {
            /* Reset the device to General MIDI defaults */
            out.sysex(OwnedSysex::Static(midi_get_standard_sysex_message(
                MidiSysexMessage::RESET_GM,
            )));
            self.playback_start_time = out.time_get_time();
            self.do_start = 3;

            return true;
        } else if self.do_start == 3 {
            /* Set up device-specific effects */
            out.sysex(OwnedSysex::Static(midi_get_standard_sysex_message(
                MidiSysexMessage::ROLAND_SET_REVERB,
            )));
            self.playback_start_time = out.time_get_time();
            self.do_start = 4;

            return true;
        } else if self.do_start == 4 {
            /* Load the new file */
            self.current_file.move_from(&mut self.next_file);
            std::mem::swap(&mut self.next_segment, &mut self.current_segment);
            self.current_segment.start_block = 0;
            self.playback_start_time = out.time_get_time();
            self.playing = true;
            self.do_start = 0;
            self.current_block = 0;

            self.channel_volumes.fill(127);
            /* Invalidate current volume. */
            self.current_volume = u8::MAX;
            self.volume_throttle = 0;
        }
        false
    }

    /// Skip the beginning of a song to `current_segment.start` with 31,250 bps preload delay
    /// compensation (`win32_m.cpp:215–240`).
    #[expect(
        clippy::cast_possible_truncation,
        reason = "block.realtime / 1000 and preload_bytes * 1000 / 3125 wrap into DWORD (win32_m.cpp)"
    )]
    #[expect(
        clippy::cast_sign_loss,
        reason = "block.realtime / 1000 converts to DWORD wrapping mod 2^32 (win32_m.cpp)"
    )]
    fn apply_start_segment(&mut self) {
        /* find first block after start time and pretend playback started earlier
         * this is to allow all blocks prior to the actual start to still affect playback,
         * as they may contain important controller and program changes */
        let mut preload_bytes = 0_usize;
        for (bl, block) in self.current_file.data().blocks.iter().enumerate() {
            preload_bytes += block.data.len();
            if block.ticktime >= self.current_segment.start {
                let sign = if block.realtime < 0 { "-" } else { "" };
                let abs_us = block.realtime.unsigned_abs();
                if self.current_segment.r#loop {
                    debug!(
                        driver,
                        2,
                        "Win32-MIDI: timer: loop from block {} (ticktime {}, realtime {}{}.{:03}, bytes {})",
                        bl,
                        block.ticktime,
                        sign,
                        abs_us / 1000,
                        abs_us % 1000,
                        preload_bytes
                    );
                    self.current_segment.start_block = bl;
                    break;
                }
                /* Calculate offset start time for playback.
                 * The preload_bytes are used to compensate for delay in transmission over traditional serial MIDI interfaces,
                 * which have a bitrate of 31,250 bits/sec, and transmit 1+8+1 start/data/stop bits per byte.
                 * The delay compensation is needed to avoid time-compression of following messages.
                 */
                debug!(
                    driver,
                    2,
                    "Win32-MIDI: timer: start from block {} (ticktime {}, realtime {}{}.{:03}, bytes {})",
                    bl,
                    block.ticktime,
                    sign,
                    abs_us / 1000,
                    abs_us % 1000,
                    preload_bytes
                );
                let block_ms = (block.realtime / 1000) as u32;
                let delay_ms = (preload_bytes.wrapping_mul(1000) / 3125) as u32;
                self.playback_start_time = self
                    .playback_start_time
                    .wrapping_sub(block_ms.wrapping_sub(delay_ms));
                break;
            }
        }
    }

    /// `TimerCallback`: realtime MIDI playback service routine, called under `_midi.lock`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "block.realtime / 1000 converts to DWORD wrapping mod 2^32 (win32_m.cpp)"
    )]
    #[expect(
        clippy::cast_sign_loss,
        reason = "block.realtime / 1000 converts to DWORD wrapping mod 2^32 (win32_m.cpp)"
    )]
    pub(crate) fn timer_tick(&mut self, timer_id: u32, out: &mut impl Win32MidiOutput) {
        /* check for stop */
        if self.do_stop {
            debug!(driver, 2, "Win32-MIDI: timer: do_stop is set");
            out.reset();
            self.playing = false;
            self.do_stop = false;
            return;
        }

        /* check for start/restart/change song */
        if self.do_start != 0 {
            if self.step_start_sequence(out) {
                return;
            }
        } else if !self.playing {
            /* not playing, stop the timer */
            debug!(driver, 2, "Win32-MIDI: timer: not playing, stopping timer");
            out.kill_timer(timer_id);
            self.timer_id = 0;
            return;
        }

        /* check for volume change */
        if self.current_volume != self.new_volume {
            if self.volume_throttle == 0 {
                debug!(driver, 2, "Win32-MIDI: timer: volume change");
                self.current_volume = self.new_volume;
                self.volume_throttle = (20 / self.time_period).cast_signed();
                for ch in 0..16_u8 {
                    let vol =
                        scale_volume(self.channel_volumes[usize::from(ch)], self.current_volume);
                    transmit_channel_msg(
                        out,
                        MidiStatus::MIDIST_CONTROLLER.on(ch),
                        MidiController::MIDICT_CHANVOLUME.0,
                        vol,
                    );
                }
            } else {
                self.volume_throttle -= 1;
            }
        }

        /* skip beginning of file? */
        if self.current_segment.start > 0
            && self.current_block == 0
            && self.current_segment.start_block == 0
        {
            self.apply_start_segment();
        }

        /* play pending blocks */
        let current_time = out.time_get_time();
        let playback_time = current_time.wrapping_sub(self.playback_start_time);
        let file_data = Arc::clone(self.current_file.data());
        while self.current_block < file_data.blocks.len() {
            let block = &file_data.blocks[self.current_block];

            /* check that block isn't at end-of-song override */
            if self.current_segment.end > 0 && block.ticktime >= self.current_segment.end {
                if self.current_segment.r#loop {
                    self.current_block = self.current_segment.start_block;
                    let start_ms = (file_data
                        .blocks
                        .get(self.current_block)
                        .map_or(0, |b| b.realtime)
                        / 1000) as u32;
                    self.playback_start_time = out.time_get_time().wrapping_sub(start_ms);
                } else {
                    self.do_stop = true;
                }
                break;
            }
            /* check that block is not in the future */
            if block.realtime / 1000 > i64::from(playback_time) {
                break;
            }

            let block_index = self.current_block;
            dispatch_block(
                &block.data,
                &mut self.channel_volumes,
                self.current_volume,
                |event| match event {
                    MidiEvent::Channel(status, p1, p2) => {
                        transmit_channel_msg(out, status, p1, p2);
                    }
                    MidiEvent::Sysex(range) => out.sysex(OwnedSysex::SongBlock {
                        file: Arc::clone(&file_data),
                        block_index,
                        range,
                    }),
                },
            );

            self.current_block += 1;
        }

        /* end? */
        if self.current_block == file_data.blocks.len() {
            if self.current_segment.r#loop {
                self.current_block = self.current_segment.start_block;
                let start_ms = (file_data
                    .blocks
                    .get(self.current_block)
                    .map_or(0, |b| b.realtime)
                    / 1000) as u32;
                self.playback_start_time = out.time_get_time().wrapping_sub(start_ms);
            } else {
                self.do_stop = true;
            }
        }
    }
}

/// `TransmitChannelMsg`: pack and emit a 2- or 3-byte MIDI channel message.
fn transmit_channel_msg(out: &mut impl Win32MidiOutput, status: u8, p1: u8, p2: u8) {
    out.short_msg(u32::from(status) | (u32::from(p1) << 8) | (u32::from(p2) << 16));
}
