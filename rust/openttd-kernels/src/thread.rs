/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `thread.h`: base of all threads.

use crate::debug::debug;
use std::thread::{Builder, JoinHandle};

/// The stack of a new thread: what Linux gives a `std::thread` by default. Rust's own default
/// is 2 MiB, which a deep recursion that fits the original's stack could overflow.
const STACK_SIZE: usize = 8 * 1024 * 1024;

/// `SetCurrentThreadName`: name the thread this function is called on for the debugger. Linux
/// refuses a name of more than 15 bytes, which nothing reports.
#[cfg(unix)]
#[expect(unsafe_code, reason = "a C library call over a local string")]
pub(crate) fn set_current_thread_name(name: &[u8]) {
    let name = crate::stdio::c_string(name);
    // SAFETY: The calling thread, and a string that lives for the call.
    unsafe { libc::pthread_setname_np(libc::pthread_self(), name.as_ptr()) };
}

/// `SetCurrentThreadName`: signal thread name to any attached debuggers.
///
/// Based on code from MSDN: <https://msdn.microsoft.com/en-us/library/xcb2z8hs.aspx>
#[cfg(windows)]
#[expect(unsafe_code, reason = "raises the exception that a debugger reads")]
pub(crate) fn set_current_thread_name(name: &[u8]) {
    use windows_sys::Win32::System::Diagnostics::Debug::RaiseException;

    const MS_VC_EXCEPTION: u32 = 0x406D_1388;
    /// `THREADNAME_INFO`.
    #[repr(C)]
    struct ThreadNameInfo {
        /// Must be 0x1000.
        r#type: u32,
        /// Pointer to name (in user addr space).
        name: *const std::ffi::c_char,
        /// Thread ID (-1=caller thread).
        thread_id: u32,
        /// Reserved for future use, must be zero.
        flags: u32,
    }
    /// `sizeof(info) / sizeof(ULONG_PTR)`.
    const ARGUMENTS: u32 = 3;
    const _: () = assert!(size_of::<ThreadNameInfo>() == ARGUMENTS as usize * size_of::<usize>());

    let name = crate::stdio::c_string(name);
    let info = ThreadNameInfo {
        r#type: 0x1000,
        name: name.as_ptr(),
        thread_id: u32::MAX,
        flags: 0,
    };
    // Without a debugger nothing handles the exception, and the guard ends it.
    let _ = crate::win32::guard(|| {
        // SAFETY: The arguments are the record's words, which live for the call.
        unsafe { RaiseException(MS_VC_EXCEPTION, 0, ARGUMENTS, (&raw const info).cast()) };
    });
}

/// `StartNewThread`: start a new thread, named `name`, that runs `body`. Returns its handle, or
/// `None` if the system starts no thread.
///
/// The original's thread first waits until its creator has stored the `std::thread`. `body`
/// cannot reach the handle returned here, so nothing waits here; the resolver of
/// `tcp_connect.rs`, whose race the wait narrows, waits itself.
pub(crate) fn start_new_thread(
    name: &'static str,
    body: impl FnOnce() + Send + 'static,
) -> Option<JoinHandle<()>> {
    start_with_stack(STACK_SIZE, name, body)
}

/// [`start_new_thread`] with a stack of `stack_size` bytes.
fn start_with_stack(
    stack_size: usize,
    name: &'static str,
    body: impl FnOnce() + Send + 'static,
) -> Option<JoinHandle<()>> {
    let started = Builder::new().stack_size(stack_size).spawn(move || {
        set_current_thread_name(name.as_bytes());
        crate::crashlog::init_thread();
        #[cfg(test)]
        testing::observe(name);
        /* Call user function with the given arguments. */
        body();
    });
    match started {
        Ok(thread) => {
            #[cfg(test)]
            testing::started(name, &thread);
            Some(thread)
        }
        Err(e) => {
            /* Something went wrong, the system we are running on might not support threads. */
            debug!(misc, 1, "Can't create thread '{}': {}", name, e);
            None
        }
    }
}

/// `SetCurrentThreadName`, for the threads that C++ names.
///
/// # Safety
/// `name` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_set_current_thread_name(name: crate::services::ByteSpan) {
    // SAFETY: This function's contract.
    set_current_thread_name(unsafe { name.bytes() });
}

/// What a test sees of the threads that production code starts.
#[cfg(test)]
pub(crate) mod testing {
    use std::sync::OnceLock;

    static OBSERVER: OnceLock<fn(&'static str)> = OnceLock::new();

    /// Have every new thread call `observer` with its name before its body runs.
    pub(crate) fn observe_new_threads(observer: fn(&'static str)) {
        OBSERVER.get_or_init(|| observer);
    }

    /// What sees a thread that has started, on the one that started it.
    type Starter = fn(&'static str, &std::thread::JoinHandle<()>);

    static STARTER: OnceLock<Starter> = OnceLock::new();

    /// Call `observer` with every new thread, before its starter goes on.
    pub(crate) fn observe_starts(observer: Starter) {
        STARTER.get_or_init(|| observer);
    }

    pub(super) fn started(name: &'static str, thread: &std::thread::JoinHandle<()>) {
        if let Some(observer) = STARTER.get() {
            observer(name, thread);
        }
    }

    pub(super) fn observe(name: &'static str) {
        if let Some(observer) = OBSERVER.get() {
            observer(name);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// The name the system has for the calling thread.
    #[cfg(unix)]
    #[expect(unsafe_code, reason = "a C library call over a local buffer")]
    fn current_name() -> String {
        let mut name = [0_u8; 16];
        // SAFETY: The buffer is writable for its length.
        let status = unsafe {
            libc::pthread_getname_np(libc::pthread_self(), name.as_mut_ptr().cast(), name.len())
        };
        assert_eq!(status, 0);
        String::from_utf8(crate::stdio::until_nul(&name).to_vec()).expect("UTF-8")
    }

    #[cfg(unix)]
    #[test]
    fn a_thread_has_its_name_when_its_body_runs() {
        let (sender, receiver) = std::sync::mpsc::channel();
        let thread = start_new_thread("ottd:test", move || {
            sender.send(current_name()).expect("the test waits");
        });
        thread.expect("a thread starts").join().expect("it returns");
        assert_eq!(receiver.recv().as_deref(), Ok("ottd:test"));
        // Linux takes 15 bytes at most, and keeps the old name.
        set_current_thread_name(b"fifteen bytes..");
        set_current_thread_name(b"sixteen bytes...");
        assert_eq!(current_name(), "fifteen bytes..");
    }

    /// The exception that names a thread ends in its guard.
    #[cfg(windows)]
    #[test]
    fn a_named_thread_runs_its_body() {
        static RAN: AtomicBool = AtomicBool::new(false);
        let thread = start_new_thread("ottd:test", || RAN.store(true, Ordering::SeqCst));
        thread.expect("a thread starts").join().expect("it returns");
        assert!(RAN.load(Ordering::SeqCst));
    }

    /// No process has seven eighths of its address space free in one piece for a stack. A 32-bit
    /// one on a 64-bit kernel can have half.
    #[test]
    fn a_thread_the_system_refuses_runs_nothing() {
        static RAN: AtomicBool = AtomicBool::new(false);
        let refused = start_with_stack(usize::MAX / 8 * 7, "ottd:test", || {
            RAN.store(true, Ordering::SeqCst);
        });
        assert!(refused.is_none());
        assert!(!RAN.load(Ordering::SeqCst));
    }
}
