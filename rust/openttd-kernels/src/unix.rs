/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/unix/unix.cpp`: implementation of Unix specific system calls.
//!
//! [`show_info`] and [`show_os_error_box`] use no service table and no lock of Rust's standard
//! library: the first runs in the signal handlers of a load, and the second before any table is
//! bound.

use crate::debug::{Bytes, debug};
use crate::stdio::{c_string, print, stderr};

/// `ShowInfoI`: show some information on the console.
pub(crate) fn show_info(str: &[u8]) {
    #[cfg(test)]
    if crate::test_kit::observe_info(str) {
        return;
    }
    print(stderr(), &[str, b"\n"].concat());
}

/// `ShowOSErrorBox`: show an error message.
#[expect(unsafe_code, reason = "a C library call without a precondition")]
pub(crate) fn show_os_error_box(buf: &[u8]) {
    // SAFETY: Any descriptor is an argument of the call.
    let is_tty = unsafe { libc::isatty(libc::STDERR_FILENO) } != 0;
    /* All unix systems. Only use escape codes on a TTY. */
    let text = if is_tty {
        [b"\x1b[1;31mError: ", buf, b"\x1b[0;39m\n"].concat()
    } else {
        [b"Error: ", buf, b"\n"].concat()
    };
    print(stderr(), &text);
}

/// `OSOpenBrowser`: open the address in the player's browser.
#[expect(unsafe_code, reason = "system calls over local strings")]
pub(crate) fn os_open_browser(url: &[u8]) {
    let address = c_string(url);
    // SAFETY: The child only starts another program, and ends if it cannot.
    let child_pid = unsafe { libc::fork() };
    if child_pid != 0 {
        return;
    }

    let args = [c"xdg-open".as_ptr(), address.as_ptr(), std::ptr::null()];
    // SAFETY: The arguments are terminated strings that end in a null.
    unsafe { libc::execvp(args[0], args.as_ptr()) };
    debug!(misc, 0, "Failed to open url: {}", Bytes(url));
    // SAFETY: The child has one thread.
    unsafe { libc::exit(0) }
}

/// `GetClipboardContents`: try to retrieve the current clipboard contents, which SDL has. Without
/// SDL there is no clipboard.
#[cfg(feature = "sdl2")]
#[expect(unsafe_code, reason = "calls the SDL library and copies its string")]
pub(crate) fn get_clipboard_contents() -> Option<Vec<u8>> {
    use std::ffi::{CStr, c_char, c_int, c_void};
    unsafe extern "C" {
        fn SDL_HasClipboardText() -> c_int;
        fn SDL_GetClipboardText() -> *mut c_char;
        fn SDL_free(mem: *mut c_void);
    }

    // SAFETY: Neither has a precondition, and the string is null or ends in a NUL and is ours
    // until it is freed.
    unsafe {
        if SDL_HasClipboardText() == 0 {
            return None;
        }

        let clip = SDL_GetClipboardText();
        if clip.is_null() {
            return None;
        }
        let result = CStr::from_ptr(clip).to_bytes().to_vec();
        SDL_free(clip.cast());
        Some(result)
    }
}

/// `GetClipboardContents`: without SDL there is no clipboard.
#[cfg(not(feature = "sdl2"))]
pub(crate) const fn get_clipboard_contents() -> Option<Vec<u8>> {
    None
}

#[cfg(test)]
mod tests;
