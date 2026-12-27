/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Forking support for dedicated servers (`dedicated.cpp`), with `_dedicated_forks` of
//! `video/dedicated_v.cpp`.
//!
//! Contract: the statics are written while the game starts, on its one thread; the dedicated video
//! driver only reads them.

use crate::game_state::GameState;

/// `_dedicated_forks`: whether the dedicated server goes on in the background. The dedicated video
/// driver reads it by this name.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_dedicated_forks")]
static DEDICATED_FORKS: GameState<bool> = GameState::new(false);

/// `_dedicated_forks`.
#[expect(unsafe_code, reason = "a load of a process-wide static")]
pub(crate) fn dedicated_forks() -> bool {
    // SAFETY: The module's contract; one load.
    unsafe { DEDICATED_FORKS.get().read() }
}

/// `_dedicated_forks = forks`.
#[expect(unsafe_code, reason = "a store of a process-wide static")]
pub(crate) fn set_dedicated_forks(forks: bool) {
    // SAFETY: The module's contract; one store.
    unsafe { DEDICATED_FORKS.get().write(forks) };
}

#[cfg(unix)]
pub(crate) use forking::{dedicated_fork, set_log_file};

#[cfg(unix)]
mod forking {
    use crate::debug::debug;
    use crate::game_state::GameState;
    use crate::stdio::{self, FileHandle};
    use std::ffi::{CStr, c_void};

    /// `_log_file`: filename to reroute output of a forked `OpenTTD` to.
    static LOG_FILE: GameState<Vec<u8>> = GameState::new(Vec::new());
    /// `_log_fd`: file to reroute output of a forked `OpenTTD` to. It stays open for the process.
    static LOG_FD: GameState<Option<FileHandle>> = GameState::new(None);

    /// `_log_file = file`.
    #[expect(unsafe_code, reason = "stores to the module's static")]
    pub(crate) fn set_log_file(file: Vec<u8>) {
        // SAFETY: The module's contract; one store.
        unsafe { *LOG_FILE.get() = file };
    }

    /// `perror(what)`, then `exit(1)`.
    #[expect(unsafe_code, reason = "two calls of the C runtime")]
    fn fail(what: &CStr) -> ! {
        // SAFETY: The text is terminated; `exit` ends the process as the original's does, on its one
        // thread.
        unsafe {
            libc::perror(what.as_ptr());
            libc::exit(1)
        }
    }

    /// `dup2(fileno(from), fileno(to)) == -1`.
    #[expect(unsafe_code, reason = "three calls of the C runtime on open streams")]
    fn redirect_fails(from: *mut c_void, to: *mut c_void) -> bool {
        // SAFETY: Both streams are open.
        unsafe { libc::dup2(libc::fileno(from.cast()), libc::fileno(to.cast())) == -1 }
    }

    /// `DedicatedFork`: go on in a child process, which writes its output to the log file. The
    /// parent ends here.
    #[expect(unsafe_code, reason = "forks the process, and the module's statics")]
    pub(crate) fn dedicated_fork() {
        /* Fork the program */
        // SAFETY: The game has one thread yet, so the child may go on as the parent would.
        let pid = unsafe { libc::fork() };
        match pid {
            -1 => fail(c"Unable to fork"),

            0 => {
                // We're the child
                /* Open the log-file to log all stuff too */
                // SAFETY: The module's contract; the borrow ends with the call.
                let Some(log) = FileHandle::open(unsafe { &*LOG_FILE.get() }, b"a") else {
                    fail(c"Unable to open logfile")
                };
                /* Redirect stdout and stderr to log-file */
                if redirect_fails(log.as_ptr(), stdio::stdout()) {
                    fail(c"Rerouting stdout");
                }
                if redirect_fails(log.as_ptr(), stdio::stderr()) {
                    fail(c"Rerouting stderr");
                }
                // SAFETY: The module's contract; one store.
                unsafe { *LOG_FD.get() = Some(log) };
            }

            _ => {
                /* We're the parent */
                debug!(net, 0, "Loading dedicated server...");
                debug!(net, 0, "  - Forked to background with pid {}", pid);
                // SAFETY: As in `fail`: static destructors run and the streams are flushed.
                unsafe { libc::exit(0) }
            }
        }
    }
}
