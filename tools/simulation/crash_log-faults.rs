/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The library that `crash_log.py` preloads into both games to crash their crash handler in
//! two sections of its log: the stack trace, by a signal of a bad access, and then the
//! operating system, by that of an abort. The harness compiles this file with `rustc` alone.

use std::ffi::{c_char, c_int, c_long, c_void};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

const SIGABRT: c_int = 6;
const SIGSEGV: c_int = 11;
/// The number of the call on x86-64.
const SYS_UNAME: c_long = 63;

/// Whether the handler is at work: it alone asks for the names of a stack's functions.
static CRASHING: AtomicBool = AtomicBool::new(false);

unsafe extern "C" {
    fn raise(signum: c_int) -> c_int;
    fn syscall(number: c_long, ...) -> c_long;
}

/// `backtrace_symbols` of `<execinfo.h>`.
#[unsafe(no_mangle)]
extern "C" fn backtrace_symbols(_: *const *mut c_void, _: c_int) -> *mut *mut c_char {
    CRASHING.store(true, Relaxed);
    // SAFETY: The handler's own signal handler takes the signal and does not return here.
    unsafe { raise(SIGSEGV) };
    std::ptr::null_mut()
}

/// `uname` of `<sys/utsname.h>`.
#[unsafe(no_mangle)]
extern "C" fn uname(name: *mut c_void) -> c_int {
    if CRASHING.load(Relaxed) {
        // SAFETY: As above.
        unsafe { raise(SIGABRT) };
    }
    // SAFETY: The caller's record, which the system fills.
    unsafe { syscall(SYS_UNAME, name) as c_int }
}
