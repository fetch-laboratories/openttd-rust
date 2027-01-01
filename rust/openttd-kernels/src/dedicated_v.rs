/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Dedicated server video 'driver' (`video/dedicated_v.h`, `video/dedicated_v.cpp`).
//!
//! # Contract
//!
//! - Driver methods run on the main thread (`is_game_threaded = false`).
//! - On Unix, [`dedicated_signal_handler`] runs asynchronously in a signal handler, saving the
//!   game (if normal mode with `autosave_on_exit`), setting `_exit_game`, and re-arming itself as
//!   the original does.
//! - On Windows, the raw console input thread reads `stdin` into `_win_console_thread_buffer` and
//!   synchronizes with the main thread via `_hInputReady` and `_hWaitForInputHandling`; only one
//!   thread accesses the buffer at a time.

use crate::company_type::CompanyID;
use crate::debug::debug;
use crate::driver::{DriverFactory, cur_resolution_height, cur_resolution_width};
use crate::game_state::GameState;
use crate::genworld::GENERATE_NEW_SEED;
use crate::gfx_func::screen::{screen_address, screen_size_changed};
use crate::openttd::SwitchMode;
use crate::raw_field::write_field;
use crate::session::{Outcome, Session, switch_mode};
use crate::stdio;
use crate::video_driver::{
    DEFAULT_SCREEN_SIZE, VideoDriver, VideoDriverBase, drain_command_queue, update_auto_resolution,
};
use std::sync::atomic::{AtomicBool, Ordering};

/// The dedicated server video driver (`VideoDriver_Dedicated`).
struct VideoDriverDedicated;

/// Static thin-pointer slot for publishing the active driver atomically.
static DRIVER: &dyn VideoDriver = &VideoDriverDedicated;

/// `_dedicated_video_mem`: backing pixel buffer when the selected blitter has non-zero depth.
/// Stored as `Option<Box<[u32]>>` so the allocation is 4-byte aligned for 32bpp pixels, matches
/// the original's fixed-size `std::unique_ptr<uint8_t[]>`, and its raw pointer is derived after
/// installation in place so no `Box` move invalidates it before `Stop`.
static DEDICATED_VIDEO_MEM: GameState<Option<Box<[u32]>>> = GameState::new(None);

/// Base loop state for `VideoDriver_Dedicated`.
static BASE: GameState<VideoDriverBase> = GameState::new(VideoDriverBase::new());

/// Whether C runtime `stdin` has reached EOF (`std::getline` never reads again after EOF, even on
/// a terminal that could give more after Ctrl+D).
static STDIN_EOF: AtomicBool = AtomicBool::new(false);

/// `FVideoDriver_Dedicated`: factory for the dedicated server video driver.
pub(crate) const fn factory() -> DriverFactory {
    // Automatically select this dedicated driver when making a dedicated server build.
    let priority = if cfg!(openttd_dedicated) { 10 } else { 0 };
    crate::video_driver::factory(
        priority,
        "dedicated",
        "Dedicated Video Driver",
        &DRIVER,
        false,
    )
}

/// Access [`BASE`].
#[expect(unsafe_code, reason = "borrows the driver's Cell-based loop state")]
fn base() -> &'static VideoDriverBase {
    // SAFETY: The module's contract: every field is a `Cell` accessed on the main thread.
    unsafe { &*BASE.get() }
}

/// Read one line from the C runtime's buffered `stdin` up to `'\n'` or EOF, matching
/// `std::getline(std::cin, line)`:
/// - Uses C stdio buffering (`fgetc(stdin)`), so a second line in the same read stays in the C
///   stream buffer and is not reported by `select` while the input stays open.
/// - Once EOF is met, sets [`STDIN_EOF`] and never reads again.
/// - Returns `None` if EOF was already set or hit before any byte was read; otherwise returns the
///   bytes before `'\n'` (or EOF).
fn read_stdin_line() -> Option<Vec<u8>> {
    if STDIN_EOF.load(Ordering::Relaxed) {
        return None;
    }
    let stdin = stdio::stdin();
    let mut line = Vec::new();
    loop {
        match stdio::get_byte(stdin) {
            Some(b'\n') => return Some(line),
            Some(byte) => line.push(byte),
            None => {
                STDIN_EOF.store(true, Ordering::Relaxed);
                return (!line.is_empty()).then_some(line);
            }
        }
    }
}

