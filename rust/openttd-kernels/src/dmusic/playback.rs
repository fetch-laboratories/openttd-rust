/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Cross-platform playback thread state machine of `music/dmusic.cpp` (`MidiThreadProc`,
//! `TransmitChannelMsg`, `TransmitSysex`, `TransmitNotesOff`).
//!
//! Runs over [`DMusicOutput`] so it compiles and is compared against the pinned original on Linux
//! as well as running against `DirectMusic` COM interfaces on Windows.

use crate::debug::debug;
use crate::midi::{
    MidiController, MidiEvent, MidiStatus, MidiSysexMessage, PlaybackSegment, dispatch_block,
    midi_get_standard_sysex_message, scale_volume,
};
use crate::midifile::MidiFile;

/// `DirectMusic` time base is 100 ns.
pub(crate) const MS_TO_REFTIME: i64 = 1000 * 10;
/// Time base of the midi file reader is 1 us.
pub(crate) const MIDITIME_TO_REFTIME: i64 = 10;

/// Clock, buffer, port, sleep, and shared playback-flag interface for [`run_playback_loop`].
pub(crate) trait DMusicOutput {
    /// `clock->GetTime(&t)`.
    fn get_time(&mut self) -> i64;
    /// `WaitForSingleObject(_thread_event, timeout_ms) == WAIT_OBJECT_0`.
    fn wait_event(&mut self, timeout_ms: u32) -> bool;
    /// `buffer->PackStructured(rt, channel_group, msg)`: returns `false` on `E_OUTOFMEMORY`.
    fn pack_structured(&mut self, rt: i64, channel_group: u32, msg: u32) -> bool;
    /// `buffer->PackUnstructured(rt, channel_group, data.len(), data)`: returns `false` on `E_OUTOFMEMORY`.
    fn pack_unstructured(&mut self, rt: i64, channel_group: u32, data: &[u8]) -> bool;
    /// `buffer->GetUsedBytes(&used)`.
    fn get_used_bytes(&mut self) -> u32;
    /// `_port->PlayBuffer(buffer); buffer->Flush();`.
    fn play_and_flush(&mut self);
    /// `Sleep(ms)`.
    fn sleep(&mut self, ms: u32);
    /// `clock->Release()` at thread exit (`dmusic.cpp:794`).
    fn release_clock(&mut self);

    /// Shared playback flags and handoff.
    fn is_shutdown(&self) -> bool;
    fn is_do_stop(&self) -> bool;
    fn is_do_start(&self) -> bool;
    fn is_playing(&self) -> bool;
    fn set_playing(&mut self, playing: bool);
    fn clear_do_stop(&mut self);
    fn set_do_stop(&mut self);
    fn preload_time(&self) -> i32;
    fn new_volume(&self) -> u8;
    /// Under `_thread_mutex`, move `_playback.next_file` into `current_file`, swap
    /// `_playback.next_segment` with `current_segment`, zero `start_block`, set `playing = true`,
    /// and clear `do_start`.
    fn take_next_song(
        &mut self,
        current_file: &mut MidiFile,
        current_segment: &mut PlaybackSegment,
    );
}

/// `TransmitChannelMsg`: pack a 2- or 3-byte channel message, flushing and retrying once on
/// `E_OUTOFMEMORY`.
fn transmit_channel_msg(out: &mut impl DMusicOutput, rt: i64, status: u8, p1: u8, p2: u8) {
    let msg = u32::from(status) | (u32::from(p1) << 8) | (u32::from(p2) << 16);
    if !out.pack_structured(rt, 0, msg) {
        /* Buffer is full, clear it and try again. */
        out.play_and_flush();
        let _ = out.pack_structured(rt, 0, msg);
    }
}

/// `TransmitSysex`: pack a `SysEx` slice, flushing and retrying once on `E_OUTOFMEMORY`.
fn transmit_sysex(out: &mut impl DMusicOutput, rt: i64, data: &[u8]) {
    if !out.pack_unstructured(rt, 0, data) {
        /* Buffer is full, clear it and try again. */
        out.play_and_flush();
        let _ = out.pack_unstructured(rt, 0, data);
    }
}

/// `TransmitStandardSysex`.
fn transmit_standard_sysex(out: &mut impl DMusicOutput, rt: i64, msg: MidiSysexMessage) {
    transmit_sysex(out, rt, midi_get_standard_sysex_message(msg));
}

/// `TransmitNotesOff`: transmit 'Note off' messages to all MIDI channels, reset GM and reverb,
/// flush, and wait until message time has passed.
#[expect(
    clippy::cast_possible_truncation,
    reason = "clamped to 5..=1000 before cast to DWORD (dmusic.cpp:571)"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "clamped to 5..=1000 before cast to DWORD (dmusic.cpp:571)"
)]
fn transmit_notes_off(out: &mut impl DMusicOutput, block_time: i64, cur_time: i64) {
    for ch in 0..16_u8 {
        transmit_channel_msg(
            out,
            block_time.wrapping_add(10),
            MidiStatus::MIDIST_CONTROLLER.on(ch),
            MidiController::MIDICT_MODE_ALLNOTESOFF.0,
            0,
        );
        transmit_channel_msg(
            out,
            block_time.wrapping_add(10),
            MidiStatus::MIDIST_CONTROLLER.on(ch),
            MidiController::MIDICT_SUSTAINSW.0,
            0,
        );
        transmit_channel_msg(
            out,
            block_time.wrapping_add(10),
            MidiStatus::MIDIST_CONTROLLER.on(ch),
            MidiController::MIDICT_MODE_RESETALLCTRL.0,
            0,
        );
    }

    /* Performing a GM reset stops all sound and resets all parameters. */
    transmit_standard_sysex(out, block_time.wrapping_add(20), MidiSysexMessage::RESET_GM);
    transmit_standard_sysex(
        out,
        block_time.wrapping_add(30),
        MidiSysexMessage::ROLAND_SET_REVERB,
    );

    /* Explicitly flush buffer to make sure the messages are processed,
     * as we want sound to stop immediately. */
    out.play_and_flush();

    /* Wait until message time has passed. */
    let wait_ms =
        crate::math::clamp(block_time.wrapping_sub(cur_time) / MS_TO_REFTIME, 5, 1000) as u32;
    out.sleep(wait_ms);
}

