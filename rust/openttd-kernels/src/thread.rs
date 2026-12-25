/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `thread.h`: base of all threads.

use crate::debug::debug;
use crate::services::ByteSpan;
use std::thread::{Builder, JoinHandle};

/// The stack of a new thread: what Linux gives a `std::thread` by default. Rust's own default
/// is 2 MiB, which a deep recursion that fits the original's stack could overflow.
const STACK_SIZE: usize = 8 * 1024 * 1024;

/// `StartNewThread`: start a new thread, named `name`, that runs `body`. Returns its handle, or
/// `None` if the system starts no thread. `init_thread` is `SetCurrentThreadName(name)`, then
/// `CrashLog::InitThread()`, for the new thread to call.
///
/// The original's thread first waits until its creator has stored the `std::thread`. `body`
/// cannot reach the handle returned here, so nothing waits.
pub(crate) fn start_new_thread(
    init_thread: extern "C" fn(ByteSpan),
    name: &'static str,
    body: impl FnOnce() + Send + 'static,
) -> Option<JoinHandle<()>> {
    start_with_stack(STACK_SIZE, init_thread, name, body)
}

/// [`start_new_thread`] with a stack of `stack_size` bytes.
fn start_with_stack(
    stack_size: usize,
    init_thread: extern "C" fn(ByteSpan),
    name: &'static str,
    body: impl FnOnce() + Send + 'static,
) -> Option<JoinHandle<()>> {
    let started = Builder::new().stack_size(stack_size).spawn(move || {
        init_thread(ByteSpan::of(name.as_bytes()));
        /* Call user function with the given arguments. */
        body();
    });
    match started {
        Ok(thread) => Some(thread),
        Err(e) => {
            /* Something went wrong, the system we are running on might not support threads. */
            debug!(misc, 1, "Can't create thread '{}': {}", name, e);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::thread::{ThreadId, current};

    /// What ran, on which thread; the threads share it.
    static RAN: Mutex<Vec<(String, ThreadId)>> = Mutex::new(Vec::new());

    fn ran(what: &str) {
        RAN.lock()
            .expect("no recorder panics")
            .push((what.to_owned(), current().id()));
    }
    #[expect(unsafe_code, reason = "reads the name the new thread passes")]
    extern "C" fn init_thread(name: ByteSpan) {
        // SAFETY: The caller's static name.
        let name = unsafe { name.bytes() };
        ran(std::str::from_utf8(name).expect("an ASCII name"));
    }

    #[test]
    fn a_thread_is_initialised_with_its_name_before_its_body_runs() {
        let thread =
            start_new_thread(init_thread, "ottd:test", || ran("body")).expect("a thread starts");
        let id = thread.thread().id();
        assert_ne!(id, current().id());
        thread.join().expect("the body returns");
        assert_eq!(
            *RAN.lock().expect("no recorder panics"),
            [("ottd:test".to_owned(), id), ("body".to_owned(), id)]
        );
    }

    /// No system has half the address space for a stack.
    #[test]
    fn a_thread_the_system_refuses_runs_nothing() {
        let refused =
            start_with_stack(usize::MAX / 2 + 1, init_thread, "ottd:test", || ran("body"));
        assert!(refused.is_none());
        assert!(RAN.lock().expect("no recorder panics").is_empty());
    }
}