/// Remove any trailing `\r` or `\n` as `input_line.find_last_not_of("\r\n")` does (a line of
/// nothing but `\r` or `\n` keeps them, since `find_last_not_of` returns `npos` and
/// `substr(0, npos)` is the whole line).
fn trim_trailing_crlf(line: &[u8]) -> &[u8] {
    let end = line
        .iter()
        .rposition(|&b| b != b'\r' && b != b'\n')
        .map_or(line.len(), |p| p + 1);
    &line[..end]
}

#[cfg(unix)]
mod platform {
    use super::{read_stdin_line, trim_trailing_crlf};
    use crate::openttd::GameMode;
    use crate::session::{Outcome, Session, game_mode};
    use crate::settings_type::settings_client;

    /// File descriptor for standard input (`STDIN`).
    const STDIN: libc::c_int = 0;

    /// `DedicatedSignalHandler`: signal handlers.
    #[expect(
        unsafe_code,
        reason = "signal handler re-arming itself via libc::signal"
    )]
    extern "C" fn dedicated_signal_handler(sig: libc::c_int) {
        if game_mode() == GameMode::GM_NORMAL && settings_client().gui.autosave_on_exit.get() {
            crate::saveload::control::do_exit_save();
        }
        crate::openttd::set_exit_game(true);
        // SAFETY: `dedicated_signal_handler` is a valid C signal handler function.
        unsafe {
            let handler: libc::sighandler_t = (dedicated_signal_handler as *const ()).addr();
            libc::signal(sig, handler);
        }
    }

    /// Install `DedicatedSignalHandler` for `SIGTERM`, `SIGINT`, and `SIGQUIT`.
    #[expect(
        unsafe_code,
        reason = "installs the dedicated server's signal handlers"
    )]
    pub(super) fn install_signal_handlers() {
        let handler: libc::sighandler_t = (dedicated_signal_handler as *const ()).addr();
        // SAFETY: `dedicated_signal_handler` is a valid C signal handler function.
        unsafe {
            libc::signal(libc::SIGTERM, handler);
            libc::signal(libc::SIGINT, handler);
            libc::signal(libc::SIGQUIT, handler);
        }
    }

    /// `InputWaiting`: poll `STDIN` with a 1-microsecond `select`.
    #[expect(unsafe_code, reason = "calls libc::select on STDIN")]
    fn input_waiting() -> bool {
        let mut tv = libc::timeval {
            tv_sec: 0,
            tv_usec: 1,
        };
        let mut readfds = std::mem::MaybeUninit::<libc::fd_set>::zeroed();
        // SAFETY: `readfds` is valid zeroed storage, `STDIN` is 0, and `tv` is live for the call.
        unsafe {
            let readfds = readfds.assume_init_mut();
            libc::FD_ZERO(readfds);
            libc::FD_SET(STDIN, readfds);
            // don't care about writefds and exceptfds:
            libc::select(
                STDIN + 1,
                readfds,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &raw mut tv,
            ) > 0
        }
    }

    /// `DedicatedHandleKeyInput`.
    pub(super) fn dedicated_handle_key_input(session: &Session<'_>) -> Outcome {
        if !input_waiting() {
            return Ok(());
        }

        if crate::openttd::exit_game() {
            return Ok(());
        }

        let Some(input_line) = read_stdin_line() else {
            return Ok(());
        };

        // Remove any trailing \r or \n, and ensure the string is valid.
        let valid = crate::string_validation::str_make_valid(trim_trailing_crlf(&input_line));
        session.exec_console(&valid)
    }
}

#[cfg(windows)]
mod platform {
    use super::{read_stdin_line, trim_trailing_crlf};
    use crate::debug::debug;
    use crate::error_func::user_error;
    use crate::game_state::GameState;
    use crate::session::{Outcome, Session};
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::{AtomicPtr, Ordering};
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
    use windows_sys::Win32::System::Console::SetConsoleTitleW;
    use windows_sys::Win32::System::Threading::{
        CreateEventW, CreateThread, INFINITE, SetEvent, SignalObjectAndWait, WaitForSingleObject,
    };
    use windows_sys::w;

    /// `_hInputReady`.
    static H_INPUT_READY: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
    /// `_hWaitForInputHandling`.
    static H_WAIT_FOR_INPUT_HANDLING: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
    /// `_hThread`: thread to close.
    static H_THREAD: AtomicPtr<c_void> = AtomicPtr::new(null_mut());
    /// `_win_console_thread_buffer`.
    static WIN_CONSOLE_THREAD_BUFFER: GameState<Vec<u8>> = GameState::new(Vec::new());

