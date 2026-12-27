/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `XAudio2` sound driver (`sound/xaudio2_s.cpp`).
//!
//! `windows-sys` has no COM interfaces, so the tables of the four that the driver uses are
//! declared here, from `xaudio2.h` of the Windows SDK. A slot that nothing calls is an address.
//!
//! # Contract
//!
//! - The main thread starts and stops the driver, and only it reaches the statics here.
//! - An interface pointer is live from the call that made it to its `Release` or `DestroyVoice`.
//! - The voice context is live from before the source voice is created until after it is
//!   destroyed; `DestroyVoice` returns once no callback runs. The context's voice is stored before
//!   the voice starts.
//! - One thread at a time submits a buffer: the main thread the first one, and `XAudio2`'s thread
//!   the next one each time a buffer has ended. So one at a time also mixes.

use crate::debug::debug;
use crate::driver::{DriverFactory, get_driver_param_int};
use crate::error_func::terminate;
use crate::game_state::GameState;
use crate::library_loader::{close_library, get_symbol, open_library};
use crate::mixer::{mx_initialize, mx_mix_samples};
use crate::sound_driver::{SoundDriver, error};
use std::borrow::Cow;
use std::cell::UnsafeCell;
use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::sync::atomic::{AtomicPtr, Ordering};
use windows_sys::Win32::Foundation::E_FAIL;
use windows_sys::Win32::Media::Audio::{AudioCategory_GameEffects, WAVE_FORMAT_PCM, WAVEFORMATEX};
use windows_sys::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows_sys::core::{HRESULT, PCWSTR};

/// `XAUDIO2_DLL_A` of the SDK that the game is built with, which `CMake` reads. It is empty where
/// that has no `XAudio2`, and in a check that links nothing.
const XAUDIO2_DLL_A: &str = env!("OPENTTD_XAUDIO2_DLL");
/// `XAUDIO2_DEFAULT_PROCESSOR`.
const XAUDIO2_DEFAULT_PROCESSOR: u32 = 1;

/// The table of `IXAudio2`.
#[repr(C)]
struct XAudio2Table {
    query_interface: usize,
    add_ref: usize,
    release: unsafe extern "system" fn(*mut XAudio2) -> u32,
    register_for_callbacks: usize,
    unregister_for_callbacks: usize,
    create_source_voice: unsafe extern "system" fn(
        this: *mut XAudio2,
        source_voice: *mut *mut SourceVoice,
        source_format: *const WAVEFORMATEX,
        flags: u32,
        max_frequency_ratio: f32,
        callback: *mut StreamingVoiceContext,
        send_list: *const c_void,
        effect_chain: *const c_void,
    ) -> HRESULT,
    create_submix_voice: usize,
    create_mastering_voice: unsafe extern "system" fn(
        this: *mut XAudio2,
        mastering_voice: *mut *mut MasteringVoice,
        input_channels: u32,
        input_sample_rate: u32,
        flags: u32,
        device_id: PCWSTR,
        effect_chain: *const c_void,
        stream_category: i32,
    ) -> HRESULT,
}
/// `IXAudio2`.
#[repr(C)]
struct XAudio2 {
    table: *const XAudio2Table,
}

/// The table of `IXAudio2Voice`, which has no `IUnknown`. `V` is the voice's own type.
#[repr(C)]
struct VoiceTable<V> {
    before_destroy_voice: [usize; 18],
    destroy_voice: unsafe extern "system" fn(*mut V),
}
/// `IXAudio2MasteringVoice`.
#[repr(C)]
struct MasteringVoice {
    table: *const VoiceTable<Self>,
}

/// The table of `IXAudio2SourceVoice`.
#[repr(C)]
struct SourceVoiceTable {
    voice: VoiceTable<SourceVoice>,
    start: unsafe extern "system" fn(*mut SourceVoice, flags: u32, operation_set: u32) -> HRESULT,
    stop: usize,
    submit_source_buffer: unsafe extern "system" fn(
        this: *mut SourceVoice,
        buffer: *const Buffer,
        buffer_wma: *const c_void,
    ) -> HRESULT,
}
/// `IXAudio2SourceVoice`.
#[repr(C)]
struct SourceVoice {
    table: *const SourceVoiceTable,
}

