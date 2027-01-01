/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Playing music via `DirectMusic` (`music/dmusic.cpp`, `music/dmusic.h`).
//!
//! `windows-sys` has no COM interfaces or `DirectMusic` declarations, so the six COM vtables
//! (`IDirectMusic`, `IDirectMusicPort`, `IDirectMusicBuffer`, `IDirectMusicPortDownload`,
//! `IDirectMusicDownload`, `IReferenceClock`) and `DirectMusic` structs are declared here from
//! Windows SDK `dmusicc.h` and `strmif.h`, and their sizes/offsets/constants are pinned in
//! `src/rust/services_constants.cpp`.
//!
//! # Contract
//!
//! - The main thread starts and stops the driver; `after_crash_log_cleanup()` may also call `stop`
//!   on any thread (including `ottd:dmusic` itself, which installs the crash handler via
//!   `start_new_thread`).
//! - COM handles (`MUSIC`, `PORT`, `BUFFER`, `THREAD_EVENT`) live in individual `AtomicPtr`s
//!   swapped out atomically during `stop`, and `DMUSIC_THREAD` / `DLS_DOWNLOADS` locks are held
//!   only for `take`/`push` and dropped before any COM call, OS call, or `join()`. Self-join on
//!   `ottd:dmusic` is skipped.
//! - Lock order: `THREAD_MUTEX` is always acquired before `MIDIFILE_INSTANCE`.

pub(crate) mod dls;
pub(crate) mod playback;