/// Mutable state owned by the `DirectMusic` playback worker loop (`dmusic.cpp:581–587`).
struct PlaybackLoopState {
    /// timestamp of the last block sent to the port
    block_time: i64,
    /// timestamp current file began playback
    playback_start_time: i64,
    /// segment info for current playback
    current_segment: PlaybackSegment,
    /// next block index to send
    current_block: usize,
    /// current effective volume setting
    current_volume: u8,
    /// last seen volume controller values in raw data
    channel_volumes: [u8; 16],
    /// wait timeout until the next event
    next_timeout: u32,
}

/// Skip the beginning of a song to `state.current_segment.start`.
fn apply_start_segment(blocks: &[crate::midifile::DataBlock], state: &mut PlaybackLoopState) {
    /* find first block after start time and pretend playback started earlier
     * this is to allow all blocks prior to the actual start to still affect playback,
     * as they may contain important controller and program changes */
    let mut preload_bytes = 0_usize;
    for (bl, block) in blocks.iter().enumerate() {
        preload_bytes += block.data.len();
        if block.ticktime >= state.current_segment.start {
            let sign = if block.realtime < 0 { "-" } else { "" };
            let abs_us = block.realtime.unsigned_abs();
            if state.current_segment.r#loop {
                debug!(
                    driver,
                    2,
                    "DMusic: timer: loop from block {} (ticktime {}, realtime {}{}.{:03}, bytes {})",
                    bl,
                    block.ticktime,
                    sign,
                    abs_us / 1000,
                    abs_us % 1000,
                    preload_bytes
                );
                state.current_segment.start_block = bl;
                break;
            }
            /* Skip the transmission delay compensation performed in the Win32 MIDI driver.
             * The DMusic driver will most likely be used with the MS softsynth, which is not subject to transmission delays.
             */
            debug!(
                driver,
                2,
                "DMusic: timer: start from block {} (ticktime {}, realtime {}{}.{:03}, bytes {})",
                bl,
                block.ticktime,
                sign,
                abs_us / 1000,
                abs_us % 1000,
                preload_bytes
            );
            state.playback_start_time = state
                .playback_start_time
                .wrapping_sub(block.realtime.wrapping_mul(MIDITIME_TO_REFTIME));
            break;
        }
    }
}