/// The offset of the slot with this index.
const fn slot(index: usize) -> usize {
    index * size_of::<usize>()
}
const _: [(); 1] = [(); (std::mem::offset_of!(XAudio2Table, release) == slot(2)
    && std::mem::offset_of!(XAudio2Table, create_source_voice) == slot(5)
    && std::mem::offset_of!(XAudio2Table, create_mastering_voice) == slot(7)
    && std::mem::offset_of!(VoiceTable<MasteringVoice>, destroy_voice) == slot(18)
    && std::mem::offset_of!(SourceVoiceTable, start) == slot(19)
    && std::mem::offset_of!(SourceVoiceTable, submit_source_buffer) == slot(21))
    as usize];

/// `XAUDIO2_BUFFER`.
#[repr(C, packed(1))]
struct Buffer {
    flags: u32,
    audio_bytes: u32,
    audio_data: *const u8,
    play_begin: u32,
    play_length: u32,
    loop_begin: u32,
    loop_length: u32,
    loop_count: u32,
    context: *mut c_void,
}
#[cfg(target_pointer_width = "64")]
const _: [(); 1] =
    [(); (size_of::<Buffer>() == 44 && std::mem::offset_of!(Buffer, context) == 36) as usize];

/// The table of `IXAudio2VoiceCallback`, which has no `IUnknown`: `OnVoiceProcessingPassStart` and
/// so on.
#[repr(C)]
struct VoiceCallbackTable {
    voice_processing_pass_start: extern "system" fn(*const StreamingVoiceContext, u32),
    voice_processing_pass_end: extern "system" fn(*const StreamingVoiceContext),
    stream_end: extern "system" fn(*const StreamingVoiceContext),
    buffer_start: extern "system" fn(*const StreamingVoiceContext, *mut c_void),
    buffer_end: unsafe extern "system" fn(*const StreamingVoiceContext, *mut c_void),
    loop_end: extern "system" fn(*const StreamingVoiceContext, *mut c_void),
    voice_error: extern "system" fn(*const StreamingVoiceContext, *mut c_void, HRESULT),
}

/// `StreamingVoiceContext`: implementation of the `IXAudio2VoiceCallback` interface. Provides
/// buffered audio to `XAudio2` from the `OpenTTD` mixer.
#[repr(C)]
struct StreamingVoiceContext {
    table: &'static VoiceCallbackTable,
    buffer: UnsafeCell<Vec<i16>>,
    source_voice: AtomicPtr<SourceVoice>,
}

impl StreamingVoiceContext {
    /// A context with a buffer of `buffer_length` samples of 16 bits.
    fn new(buffer_length: usize) -> Self {
        static TABLE: VoiceCallbackTable = VoiceCallbackTable {
            voice_processing_pass_start: on_voice_processing_pass_start,
            voice_processing_pass_end: on_nothing,
            stream_end: on_nothing,
            buffer_start: on_buffer,
            buffer_end: on_buffer_end,
            loop_end: on_buffer,
            voice_error: on_voice_error,
        };
        Self {
            table: &TABLE,
            buffer: UnsafeCell::new(vec![0; buffer_length]),
            source_voice: AtomicPtr::new(null_mut()),
        }
    }