    /// `CheckForConsoleInput`: Windows console thread. Just loop and signal when input has been
    /// received.
    #[expect(
        unsafe_code,
        reason = "Windows console thread entry writing the synchronized buffer and signaling events"
    )]
    unsafe extern "system" fn check_for_console_input(_: *mut c_void) -> u32 {
        crate::thread::set_current_thread_name(b"ottd:win-console");

        loop {
            let line = read_stdin_line().unwrap_or_default();
            // SAFETY: The module's contract: this thread owns `WIN_CONSOLE_THREAD_BUFFER` until it
            // signals `H_INPUT_READY` and waits on `H_WAIT_FOR_INPUT_HANDLING`.
            unsafe { *WIN_CONSOLE_THREAD_BUFFER.get() = line };

            // Signal input waiting that input is read and wait for it being handled.
            let ready: HANDLE = H_INPUT_READY.load(Ordering::Acquire);
            let handled: HANDLE = H_WAIT_FOR_INPUT_HANDLING.load(Ordering::Acquire);
            // SAFETY: Both event handles were created before this thread started.
            unsafe { SignalObjectAndWait(ready, handled, INFINITE, 0) };
        }
    }

    /// `CreateWindowsConsoleThread` plus `CreateConsole` and `SetConsoleTitle`.
    #[expect(
        unsafe_code,
        reason = "Windows API calls creating console events, console thread, and console title"
    )]
    pub(super) fn start_windows_console() {
        // For win32 we need to allocate a console (debug mode does the same)
        crate::win32::create_console();

        let mut thread_id = 0u32;
        // Create event to signal when console input is ready
        // SAFETY: Null security attributes and name create unnamed auto-reset events.
        let input_ready = unsafe { CreateEventW(null(), 0, 0, null()) };
        // SAFETY: As above.
        let wait_handled = unsafe { CreateEventW(null(), 0, 0, null()) };
        if input_ready.is_null() || wait_handled.is_null() {
            user_error(b"Cannot create console event!");
        }
        H_INPUT_READY.store(input_ready, Ordering::Release);
        H_WAIT_FOR_INPUT_HANDLING.store(wait_handled, Ordering::Release);

        // SAFETY: `check_for_console_input` matches `LPTHREAD_START_ROUTINE` and the events are
        // published with Release before the thread starts.
        let thread = unsafe {
            CreateThread(
                null(),
                0,
                Some(check_for_console_input),
                null(),
                0,
                &raw mut thread_id,
            )
        };
        if thread.is_null() {
            user_error(b"Cannot create console thread!");
        }
        H_THREAD.store(thread, Ordering::Release);

        debug!(driver, 2, "Windows console thread started");

        // SAFETY: Wide literal is NUL-terminated.
        unsafe { SetConsoleTitleW(w!("OpenTTD Dedicated Server")) };
    }

    /// `CloseWindowsConsoleThread`.
    #[expect(
        unsafe_code,
        reason = "closes the Windows console thread and event handles"
    )]
    pub(super) fn close_windows_console_thread() {
        let thread = H_THREAD.swap(null_mut(), Ordering::AcqRel);
        let input_ready = H_INPUT_READY.swap(null_mut(), Ordering::AcqRel);
        let wait_handled = H_WAIT_FOR_INPUT_HANDLING.swap(null_mut(), Ordering::AcqRel);
        // SAFETY: Each handle was created in `start_windows_console` and is closed once.
        unsafe {
            CloseHandle(thread);
            CloseHandle(input_ready);
            CloseHandle(wait_handled);
        }
        debug!(driver, 2, "Windows console thread shut down");
    }

    /// `InputWaiting`: wait up to 1 ms for the console input thread's event.
    #[expect(unsafe_code, reason = "waits on the Windows console input event")]
    fn input_waiting() -> bool {
        let ready = H_INPUT_READY.load(Ordering::Acquire);
        // SAFETY: The event handle is live while the driver runs.
        unsafe { WaitForSingleObject(ready, 1) == WAIT_OBJECT_0 }
    }

    /// `DedicatedHandleKeyInput`.
    #[expect(
        unsafe_code,
        reason = "takes the synchronized console buffer and signals the console thread"
    )]
    pub(super) fn dedicated_handle_key_input(session: &Session<'_>) -> Outcome {
        if !input_waiting() {
            return Ok(());
        }

        if crate::openttd::exit_game() {
            return Ok(());
        }

        // Handle console input, and signal console thread, it can accept input again
        // SAFETY: The console thread is blocked on `H_WAIT_FOR_INPUT_HANDLING` until `SetEvent`.
        let input_line = unsafe { std::mem::take(&mut *WIN_CONSOLE_THREAD_BUFFER.get()) };
        let wait_handled = H_WAIT_FOR_INPUT_HANDLING.load(Ordering::Acquire);
        // SAFETY: The event handle is live while the driver runs.
        unsafe { SetEvent(wait_handled) };

        // Remove any trailing \r or \n, and ensure the string is valid.
        let valid = crate::string_validation::str_make_valid(trim_trailing_crlf(&input_line));
        session.exec_console(&valid)
    }
}

