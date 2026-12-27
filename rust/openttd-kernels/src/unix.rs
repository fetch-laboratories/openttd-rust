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

#[cfg(test)]
mod tests;
