/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/windows/win32.cpp`: implementation of MS Windows system calls.
//!
//! Contract: a system call here reads and writes only local buffers of the lengths it is given,
//! unless its comment names more. The current locale's name follows the game-state mutex, as the
//! current language does. [`show_info`] and [`show_os_error_box`] use no service table and no lock
//! of Rust's standard library: the first runs in the signal handlers of a load, and the second
//! before any table is bound.

use crate::debug::debug;
use crate::game_state::GameState;
use crate::gfx_func::screen::{set_left_button_clicked, set_left_button_down};
use crate::news_func::Sink;
use crate::stdio::{ottd2fs_terminated, print, stderr};
use std::ffi::{c_char, c_int, c_void};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HWND, LPARAM, WPARAM};
use windows_sys::Win32::Globalization::{
    CP_UTF8, CompareStringEx, CompareStringW, FIND_FROMSTART, FindNLSStringEx, GetLocaleInfoA,
    GetUserDefaultUILanguage, LINGUISTIC_IGNORECASE, LOCALE_SISO639LANGNAME,
    LOCALE_SISO3166CTRYNAME, MultiByteToWideChar, NORM_IGNORECASE, SORT_DIGITSASNUMBERS,
    WideCharToMultiByte,
};
use windows_sys::Win32::Graphics::Gdi::{ANSI_FIXED_FONT, GetStockObject};
use windows_sys::Win32::System::Console::{
    AllocConsole, CONSOLE_SCREEN_BUFFER_INFO, FreeConsole, GetConsoleScreenBufferInfo,
    GetStdHandle, STD_OUTPUT_HANDLE, SetConsoleScreenBufferSize,
};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::System::Threading::ExitProcess;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetActiveWindow, ReleaseCapture};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DialogBoxParamW, MB_ICONINFORMATION, MB_OK, MessageBoxW, SW_SHOWNORMAL, SendDlgItemMessageW,
    SetDlgItemTextW, ShowCursor, WM_CLOSE, WM_COMMAND, WM_INITDIALOG, WM_SETFONT,
};
use windows_sys::w;

/// `_has_console`.
static HAS_CONSOLE: AtomicBool = AtomicBool::new(false);
/// `_cursor_disable`.
static CURSOR_DISABLE: AtomicBool = AtomicBool::new(true);
/// `_cursor_visible`.
static CURSOR_VISIBLE: AtomicBool = AtomicBool::new(true);

/// `MyShowCursor`. Returns whether the cursor was shown before.
#[expect(unsafe_code, reason = "a system call without a precondition")]
fn my_show_cursor(show: bool, toggle: bool) -> bool {
    if toggle {
        CURSOR_DISABLE.store(!CURSOR_DISABLE.load(Ordering::Relaxed), Ordering::Relaxed);
    }
    if CURSOR_DISABLE.load(Ordering::Relaxed) {
        return show;
    }
    if CURSOR_VISIBLE.load(Ordering::Relaxed) == show {
        return show;
    }

    CURSOR_VISIBLE.store(show, Ordering::Relaxed);
    // SAFETY: The call takes a number.
    unsafe { ShowCursor(show.into()) };

    !show
}

/// `ShowOSErrorBox`: show an error message box with the operating system's own means.
pub(crate) fn show_os_error_box(buf: &[u8]) {
    // Nobody can close the box of a test, so there the text goes where Unix writes it.
    #[cfg(test)]
    {
        use std::io::Write;
        let _ = std::io::stderr().write_all(&[b"Error: ", buf, b"\n"].concat());
    }
    #[cfg(not(test))]
    message_box(buf);
}

/// The box of [`show_os_error_box`].
#[cfg(not(test))]
#[expect(unsafe_code, reason = "a system call over local strings")]
fn message_box(buf: &[u8]) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONSTOP, MB_TASKMODAL};
    my_show_cursor(true, false);
    let text = ottd2fs_terminated(buf);
    // SAFETY: Both strings are terminated and live for the call.
    unsafe {
        MessageBoxW(
            GetActiveWindow(),
            text.as_ptr(),
            w!("Error!"),
            MB_ICONSTOP | MB_TASKMODAL,
        )
    };
}

/// `OSOpenBrowser`: open the address in the player's browser.
#[expect(unsafe_code, reason = "a system call over local strings")]
pub(crate) fn os_open_browser(url: &[u8]) {
    let url = ottd2fs_terminated(url);
    // SAFETY: The strings are terminated and live for the call.
    unsafe {
        ShellExecuteW(
            GetActiveWindow(),
            w!("open"),
            url.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        )
    };
}

/// `CreateConsole`: open a console for the game's output, unless the game has one. The C
/// runtime's streams are reopened, which the whole game writes to; a process that has a console
/// keeps the streams its caller gave it.
#[expect(
    unsafe_code,
    reason = "system calls, and C runtime calls over its own streams"
)]
pub(crate) fn create_console() {
    /// `_O_TEXT`.
    const O_TEXT: c_int = 0x4000;
    /// `_IONBF`.
    const IONBF: c_int = 4;
    unsafe extern "C" {
        fn _open_osfhandle(handle: isize, flags: c_int) -> c_int;
        fn _close(fd: c_int) -> c_int;
        fn freopen(name: *const c_char, mode: *const c_char, file: *mut c_void) -> *mut c_void;
        fn setvbuf(file: *mut c_void, buffer: *mut c_char, mode: c_int, size: usize) -> c_int;
    }

    if HAS_CONSOLE.load(Ordering::Relaxed) {
        return;
    }
    HAS_CONSOLE.store(true, Ordering::Relaxed);

    // SAFETY: The module's contract; `hand` is the console's handle, which only the failure below
    // closes, and the streams are the runtime's own.
    unsafe {
        if AllocConsole() == 0 {
            return;
        }

        let hand = GetStdHandle(STD_OUTPUT_HANDLE);
        let mut coninfo = CONSOLE_SCREEN_BUFFER_INFO::default();
        GetConsoleScreenBufferInfo(hand, &raw mut coninfo);
        coninfo.dwSize.Y = 500;
        SetConsoleScreenBufferSize(hand, coninfo.dwSize);

        /* redirect unbuffered STDIN, STDOUT, STDERR to the console */

        /* Check if we can open a handle to STDOUT. */
        let fd = _open_osfhandle(hand.expose_provenance().cast_signed(), O_TEXT);
        if fd == -1 {
            /* Free everything related to the console. */
            FreeConsole();
            HAS_CONSOLE.store(false, Ordering::Relaxed);
            _close(fd);
            CloseHandle(hand);

            show_info(
                b"Unable to open an output handle to the console. Check known-bugs.md for details.",
            );
            return;
        }

        let stdin = crate::stdio::stdin();
        freopen(c"CONOUT$".as_ptr(), c"a".as_ptr(), crate::stdio::stdout());
        freopen(c"CONIN$".as_ptr(), c"r".as_ptr(), stdin);
        freopen(c"CONOUT$".as_ptr(), c"a".as_ptr(), stderr());

        setvbuf(stdin, null_mut(), IONBF, 0);
        setvbuf(crate::stdio::stdout(), null_mut(), IONBF, 0);
        setvbuf(stderr(), null_mut(), IONBF, 0);
    }
}

/// `ConvertLfToCrLf`: replace linefeeds with carriage-return and linefeed.
fn convert_lf_to_cr_lf(msg: &[u8]) -> Vec<u8> {
    msg.split(|&c| c == b'\n')
        .collect::<Vec<_>>()
        .join(b"\r\n".as_slice())
}

/// `HelpDialogFunc`: callback function to handle the window. `lparam` of the first message is
/// the terminated text to show.
#[expect(unsafe_code, reason = "a callback of the system over its window")]
unsafe extern "system" fn help_dialog_func(
    wnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> isize {
    const TRUE: isize = 1;
    const FALSE: isize = 0;
    match msg {
        WM_INITDIALOG => {
            let text = std::ptr::with_exposed_provenance::<u16>(lparam.cast_unsigned());
            // SAFETY: `show_info` passes its terminated text, which outlives the dialog.
            unsafe {
                SetDlgItemTextW(wnd, 11, text);
                let font = GetStockObject(ANSI_FIXED_FONT);
                SendDlgItemMessageW(wnd, 11, WM_SETFONT, font.expose_provenance(), FALSE);
            }
            TRUE
        }
        WM_COMMAND => {
            if wparam == 12 {
                // SAFETY: The call takes a number.
                unsafe { ExitProcess(0) };
            }
            TRUE
        }
        // SAFETY: The call takes a number.
        WM_CLOSE => unsafe { ExitProcess(0) },
        _ => FALSE,
    }
}

/// `ShowInfoI`: show some information on the console, or in a window of the operating system's
/// if there is no console.
#[expect(unsafe_code, reason = "system calls over a local string")]
pub(crate) fn show_info(str: &[u8]) {
    #[cfg(test)]
    if crate::test_kit::observe_info(str) {
        return;
    }

    if HAS_CONSOLE.load(Ordering::Relaxed) {
        print(stderr(), &[str, b"\n"].concat());
        return;
    }

    // SAFETY: The call has no arguments.
    unsafe { ReleaseCapture() };
    set_left_button_down(false);
    set_left_button_clicked(false);

    let old = my_show_cursor(true, false);
    let mut native_str = to_wide(&convert_lf_to_cr_lf(str));
    let size = native_str.len();
    native_str.push(0);
    // SAFETY: The text is terminated and lives until the call returns; the dialog is a resource
    // of the game.
    unsafe {
        if size > 2048 {
            /* The minimum length of the help message is 2048. Other messages sent via
             * ShowInfo are much shorter, or so long they need this way of displaying
             * them anyway. */
            DialogBoxParamW(
                GetModuleHandleW(null()),
                std::ptr::without_provenance(101),
                null_mut(),
                Some(help_dialog_func),
                native_str.as_ptr().expose_provenance().cast_signed(),
            );
        } else {
            MessageBoxW(
                GetActiveWindow(),
                native_str.as_ptr(),
                w!("OpenTTD"),
                MB_ICONINFORMATION | MB_OK,
            );
        }
    }
    my_show_cursor(old, false);
}

/// `GetClipboardContents`: the text on the clipboard, if it has any.
#[expect(unsafe_code, reason = "reads the clipboard's memory while it is open")]
fn get_clipboard_contents() -> Option<Vec<u8>> {
    // SAFETY: The text ends in a NUL, and stays while the clipboard is open and the memory locked.
    let result = unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT.into()) == 0 {
            return None;
        }

        OpenClipboard(null_mut());
        let cbuf = GetClipboardData(CF_UNICODETEXT.into());

        // While another program holds the clipboard open there is no text. The runtime reads the
        // null then, and the game crashes there as the original does.
        let text = GlobalLock(cbuf).cast::<u16>();
        let result = from_wide(std::slice::from_raw_parts(text, libc::wcslen(text)));
        GlobalUnlock(cbuf);
        CloseClipboard();
        result
    };

    (!result.is_empty()).then_some(result)
}

/// The length of a text as the system takes it.
pub(crate) fn int(length: usize) -> i32 {
    i32::try_from(length).unwrap_or(i32::MAX)
}

/// `FS2OTTD`: convert to `OpenTTD`'s encoding from a wide string. `OpenTTD` internal encoding is
/// UTF8. Returns the converted string; if failed string is of zero-length.
#[expect(unsafe_code, reason = "a system call over two live buffers")]
pub(crate) fn from_wide(name: &[u16]) -> Vec<u8> {
    let convert = |output: *mut u8, length: i32| {
        // SAFETY: `output` is writable for `length` bytes, of which 0 asks for the size.
        unsafe {
            WideCharToMultiByte(
                CP_UTF8,
                0,
                name.as_ptr(),
                int(name.len()),
                output,
                length,
                null(),
                null_mut(),
            )
        }
    };
    let len = convert(null_mut(), 0);
    let mut utf8_buf = vec![0; usize::try_from(len).unwrap_or(0)];
    if len > 0 {
        convert(utf8_buf.as_mut_ptr(), len);
    }
    utf8_buf
}

/// The number of UTF-16 units of a text, or 0 if the system cannot convert it.
#[expect(unsafe_code, reason = "a system call over a live buffer")]
fn wide_length(name: &[u8]) -> i32 {
    // SAFETY: A length of 0 asks for the size.
    unsafe { MultiByteToWideChar(CP_UTF8, 0, name.as_ptr(), int(name.len()), null_mut(), 0) }
}

/// The text in UTF-16, of [`wide_length`] units.
#[expect(unsafe_code, reason = "a system call over two live buffers")]
fn to_wide_of_length(name: &[u8], len: i32) -> Vec<u16> {
    let mut system_buf = vec![0; usize::try_from(len).unwrap_or(0)];
    if len > 0 {
        let output = system_buf.as_mut_ptr();
        // SAFETY: `output` is writable for `len` units.
        unsafe { MultiByteToWideChar(CP_UTF8, 0, name.as_ptr(), int(name.len()), output, len) };
    }
    system_buf
}

/// `OTTD2FS`: convert from `OpenTTD`'s encoding to a wide string. `OpenTTD` internal encoding is
/// UTF8. Returns the converted string; if failed string is of zero-length.
pub(crate) fn to_wide(name: &[u8]) -> Vec<u16> {
    to_wide_of_length(name, wide_length(name))
}

/// `convert_from_fs`: convert to `OpenTTD`'s encoding from that of the environment in UNICODE.
/// `OpenTTD` encoding is UTF8, local is wide. `src` is the string that will be converted and
/// `dst_buf` the buffer that will receive the converted string and a NUL. Returns the string; if
/// conversion fails it is of zero-length.
#[expect(unsafe_code, reason = "a system call over two live buffers")]
pub(crate) fn convert_from_fs<'a>(src: &[u16], dst_buf: &'a mut [u8]) -> &'a [u8] {
    let room = int(dst_buf.len().saturating_sub(1));
    // SAFETY: Both buffers are live for the lengths given.
    let len = unsafe {
        WideCharToMultiByte(
            CP_UTF8,
            0,
            src.as_ptr(),
            int(src.len()),
            dst_buf.as_mut_ptr(),
            room,
            null(),
            null_mut(),
        )
    };
    let len = usize::try_from(len).unwrap_or(0);
    if let Some(end) = dst_buf.get_mut(len) {
        *end = 0;
    }

    &dst_buf[..len]
}

/// `convert_to_fs`: convert from `OpenTTD`'s encoding to that of the environment in
/// UNICODE. `OpenTTD` encoding is UTF8, local is wide. `src` is the string that will be converted and
/// `dst_buf` the buffer that will receive the converted string. Returns the start of `dst_buf`;
/// if conversion fails the string is of zero-length.
#[expect(unsafe_code, reason = "a system call over two live buffers")]
pub(crate) fn convert_to_fs(src: &[u8], dst_buf: &mut [u16]) -> *const u16 {
    let room = int(dst_buf.len().saturating_sub(1));
    // SAFETY: Both buffers are live for the lengths given.
    let len = unsafe {
        MultiByteToWideChar(
            CP_UTF8,
            0,
            src.as_ptr(),
            int(src.len()),
            dst_buf.as_mut_ptr(),
            room,
        )
    };
    if let Some(end) = dst_buf.get_mut(usize::try_from(len).unwrap_or(0)) {
        *end = 0;
    }

    dst_buf.as_ptr()
}

/// The part of a buffer before its first NUL, as `std::wstring_view` takes a `wchar_t *`.
pub(crate) fn until_nul(buffer: &[u16]) -> &[u16] {
    let end = buffer.iter().position(|&unit| unit == 0);
    &buffer[..end.unwrap_or(buffer.len())]
}

/// `GetCurrentLocale`: determine the current user's locale. No variable of the environment matters.
#[expect(unsafe_code, reason = "system calls over local buffers")]
pub(crate) fn get_current_locale(_param: Option<&str>) -> Option<Vec<u8>> {
    // SAFETY: The call has no arguments. `MAKELCID(userUiLang, SORT_DEFAULT)` is the number itself.
    let user_ui_locale = u32::from(unsafe { GetUserDefaultUILanguage() });

    let mut lang = [0; 9];
    let mut country = [0; 9];
    for (info, buffer) in [
        (LOCALE_SISO639LANGNAME, &mut lang),
        (LOCALE_SISO3166CTRYNAME, &mut country),
    ] {
        // SAFETY: The buffer is writable for its length.
        let length =
            unsafe { GetLocaleInfoA(user_ui_locale, info, buffer.as_mut_ptr(), int(buffer.len())) };
        if length == 0 {
            /* Unable to retrieve the locale. */
            return None;
        }
    }
    /* Format it as 'en_us'. */
    Some([&lang[..2], b"_", &country[..2]].concat())
}

/// `_cur_iso_locale`.
static CUR_ISO_LOCALE: GameState<[u16; 16]> = GameState::new([0; _]);

/// `Win32SetCurrentLocaleName`: the locale for sorting and searching, from the ISO code of a
/// language. The new name overwrites the old one without a NUL of its own, so a shorter name
/// keeps the end of a longer one.
#[expect(unsafe_code, reason = "a system call over the module's static")]
pub(crate) fn win32_set_current_locale_name(iso_code: &[u8]) {
    /* Convert the iso code into the format that windows expects. */
    let mut iso_code = iso_code.to_vec();
    if iso_code == b"zh_TW" {
        iso_code = b"zh-Hant".to_vec();
    } else if iso_code == b"zh_CN" {
        iso_code = b"zh-Hans".to_vec();
    } else {
        /* Windows expects a '-' between language and country code, but we use a '_'. */
        for c in &mut iso_code {
            if *c == b'_' {
                *c = b'-';
            }
        }
    }

    // SAFETY: The module's contract; the static is writable for its length.
    unsafe {
        MultiByteToWideChar(
            CP_UTF8,
            0,
            iso_code.as_ptr(),
            int(iso_code.len()),
            CUR_ISO_LOCALE.get().cast(),
            16,
        )
    };
}

/// `OTTDStringCompare`: compare two strings in the current locale: 1, 2 or 3 for less, equal or
/// greater, or 0 when it is not supported.
#[expect(unsafe_code, reason = "system calls over local strings and the locale")]
pub(crate) fn ottd_string_compare(s1: &[u8], s2: &[u8]) -> i32 {
    let str_s1 = to_wide(s1);
    let str_s2 = to_wide(s2);

    // SAFETY: The module's contract; the strings live for the calls.
    unsafe {
        let result = CompareStringEx(
            CUR_ISO_LOCALE.get().cast(),
            LINGUISTIC_IGNORECASE | SORT_DIGITSASNUMBERS,
            str_s1.as_ptr(),
            int(str_s1.len()),
            str_s2.as_ptr(),
            int(str_s2.len()),
            null(),
            null(),
            0,
        );
        if result != 0 {
            return result;
        }

        let language = crate::language::current_language().expect("a language is loaded");
        CompareStringW(
            // `MAKELCID(winlangid, SORT_DEFAULT)`.
            language.header.winlangid.into(),
            NORM_IGNORECASE,
            str_s1.as_ptr(),
            int(str_s1.len()),
            str_s2.as_ptr(),
            int(str_s2.len()),
        )
    }
}

/// `Win32StringContains`: search if a string is contained in another string using the current
/// locale. `None` when it is not supported by the OS.
#[expect(
    unsafe_code,
    reason = "a system call over local strings and the locale"
)]
pub(crate) fn win32_string_contains(
    str: &[u8],
    value: &[u8],
    case_insensitive: bool,
) -> Option<bool> {
    let len_str = wide_length(str);
    let len_value = wide_length(value);
    if len_str == 0 || len_value == 0 {
        return None;
    }
    let str = to_wide_of_length(str, len_str);
    let value = to_wide_of_length(value, len_value);

    let ignore_case = if case_insensitive {
        LINGUISTIC_IGNORECASE
    } else {
        0
    };
    // SAFETY: The module's contract; the strings live for the call.
    let found = unsafe {
        FindNLSStringEx(
            CUR_ISO_LOCALE.get().cast(),
            FIND_FROMSTART | ignore_case,
            str.as_ptr(),
            int(str.len()),
            value.as_ptr(),
            int(value.len()),
            null_mut(),
            null(),
            null(),
            0,
        )
    };
    Some(found >= 0)
}

/// `Debug(misc, 0, "{} failed ({})", function, GetLastError())`.
#[expect(unsafe_code, reason = "a system call without arguments")]
pub(crate) fn debug_last_error(function: &str) {
    // SAFETY: The call has no arguments.
    let error = unsafe { GetLastError() };
    debug!(misc, 0, "{function} failed ({error})");
}

/// `MyShowCursor`, for the video driver.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "a C ABI export")]
pub extern "C" fn openttd_rust_my_show_cursor(show: bool, toggle: bool) -> u8 {
    my_show_cursor(show, toggle).into()
}

/// `CreateConsole`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "a C ABI export")]
pub extern "C" fn openttd_rust_create_console() {
    create_console();
}

/// `GetClipboardContents`: give the text to `target` through `sink`. Returns whether there is one.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "a C ABI export")]
pub extern "C" fn openttd_rust_get_clipboard_contents(sink: Sink, target: *mut c_void) -> u8 {
    let contents = get_clipboard_contents();
    if let Some(contents) = &contents {
        sink(target, contents.as_ptr(), contents.len());
    }
    contents.is_some().into()
}

/// The function that [`guard`] enters: it calls `body(data)` and returns 0, or
/// the code of a structured exception that no frame below handled and that ended the call, with
/// bit 32 set. The scope entry and its filter, the
/// constant `EXCEPTION_EXECUTE_HANDLER`, are what the compiler of the original makes of
/// `__try` and `__except`; Rust has no form of them.
macro_rules! define_seh_guard {
    () => {
        #[expect(unsafe_code, reason = "the frame of a structured exception handler")]
        const _: () = {
            // An attribute on `global_asm!` itself has no effect, and a block cannot hold it.
            mod frame {
                std::arch::global_asm!(
                    ".def openttd_seh_guard",
                    ".scl 2",
                    ".type 32",
                    ".endef",
                    ".text",
                    ".globl openttd_seh_guard",
                    ".p2align 4",
                    "openttd_seh_guard:",
                    ".seh_proc openttd_seh_guard",
                    "sub rsp, 40",
                    ".seh_stackalloc 40",
                    ".seh_endprologue",
                    ".Lopenttd_seh_guard_begin:",
                    "mov rax, rcx",
                    "mov rcx, rdx",
                    "call rax",
                    // The address the call returns to is inside the guarded range.
                    "nop",
                    ".Lopenttd_seh_guard_end:",
                    "xor eax, eax",
                    "add rsp, 40",
                    "ret",
                    // The unwinder leaves the exception's code in eax.
                    ".Lopenttd_seh_guard_except:",
                    "mov eax, eax",
                    "bts rax, 32",
                    "add rsp, 40",
                    "ret",
                    ".seh_handler __C_specific_handler, @unwind, @except",
                    ".seh_handlerdata",
                    ".long 1",
                    ".long .Lopenttd_seh_guard_begin@IMGREL",
                    ".long .Lopenttd_seh_guard_end@IMGREL",
                    ".long 1",
                    ".long .Lopenttd_seh_guard_except@IMGREL",
                    ".text",
                    ".seh_endproc",
                );
            }
        };
    };
}
define_seh_guard!();

/// `__try { body(); } __except (EXCEPTION_EXECUTE_HANDLER) {}`: `body` returned, or what
/// `GetExceptionCode()` gives in the handler. An exception that it raises, as by an access
/// violation, ends it where it is, and nothing it owns is dropped.
#[expect(unsafe_code, reason = "calls the body through the guard's frame")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetExceptionCode()'s DWORD is the low half of what the frame returns"
)]
pub(crate) fn guard<F: FnMut()>(mut body: F) -> Result<(), u32> {
    unsafe extern "C-unwind" {
        fn openttd_seh_guard(
            body: unsafe extern "C-unwind" fn(*mut c_void),
            data: *mut c_void,
        ) -> u64;
    }
    /// Call the closure at `data`.
    ///
    /// # Safety
    /// `data` is a live `F` that nothing else uses.
    unsafe extern "C-unwind" fn call<F: FnMut()>(data: *mut c_void) {
        // SAFETY: This function's contract.
        unsafe { (*data.cast::<F>())() }
    }
    // SAFETY: The guard passes the closure of this frame to the function of its type.
    let ended = unsafe { openttd_seh_guard(call::<F>, (&raw mut body).cast()) };
    if ended == 0 {
        return Ok(());
    }
    Err(ended as u32)
}

#[cfg(test)]
mod tests;