impl VideoDriver for VideoDriverDedicated {
    #[expect(
        unsafe_code,
        clippy::cast_possible_wrap,
        reason = "manages the backing video buffer and writes `_screen`; original casts uint resolution to int"
    )]
    fn start(&self, _parm: &[&[u8]]) -> Result<(), std::borrow::Cow<'static, [u8]>> {
        base().reset();
        update_auto_resolution(|| DEFAULT_SCREEN_SIZE);

        let (width, height) = (cur_resolution_width(), cur_resolution_height());
        let bpp = usize::from(crate::blitter::current_blitter().screen_depth());
        let dst_ptr = if bpp != 0 {
            let bytes = (width as usize) * (height as usize) * (bpp / 8);
            let words = bytes.div_ceil(size_of::<u32>());
            // SAFETY: Single-threaded driver lifecycle; the boxed slice is installed into
            // `DEDICATED_VIDEO_MEM` before deriving `_screen.dst_ptr` and stays untouched until
            // `Stop`, so no move invalidates the pointer.
            unsafe {
                let mem = &mut *DEDICATED_VIDEO_MEM.get();
                let buf = mem.insert(vec![0u32; words].into_boxed_slice());
                buf.as_mut_ptr().cast()
            }
        } else {
            // SAFETY: Single-threaded driver lifecycle; no screen buffer is active.
            unsafe { *DEDICATED_VIDEO_MEM.get() = None };
            std::ptr::null_mut()
        };

        let screen = screen_address();
        write_field!(screen, width, width as i32);
        write_field!(screen, pitch, width as i32);
        write_field!(screen, height, height as i32);
        write_field!(screen, dst_ptr, dst_ptr);
        screen_size_changed();
        crate::blitter::current_blitter().post_resize();

        #[cfg(windows)]
        {
            platform::start_windows_console();
            crate::video_driver::disable_msvc_assert_dialog();
        }

        debug!(driver, 1, "Loading dedicated server");
        Ok(())
    }

    #[expect(unsafe_code, reason = "frees the dedicated video buffer on Stop")]
    fn stop(&self) {
        #[cfg(windows)]
        platform::close_windows_console_thread();
        // SAFETY: The module's contract: single-threaded driver lifecycle.
        unsafe { *DEDICATED_VIDEO_MEM.get() = None };
    }

    fn make_dirty(&self, _left: i32, _top: i32, _width: i32, _height: i32) {}

    fn main_loop(&self, session: &Session<'_>) -> Outcome {
        // Signal handlers
        #[cfg(unix)]
        platform::install_signal_handlers();

        // Load the dedicated server stuff
        crate::network::set_is_network_server(true);
        crate::network::set_network_dedicated(true);
        crate::company_func::set_current_company(CompanyID::COMPANY_SPECTATOR);
        (session.services().shared().set_local_company_id)(CompanyID::COMPANY_SPECTATOR.base());

        // If SwitchMode is SM_LOAD_GAME / SM_START_HEIGHTMAP, it means that the user used the '-g' options
        let mode = switch_mode();
        if mode != SwitchMode::SM_LOAD_GAME && mode != SwitchMode::SM_START_HEIGHTMAP {
            crate::genworld::start_new_game_without_gui(GENERATE_NEW_SEED);
        }

        base().is_game_threaded.set(false);

        // Done loading, start game!
        while !crate::openttd::exit_game() {
            if !crate::dedicated::dedicated_forks() {
                platform::dedicated_handle_key_input(session)?;
            }
            drain_command_queue();

            base().tick(session)?;
            base().sleep_till_next_tick();
        }
        Ok(())
    }

    fn change_resolution(&self, _w: i32, _h: i32) -> bool {
        false
    }

    fn toggle_fullscreen(&self, _fullscreen: bool) -> bool {
        false
    }

    fn get_name(&self) -> &'static str {
        "dedicated"
    }

    fn has_gui(&self) -> bool {
        false
    }
}
