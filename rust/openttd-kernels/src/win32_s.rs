/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of sound for Windows (`sound/win32_s.cpp`).
//!
//! # Contract
//!
//! - The main thread starts and stops the driver. [`SoundDriver::start`] fills the headers before
//!   the sound thread exists, and [`SoundDriver::stop`] touches them only after its wait for that
//!   thread.
//! - In between, the sound thread owns a header and its samples while the header's `is_queued` is
//!   clear. `waveOutWrite` gives them to Windows, which says in [`wave_out_proc`] that it is done
//!   with them; that clears the flag, and the thread's load of it comes after. The event says only
//!   that something happened to some buffer.
//! - Windows writes to a header behind Rust's back, so nothing here forms a reference to one.
//!
//! The original has Windows signal the event itself (`CALLBACK_EVENT`) and reads `WHDR_INQUEUE` in
//! the header, a plain field that Windows may write at that moment. Here a function of the driver
//! gets the same messages (`CALLBACK_FUNCTION`) and signals the event for each.

use crate::driver::{DriverFactory, get_driver_param_int};
use crate::error_func::terminate;
use crate::game_state::GameState;
use crate::mixer::{mx_initialize, mx_mix_samples};
use crate::sound_driver::{SoundDriver, error};
use std::borrow::Cow;
use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::Media::Audio::{
    CALLBACK_FUNCTION, WAVE_FORMAT_PCM, WAVE_MAPPER, WAVEFORMATEX, WAVEHDR, waveOutClose,
    waveOutOpen, waveOutPrepareHeader, waveOutReset, waveOutUnprepareHeader, waveOutWrite,
};
use windows_sys::Win32::Media::{MM_WOM_DONE, MMSYSERR_NOERROR};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateThread, INFINITE, SetEvent, SignalObjectAndWait, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONINFORMATION, MessageBoxW};
use windows_sys::w;

/// `sizeof(WAVEHDR)`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the size of a small record"
)]
const HEADER_SIZE: u32 = size_of::<WAVEHDR>() as u32;

/// A header, which the type itself packs, at the alignment that the system's C headers give its
/// place, and whether Windows has it.
#[repr(C, align(8))]
struct Header {
    wave_hdr: UnsafeCell<WAVEHDR>,
    is_queued: AtomicBool,
}
#[expect(unsafe_code, reason = "headers that two threads hand to each other")]
// SAFETY: The module's contract says which thread reaches a header.
unsafe impl Sync for Header {}

/// The headers of `_wave_hdr`.
static WAVE_HDR: [Header; 2] = [const {
    Header {
        wave_hdr: UnsafeCell::new(WAVEHDR {
            lpData: null_mut(),
            dwBufferLength: 0,
            dwBytesRecorded: 0,
            dwUser: 0,
            dwFlags: 0,
            dwLoops: 0,
            lpNext: null_mut(),
            reserved: 0,
        }),
        is_queued: AtomicBool::new(false),
    }
}; 2];
/// The samples of `_wave_hdr`, which only the main thread allocates and frees.
static SAMPLES: GameState<[Vec<i16>; 2]> = GameState::new([Vec::new(), Vec::new()]);
static WAVEOUT: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
static BUFSIZE: GameState<i32> = GameState::new(0);
static THREAD: GameState<HANDLE> = GameState::new(null_mut());
static EVENT: AtomicPtr<c_void> = AtomicPtr::new(null_mut());

/// `SoundDriver_Win32`: implementation of the sound driver for Windows.
struct SoundDriverWin32;

/// `FSoundDriver_Win32`: factory for the sound driver for Windows.
pub(crate) fn factory() -> DriverFactory {
    crate::sound_driver::factory(
        9,
        "win32",
        "Win32 WaveOut Sound Driver (param hz,samples)",
        &SoundDriverWin32,
    )
}

