/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `error_func.h`: fatal errors, with `UserErrorI` and `FatalErrorI` of `openttd.cpp`.
//!
//! An error can come on any thread and before `main`, from the constructor of another static, when
//! C++ has not bound its tables yet. There is no video driver then, and the text goes to the
//! standard error instead of an error box.

use crate::openttd::bound_startup_services;
use crate::services::ByteSpan;

/// `ShowOSErrorBox(message, system)`, or the text on the standard error before the table is bound.
fn show_os_error_box(message: &[u8], system: bool) {
    match bound_startup_services() {
        Some(s) => (s.show_os_error_box)(ByteSpan::of(message), system),
        None => {
            // Nothing can report that the standard error does not take the text.
            let _ = crate::stdio::print(
                crate::stdio::stderr(),
                &[b"Error: ", message, b"\n"].concat(),
            );
        }
    }
}

/// `UserErrorI`: error handling for fatal user errors. `message` is the text to print. It does
/// NEVER return.
#[expect(unsafe_code, reason = "calls the C runtime's _exit")]
pub(crate) fn user_error(message: &[u8]) -> ! {
    mod runtime {
        unsafe extern "C" {
            pub(super) fn _exit(status: std::ffi::c_int) -> !;
        }
    }
    show_os_error_box(message, false);
    crate::driver::stop_video_driver();

    // SAFETY: It has no precondition: nothing of the process runs after it.
    unsafe { runtime::_exit(1) }
}

/// `FatalErrorI`: error handling for fatal non-user errors. `message` is the text to print. It
/// does NEVER return.
pub(crate) fn fatal_error(message: &str) -> ! {
    fatal_error_bytes(message.as_bytes())
}

/// [`fatal_error`] of a text that need not be UTF-8.
fn fatal_error_bytes(message: &[u8]) -> ! {
    if crate::video_driver::no_driver_or_has_gui() {
        show_os_error_box(message, true);
    }

    /* Set the error message for the crash log and then invoke it. */
    crate::crashlog::set_error_message(message.to_vec());
    abort()
}

/// [`user_error`] for `UserErrorI`.
///
/// # Safety
/// `message` views live bytes.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
unsafe extern "C" fn openttd_rust_user_error(message: ByteSpan) -> ! {
    // SAFETY: This function's contract.
    user_error(unsafe { message.bytes() })
}

/// [`fatal_error`] for `FatalErrorI`.
///
/// # Safety
/// `message` views live bytes.
#[expect(unsafe_code, reason = "an export over the caller's live bytes")]
#[unsafe(no_mangle)]
unsafe extern "C" fn openttd_rust_fatal_error(message: ByteSpan) -> ! {
    // SAFETY: This function's contract.
    fatal_error_bytes(unsafe { message.bytes() })
}

/// End the program as an exception that nothing catches does: write its text, `what`, to the
/// standard error, and raise the C runtime's `SIGABRT`, for which the crash log has a handler on
/// every system.
pub(crate) fn terminate(what: &str) -> ! {
    terminate_with("for an uncaught exception", what)
}

/// [`terminate`] with the line that the C++ runtime of Linux prints for an exception of the type
/// `thrown`.
pub(crate) fn terminate_thrown(thrown: &str, what: &str) -> ! {
    terminate_with(&format!("after throwing an instance of '{thrown}'"), what)
}

/// [`terminate`], which `cause` words.
fn terminate_with(cause: &str, what: &str) -> ! {
    use std::io::Write;

    // Nothing can report that the standard error does not take the text.
    let _ = writeln!(
        std::io::stderr(),
        "terminate called {cause}\n  what():  {what}"
    );
    abort()
}

/// End the program as `std::terminate` does where no exception is thrown.
pub(crate) fn terminate_without_exception() -> ! {
    use std::io::Write;

    // As in `terminate`.
    let _ = writeln!(
        std::io::stderr(),
        "terminate called without an active exception"
    );
    abort()
}

/// `abort()` of the C runtime, whose signal the crash log handles. Rust's own `abort` raises no
/// signal on Windows, where it would end the game without a crash log.
#[expect(unsafe_code, reason = "calls the C runtime's abort")]
pub(crate) fn abort() -> ! {
    mod runtime {
        unsafe extern "C" {
            pub(super) fn abort() -> !;
        }
    }
    // SAFETY: It has no precondition, and the handler of its signal does not return here.
    unsafe { runtime::abort() }
}

#[cfg(test)]
mod tests {
    use super::{fatal_error, user_error};

    /// An error in the constructor of a C++ static comes before the table is bound.
    #[test]
    fn a_fatal_error_without_the_table_aborts_with_its_text() {
        crate::services_assert::isolate_test!(isolate_test_aborts, "Error: too early\n");
        fatal_error("too early");
    }

    /// As above, of the user's making.
    #[test]
    fn a_user_error_without_the_table_ends_with_its_text() {
        crate::services_assert::isolate_test!(isolate_test_ends, 1, "Error: no file\n");
        user_error(b"no file");
    }
}