    /// `SubmitBuffer`.
    #[expect(unsafe_code, reason = "fills the buffer and gives it to the voice")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "static_cast<UINT32> of the buffer's size (xaudio2_s.cpp)"
    )]
    fn submit_buffer(&self) -> HRESULT {
        /* Ensure we do have a valid voice */
        let source_voice = self.source_voice.load(Ordering::Acquire);
        if source_voice.is_null() {
            return E_FAIL;
        }

        // SAFETY: The module's contract: the voice has ended the last buffer, and nothing else
        // submits one. The voice copies the record, and reads the samples until the buffer ends.
        unsafe {
            let samples = &mut *self.buffer.get();
            let size = size_of_val(samples.as_slice());
            mx_mix_samples(samples.as_mut_ptr(), (size / 4) as u32);

            let buf = Buffer {
                flags: 0,
                audio_bytes: size as u32,
                // `std::vector::data` of an empty one.
                audio_data: if size == 0 {
                    null()
                } else {
                    samples.as_ptr().cast()
                },
                play_begin: 0,
                play_length: 0,
                loop_begin: 0,
                loop_length: 0,
                loop_count: 0,
                context: null_mut(),
            };

            ((*(*source_voice).table).submit_source_buffer)(source_voice, &raw const buf, null())
        }
    }
}

extern "system" fn on_voice_processing_pass_start(_: *const StreamingVoiceContext, _: u32) {}
/// `OnVoiceProcessingPassEnd` and `OnStreamEnd`.
extern "system" fn on_nothing(_: *const StreamingVoiceContext) {}
/// `OnBufferStart` and `OnLoopEnd`.
extern "system" fn on_buffer(_: *const StreamingVoiceContext, _: *mut c_void) {}
extern "system" fn on_voice_error(_: *const StreamingVoiceContext, _: *mut c_void, _: HRESULT) {}
/// `OnBufferEnd`.
///
/// # Safety
/// The source voice calls this with its context.
#[expect(unsafe_code, reason = "a callback on the live context")]
unsafe extern "system" fn on_buffer_end(context: *const StreamingVoiceContext, _: *mut c_void) {
    // SAFETY: The module's contract.
    unsafe { (*context).submit_buffer() };
}

/// Definition of the "`XAudio2Create`" call used to initialise `XAudio2`
type ApiXAudio2Create =
    unsafe extern "system" fn(xaudio2: *mut *mut XAudio2, flags: u32, processor: u32) -> HRESULT;

static XAUDIO_DLL_HANDLE: GameState<Option<NonNull<c_void>>> = GameState::new(None);
static SOURCE_VOICE: GameState<*mut SourceVoice> = GameState::new(null_mut());
static MASTERING_VOICE: GameState<*mut MasteringVoice> = GameState::new(null_mut());
static XAUDIO2: GameState<*mut XAudio2> = GameState::new(null_mut());
static VOICE_CONTEXT: GameState<*mut StreamingVoiceContext> = GameState::new(null_mut());

/// `CreateXAudio`: create `XAudio2` context with SEH exception checking.
#[expect(unsafe_code, reason = "calls the library's function")]
fn create_xaudio(xaudio2_create: ApiXAudio2Create) -> HRESULT {
    let mut hr = 0;
    let guarded = crate::win32::guard(|| {
        // SAFETY: The module's contract; the call stores the interface or nothing.
        hr = unsafe { xaudio2_create(XAUDIO2.get(), 0, XAUDIO2_DEFAULT_PROCESSOR) };
    });
    match guarded {
        Ok(()) => hr,
        Err(code) => code.cast_signed(),
    }
}

/// `FAILED(hr)`.
const fn failed(hr: HRESULT) -> bool {
    hr < 0
}

/// `_mastering_voice->DestroyVoice()`.
#[expect(unsafe_code, reason = "a call of a live interface")]
fn destroy_mastering_voice() {
    // SAFETY: The module's contract: the callers have one.
    unsafe {
        let voice = *MASTERING_VOICE.get();
        ((*(*voice).table).destroy_voice)(voice);
    }
}

/// `_xaudio2.Reset()`.
#[expect(unsafe_code, reason = "a call of a live interface")]
fn reset_xaudio2() {
    // SAFETY: The module's contract.
    unsafe {
        let xaudio2 = std::ptr::replace(XAUDIO2.get(), null_mut());
        if !xaudio2.is_null() {
            ((*(*xaudio2).table).release)(xaudio2);
        }
    }
}