#[cfg(windows)]
mod driver_impl {
    use super::dls::{
        DlsFile, instrument_download_size, pack_instrument_download, pack_wave_download,
        wave_download_alloc_size,
    };
    use super::playback::{DMusicOutput, run_playback_loop};
    use crate::base_media_music::MusicSongInfo;
    use crate::debug::{Bytes, debug, level};
    use crate::driver::{DriverFactory, get_driver_param, get_driver_param_int};
    use crate::midi::PlaybackSegment;
    use crate::midifile::MidiFile;
    use crate::music_driver::MusicDriver;
    use std::ffi::c_void;
    use std::mem::MaybeUninit;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, AtomicU8, Ordering};
    use std::sync::{LazyLock, Mutex, PoisonError};
    use std::thread::JoinHandle;
    use windows_sys::Win32::Foundation::{
        CloseHandle, E_OUTOFMEMORY, ERROR_SUCCESS, HWND, MAX_PATH, S_OK, WAIT_OBJECT_0,
    };
    use windows_sys::Win32::System::Com::{
        CLSCTX_INPROC_HANDLER, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance,
        CoInitializeEx, CoUninitialize,
    };
    use windows_sys::Win32::System::Environment::ExpandEnvironmentStringsW;
    use windows_sys::Win32::System::Registry::{
        HKEY, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
    };
    use windows_sys::Win32::System::Threading::{
        CreateEventW, SetEvent, Sleep, WaitForSingleObject,
    };
    use windows_sys::core::{GUID, HRESULT};
    use windows_sys::w;

    /// `CLSCTX_INPROC`.
    const CLSCTX_INPROC: u32 = CLSCTX_INPROC_SERVER | CLSCTX_INPROC_HANDLER;
    /// `DMUS_PC_OUTPUTCLASS`.
    const DMUS_PC_OUTPUTCLASS: u32 = 0x1;
    /// `DMUS_PORTPARAMS_CHANNELGROUPS`.
    const DMUS_PORTPARAMS_CHANNELGROUPS: u32 = 0x0000_0002;
    /// `DMUS_MAX_DESCRIPTION`.
    const DMUS_MAX_DESCRIPTION: usize = 128;

    /// Typed `DMUS_PC_*` capability flag positions (`dmusicc.h`, pinned in `services_constants.cpp`).
    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct DMusPortCapFlag(u8);
    crate::enum_type::impl_underlying!(DMusPortCapFlag, u8; to_underlying);
    impl DMusPortCapFlag {
        /// `DMUS_PC_DLS` (`0x0000_0001`).
        const DLS: Self = Self(0);
        /// `DMUS_PC_GMINHARDWARE` (`0x0000_0010`).
        const GM_IN_HARDWARE: Self = Self(4);
        /// `DMUS_PC_DLS2` (`0x0000_0200`).
        const DLS2: Self = Self(9);
    }

    /// Typed `DMUS_PORTCAPS::dwFlags` bitset (`dmusicc.h`).
    #[repr(transparent)]
    #[derive(Clone, Copy, Default)]
    struct DMusPortCapFlags(u32);
    crate::base_bitset_type::impl_enum_bitset!(DMusPortCapFlags, DMusPortCapFlag, u32; test);
    const _: () = assert!(size_of::<DMusPortCapFlags>() == size_of::<u32>());

    /// `CLSID_DirectMusic`: `{636b9f10-0c7d-11d1-95b2-0020afdc7421}`.
    static CLSID_DIRECT_MUSIC: GUID = GUID::from_u128(0x636b_9f10_0c7d_11d1_95b2_0020_afdc_7421);
    /// `IID_IDirectMusic`: `{6536115a-7b2d-11d2-ba18-0000f875ac12}`.
    static IID_IDIRECT_MUSIC: GUID = GUID::from_u128(0x6536_115a_7b2d_11d2_ba18_0000_f875_ac12);
    /// `IID_IDirectMusicPortDownload`: `{d2ac287a-b39b-11d1-8704-00600893b1bd}`.
    static IID_IDIRECT_MUSIC_PORT_DOWNLOAD: GUID =
        GUID::from_u128(0xd2ac_287a_b39b_11d1_8704_0060_0893_b1bd);
    /// `KSDATAFORMAT_SUBTYPE_DIRECTMUSIC`: `{1a82f8bc-3f8b-11d2-b774-0060083316c1}`.
    const KSDATAFORMAT_SUBTYPE_DIRECTMUSIC: GUID =
        GUID::from_u128(0x1a82_f8bc_3f8b_11d2_b774_0060_0833_16c1);

    /// `DMUS_PORTCAPS`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DMusPortCaps {
        dw_size: u32,
        dw_flags: DMusPortCapFlags,
        guid_port: GUID,
        dw_class: u32,
        dw_type: u32,
        dw_memory_size: u32,
        dw_max_channel_groups: u32,
        dw_max_voices: u32,
        dw_max_audio_channels: u32,
        dw_effect_flags: u32,
        wsz_description: [u16; DMUS_MAX_DESCRIPTION],
    }

    impl Default for DMusPortCaps {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "sizeof(DMUS_PORTCAPS) fits in DWORD"
        )]
        fn default() -> Self {
            Self {
                dw_size: size_of::<Self>() as u32,
                dw_flags: DMusPortCapFlags::default(),
                guid_port: GUID::from_u128(0),
                dw_class: 0,
                dw_type: 0,
                dw_memory_size: 0,
                dw_max_channel_groups: 0,
                dw_max_voices: 0,
                dw_max_audio_channels: 0,
                dw_effect_flags: 0,
                wsz_description: [0; DMUS_MAX_DESCRIPTION],
            }
        }
    }

    /// `DMUS_PORTPARAMS` (`DMUS_PORTPARAMS8`).
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DMusPortParams {
        dw_size: u32,
        dw_valid_params: u32,
        dw_voices: u32,
        dw_channel_groups: u32,
        dw_audio_channels: u32,
        dw_sample_rate: u32,
        dw_effect_flags: u32,
        f_share: i32,
        dw_features: u32,
    }

    /// `DMUS_BUFFERDESC`.
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct DMusBufferDesc {
        dw_size: u32,
        dw_flags: u32,
        guid_buffer_format: GUID,
        cb_buffer: u32,
    }

    /// Vtable of `IDirectMusic` (`dmusicc.h`).
    #[repr(C)]
    struct IDirectMusicVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut IDirectMusic) -> u32,
        enum_port: unsafe extern "system" fn(*mut IDirectMusic, u32, *mut DMusPortCaps) -> HRESULT,
        create_music_buffer: unsafe extern "system" fn(
            *mut IDirectMusic,
            *mut DMusBufferDesc,
            *mut *mut IDirectMusicBuffer,
            *mut c_void,
        ) -> HRESULT,
        create_port: unsafe extern "system" fn(
            *mut IDirectMusic,
            *const GUID,
            *mut DMusPortParams,
            *mut *mut IDirectMusicPort,
            *mut c_void,
        ) -> HRESULT,
        enum_master_clock: usize,
        get_master_clock: usize,
        set_master_clock: usize,
        activate: usize,
        get_default_port: unsafe extern "system" fn(*mut IDirectMusic, *mut GUID) -> HRESULT,
        set_direct_sound:
            unsafe extern "system" fn(*mut IDirectMusic, *mut c_void, HWND) -> HRESULT,
    }
    #[repr(C)]
    struct IDirectMusic {
        vtbl: *const IDirectMusicVtbl,
    }

    /// Vtable of `IDirectMusicPort` (`dmusicc.h:655–690`).
    #[repr(C)]
    struct IDirectMusicPortVtbl {
        query_interface: unsafe extern "system" fn(
            *mut IDirectMusicPort,
            *const GUID,
            *mut *mut c_void,
        ) -> HRESULT,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut IDirectMusicPort) -> u32,
        play_buffer:
            unsafe extern "system" fn(*mut IDirectMusicPort, *mut IDirectMusicBuffer) -> HRESULT,
        set_read_notification_handle: usize,
        read: usize,
        download_instrument: usize,
        unload_instrument: usize,
        get_latency_clock:
            unsafe extern "system" fn(*mut IDirectMusicPort, *mut *mut IReferenceClock) -> HRESULT,
        get_running_stats: usize,
        compact: usize,
        get_caps: unsafe extern "system" fn(*mut IDirectMusicPort, *mut DMusPortCaps) -> HRESULT,
        device_io_control: usize,
        set_num_channel_groups: usize,
        get_num_channel_groups: usize,
        activate: unsafe extern "system" fn(*mut IDirectMusicPort, i32) -> HRESULT,
    }
    #[repr(C)]
    struct IDirectMusicPort {
        vtbl: *const IDirectMusicPortVtbl,
    }

    /// Vtable of `IDirectMusicBuffer` (`dmusicc.h`).
    #[repr(C)]
    struct IDirectMusicBufferVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut IDirectMusicBuffer) -> u32,
        flush: unsafe extern "system" fn(*mut IDirectMusicBuffer) -> HRESULT,
        total_time: usize,
        pack_structured:
            unsafe extern "system" fn(*mut IDirectMusicBuffer, i64, u32, u32) -> HRESULT,
        pack_unstructured:
            unsafe extern "system" fn(*mut IDirectMusicBuffer, i64, u32, u32, *mut u8) -> HRESULT,
        reset_read_ptr: usize,
        get_next_event: usize,
        get_raw_buffer_ptr: usize,
        get_start_time: usize,
        get_used_bytes: unsafe extern "system" fn(*mut IDirectMusicBuffer, *mut u32) -> HRESULT,
    }
    #[repr(C)]
    struct IDirectMusicBuffer {
        vtbl: *const IDirectMusicBufferVtbl,
    }

    /// Vtable of `IDirectMusicPortDownload` (`dmusicc.h`).
    #[repr(C)]
    struct IDirectMusicPortDownloadVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut IDirectMusicPortDownload) -> u32,
        get_buffer: usize,
        allocate_buffer: unsafe extern "system" fn(
            *mut IDirectMusicPortDownload,
            u32,
            *mut *mut IDirectMusicDownload,
        ) -> HRESULT,
        get_dl_id:
            unsafe extern "system" fn(*mut IDirectMusicPortDownload, *mut u32, u32) -> HRESULT,
        get_append: unsafe extern "system" fn(*mut IDirectMusicPortDownload, *mut u32) -> HRESULT,
        download: unsafe extern "system" fn(
            *mut IDirectMusicPortDownload,
            *mut IDirectMusicDownload,
        ) -> HRESULT,
        unload: unsafe extern "system" fn(
            *mut IDirectMusicPortDownload,
            *mut IDirectMusicDownload,
        ) -> HRESULT,
    }
    #[repr(C)]
    struct IDirectMusicPortDownload {
        vtbl: *const IDirectMusicPortDownloadVtbl,
    }

    /// Vtable of `IDirectMusicDownload` (`dmusicc.h`).
    #[repr(C)]
    struct IDirectMusicDownloadVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut IDirectMusicDownload) -> u32,
        get_buffer: unsafe extern "system" fn(
            *mut IDirectMusicDownload,
            *mut *mut c_void,
            *mut u32,
        ) -> HRESULT,
    }
    #[repr(C)]
    struct IDirectMusicDownload {
        vtbl: *const IDirectMusicDownloadVtbl,
    }

    /// Vtable of `IReferenceClock` (`strmif.h`).
    #[repr(C)]
    struct IReferenceClockVtbl {
        query_interface: usize,
        add_ref: usize,
        release: unsafe extern "system" fn(*mut IReferenceClock) -> u32,
        get_time: unsafe extern "system" fn(*mut IReferenceClock, *mut i64) -> HRESULT,
    }
    #[repr(C)]
    struct IReferenceClock {
        vtbl: *const IReferenceClockVtbl,
    }

    const fn slot(index: usize) -> usize {
        index * size_of::<usize>()
    }
    const _: [(); 1] = [(); (std::mem::offset_of!(IDirectMusicVtbl, release) == slot(2)
        && std::mem::offset_of!(IDirectMusicVtbl, enum_port) == slot(3)
        && std::mem::offset_of!(IDirectMusicVtbl, create_music_buffer) == slot(4)
        && std::mem::offset_of!(IDirectMusicVtbl, create_port) == slot(5)
        && std::mem::offset_of!(IDirectMusicVtbl, get_default_port) == slot(10)
        && std::mem::offset_of!(IDirectMusicVtbl, set_direct_sound) == slot(11)
        && std::mem::offset_of!(IDirectMusicPortVtbl, query_interface) == slot(0)
        && std::mem::offset_of!(IDirectMusicPortVtbl, release) == slot(2)
        && std::mem::offset_of!(IDirectMusicPortVtbl, play_buffer) == slot(3)
        && std::mem::offset_of!(IDirectMusicPortVtbl, get_latency_clock) == slot(8)
        && std::mem::offset_of!(IDirectMusicPortVtbl, get_caps) == slot(11)
        && std::mem::offset_of!(IDirectMusicPortVtbl, activate) == slot(15)
        && std::mem::offset_of!(IDirectMusicBufferVtbl, release) == slot(2)
        && std::mem::offset_of!(IDirectMusicBufferVtbl, flush) == slot(3)
        && std::mem::offset_of!(IDirectMusicBufferVtbl, pack_structured) == slot(5)
        && std::mem::offset_of!(IDirectMusicBufferVtbl, pack_unstructured) == slot(6)
        && std::mem::offset_of!(IDirectMusicBufferVtbl, get_used_bytes) == slot(11)
        && std::mem::offset_of!(IDirectMusicPortDownloadVtbl, release) == slot(2)
        && std::mem::offset_of!(IDirectMusicPortDownloadVtbl, allocate_buffer) == slot(4)
        && std::mem::offset_of!(IDirectMusicPortDownloadVtbl, get_dl_id) == slot(5)
        && std::mem::offset_of!(IDirectMusicPortDownloadVtbl, get_append) == slot(6)
        && std::mem::offset_of!(IDirectMusicPortDownloadVtbl, download) == slot(7)
        && std::mem::offset_of!(IDirectMusicPortDownloadVtbl, unload) == slot(8)
        && std::mem::offset_of!(IDirectMusicDownloadVtbl, release) == slot(2)
        && std::mem::offset_of!(IDirectMusicDownloadVtbl, get_buffer) == slot(3)
        && std::mem::offset_of!(IReferenceClockVtbl, release) == slot(2)
        && std::mem::offset_of!(IReferenceClockVtbl, get_time) == slot(3))
        as usize];

    const _: () = assert!(
        size_of::<DMusPortCaps>() == 308
            && size_of::<DMusPortParams>() == 36
            && size_of::<DMusBufferDesc>() == 28
    );

    /// `FAILED(hr)`.
    const fn failed(hr: HRESULT) -> bool {
        hr < 0
    }

    /// Pending song state guarded by `THREAD_MUTEX`.
    struct PendingSong {
        next_file: MidiFile,
        next_segment: PlaybackSegment,
    }

    /// `Send` wrapper for an MTA `IDirectMusicDownload *`.
    struct SendDownload(*mut IDirectMusicDownload);
    // SAFETY: DirectMusic is initialized in the multi-threaded COM apartment (`COINIT_MULTITHREADED`),
    // and `DLS_DOWNLOADS` is drained once on teardown.
    #[expect(unsafe_code, reason = "MTA COM interface pointer stored for teardown")]
    unsafe impl Send for SendDownload {}

    /// `Send` wrapper for MTA COM pointers passed to `ottd:dmusic`.
    #[derive(Clone, Copy)]
    struct ThreadHandles {
        port: *mut IDirectMusicPort,
        buffer: *mut IDirectMusicBuffer,
    }
    // SAFETY: DirectMusic is initialized in MTA (`COINIT_MULTITHREADED`), and `Stop` joins the
    // thread before releasing `port` and `buffer`.
    #[expect(unsafe_code, reason = "MTA COM pointers shared with ottd:dmusic")]
    unsafe impl Send for ThreadHandles {}

    /* Shared playback flags (`_playback` in `dmusic.cpp`). */
    static SHUTDOWN: AtomicBool = AtomicBool::new(false);
    static PLAYING: AtomicBool = AtomicBool::new(false);
    static DO_START: AtomicBool = AtomicBool::new(false);
    static DO_STOP: AtomicBool = AtomicBool::new(false);
    static PRELOAD_TIME: AtomicI32 = AtomicI32::new(0);
    static NEW_VOLUME: AtomicU8 = AtomicU8::new(0);

    static THREAD_MUTEX: LazyLock<Mutex<PendingSong>> = LazyLock::new(|| {
        Mutex::new(PendingSong {
            next_file: MidiFile::new(),
            next_segment: PlaybackSegment::default(),
        })
    });

    /// Handle to our worker thread (`_dmusic_thread`).
    static DMUSIC_THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);
    /// Event to signal the thread that it should look at a state change (`_thread_event`).
    static THREAD_EVENT: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
    /// The direct music object manages buffers and ports (`_music`).
    static MUSIC: AtomicPtr<IDirectMusic> = AtomicPtr::new(null_mut());
    /// The port object lets us send MIDI data to the synthesizer (`_port`).
    static PORT: AtomicPtr<IDirectMusicPort> = AtomicPtr::new(null_mut());
    /// The buffer object collects the data to send (`_buffer`).
    static BUFFER: AtomicPtr<IDirectMusicBuffer> = AtomicPtr::new(null_mut());
    /// List of downloaded DLS instruments (`_dls_downloads`).
    static DLS_DOWNLOADS: Mutex<Vec<SendDownload>> = Mutex::new(Vec::new());

    /// Live COM output backend for `ottd:dmusic`.
    struct ComOutput {
        port: *mut IDirectMusicPort,
        buffer: *mut IDirectMusicBuffer,
        clock: *mut IReferenceClock,
    }

    impl DMusicOutput for ComOutput {
        #[expect(unsafe_code, reason = "COM IReferenceClock::GetTime")]
        fn get_time(&mut self) -> i64 {
            let mut time = 0_i64;
            // SAFETY: `clock` is a live `IReferenceClock` acquired from `port`.
            unsafe { ((*(*self.clock).vtbl).get_time)(self.clock, &raw mut time) };
            time
        }

        #[expect(unsafe_code, reason = "Win32 WaitForSingleObject on _thread_event")]
        fn wait_event(&mut self, timeout_ms: u32) -> bool {
            // SAFETY: `_thread_event` lives until after `stop` joins this thread.
            unsafe {
                WaitForSingleObject(THREAD_EVENT.load(Ordering::Acquire), timeout_ms)
                    == WAIT_OBJECT_0
            }
        }

        #[expect(unsafe_code, reason = "COM IDirectMusicBuffer::PackStructured")]
        fn pack_structured(&mut self, rt: i64, channel_group: u32, msg: u32) -> bool {
            // SAFETY: `buffer` is a live `IDirectMusicBuffer`.
            unsafe {
                ((*(*self.buffer).vtbl).pack_structured)(self.buffer, rt, channel_group, msg)
                    != E_OUTOFMEMORY
            }
        }

        #[expect(unsafe_code, reason = "COM IDirectMusicBuffer::PackUnstructured")]
        #[expect(
            clippy::cast_possible_truncation,
            reason = "SysEx slice length fits in DWORD (dmusic.cpp:540)"
        )]
        fn pack_unstructured(&mut self, rt: i64, channel_group: u32, data: &[u8]) -> bool {
            // SAFETY: `buffer` is live and `PackUnstructured` copies `data` synchronously.
            unsafe {
                ((*(*self.buffer).vtbl).pack_unstructured)(
                    self.buffer,
                    rt,
                    channel_group,
                    data.len() as u32,
                    data.as_ptr().cast_mut(),
                ) != E_OUTOFMEMORY
            }
        }

        #[expect(unsafe_code, reason = "COM IDirectMusicBuffer::GetUsedBytes")]
        fn get_used_bytes(&mut self) -> u32 {
            let mut used = 0_u32;
            // SAFETY: `buffer` is a live `IDirectMusicBuffer`.
            unsafe { ((*(*self.buffer).vtbl).get_used_bytes)(self.buffer, &raw mut used) };
            used
        }

        #[expect(unsafe_code, reason = "COM PlayBuffer and Flush")]
        fn play_and_flush(&mut self) {
            // SAFETY: `port` and `buffer` are live COM interfaces.
            unsafe {
                ((*(*self.port).vtbl).play_buffer)(self.port, self.buffer);
                ((*(*self.buffer).vtbl).flush)(self.buffer);
            }
        }

        #[expect(unsafe_code, reason = "Win32 Sleep")]
        fn sleep(&mut self, ms: u32) {
            // SAFETY: `Sleep` has no preconditions.
            unsafe { Sleep(ms) };
        }

        #[expect(unsafe_code, reason = "COM IReferenceClock::Release on thread exit")]
        fn release_clock(&mut self) {
            if !self.clock.is_null() {
                let clock = self.clock;
                self.clock = null_mut();
                // SAFETY: `clock` was acquired in `midi_thread_proc` and is released once.
                unsafe { ((*(*clock).vtbl).release)(clock) };
            }
        }

        fn is_shutdown(&self) -> bool {
            SHUTDOWN.load(Ordering::Acquire)
        }

        fn is_do_stop(&self) -> bool {
            DO_STOP.load(Ordering::Acquire)
        }

        fn is_do_start(&self) -> bool {
            DO_START.load(Ordering::Acquire)
        }

        fn is_playing(&self) -> bool {
            PLAYING.load(Ordering::Acquire)
        }

        fn set_playing(&mut self, playing: bool) {
            PLAYING.store(playing, Ordering::Release);
        }

        fn clear_do_stop(&mut self) {
            DO_STOP.store(false, Ordering::Release);
        }

        fn set_do_stop(&mut self) {
            DO_STOP.store(true, Ordering::Release);
        }

        fn preload_time(&self) -> i32 {
            PRELOAD_TIME.load(Ordering::Acquire)
        }

        fn new_volume(&self) -> u8 {
            NEW_VOLUME.load(Ordering::Acquire)
        }

        fn take_next_song(
            &mut self,
            current_file: &mut MidiFile,
            current_segment: &mut PlaybackSegment,
        ) {
            let mut pending = THREAD_MUTEX.lock().unwrap_or_else(PoisonError::into_inner);
            current_file.move_from(&mut pending.next_file);
            std::mem::swap(&mut pending.next_segment, current_segment);
            current_segment.start_block = 0;
            PLAYING.store(true, Ordering::Release);
            DO_START.store(false, Ordering::Release);
        }
    }

    /// Entry point of the `ottd:dmusic` playback thread.
    #[expect(unsafe_code, reason = "acquires IReferenceClock for the playback loop")]
    fn midi_thread_proc(handles: ThreadHandles) {
        /* Get pointer to the reference clock of our output port. */
        let mut clock: *mut IReferenceClock = null_mut();
        // SAFETY: `handles.port` is a live `IDirectMusicPort`.
        unsafe {
            ((*(*handles.port).vtbl).get_latency_clock)(handles.port, &raw mut clock);
        }

        let mut out = ComOutput {
            port: handles.port,
            buffer: handles.buffer,
            clock,
        };
        run_playback_loop(&mut out);
    }

    /// Load the DLS collection from `user_dls`, the `DirectMusic` registry key, or `%windir%\System32\drivers\gm.dls`.
    #[expect(
        unsafe_code,
        reason = "Win32 Registry and environment string expansion"
    )]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "buffer sizes in bytes/chars fit in DWORD (dmusic.cpp:856–876)"
    )]
    fn read_dls_collection(user_dls: Option<&[u8]>) -> Result<DlsFile, &'static str> {
        let mut dls_file = DlsFile::default();

        if let Some(path) = user_dls {
            if !dls_file.load_file(path) {
                return Err("Can't load GM DLS collection");
            }
            return Ok(dls_file);
        }

        /* Try loading the default GM DLS file stored in the registry.
         * Check `== ERROR_SUCCESS` rather than C++ `SUCCEEDED(...)` so a missing key/value never
         * causes UB reading uninitialized handles or paths. */
        let mut hk_dm: HKEY = null_mut();
        // SAFETY: `hk_dm` is writable and the subkey literal is NUL-terminated.
        if unsafe {
            RegOpenKeyExW(
                HKEY_LOCAL_MACHINE,
                w!("Software\\Microsoft\\DirectMusic"),
                0,
                KEY_READ,
                &raw mut hk_dm,
            )
        } == ERROR_SUCCESS
        {
            let mut dls_path = [0_u16; MAX_PATH as usize + 1];
            let mut buf_size = (MAX_PATH as usize * size_of::<u16>()) as u32; // Buffer size has to be given in bytes!
            // SAFETY: `hk_dm` is open; `dls_path` has `MAX_PATH + 1` elements so `RegQueryValueExW`
            // writes at most the first `MAX_PATH` UTF-16 code units, leaving `dls_path[MAX_PATH] == 0`.
            if unsafe {
                RegQueryValueExW(
                    hk_dm,
                    w!("GMFilePath"),
                    null(),
                    null_mut(),
                    dls_path.as_mut_ptr().cast(),
                    &raw mut buf_size,
                )
            } == ERROR_SUCCESS
            {
                let mut expand_path = [0_u16; (MAX_PATH as usize) * 2];
                // SAFETY: `dls_path[MAX_PATH]` was never written by `RegQueryValueExW` and remains
                // `0`, guaranteeing a UTF-16 NUL terminator even on a full-buffer registry value;
                // `expand_path` is writable for `expand_path.len()` UTF-16 code units.
                unsafe {
                    ExpandEnvironmentStringsW(
                        dls_path.as_ptr(),
                        expand_path.as_mut_ptr(),
                        expand_path.len() as u32,
                    );
                }
                let utf8 = crate::win32::from_wide(crate::win32::until_nul(&expand_path));
                if !dls_file.load_file(&utf8) {
                    debug!(
                        driver,
                        1, "Failed to load default GM DLS file from registry"
                    );
                }
            }
            // SAFETY: `hk_dm` was opened above.
            unsafe { RegCloseKey(hk_dm) };
        }

        /* If we couldn't load the file from the registry, try again at the default install path of the GM DLS file. */
        if dls_file.instruments.is_empty() {
            let mut path = [0_u16; MAX_PATH as usize];
            // SAFETY: literal is NUL-terminated and `path` is writable for its length.
            unsafe {
                ExpandEnvironmentStringsW(
                    w!("%windir%\\System32\\drivers\\gm.dls"),
                    path.as_mut_ptr(),
                    path.len() as u32,
                );
            }
            let utf8 = crate::win32::from_wide(crate::win32::until_nul(&path));
            if !dls_file.load_file(&utf8) {
                return Err("Can't load GM DLS collection");
            }
        }

        Ok(dls_file)
    }

    /// Download every wave in `dls_file` to `download_port`.
    #[expect(
        unsafe_code,
        reason = "DirectMusic COM wave buffer allocation and download"
    )]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "DLS wave count and buffer size fit in DWORD (dmusic.cpp)"
    )]
    fn download_dls_waves(
        download_port: *mut IDirectMusicPortDownload,
        dls_file: &DlsFile,
        dlid_wave: u32,
        dw_append: u32,
    ) -> Result<(), &'static str> {
        for (i, wave) in dls_file.waves.iter().enumerate() {
            let alloc_size = wave_download_alloc_size(wave, dw_append) as u32;
            let mut dl_wave: *mut IDirectMusicDownload = null_mut();
            // SAFETY: `download_port` is live.
            if failed(unsafe {
                ((*(*download_port).vtbl).allocate_buffer)(
                    download_port,
                    alloc_size,
                    &raw mut dl_wave,
                )
            }) {
                return Err("Can't allocate wave download buffer");
            }

            let mut wave_ptr: *mut c_void = null_mut();
            let mut wave_size = 0_u32;
            // SAFETY: `dl_wave` is live.
            if failed(unsafe {
                ((*(*dl_wave).vtbl).get_buffer)(dl_wave, &raw mut wave_ptr, &raw mut wave_size)
            }) {
                // SAFETY: `dl_wave` is live.
                unsafe { ((*(*dl_wave).vtbl).release)(dl_wave) };
                return Err("Can't get wave download buffer");
            }

            // SAFETY: `GetBuffer` returned writable (possibly uninitialized) storage of
            // `wave_size` bytes; `MaybeUninit<u8>` requires no prior initialization.
            let buf = unsafe {
                std::slice::from_raw_parts_mut(
                    wave_ptr.cast::<MaybeUninit<u8>>(),
                    wave_size as usize,
                )
            };
            pack_wave_download(buf, wave, dlid_wave.wrapping_add(i as u32), wave_size);

            DLS_DOWNLOADS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(SendDownload(dl_wave));
            // SAFETY: `download_port` and `dl_wave` are live.
            if failed(unsafe { ((*(*download_port).vtbl).download)(download_port, dl_wave) }) {
                return Err("Downloading DLS wave failed");
            }
        }
        Ok(())
    }

    /// Download every instrument in `dls_file` to `download_port`.
    #[expect(
        unsafe_code,
        reason = "DirectMusic COM instrument buffer allocation and download"
    )]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "DLS instrument buffer size fits in DWORD (dmusic.cpp)"
    )]
    fn download_dls_instruments(
        download_port: *mut IDirectMusicPortDownload,
        dls_file: &DlsFile,
        dlid_wave: u32,
        dlid_inst: u32,
    ) -> Result<(), &'static str> {
        for i in 0..dls_file.instruments.len() {
            let (offsets, i_size) = instrument_download_size(dls_file, i);

            /* Allocate download buffer. */
            let mut dl_inst: *mut IDirectMusicDownload = null_mut();
            // SAFETY: `download_port` is live.
            if failed(unsafe {
                ((*(*download_port).vtbl).allocate_buffer)(
                    download_port,
                    i_size as u32,
                    &raw mut dl_inst,
                )
            }) {
                return Err("Can't allocate instrument download buffer");
            }

            let mut inst_ptr: *mut c_void = null_mut();
            let mut inst_size = 0_u32;
            // SAFETY: `dl_inst` is live.
            if failed(unsafe {
                ((*(*dl_inst).vtbl).get_buffer)(dl_inst, &raw mut inst_ptr, &raw mut inst_size)
            }) {
                // SAFETY: `dl_inst` is live.
                unsafe { ((*(*dl_inst).vtbl).release)(dl_inst) };
                return Err("Can't get instrument download buffer");
            }

            // SAFETY: `GetBuffer` returned writable (possibly uninitialized) storage of
            // `inst_size` bytes; `MaybeUninit<u8>` requires no prior initialization.
            let buf = unsafe {
                std::slice::from_raw_parts_mut(
                    inst_ptr.cast::<MaybeUninit<u8>>(),
                    inst_size as usize,
                )
            };
            pack_instrument_download(buf, dls_file, i, dlid_wave, dlid_inst, offsets, inst_size);

            DLS_DOWNLOADS
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(SendDownload(dl_inst));
            // SAFETY: `download_port` and `dl_inst` are live.
            if failed(unsafe { ((*(*download_port).vtbl).download)(download_port, dl_inst) }) {
                return Err("Downloading DLS instrument failed");
            }
        }
        Ok(())
    }

    /// `LoadDefaultDLSFile`: check port caps and download GM DLS waves and instruments if needed.
    #[expect(unsafe_code, reason = "DirectMusic COM DLS download interface calls")]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "DLS wave/instrument counts fit in DWORD (dmusic.cpp)"
    )]
    fn load_default_dls_file(
        port: *mut IDirectMusicPort,
        user_dls: Option<&[u8]>,
    ) -> Result<(), &'static str> {
        let mut caps = DMusPortCaps::default();
        // SAFETY: `port` is live and `caps.dw_size` is initialized.
        unsafe { ((*(*port).vtbl).get_caps)(port, &raw mut caps) };

        /* Nothing to do unless it is a synth with instrument download that doesn't come with GM voices by default. */
        if (!caps.dw_flags.test(DMusPortCapFlag::DLS) && !caps.dw_flags.test(DMusPortCapFlag::DLS2))
            || caps.dw_flags.test(DMusPortCapFlag::GM_IN_HARDWARE)
        {
            return Ok(());
        }

        let dls_file = read_dls_collection(user_dls)?;

        /* Get download port and allocate download IDs. */
        let mut download_port: *mut IDirectMusicPortDownload = null_mut();
        // SAFETY: `port` is live; `QueryInterface` writes `download_port` on success.
        if failed(unsafe {
            ((*(*port).vtbl).query_interface)(
                port,
                &raw const IID_IDIRECT_MUSIC_PORT_DOWNLOAD,
                (&raw mut download_port).cast(),
            )
        }) {
            return Err("Can't get download port");
        }

        let mut dlid_wave = 0_u32;
        let mut dlid_inst = 0_u32;
        // SAFETY: `download_port` is live.
        let got_ids = unsafe {
            !failed(((*(*download_port).vtbl).get_dl_id)(
                download_port,
                &raw mut dlid_wave,
                dls_file.waves.len() as u32,
            )) && !failed(((*(*download_port).vtbl).get_dl_id)(
                download_port,
                &raw mut dlid_inst,
                dls_file.instruments.len() as u32,
            ))
        };
        if !got_ids {
            // SAFETY: `download_port` was acquired above.
            unsafe { ((*(*download_port).vtbl).release)(download_port) };
            return Err("Can't get enough DLS ids");
        }

        let mut dw_append = 0_u32;
        // SAFETY: `download_port` is live.
        unsafe { ((*(*download_port).vtbl).get_append)(download_port, &raw mut dw_append) };

        let result =
            download_dls_waves(download_port, &dls_file, dlid_wave, dw_append).and_then(|()| {
                download_dls_instruments(download_port, &dls_file, dlid_wave, dlid_inst)
            });

        // SAFETY: `download_port` is live.
        unsafe { ((*(*download_port).vtbl).release)(download_port) };
        result
    }

    /// Log detected output ports (when `driver` debug >= 1) and choose the requested or default port GUID.
    #[expect(unsafe_code, reason = "DirectMusic COM port enumeration")]
    fn select_output_port(music: *mut IDirectMusic, p_idx: i32) -> Result<GUID, &'static str> {
        if level(|l| l.driver) > 0 {
            /* Print all valid output ports. */
            let mut desc = [0_u8; DMUS_MAX_DESCRIPTION];
            let mut caps = DMusPortCaps::default();

            debug!(driver, 1, "Detected DirectMusic ports:");
            let mut i = 0_i32;
            // SAFETY: `music` is live and `caps.dw_size` is set. Strictly compare `== S_OK`
            // because `S_FALSE` terminates enumeration.
            while unsafe { ((*(*music).vtbl).enum_port)(music, i.cast_unsigned(), &raw mut caps) }
                == S_OK
            {
                if caps.dw_class == DMUS_PC_OUTPUTCLASS {
                    let text = crate::win32::convert_from_fs(
                        crate::win32::until_nul(&caps.wsz_description),
                        &mut desc,
                    );
                    debug!(
                        driver,
                        1,
                        " {}: {}{}",
                        i,
                        Bytes(text),
                        if i == p_idx { " (selected)" } else { "" }
                    );
                }
                i = i.wrapping_add(1);
            }
        }

        let mut guid_port = GUID::from_u128(0);
        if p_idx >= 0 {
            /* Check if the passed port is a valid port. */
            let mut caps = DMusPortCaps::default();
            // SAFETY: `music` is live and `caps.dw_size` is set.
            if failed(unsafe {
                ((*(*music).vtbl).enum_port)(music, p_idx.cast_unsigned(), &raw mut caps)
            }) {
                return Err("Supplied port parameter is not a valid port");
            }
            if caps.dw_class != DMUS_PC_OUTPUTCLASS {
                return Err("Supplied port parameter is not an output port");
            }
            guid_port = caps.guid_port;
        } else {
            // SAFETY: `music` is live and `guid_port` is writable.
            if failed(unsafe { ((*(*music).vtbl).get_default_port)(music, &raw mut guid_port) }) {
                return Err("Can't query default music port");
            }
        }
        Ok(guid_port)
    }

    /// `MusicDriver_DMusic`: music player making use of `DirectMusic`.
    struct MusicDriverDMusic;

    /// `FMusicDriver_DMusic`: factory for the `DirectX` music player.
    pub(crate) fn factory() -> DriverFactory {
        crate::music_driver::factory(10, "dmusic", "DirectMusic MIDI Driver", &MusicDriverDMusic)
    }

    impl MusicDriver for MusicDriverDMusic {
        #[expect(unsafe_code, reason = "COM DirectMusic initialization and port setup")]
        #[expect(
            clippy::cast_possible_truncation,
            reason = "DMUS struct sizes fit in DWORD"
        )]
        fn start(&self, parm: &[&[u8]]) -> Result<(), &'static str> {
            /* Initialize COM */
            // SAFETY: `CoInitializeEx` has no preconditions.
            if failed(unsafe { CoInitializeEx(null(), COINIT_MULTITHREADED.cast_unsigned()) }) {
                return Err("COM initialization failed");
            }

            /* Create the DirectMusic object */
            let mut music: *mut IDirectMusic = null_mut();
            // SAFETY: COM is initialized; GUID pointers are valid.
            if failed(unsafe {
                CoCreateInstance(
                    &raw const CLSID_DIRECT_MUSIC,
                    null_mut(),
                    CLSCTX_INPROC,
                    &raw const IID_IDIRECT_MUSIC,
                    (&raw mut music).cast(),
                )
            }) {
                return Err("Failed to create the music object");
            }
            MUSIC.store(music, Ordering::Release);

            /* Assign sound output device. */
            // SAFETY: `music` is live.
            if failed(unsafe { ((*(*music).vtbl).set_direct_sound)(music, null_mut(), null_mut()) })
            {
                return Err("Can't set DirectSound interface");
            }

            /* MIDI events need to be send to the synth in time before their playback time
             * has come. By default, we try send any events at least 50 ms before playback. */
            PRELOAD_TIME.store(
                get_driver_param_int(parm, b"preload", 50),
                Ordering::Release,
            );

            let guid_port = select_output_port(music, get_driver_param_int(parm, b"port", -1))?;

            /* Create new port. */
            let mut params = DMusPortParams {
                dw_size: size_of::<DMusPortParams>() as u32,
                dw_valid_params: DMUS_PORTPARAMS_CHANNELGROUPS,
                dw_voices: 0,
                dw_channel_groups: 1,
                dw_audio_channels: 0,
                dw_sample_rate: 0,
                dw_effect_flags: 0,
                f_share: 0,
                dw_features: 0,
            };
            let mut port: *mut IDirectMusicPort = null_mut();
            // SAFETY: `music` is live; `guid_port` and `params` are valid.
            if failed(unsafe {
                ((*(*music).vtbl).create_port)(
                    music,
                    &raw const guid_port,
                    &raw mut params,
                    &raw mut port,
                    null_mut(),
                )
            }) {
                return Err("Failed to create port");
            }
            PORT.store(port, Ordering::Release);

            /* Activate port. */
            // SAFETY: `port` is live.
            if failed(unsafe { ((*(*port).vtbl).activate)(port, 1) }) {
                return Err("Failed to activate port");
            }

            /* Create playback buffer. */
            let mut desc = DMusBufferDesc {
                dw_size: size_of::<DMusBufferDesc>() as u32,
                dw_flags: 0,
                guid_buffer_format: KSDATAFORMAT_SUBTYPE_DIRECTMUSIC,
                cb_buffer: 1024,
            };
            let mut buffer: *mut IDirectMusicBuffer = null_mut();
            // SAFETY: `music` is live and `desc` is valid.
            if failed(unsafe {
                ((*(*music).vtbl).create_music_buffer)(
                    music,
                    &raw mut desc,
                    &raw mut buffer,
                    null_mut(),
                )
            }) {
                return Err("Failed to create music buffer");
            }
            BUFFER.store(buffer, Ordering::Release);

            /* On soft-synths (e.g. the default DirectMusic one), we might need to load a wavetable set to get music. */
            load_default_dls_file(port, get_driver_param(parm, b"dls"))?;

            /* Create playback thread and synchronization primitives. */
            // SAFETY: `CreateEventW` has no preconditions with null pointers.
            let event = unsafe { CreateEventW(null(), 0, 0, null()) };
            THREAD_EVENT.store(event, Ordering::Release);
            if event.is_null() {
                return Err("Can't create thread shutdown event");
            }

            let handles = ThreadHandles { port, buffer };
            let Some(thread) =
                crate::thread::start_new_thread("ottd:dmusic", move || midi_thread_proc(handles))
            else {
                return Err("Can't create MIDI output thread");
            };
            *DMUSIC_THREAD.lock().unwrap_or_else(PoisonError::into_inner) = Some(thread);

            Ok(())
        }

        #[expect(unsafe_code, reason = "crash-safe DirectMusic COM teardown")]
        fn stop(&self) {
            let handle = DMUSIC_THREAD
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(handle) = handle {
                SHUTDOWN.store(true, Ordering::Release);
                let event = THREAD_EVENT.load(Ordering::Acquire);
                if !event.is_null() {
                    // SAFETY: `event` is a valid Win32 event handle.
                    unsafe { SetEvent(event) };
                }
                if handle.thread().id() != std::thread::current().id() {
                    let _ = handle.join();
                }
            }

            /* Unload any instruments we loaded. */
            let downloads =
                std::mem::take(&mut *DLS_DOWNLOADS.lock().unwrap_or_else(PoisonError::into_inner));
            if !downloads.is_empty() {
                let port = PORT.load(Ordering::Acquire);
                let mut download_port: *mut IDirectMusicPortDownload = null_mut();
                if !port.is_null() {
                    // SAFETY: `port` is live until swapped out below.
                    unsafe {
                        ((*(*port).vtbl).query_interface)(
                            port,
                            &raw const IID_IDIRECT_MUSIC_PORT_DOWNLOAD,
                            (&raw mut download_port).cast(),
                        );
                    }
                }

                /* Instruments refer to waves. As the waves are at the beginning of the download list,
                 * do the unload from the back so that references are cleared properly. */
                if !download_port.is_null() {
                    for dl in downloads.into_iter().rev() {
                        // SAFETY: `download_port` and `dl.0` are live COM interfaces.
                        unsafe {
                            ((*(*download_port).vtbl).unload)(download_port, dl.0);
                            ((*(*dl.0).vtbl).release)(dl.0);
                        }
                    }
                    // SAFETY: `download_port` was acquired above.
                    unsafe { ((*(*download_port).vtbl).release)(download_port) };
                }
            }

            let buffer = BUFFER.swap(null_mut(), Ordering::AcqRel);
            if !buffer.is_null() {
                // SAFETY: `buffer` is owned exclusively after atomic swap.
                unsafe { ((*(*buffer).vtbl).release)(buffer) };
            }

            let port = PORT.swap(null_mut(), Ordering::AcqRel);
            if !port.is_null() {
                // SAFETY: `port` is owned exclusively after atomic swap.
                unsafe {
                    ((*(*port).vtbl).activate)(port, 0);
                    ((*(*port).vtbl).release)(port);
                }
            }

            let music = MUSIC.swap(null_mut(), Ordering::AcqRel);
            if !music.is_null() {
                // SAFETY: `music` is owned exclusively after atomic swap.
                unsafe { ((*(*music).vtbl).release)(music) };
            }

            let event = THREAD_EVENT.swap(null_mut(), Ordering::AcqRel);
            if !event.is_null() {
                // SAFETY: `event` is owned exclusively after atomic swap.
                unsafe { CloseHandle(event) };
            }

            // SAFETY: Matches `dmusic.cpp:1190`, which unconditionally calls `CoUninitialize`.
            unsafe { CoUninitialize() };
        }

        fn destroy(&self) {
            self.stop();
        }

        #[expect(unsafe_code, reason = "signals _thread_event")]
        fn play_song(&self, song: &MusicSongInfo) {
            let mut pending = THREAD_MUTEX.lock().unwrap_or_else(PoisonError::into_inner);

            if !pending.next_file.load_song(song) {
                return;
            }

            pending.next_segment.start = song.override_start.cast_unsigned();
            pending.next_segment.end = song.override_end.cast_unsigned();
            pending.next_segment.r#loop = song.r#loop;

            DO_START.store(true, Ordering::Release);
            let event = THREAD_EVENT.load(Ordering::Acquire);
            if !event.is_null() {
                // SAFETY: `event` is a valid Win32 event handle.
                unsafe { SetEvent(event) };
            }
        }

        #[expect(unsafe_code, reason = "signals _thread_event")]
        fn stop_song(&self) {
            DO_STOP.store(true, Ordering::Release);
            let event = THREAD_EVENT.load(Ordering::Acquire);
            if !event.is_null() {
                // SAFETY: `event` is a valid Win32 event handle.
                unsafe { SetEvent(event) };
            }
        }

        fn is_song_playing(&self) -> bool {
            PLAYING.load(Ordering::Acquire) || DO_START.load(Ordering::Acquire)
        }

        fn set_volume(&self, vol: u8) {
            NEW_VOLUME.store(vol, Ordering::Release);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::Write as _;

        /// `DirectMusic` starts and stops (and destroys cleanly), or fails with one of its original
        /// error texts where the runner lacks `DirectMusic`/devices/DLS, and leaves all COM handles
        /// cleared after `destroy()`.
        #[test]
        fn the_driver_starts_and_stops_or_says_why_not_and_cleans_up() {
            let result = MusicDriverDMusic.start(&[]);
            if result.is_ok() {
                MusicDriverDMusic.stop();
            }
            MusicDriverDMusic.destroy();
            assert!(MUSIC.load(Ordering::Acquire).is_null());
            assert!(PORT.load(Ordering::Acquire).is_null());
            assert!(BUFFER.load(Ordering::Acquire).is_null());
            assert!(THREAD_EVENT.load(Ordering::Acquire).is_null());
            writeln!(std::io::stderr(), "observed: dmusic: {result:?}").expect("stderr");
            if let Err(message) = result {
                const EXPECTED: &[&str] = &[
                    "COM initialization failed",
                    "Failed to create the music object",
                    "Can't set DirectSound interface",
                    "Can't query default music port",
                    "Failed to create port",
                    "Failed to activate port",
                    "Failed to create music buffer",
                    "Can't load GM DLS collection",
                    "Can't get download port",
                    "Can't get enough DLS ids",
                    "Can't allocate wave download buffer",
                    "Can't get wave download buffer",
                    "Downloading DLS wave failed",
                    "Can't allocate instrument download buffer",
                    "Can't get instrument download buffer",
                    "Downloading DLS instrument failed",
                ];
                assert!(
                    EXPECTED.contains(&message),
                    "unexpected dmusic error: {message}"
                );
            }
        }
    }
}

#[cfg(windows)]
pub(crate) use driver_impl::factory;

#[cfg(test)]
mod tests;
