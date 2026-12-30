/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/unix/crashlog_unix.cpp`: Unix crash log handler.
//!
//! Safety contract, beside that of the parent module: a call of the system reads and writes
//! only the variables it is given, for its own duration.

use super::{
    CURRENT, CrashLog, NO_SECTION, SECTION, STEPS, after_crash_log_cleanup, make_crash_log, print,
    print_crashed_section, run_steps,
};
use crate::afterload::signals::saveload_crash_with_missing_newgrfs;
use crate::gamelog;
use crate::json::Value;
use libc::{SIGABRT, SIGBUS, SIGFPE, SIGILL, SIGQUIT, SIGSEGV, sigset_t};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::mem::MaybeUninit;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicI32, Ordering};

/// The signals we want our crash handler to handle.
const SIGNALS_TO_HANDLE: [c_int; 6] = [SIGSEGV, SIGABRT, SIGFPE, SIGBUS, SIGILL, SIGQUIT];

/// Signal that has been thrown.
pub(super) type Cause = c_int;

/// The writer of a dump, or nothing in a build without Breakpad.
#[cfg(all(target_os = "linux", target_arch = "x86_64", feature = "breakpad"))]
pub(super) const WRITE_MINIDUMP: Option<super::WriteMinidump> =
    Some(super::breakpad::write_minidump);
#[cfg(not(all(target_os = "linux", target_arch = "x86_64", feature = "breakpad")))]
pub(super) const WRITE_MINIDUMP: Option<super::WriteMinidump> = None;

/// `gettid()` of the thread that writes the log.
static OWNER: AtomicI32 = AtomicI32::new(0);

/// `gettid()`.
#[expect(unsafe_code, reason = "a system call without arguments")]
fn this_thread() -> libc::pid_t {
    // SAFETY: The module's contract.
    unsafe { libc::gettid() }
}

/// The system's text at `text`.
#[expect(unsafe_code, reason = "reads a string that the system owns")]
fn system_text(text: *const c_char) -> Value {
    // SAFETY: The callers pass live, terminated strings of the C library.
    Value::String(unsafe { CStr::from_ptr(text) }.to_bytes().to_vec())
}

/// `CrashLogUnix::SurveyCrash`: convert system crash reason to JSON.
#[expect(unsafe_code, reason = "a C library call without a precondition")]
pub(super) fn survey_crash(signum: Cause, survey: &mut Value) {
    survey.set("id", Value::NumberInteger(signum.into()));
    // SAFETY: The module's contract; every number has a text.
    survey.set("reason", system_text(unsafe { libc::strsignal(signum) }));
}

/// `CrashLogUnix::SurveyStacktrace`: convert stacktrace to JSON.
#[expect(unsafe_code, reason = "the C library's stack walk")]
pub(super) fn survey_stacktrace(_: Cause, survey: &mut Value) {
    const TRACE: c_int = 64;
    let mut trace = [null_mut::<c_void>(); TRACE as usize];
    // SAFETY: The module's contract: the buffer holds as many addresses as it is said to.
    let trace_size = unsafe { libc::backtrace(trace.as_mut_ptr(), TRACE) };

    *survey = Value::Array(Vec::new());

    // SAFETY: As above.
    let messages = unsafe { libc::backtrace_symbols(trace.as_ptr(), trace_size) };
    if messages.is_null() {
        return;
    }
    for i in 0..usize::try_from(trace_size).unwrap_or(0) {
        // SAFETY: The library gives a string for each address.
        survey.push_back(system_text(unsafe { *messages.add(i) }));
    }
    // SAFETY: The library's allocation, which its caller frees.
    unsafe { libc::free(messages.cast()) };
}

/// `TryExecute`: a crash of `section` ends in [`handle_internal_crash`] and never returns here.
pub(super) fn try_execute(section: impl FnOnce() -> bool) -> bool {
    section()
}

/// `_exit(status)`.
#[expect(unsafe_code, reason = "ends the process")]
fn exit(status: c_int) -> ! {
    // SAFETY: It has no precondition.
    unsafe { libc::_exit(status) }
}

/// All signals we want to capture.
#[expect(unsafe_code, reason = "fills a local signal set")]
fn signals() -> sigset_t {
    let mut sigs = MaybeUninit::uninit();
    // SAFETY: The module's contract; the first call initialises the set.
    unsafe {
        libc::sigemptyset(sigs.as_mut_ptr());
        for signum in SIGNALS_TO_HANDLE {
            libc::sigaddset(sigs.as_mut_ptr(), signum);
        }
        sigs.assume_init()
    }
}

/// `SetSignals`: set a signal handler for all signals we want to capture.
#[expect(unsafe_code, reason = "installs a handler of this module")]
fn set_signals(handler: extern "C" fn(c_int)) {
    // SAFETY: The module's contract: all zeros are a `struct sigaction`, and the handler takes
    // what the system passes without `SA_SIGINFO`.
    unsafe {
        let mut sa: libc::sigaction = MaybeUninit::zeroed().assume_init();
        sa.sa_flags = libc::SA_RESTART;
        sa.sa_sigaction = handler as *const () as usize;
        sa.sa_mask = signals();

        for signum in SIGNALS_TO_HANDLE {
            libc::sigaction(signum, &raw const sa, null_mut());
        }
    }
}

/// Let the captured signals arrive again: while a handler runs, the system holds them back.
#[expect(unsafe_code, reason = "a system call over a local signal set")]
fn unblock_signals() {
    let sigs = signals();
    // SAFETY: The module's contract.
    unsafe { libc::sigprocmask(libc::SIG_UNBLOCK, &raw const sigs, null_mut()) };
}

/// `HandleInternalCrash`: entry point for a crash that happened during the handling of a crash.
///
/// The original jumps back into `TryExecute`, which goes on behind the section. This handler
/// goes on there by itself, and does not return. A crash of another thread while the log is
/// written would in the original jump to the stack of the first; here it ends the process, as a
/// crash outside every section does.
extern "C" fn handle_internal_crash(_: c_int) {
    if !CrashLog::try_execute_active() || OWNER.load(Ordering::SeqCst) != this_thread() {
        print(b"Something went seriously wrong when creating the crash log. Aborting.\n");
        exit(1);
    }

    let log = CURRENT.load(Ordering::SeqCst);
    print_crashed_section();

    /* Reset the signals and continue on. The handler is responsible for dealing with the crash. */
    unblock_signals();

    let section = SECTION.swap(NO_SECTION, Ordering::SeqCst);
    if let Some(step) = STEPS.get(section) {
        step.finish(log, false);
    }
    run_steps(log, section.saturating_add(1));

    after_crash_log_cleanup();
    exit(2);
}

/// `HandleCrash`: entry point for the crash handler.
extern "C" fn handle_crash(signum: c_int) {
    if !CURRENT.load(Ordering::SeqCst).is_null() {
        after_crash_log_cleanup();
        exit(2);
    }

    /* Capture crashing during the handling of a crash. */
    set_signals(handle_internal_crash);
    unblock_signals();

    if gamelog::test_emergency() {
        print(b"A serious fault condition occurred in the game. The game will shut down.\n");
        print(b"As you loaded an emergency savegame no crash information will be generated.\n");
        exit(3);
    }

    if saveload_crash_with_missing_newgrfs() {
        print(b"A serious fault condition occurred in the game. The game will shut down.\n");
        print(b"As you loaded an savegame for which you do not have the required NewGRFs\n");
        print(b"no crash information will be generated.\n");
        exit(3);
    }

    OWNER.store(this_thread(), Ordering::SeqCst);
    let log = CrashLog::start(signum);
    make_crash_log(log);

    after_crash_log_cleanup();
    exit(2);
}

/// `CrashLog::InitialiseCrashLog`.
pub(super) fn initialise_crash_log() {
    set_signals(handle_crash);
}

/// `CrashLog::InitThread`, for which nothing is to do.
pub(super) const fn init_thread() {}