/// `_voice_context = context`, which frees the last one.
#[expect(unsafe_code, reason = "frees the context this module made")]
fn assign_voice_context(context: *mut StreamingVoiceContext) {
    // SAFETY: The module's contract: no voice has the old context any more.
    unsafe {
        let old = std::ptr::replace(VOICE_CONTEXT.get(), context);
        if !old.is_null() {
            drop(Box::from_raw(old));
        }
    }
}

/// `FreeLibrary(_xaudio_dll_handle)` and `CoUninitialize()`.
#[expect(unsafe_code, reason = "ends what the start began")]
fn unload() {
    // SAFETY: The module's contract: nothing of the library is left.
    unsafe {
        if let Some(handle) = *XAUDIO_DLL_HANDLE.get() {
            close_library(handle);
        }
        CoUninitialize();
    }
}

/// The first part of `Start`: load the library `dll` and create the engine.
#[expect(unsafe_code, reason = "calls the library")]
fn create_engine(dll: &str) -> Result<(), &'static str> {
    // SAFETY: The module's contract, for every block of this function.
    let hr = unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED.cast_unsigned()) };

    if failed(hr) {
        debug!(driver, 0, "xaudio2_s: CoInitializeEx failed ({hr:08x})");
        return Err("Failed to initialise COM");
    }

    let handle = open_library(dll.as_bytes()).ok();
    // SAFETY: As above.
    unsafe { *XAUDIO_DLL_HANDLE.get() = handle };

    let Some(handle) = handle else {
        unload();

        debug!(driver, 0, "xaudio2_s: Unable to load {dll}");
        return Err("Failed to load XAudio2 DLL");
    };

    let Ok(xaudio2_create) = get_symbol(handle, b"XAudio2Create") else {
        unload();

        debug!(
            driver,
            0, "xaudio2_s: Unable to find XAudio2Create function in DLL"
        );
        return Err("Failed to load XAudio2 DLL");
    };

    /* Create the XAudio engine */
    // SAFETY: The library's function of this name has this type.
    let xaudio2_create =
        unsafe { std::mem::transmute::<NonNull<c_void>, ApiXAudio2Create>(xaudio2_create) };
    let hr = create_xaudio(xaudio2_create);

    if failed(hr) {
        unload();

        debug!(driver, 0, "xaudio2_s: XAudio2Create failed ({hr:08x})");
        return Err("Failed to initialise the XAudio2 engine");
    }
    Ok(())
}

/// `Start`: initialises the `XAudio2` driver from the library `dll`. `parm` holds the driver
/// parameters. Returns an error message if unsuccessful.
#[expect(unsafe_code, reason = "calls the library's interfaces")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "WAVE_FORMAT_PCM, which wFormatTag takes (xaudio2_s.cpp)"
)]
fn start(dll: &str, parm: &[&[u8]]) -> Result<(), &'static str> {
    create_engine(dll)?;

    /* Create a mastering voice */
    // SAFETY: The module's contract, for every block of this function; the engine is live. The
    // arguments are the header's defaults.
    let (xaudio2, hr) = unsafe {
        let xaudio2 = *XAUDIO2.get();
        let hr = ((*(*xaudio2).table).create_mastering_voice)(
            xaudio2,
            MASTERING_VOICE.get(),
            0,
            0,
            0,
            null(),
            null(),
            AudioCategory_GameEffects,
        );
        (xaudio2, hr)
    };

    if failed(hr) {
        reset_xaudio2();
        unload();

        debug!(
            driver,
            0, "xaudio2_s: CreateMasteringVoice failed ({hr:08x})"
        );
        return Err("Failed to create a mastering voice");
    }

    /* Create a source voice to stream our audio */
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

    /* Limit buffer size to prevent overflows */
    let bufsize = get_driver_param_int(parm, b"samples", 1024).min(i32::from(u16::MAX));
    let Ok(bytes) = usize::try_from(bufsize.wrapping_mul(4)) else {
        // Nothing catches what `std::vector::resize` throws.
        terminate("vector too long");
    };

    let context = Box::into_raw(Box::new(StreamingVoiceContext::new(bytes / 2)));
    assign_voice_context(context);
    // SAFETY: As above; the context outlives the voice, which copies the format.
    let hr = unsafe {
        ((*(*xaudio2).table).create_source_voice)(
            xaudio2,
            SOURCE_VOICE.get(),
            &raw const wfex,
            0,
            1.0,
            context,
            null(),
            null(),
        )
    };

    if failed(hr) {
        destroy_mastering_voice();
        reset_xaudio2();
        unload();

        debug!(driver, 0, "xaudio2_s: CreateSourceVoice failed ({hr:08x})");
        return Err("Failed to create a source voice");
    }

    // SAFETY: As above; the voice and its context are live.
    let hr = unsafe {
        let source_voice = *SOURCE_VOICE.get();
        (*context)
            .source_voice
            .store(source_voice, Ordering::Release);
        ((*(*source_voice).table).start)(source_voice, 0, 0)
    };

    if failed(hr) {
        debug!(
            driver,
            0, "xaudio2_s: _source_voice->Start failed ({hr:08x})"
        );

        stop();
        return Err("Failed to start the source voice");
    }

    mx_initialize(samples_per_sec);

    /* Submit the first buffer */
    // SAFETY: As above.
    let hr = unsafe { (*context).submit_buffer() };

    if failed(hr) {
        debug!(
            driver,
            0, "xaudio2_s: _voice_context->SubmitBuffer failed ({hr:08x})"
        );

        stop();
        return Err("Failed to submit the first audio buffer");
    }

    Ok(())
}