/// Stream every block within the `3 * preload_time` lookahead window.
#[expect(
    clippy::cast_possible_truncation,
    reason = "next_timeout is clamped to 0..=1000 before cast to DWORD (dmusic.cpp:718)"
)]
#[expect(
    clippy::cast_sign_loss,
    reason = "next_timeout is clamped to 0..=1000 before cast to DWORD (dmusic.cpp:718)"
)]
fn stream_due_blocks(
    out: &mut impl DMusicOutput,
    blocks: &[crate::midifile::DataBlock],
    current_time: i64,
    state: &mut PlaybackLoopState,
) {
    while state.current_block < blocks.len() {
        let block = &blocks[state.current_block];

        /* check that block isn't at end-of-song override */
        if state.current_segment.end > 0 && block.ticktime >= state.current_segment.end {
            if state.current_segment.r#loop {
                debug!(driver, 2, "DMusic thread: Looping song");
                state.current_block = state.current_segment.start_block;
                let start_rt = blocks.get(state.current_block).map_or(0, |b| b.realtime);
                state.playback_start_time =
                    current_time.wrapping_sub(start_rt.wrapping_mul(MIDITIME_TO_REFTIME));
            } else {
                out.set_do_stop();
            }
            state.next_timeout = 0;
            break;
        }
        /* check that block is not in the future */
        let playback_time = current_time.wrapping_sub(state.playback_start_time);
        let preload = i64::from(out.preload_time());
        let block_rt = block.realtime.wrapping_mul(MIDITIME_TO_REFTIME);
        if block_rt
            > playback_time.wrapping_add(3_i64.wrapping_mul(preload).wrapping_mul(MS_TO_REFTIME))
        {
            /* Stop the thread loop until we are at the preload time of the next block. */
            state.next_timeout = crate::math::clamp(
                block_rt.wrapping_sub(playback_time) / MS_TO_REFTIME - preload,
                0,
                1000,
            ) as u32;
            debug!(
                driver,
                9,
                "DMusic thread: Next event in {} ms (music {}, ref {})",
                state.next_timeout,
                block_rt,
                playback_time
            );
            break;
        }

        /* Timestamp of the current block. */
        state.block_time = state.playback_start_time.wrapping_add(block_rt);
        debug!(
            driver,
            9,
            "DMusic thread: Streaming block {} (cur={}, block={})",
            state.current_block,
            current_time / MS_TO_REFTIME,
            state.block_time / MS_TO_REFTIME
        );

        let ts = state.block_time;
        dispatch_block(
            &block.data,
            &mut state.channel_volumes,
            state.current_volume,
            |event| match event {
                MidiEvent::Channel(status, p1, p2) => {
                    transmit_channel_msg(out, ts, status, p1, p2);
                }
                MidiEvent::Sysex(range) => transmit_sysex(out, ts, &block.data[range]),
            },
        );

        state.current_block += 1;
    }
}

