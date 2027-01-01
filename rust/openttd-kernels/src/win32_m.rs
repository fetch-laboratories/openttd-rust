/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Music playback for Windows (`music/win32_m.cpp`, `music/win32_m.h`).
//!
//! # Contract
//!
//! - `MIDI` guards the `WinMM` handle, timer state and [`playback::Win32MidiCore`]; `timer_callback`
//!   uses `try_lock()` and returns immediately if busy.
//! - Lock order: `MIDI` is always acquired before `MIDIFILE_INSTANCE` (`move_from`). `play_song`
//!   loads into a local `MidiFile` before locking `MIDI`.
//! - `PLAYING` and `DO_START` mirror `core.playing` and `core.do_start` so `is_song_playing` reads
//!   them lock-free.
//! - Each async `SysEx` buffer wraps `MIDIHDR` at offset 0 alongside an `Option<Arc<MidiFileData>>`
//!   so the song buffer outlives Windows' async read across song switches until `midi_out_proc`
//!   reclaims it on `MM_MOM_DONE`. `midi_out_proc` never locks `MIDI`, so `midiOutReset` in `Stop`
//!   cannot deadlock.

pub(crate) mod playback;

#[cfg(windows)]
mod driver_impl {
    use super::playback::{OwnedSysex, Win32MidiCore, Win32MidiOutput};
    use crate::base_media_music::MusicSongInfo;
    use crate::debug::{Bytes, debug, level};
    use crate::driver::{DriverFactory, get_driver_param, get_driver_param_int};
    use crate::midifile::{MidiFile, MidiFileData};
    use crate::music_driver::MusicDriver;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
    use std::sync::{Arc, LazyLock, Mutex, PoisonError};
    use windows_sys::Win32::Media::Audio::{
        CALLBACK_FUNCTION, HMIDIOUT, MIDIHDR, MIDIOUTCAPSW, midiOutClose, midiOutGetDevCapsW,
        midiOutGetNumDevs, midiOutLongMsg, midiOutOpen, midiOutPrepareHeader, midiOutReset,
        midiOutShortMsg, midiOutUnprepareHeader,
    };
    use windows_sys::Win32::Media::{
        MM_MOM_DONE, MMSYSERR_NOERROR, TIME_CALLBACK_FUNCTION, TIME_PERIODIC, TIMECAPS,
        timeBeginPeriod, timeEndPeriod, timeGetDevCaps, timeGetTime, timeKillEvent, timeSetEvent,
    };

    /// `MIDI_MAPPER` (`(UINT)-1`). `windows-sys` defines `MM_MIDI_MAPPER = 1`, not `MIDI_MAPPER`.
    const MIDI_MAPPER: u32 = u32::MAX;