/// `Stop`: terminates the `XAudio2` driver.
#[expect(unsafe_code, reason = "a call of a live interface")]
fn stop() {
    /* Clean up XAudio2 */
    // SAFETY: The module's contract: the driver has a voice.
    unsafe {
        let voice = *SOURCE_VOICE.get();
        ((*(*voice).table).voice.destroy_voice)(voice);
    }

    assign_voice_context(null_mut());

    destroy_mastering_voice();

    reset_xaudio2();

    unload();
}

/// `SoundDriver_XAudio2`: implementation of the `XAudio2` sound driver.
struct SoundDriverXAudio2;

/// `FSoundDriver_XAudio2`: factory for the `XAudio2` sound driver, where the build has one.
pub(crate) fn factory() -> Option<DriverFactory> {
    const { !XAUDIO2_DLL_A.is_empty() }.then(|| {
        crate::sound_driver::factory(
            10,
            "xaudio2",
            "XAudio2 Sound Driver (param hz,samples)",
            &SoundDriverXAudio2,
        )
    })
}

impl SoundDriver for SoundDriverXAudio2 {
    fn start(&self, parm: &[&[u8]]) -> Result<(), Cow<'static, [u8]>> {
        start(XAUDIO2_DLL_A, parm).map_err(error)
    }

    fn stop(&self) {
        stop();
    }

    fn get_name(&self) -> &'static str {
        "xaudio2"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;

    /// The driver starts and stops, or fails where there is no device: after the engine was
    /// created and before it has a voice. It does the same once more.
    #[test]
    #[expect(unsafe_code, reason = "reads the state of the driver")]
    fn the_driver_starts_and_stops_or_says_why_not_and_does_so_again() {
        let attempt = || {
            let result = start("xaudio2_9.dll", &[b"hz=22050", b"samples=512"]);
            if result.is_ok() {
                // SAFETY: The driver runs, so its voice plays the first buffer.
                assert!(!unsafe { *SOURCE_VOICE.get() }.is_null());
                stop();
            }
            // SAFETY: The driver has stopped.
            assert!(unsafe { (*XAUDIO2.get()).is_null() });
            result
        };
        let first = attempt();
        // The runner of the tests shows this line, which libtest does not capture.
        writeln!(std::io::stderr(), "observed: xaudio2: {first:?}").expect("the standard error");
        if let Err(message) = first {
            assert_eq!(message, "Failed to create a mastering voice");
        }
        assert_eq!(attempt(), first);
    }
}