/// `MidiThreadProc`: `DirectMusic` worker playback loop.
pub(crate) fn run_playback_loop(out: &mut impl DMusicOutput) {
    debug!(driver, 2, "DMusic: Entering playback thread");

    let mut last_volume_time = 0_i64; // timestamp of the last volume change
    let mut current_file = MidiFile::new(); // file currently being played from
    let mut state = PlaybackLoopState {
        block_time: 0,
        playback_start_time: 0,
        current_segment: PlaybackSegment::default(),
        current_block: 0,
        current_volume: 0,
        channel_volumes: [0; 16],
        next_timeout: 1000,
    };

    let _ = out.get_time();

    out.play_and_flush();

    loop {
        /* Wait for a signal from the GUI thread or until the time for the next event has come. */
        let signaled = out.wait_event(state.next_timeout);

        if out.is_shutdown() {
            out.set_playing(false);
            break;
        }

        if out.is_do_stop() {
            debug!(driver, 2, "DMusic thread: Stopping playback");

            /* Turn all notes off and wait a bit to allow the messages to be handled. */
            let cur_time = out.get_time();
            transmit_notes_off(out, state.block_time, cur_time);

            out.set_playing(false);
            out.clear_do_stop();
            state.block_time = 0;
            state.next_timeout = 1000;
            continue;
        }

        if signaled && out.is_do_start() {
            debug!(driver, 2, "DMusic thread: Starting playback");
            out.take_next_song(&mut current_file, &mut state.current_segment);
            state.current_block = 0;

            /* Reset playback device between songs. */
            let cur_time = out.get_time();
            transmit_notes_off(out, state.block_time, cur_time);

            state.channel_volumes.fill(127);
            /* Invalidate current volume. */
            state.current_volume = u8::MAX;
            last_volume_time = 0;

            /* Take the current time plus the preload time as the music start time. */
            state.playback_start_time = out
                .get_time()
                .wrapping_add(i64::from(out.preload_time()).wrapping_mul(MS_TO_REFTIME));
        }

        if out.is_playing() {
            let blocks = &current_file.data().blocks;

            /* skip beginning of file? */
            if state.current_segment.start > 0
                && state.current_block == 0
                && state.current_segment.start_block == 0
            {
                apply_start_segment(blocks, &mut state);
            }

            /* Get current playback timestamp. */
            let current_time = out.get_time();

            /* Check for volume change. */
            let new_volume = out.new_volume();
            if state.current_volume != new_volume
                && current_time.wrapping_sub(last_volume_time) > 10 * MS_TO_REFTIME
            {
                debug!(driver, 2, "DMusic thread: volume change");
                state.current_volume = new_volume;
                last_volume_time = current_time;
                for ch in 0..16_u8 {
                    let vol =
                        scale_volume(state.channel_volumes[usize::from(ch)], state.current_volume);
                    transmit_channel_msg(
                        out,
                        state.block_time.wrapping_add(1),
                        MidiStatus::MIDIST_CONTROLLER.on(ch),
                        MidiController::MIDICT_CHANVOLUME.0,
                        vol,
                    );
                }
                out.play_and_flush();
            }

            stream_due_blocks(out, blocks, current_time, &mut state);

            /* Anything in the playback buffer? Send it down the port. */
            if out.get_used_bytes() > 0 {
                out.play_and_flush();
            }

            /* end? */
            if state.current_block == blocks.len() {
                if state.current_segment.r#loop {
                    state.current_block = state.current_segment.start_block;
                    let start_rt = blocks.get(state.current_block).map_or(0, |b| b.realtime);
                    state.playback_start_time = state
                        .block_time
                        .wrapping_sub(start_rt.wrapping_mul(MIDITIME_TO_REFTIME));
                } else {
                    out.set_do_stop();
                }
                state.next_timeout = 0;
            }
        }
    }

    debug!(driver, 2, "DMusic: Exiting playback thread");

    /* Turn all notes off and wait a bit to allow the messages to be handled by real hardware. */
    let cur_time = out.get_time();
    transmit_notes_off(out, state.block_time, cur_time);
    out.sleep(out.preload_time().wrapping_mul(4).cast_unsigned());
    out.release_clock();
}