/// `PrepareHeader`.
#[expect(unsafe_code, reason = "fills a header and gives it to the system")]
fn prepare_header(hdr: &Header, samples: &mut Vec<i16>, bufsize: i32) -> Result<(), &'static str> {
    let bytes = bufsize.wrapping_mul(4);
    let Ok(length) = u32::try_from(bytes) else {
        // Nothing catches what `std::make_unique` throws.
        terminate("bad allocation");
    };
    // Without samples, the header still needs the address of an allocation.
    *samples = vec![0; (length as usize / 2).max(1)];
    hdr.is_queued.store(false, Ordering::Relaxed);
    let hdr = hdr.wave_hdr.get();
    // SAFETY: The module's contract: no other thread has the header yet.
    let result = unsafe {
        (*hdr).dwBufferLength = length;
        (*hdr).dwFlags = 0;
        (*hdr).lpData = samples.as_mut_ptr().cast();
        waveOutPrepareHeader(WAVEOUT.load(Ordering::Acquire), hdr, HEADER_SIZE)
    };
    if result != MMSYSERR_NOERROR {
        return Err("waveOutPrepareHeader failed");
    }
    Ok(())
}

/// What Windows tells of the device: that it opened, closed, or is done with a header.
///
/// # Safety
/// Windows calls this for the device of [`open`], whose event is live until after the device has
/// closed.
#[expect(unsafe_code, reason = "a callback of the system")]
unsafe extern "system" fn wave_out_proc(
    _: *mut c_void,
    msg: u32,
    _: usize,
    param1: usize,
    _: usize,
) {
    if msg == MM_WOM_DONE {
        let done = WAVE_HDR
            .iter()
            .find(|hdr| hdr.wave_hdr.get().addr() == param1);
        if let Some(hdr) = done {
            hdr.is_queued.store(false, Ordering::Release);
        }
    }
    // SAFETY: This function's contract. It is one of the calls that Windows allows here.
    unsafe { SetEvent(EVENT.load(Ordering::Acquire)) };
}

/// `SoundThread`.
#[expect(unsafe_code, reason = "fills the buffers that the system plays")]
unsafe extern "system" fn sound_thread(_: *mut c_void) -> u32 {
    crate::thread::set_current_thread_name(b"ottd:win-sound");

    loop {
        for Header {
            wave_hdr,
            is_queued,
        } in &WAVE_HDR
        {
            if is_queued.load(Ordering::Acquire) {
                continue;
            }
            let hdr = wave_hdr.get();
            // SAFETY: The module's contract: the thread has the header until `waveOutWrite`.
            unsafe {
                mx_mix_samples((*hdr).lpData.cast(), (*hdr).dwBufferLength / 4);
                is_queued.store(true, Ordering::Relaxed);
                let waveout = WAVEOUT.load(Ordering::Acquire);
                if waveOutWrite(waveout, hdr, HEADER_SIZE) != MMSYSERR_NOERROR {
                    MessageBoxW(
                        null_mut(),
                        w!("Sounds are disabled until restart."),
                        w!("waveOutWrite failed"),
                        MB_ICONINFORMATION,
                    );
                    return 0;
                }
            }
        }
        // SAFETY: The event lives until `stop` has waited for this thread.
        unsafe { WaitForSingleObject(EVENT.load(Ordering::Acquire), INFINITE) };
        if WAVEOUT.load(Ordering::Acquire).is_null() {
            return 0;
        }
    }
}

/// The part of `Start` that throws its error messages.
#[expect(unsafe_code, reason = "opens the device and starts the thread")]
fn open(wfex: &WAVEFORMATEX) -> Result<(), &'static str> {
    // SAFETY: The module's contract; the system copies the format.
    unsafe {
        let event = CreateEventW(null(), 0, 0, null());
        EVENT.store(event, Ordering::Release);
        if event.is_null() {
            return Err("Failed to create event");
        }

        if waveOutOpen(
            WAVEOUT.as_ptr(),
            WAVE_MAPPER,
            wfex,
            wave_out_proc as *const () as usize,
            0,
            CALLBACK_FUNCTION,
        ) != MMSYSERR_NOERROR
        {
            return Err("waveOutOpen failed");
        }

        mx_initialize(wfex.nSamplesPerSec);

        for (hdr, samples) in WAVE_HDR.iter().zip(&mut *SAMPLES.get()) {
            prepare_header(hdr, samples, *BUFSIZE.get())?;
        }

        let thread = CreateThread(null(), 8192, Some(sound_thread), null(), 0, null_mut());
        *THREAD.get() = thread;
        if thread.is_null() {
            return Err("Failed to create thread");
        }
    }
    Ok(())
}

