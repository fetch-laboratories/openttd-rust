/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `error_func.h`: fatal errors.

use crate::services::Services;

/// `FatalError(message)`: show the fatal error `message` and end the program. It does not
/// return. The message is the original's formatted text, passed as bytes.
pub(crate) fn fatal_error(shared: &Services, message: &str) -> ! {
    (shared.fatal_error)(message.as_ptr(), message.len());
    /* The native FatalErrorI is [[noreturn]]. */
    std::process::abort()
}

/// End the program as an exception that nothing catches does: write its text, `what`, to the
/// standard error, and raise the C runtime's `SIGABRT`, for which the crash log has a handler on
/// every system.
pub(crate) fn terminate(what: &str) -> ! {
    use std::io::Write;

    // Nothing can report that the standard error does not take the text.
    let _ = writeln!(
        std::io::stderr(),
        "terminate called for an uncaught exception\n  what():  {what}"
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
