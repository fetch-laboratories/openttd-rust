/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/unix/unix_main.cpp`: main entry for Unix.

use crate::openttd::startup::openttd_main;
use crate::random_func::set_random_seed;
use crate::session::{Frame, Services};
use crate::string_validation::{DEFAULT_SETTINGS, make_valid_in_place};
use std::ffi::{CStr, c_char};

/// `StrMakeValidInPlace(char *)`: scans the string for invalid characters and replaces them with a
/// question mark. Returns what is left of it.
///
/// # Safety
/// `str` is a terminated string that nothing else uses during the life of the result.
#[expect(unsafe_code, reason = "borrows the caller's string")]
unsafe fn str_make_valid_in_place<'a>(str: *mut c_char) -> &'a [u8] {
    // SAFETY: This function's contract.
    let bytes = unsafe {
        let length = CStr::from_ptr(str).to_bytes().len();
        std::slice::from_raw_parts_mut(str.cast::<u8>(), length)
    };
    let written = make_valid_in_place(bytes, DEFAULT_SETTINGS)
        .expect("a decision writes no more bytes than it reads");
    /* Add NUL terminator, if we ended up with less bytes than before */
    if let Some(end) = bytes.get_mut(written) {
        *end = 0;
    }
    &bytes[..written]
}

/// `main`, but for what stays in C++: the frame, which holds an exception that a script raises,
/// and what follows from it. Returns the exit status.
///
/// # Safety
/// `arguments` holds `count` strings, one or more, as the system passes them to `main`, and `frame` is
/// the caller's live one.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the arguments of `main`")]
#[expect(
    clippy::cast_sign_loss,
    reason = "SetRandomSeed(time(nullptr)) takes a uint32_t"
)]
#[cfg_attr(
    target_pointer_width = "64",
    expect(
        clippy::cast_possible_truncation,
        reason = "SetRandomSeed(time(nullptr)) takes a uint32_t"
    )
)]
unsafe extern "C" fn openttd_rust_unix_main(
    services: &'static Services,
    frame: *mut Frame,
    count: i32,
    arguments: *const *mut c_char,
) -> i32 {
    /* Make sure our arguments contain only valid UTF-8 characters. */
    let params: Vec<&[u8]> = (0..usize::try_from(count).unwrap_or(0))
        // SAFETY: This function's contract.
        .map(|i| unsafe { str_make_valid_in_place(*arguments.add(i)) })
        .collect();

    crate::crashlog::initialise_crash_log();

    // SAFETY: Neither call has a precondition: the time has no second place to go to.
    unsafe {
        set_random_seed(libc::time(std::ptr::null_mut()) as u32);

        libc::signal(libc::SIGPIPE, libc::SIG_IGN);
    }

    openttd_main(services, frame, &params)
}