impl SoundDriver for SoundDriverWin32 {
    #[expect(unsafe_code, reason = "stores the size that the headers get")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "WAVE_FORMAT_PCM, which wFormatTag takes (win32_s.cpp)"
    )]
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        let samples_per_sec = get_driver_param_int(parm, b"hz", 44100).cast_unsigned();
        let block_align = (2 * 16) / 8;
        let wfex = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 2,
            nSamplesPerSec: samples_per_sec,
            nAvgBytesPerSec: samples_per_sec.wrapping_mul(u32::from(block_align)),
            nBlockAlign: block_align,
            wBitsPerSample: 16,
            cbSize: 0,
        };

        /* Limit buffer size to prevent overflows. */
        let bufsize = get_driver_param_int(parm, b"samples", 1024).min(i32::from(u16::MAX));
        // SAFETY: The module's contract: only the main thread reaches it.
        unsafe { *BUFSIZE.get() = bufsize };

        open(&wfex).map_err(|message| {
            self.stop();
            error(message)
        })
    }

    #[expect(unsafe_code, reason = "ends the thread and closes the device")]
    fn stop(&self) {
        /* Stop the sound thread. */
        let waveout = WAVEOUT.swap(null_mut(), Ordering::AcqRel);
        let event = EVENT.load(Ordering::Acquire);
        // SAFETY: The module's contract. After a start that failed, handles are null, which the
        // system refuses.
        unsafe {
            let thread = *THREAD.get();
            SignalObjectAndWait(event, thread, INFINITE, 0);

            /* Close the sound device. */
            waveOutReset(waveout);
            for (hdr, samples) in WAVE_HDR.iter().zip(&mut *SAMPLES.get()) {
                waveOutUnprepareHeader(waveout, hdr.wave_hdr.get(), HEADER_SIZE);
                *samples = Vec::new();
            }
            waveOutClose(waveout);

            CloseHandle(thread);
            CloseHandle(event);
        }
    }

    fn get_name(&self) -> &'static str {
        "win32"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// Windows' message about a header clears the flag of that one alone, and each message
    /// signals the event.
    #[test]
    #[expect(unsafe_code, reason = "sends the messages of the system")]
    fn a_finished_header_is_the_threads_again() {
        const MM_WOM_OPEN: u32 = 955;
        // SAFETY: An event of the test's process, and the messages that the system sends.
        unsafe {
            let event = CreateEventW(null(), 0, 0, null());
            EVENT.store(event, Ordering::Release);
            let state = || {
                let queued = WAVE_HDR
                    .each_ref()
                    .map(|hdr| hdr.is_queued.load(Ordering::Acquire));
                (queued, WaitForSingleObject(event, 0))
            };
            for hdr in &WAVE_HDR {
                hdr.is_queued.store(true, Ordering::Release);
            }
            wave_out_proc(null_mut(), MM_WOM_OPEN, 0, 0, 0);
            assert_eq!(state(), ([true, true], 0));
            assert_ne!(state().1, 0);
            wave_out_proc(
                null_mut(),
                MM_WOM_DONE,
                0,
                WAVE_HDR[1].wave_hdr.get().addr(),
                0,
            );
            assert_eq!(state(), ([true, false], 0));
            CloseHandle(event);
        }
    }

    /// The driver starts and stops, or fails with a text of the original where there is no
    /// device, and does the same once more.
    #[test]
    fn the_driver_starts_and_stops_or_says_why_not_and_does_so_again() {
        let attempt = || {
            let result = SoundDriverWin32.start(&[b"hz=22050", b"samples=512"]);
            if result.is_ok() {
                SoundDriverWin32.stop();
            }
            assert!(WAVEOUT.load(Ordering::Acquire).is_null());
            result.map_err(|error| String::from_utf8_lossy(&error).into_owned())
        };
        let first = attempt();
        // The runner of the tests shows this line, which libtest does not capture.
        writeln!(std::io::stderr(), "observed: win32: {first:?}").expect("the standard error");
        if let Err(message) = &first {
            assert_eq!(message, "waveOutOpen failed");
        }
        assert_eq!(attempt(), first);
    }
}