    /// `sizeof(MIDIHDR)`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the size of a small WinMM record"
    )]
    const MIDIHDR_SIZE: u32 = size_of::<MIDIHDR>() as u32;

    /// `sizeof(MIDIOUTCAPSW)`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the size of a small WinMM record"
    )]
    const MIDIOUTCAPSW_SIZE: u32 = size_of::<MIDIOUTCAPSW>() as u32;

    /// `sizeof(TIMECAPS)`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the size of a small WinMM record"
    )]
    const TIMECAPS_SIZE: u32 = size_of::<TIMECAPS>() as u32;

    /// Prepared `SysEx` header with an owned `Arc<MidiFileData>` keeping the song buffer alive until
    /// `MM_MOM_DONE`. `hdr` sits at offset 0 so `LPMIDIHDR` recovers `*mut SysexHeader`.
    #[repr(C)]
    struct SysexHeader {
        hdr: MIDIHDR,
        _keep_alive: Option<Arc<MidiFileData>>,
    }
    const _: () = assert!(std::mem::offset_of!(SysexHeader, hdr) == 0);

    /// `WinMM` state guarded by `MIDI`.
    struct Win32MidiState {
        /// handle to open `midiOut`
        midi_out: HMIDIOUT,
        /// playback state machine
        core: Win32MidiCore,
    }

    // SAFETY: `HMIDIOUT` is a WinMM handle guarded by `MIDI` and used across the main thread and
    // multimedia timer callback, matching `_midi.midi_out` in `win32_m.cpp`.
    #[expect(
        unsafe_code,
        reason = "HMIDIOUT is a thread-safe WinMM handle guarded by MIDI"
    )]
    unsafe impl Send for Win32MidiState {}

    /// `_midi`: `WinMM` handle, timer state, and playback core.
    static MIDI: LazyLock<Mutex<Win32MidiState>> = LazyLock::new(|| {
        Mutex::new(Win32MidiState {
            midi_out: null_mut(),
            core: Win32MidiCore::new(),
        })
    });

    /// Atomic mirrors for lock-free `IsSongPlaying()`.
    static PLAYING: AtomicBool = AtomicBool::new(false);
    static DO_START: AtomicI32 = AtomicI32::new(0);

    /// Synchronize the lock-free playback indicators from the core under `MIDI`.
    fn sync_playing(core: &Win32MidiCore) {
        PLAYING.store(core.playing, Ordering::Release);
        DO_START.store(core.do_start, Ordering::Release);
    }

    /// `WinMM` output backend for [`Win32MidiCore::timer_tick`].
    struct Win32MidiOut {
        midi_out: HMIDIOUT,
    }

    impl Win32MidiOutput for Win32MidiOut {
        #[expect(unsafe_code, reason = "WinMM clock query with no preconditions")]
        fn time_get_time(&mut self) -> u32 {
            // SAFETY: `timeGetTime` has no preconditions.
            unsafe { timeGetTime() }
        }

        #[expect(unsafe_code, reason = "WinMM reset on open HMIDIOUT under MIDI lock")]
        fn reset(&mut self) {
            // SAFETY: The module's contract: `midi_out` is open while `MIDI` is held.
            unsafe { midiOutReset(self.midi_out) };
        }

        #[expect(unsafe_code, reason = "WinMM short message on open HMIDIOUT")]
        fn short_msg(&mut self, msg: u32) {
            // SAFETY: The module's contract: `midi_out` is open while `MIDI` is held.
            unsafe { midiOutShortMsg(self.midi_out, msg) };
        }

        #[expect(
            unsafe_code,
            reason = "WinMM async SysEx submission with packed MIDIHDR raw-pointer access"
        )]
        #[expect(
            clippy::cast_possible_truncation,
            reason = "static_cast<DWORD>(msg_end - msg_start) (win32_m.cpp)"
        )]
        fn sysex(&mut self, msg: OwnedSysex) {
            let (ptr, len, keep_alive) = match msg {
                OwnedSysex::Static(bytes) => (bytes.as_ptr(), bytes.len(), None),
                OwnedSysex::SongBlock {
                    file,
                    block_index,
                    range,
                } => {
                    let slice = &file.blocks[block_index].data[range];
                    (slice.as_ptr(), slice.len(), Some(file))
                }
            };
            /* prepare header */
            let hdr = MIDIHDR {
                lpData: ptr.cast_mut(),
                dwBufferLength: len as u32,
                ..MIDIHDR::default()
            };
            let raw = Box::into_raw(Box::new(SysexHeader {
                hdr,
                _keep_alive: keep_alive,
            }));
            // SAFETY: `raw` is a valid heap-allocated `SysexHeader` with `MIDIHDR` at offset 0.
            // `ptr` points either into static memory (`OwnedSysex::Static`) or into the heap buffer
            // of `keep_alive: Arc<MidiFileData>` moved into `SysexHeader._keep_alive`, which stays
            // live and immutable until `midi_out_proc` reclaims `raw` on `MM_MOM_DONE`.
            // Accesses to `MIDIHDR` fields use raw pointers only (`MIDIHDR` is `packed(1)`). If
            // `midiOutPrepareHeader` succeeds, ownership passes unconditionally to `midiOutLongMsg`
            // (matching `win32_m.cpp:87–91`) and is reclaimed on `MM_MOM_DONE` in `midi_out_proc`.
            unsafe {
                let hdr_ptr = &raw mut (*raw).hdr;
                if midiOutPrepareHeader(self.midi_out, hdr_ptr, MIDIHDR_SIZE) == MMSYSERR_NOERROR {
                    /* transmit - just point directly into the data buffer */
                    let len = std::ptr::addr_of!((*raw).hdr.dwBufferLength).read_unaligned();
                    std::ptr::addr_of_mut!((*raw).hdr.dwBytesRecorded).write_unaligned(len);
                    let _ = raw.expose_provenance();
                    midiOutLongMsg(self.midi_out, hdr_ptr, MIDIHDR_SIZE);
                } else {
                    drop(Box::from_raw(raw));
                }
            }
        }

        #[expect(unsafe_code, reason = "WinMM timer cancellation under MIDI lock")]
        fn kill_timer(&mut self, timer_id: u32) {
            // SAFETY: `timer_id` is the active multimedia timer ID passed to `timer_callback`.
            unsafe { timeKillEvent(timer_id) };
        }
    }

    /// `MidiOutProc`: reclaim prepared `SysEx` headers once Windows finishes transmitting them.
    ///
    /// # Safety
    /// Called by `WinMM` for the open `midi_out` device; on `MM_MOM_DONE`, `param1` is the address
    /// of a `SysexHeader` submitted by [`Win32MidiOut::sysex`].
    #[expect(unsafe_code, reason = "WinMM callback reclaiming boxed SysexHeader")]
    unsafe extern "system" fn midi_out_proc(
        hmo: HMIDIOUT,
        msg: u32,
        _instance: usize,
        param1: usize,
        _param2: usize,
    ) {
        if msg == MM_MOM_DONE {
            let raw = std::ptr::with_exposed_provenance_mut::<SysexHeader>(param1);
            // SAFETY: This function's contract; `SysexHeader` has `MIDIHDR` at offset 0.
            unsafe {
                midiOutUnprepareHeader(hmo, &raw mut (*raw).hdr, MIDIHDR_SIZE);
                drop(Box::from_raw(raw));
            }
        }
    }

    /// `TimerCallback`: multimedia timer callback driving MIDI playback.
    ///
    /// # Safety
    /// Called by `WinMM` on the multimedia timer thread while the timer is active.
    #[expect(unsafe_code, reason = "WinMM multimedia timer callback")]
    unsafe extern "system" fn timer_callback(
        timer_id: u32,
        _msg: u32,
        _user: usize,
        _dw1: usize,
        _dw2: usize,
    ) {
        /* Ensure only one timer callback is running at once, and prevent races on status flags */
        let Ok(mut state) = MIDI.try_lock() else {
            return;
        };
        let mut out = Win32MidiOut {
            midi_out: state.midi_out,
        };
        state.core.timer_tick(timer_id, &mut out);
        sync_playing(&state.core);
    }

    /// `MusicDriver_Win32`: the Windows `WinMM` music player.
    struct MusicDriverWin32;

    /// `FMusicDriver_Win32`: factory for Windows' music player.
    pub(crate) fn factory() -> DriverFactory {
        crate::music_driver::factory(5, "win32", "Win32 Music Driver", &MusicDriverWin32)
    }

    impl MusicDriver for MusicDriverWin32 {
        #[expect(
            unsafe_code,
            reason = "WinMM device enumeration, open, and timer setup"
        )]
        fn start(&self, parm: &[&[u8]]) -> Result<(), &'static str> {
            debug!(driver, 2, "Win32-MIDI: Start: initializing");

            let resolution = get_driver_param_int(parm, b"resolution", 5);
            let mut port = get_driver_param_int(parm, b"port", -1).cast_unsigned();
            let portname = get_driver_param(parm, b"portname");

            /* Enumerate ports either for selecting port by name, or for debug output */
            if portname.is_some() || level(|l| l.driver) > 0 {
                // SAFETY: `midiOutGetNumDevs` has no preconditions.
                let numports = unsafe { midiOutGetNumDevs() };
                debug!(driver, 1, "Win32-MIDI: Found {} output devices:", numports);
                for tryport in 0..numports {
                    let mut moc = MIDIOUTCAPSW::default();
                    // SAFETY: `moc` is writable for `MIDIOUTCAPSW_SIZE` bytes.
                    if unsafe {
                        midiOutGetDevCapsW(tryport as usize, &raw mut moc, MIDIOUTCAPSW_SIZE)
                    } == MMSYSERR_NOERROR
                    {
                        // Copy packed `szPname` to an aligned local before slicing (avoids E0793).
                        let pname = moc.szPname;
                        let mut buf = [0_u8; 128];
                        let tryportname = crate::win32::convert_from_fs(
                            crate::win32::until_nul(&pname),
                            &mut buf,
                        );

                        /* Compare requested and detected port name.
                         * If multiple ports have the same name, this will select the last matching port, and the debug output will be confusing. */
                        if portname.is_some_and(|name| name == tryportname) {
                            port = tryport;
                        }

                        debug!(
                            driver,
                            1,
                            "MIDI port {:2}: {}{}",
                            tryport,
                            Bytes(tryportname),
                            if tryport == port { " [selected]" } else { "" }
                        );
                    }
                }
            }

            let devid = if port == u32::MAX { MIDI_MAPPER } else { port };
            let resolution = crate::math::clamp(resolution, 1, 20).cast_unsigned();

            let mut midi_out: HMIDIOUT = null_mut();
            // SAFETY: `midi_out` is writable; `midi_out_proc` has the WinMM callback signature.
            if unsafe {
                midiOutOpen(
                    &raw mut midi_out,
                    devid,
                    midi_out_proc as *const () as usize,
                    0,
                    CALLBACK_FUNCTION,
                )
            } != MMSYSERR_NOERROR
            {
                return Err("could not open midi device");
            }

            // SAFETY: `midi_out` was just opened.
            unsafe { midiOutReset(midi_out) };

            /* prepare multimedia timer */
            let mut timecaps = TIMECAPS::default();
            // SAFETY: `timecaps` is writable for `TIMECAPS_SIZE` bytes.
            if unsafe { timeGetDevCaps(&raw mut timecaps, TIMECAPS_SIZE) } == MMSYSERR_NOERROR {
                let time_period = resolution.max(timecaps.wPeriodMin).min(timecaps.wPeriodMax);
                // SAFETY: `time_period` lies within the reported timer caps.
                if unsafe { timeBeginPeriod(time_period) } == MMSYSERR_NOERROR {
                    /* success */
                    let mut state = MIDI.lock().unwrap_or_else(PoisonError::into_inner);
                    state.midi_out = midi_out;
                    state.core.time_period = time_period;
                    debug!(
                        driver,
                        2, "Win32-MIDI: Start: timer resolution is {}", time_period
                    );
                    return Ok(());
                }
            }

            // SAFETY: `midi_out` was opened above and is not stored on failure.
            unsafe { midiOutClose(midi_out) };
            Err("could not set timer resolution")
        }

        #[expect(
            unsafe_code,
            reason = "WinMM timer teardown and midiOut close under MIDI lock"
        )]
        fn stop(&self) {
            let mut state = MIDI.lock().unwrap_or_else(PoisonError::into_inner);

            if state.core.timer_id != 0 {
                // SAFETY: `timer_id` is the active multimedia timer.
                unsafe { timeKillEvent(state.core.timer_id) };
                state.core.timer_id = 0;
            }

            // SAFETY: `time_period` and `midi_out` were initialized by `start`. `midi_out_proc`
            // does not acquire `MIDI`, so `midiOutReset` flushing `MM_MOM_DONE` cannot deadlock.
            unsafe {
                timeEndPeriod(state.core.time_period);
                midiOutReset(state.midi_out);
                midiOutClose(state.midi_out);
            }
            state.midi_out = null_mut();
        }

        #[expect(unsafe_code, reason = "starts the WinMM multimedia timer")]
        fn play_song(&self, song: &MusicSongInfo) {
            debug!(driver, 2, "Win32-MIDI: PlaySong: entry");

            let mut new_song = MidiFile::new();
            if !new_song.load_song(song) {
                return;
            }
            debug!(driver, 2, "Win32-MIDI: PlaySong: Loaded song");

            let mut state = MIDI.lock().unwrap_or_else(PoisonError::into_inner);

            state.core.next_file.move_from(&mut new_song);
            state.core.next_segment.start = song.override_start.cast_unsigned();
            state.core.next_segment.end = song.override_end.cast_unsigned();
            state.core.next_segment.r#loop = song.r#loop;

            debug!(driver, 2, "Win32-MIDI: PlaySong: setting flag");
            state.core.do_stop = state.core.playing;
            state.core.do_start = 1;
            sync_playing(&state.core);

            if state.core.timer_id == 0 {
                debug!(driver, 2, "Win32-MIDI: PlaySong: starting timer");
                // SAFETY: `timer_callback` has the WinMM timer callback signature; `MIDI` is live.
                state.core.timer_id = unsafe {
                    timeSetEvent(
                        state.core.time_period,
                        state.core.time_period,
                        Some(timer_callback),
                        0,
                        TIME_PERIODIC | TIME_CALLBACK_FUNCTION,
                    )
                };
            }
        }

        fn stop_song(&self) {
            debug!(driver, 2, "Win32-MIDI: StopSong: entry");
            let mut state = MIDI.lock().unwrap_or_else(PoisonError::into_inner);
            debug!(driver, 2, "Win32-MIDI: StopSong: setting flag");
            state.core.do_stop = true;
        }

        fn is_song_playing(&self) -> bool {
            PLAYING.load(Ordering::Acquire) || DO_START.load(Ordering::Acquire) != 0
        }

        fn set_volume(&self, vol: u8) {
            let mut state = MIDI.lock().unwrap_or_else(PoisonError::into_inner);
            state.core.new_volume = vol;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::Write as _;

        /// The `WinMM` music driver starts and stops, or fails with an original error text where
        /// the runner has no MIDI device, and repeats with the same result.
        #[test]
        fn the_driver_starts_and_stops_or_says_why_not_and_does_so_again() {
            let attempt = || {
                let result = MusicDriverWin32.start(&[]);
                if result.is_ok() {
                    MusicDriverWin32.stop();
                }
                result
            };
            let first = attempt();
            writeln!(std::io::stderr(), "observed: win32_m: {first:?}").expect("stderr");
            if let Err(message) = first {
                assert!(
                    message == "could not open midi device"
                        || message == "could not set timer resolution",
                    "unexpected win32_m error: {message}"
                );
            }
            assert_eq!(attempt(), first);
        }
    }
}

#[cfg(windows)]
pub(crate) use driver_impl::factory;
