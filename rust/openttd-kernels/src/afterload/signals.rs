/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The signal handlers that `AfterLoadGame` installs (`saveload/afterload.cpp`), over the C
//! runtime's `signal`, which both systems have.
//!
//! Safety contract: the load installs and removes the handlers on its thread, with every
//! `NewGRF`'s config live. A handler runs on the thread that crashed, over state that may be
//! damaged: it allocates and shows a message, as the original's does.

use crate::byte_strings::array_as_hex;
use crate::gamelog::get_overridden_identifier;
use crate::newgrf_config::{GRFConfig, GRFConfigFlag, GRFStatus, grfconfig};
use crate::services_assert::not_reached;
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

/// The numbers of `<signal.h>`.
#[cfg(unix)]
use libc::{SIGABRT, SIGFPE, SIGSEGV};
#[cfg(windows)]
pub(crate) const SIGABRT: c_int = 22;
#[cfg(windows)]
const SIGFPE: c_int = 8;
#[cfg(windows)]
const SIGSEGV: c_int = 11;

/// `_prev_segfault`.
static PREV_SEGFAULT: AtomicUsize = AtomicUsize::new(0);
/// `_prev_abort`.
static PREV_ABORT: AtomicUsize = AtomicUsize::new(0);
/// `_prev_fpe`.
static PREV_FPE: AtomicUsize = AtomicUsize::new(0);

/// `signal(signum, handler)`: the previous handler.
#[expect(unsafe_code, reason = "a C runtime call on a handler")]
fn signal(signum: c_int, handler: usize) -> usize {
    mod runtime {
        unsafe extern "C" {
            pub(super) fn signal(signum: super::c_int, handler: usize) -> usize;
        }
    }
    // SAFETY: The callers pass a handler of the runtime's type, or one that this call returned before.
    unsafe { runtime::signal(signum, handler) }
}

/// `signal(signum, handler)` of a function: the previous handler.
pub(crate) fn install_handler(signum: c_int, handler: extern "C" fn(c_int)) -> usize {
    signal(signum, handler as *const () as usize)
}

/// `SetSignalHandlers`: replaces signal handlers of SIGSEGV and SIGABRT and stores pointers to
/// original handlers in memory.
fn set_signal_handlers() {
    for (signum, previous) in [
        (SIGSEGV, &PREV_SEGFAULT),
        (SIGABRT, &PREV_ABORT),
        (SIGFPE, &PREV_FPE),
    ] {
        previous.store(
            install_handler(signum, handle_savegame_load_crash),
            Ordering::SeqCst,
        );
    }
}

/// `ResetSignalHandlers`: resets signal handlers back to original handlers.
pub(super) fn reset_signal_handlers() {
    signal(SIGSEGV, PREV_SEGFAULT.load(Ordering::SeqCst));
    signal(SIGABRT, PREV_ABORT.load(Ordering::SeqCst));
    signal(SIGFPE, PREV_FPE.load(Ordering::SeqCst));
}

/// `_saveload_crash_with_missing_newgrfs`: was the saveload crash because of missing `NewGRFs`?
static SAVELOAD_CRASH_WITH_MISSING_NEWGRFS: AtomicBool = AtomicBool::new(false);

/// `SaveloadCrashWithMissingNewGRFs`: did loading the savegame cause a crash? If so, were
/// `NewGRFs` missing?
pub(crate) fn saveload_crash_with_missing_newgrfs() -> bool {
    SAVELOAD_CRASH_WITH_MISSING_NEWGRFS.load(Ordering::SeqCst)
}

/// The message for a crash with these configs, and whether `NewGRFs` were missing.
fn crash_message(configs: &[&GRFConfig]) -> (Vec<u8>, bool) {
    let mut message = b"Loading your savegame caused OpenTTD to crash.\n".to_vec();

    let missing_newgrfs = configs
        .iter()
        .any(|c| c.flags.test(GRFConfigFlag::Compatible) || c.status == GRFStatus::GCS_NOT_FOUND);

    if !missing_newgrfs {
        message.extend_from_slice(
            b"This is probably caused by a corruption in the savegame.\n\
            Please file a bug report and attach this savegame.\n",
        );
        return (message, false);
    }

    message.extend_from_slice(
        b"This is most likely caused by a missing NewGRF or a NewGRF that\n\
        has been loaded as replacement for a missing NewGRF. OpenTTD\n\
        cannot easily determine whether a replacement NewGRF is of a newer\n\
        or older version.\n\
        It will load a NewGRF with the same GRF ID as the missing NewGRF.\n\
        This means that if the author makes incompatible NewGRFs with the\n\
        same GRF ID, OpenTTD cannot magically do the right thing. In most\n\
        cases, OpenTTD will load the savegame and not crash, but this is an\n\
        exception.\n\
        Please load the savegame with the appropriate NewGRFs installed.\n\
        The missing/compatible NewGRFs are:\n",
    );

    for c in configs {
        let grfid = format!("NewGRF {:08X} (", c.ident.grfid.swap_bytes());
        if c.flags.test(GRFConfigFlag::Compatible) {
            let replaced = get_overridden_identifier(c);
            let line = [
                grfid.as_bytes(),
                b"checksum ",
                &array_as_hex(&c.original_md5sum),
                b") not found.\n  Loaded NewGRF \"",
                &c.filename,
                b"\" (checksum ",
                &array_as_hex(&replaced.md5sum),
                b") with same GRF ID instead.\n",
            ];
            message.extend_from_slice(&line.concat());
        }
        if c.status == GRFStatus::GCS_NOT_FOUND {
            let line = [
                grfid.as_bytes(),
                &c.filename,
                b") not found; checksum ",
                &array_as_hex(&c.ident.md5sum),
                b".\n",
            ];
            message.extend_from_slice(&line.concat());
        }
    }
    (message, true)
}

/// `HandleSavegameLoadCrash`: signal handler used to give a user a more useful report for
/// crashes during the savegame loading process; especially when there's problems with the
/// `NewGRFs` that are required by the savegame. `signum` is the received signal.
#[expect(
    unsafe_code,
    reason = "reads the live configs, and calls the handler that this one replaced"
)]
extern "C" fn handle_savegame_load_crash(signum: c_int) {
    reset_signal_handlers();

    // SAFETY: The module's contract; the borrows end with the statement that uses them.
    let configs: Vec<&GRFConfig> = unsafe { (*grfconfig()).iter().map(|&c| &*c).collect() };
    let (message, missing_newgrfs) = crash_message(&configs);
    SAVELOAD_CRASH_WITH_MISSING_NEWGRFS.store(missing_newgrfs, Ordering::SeqCst);

    crate::gfxinit::show_info(&message);

    let call = match signum {
        SIGSEGV => &PREV_SEGFAULT,
        SIGABRT => &PREV_ABORT,
        SIGFPE => &PREV_FPE,
        _ => not_reached(),
    }
    .load(Ordering::SeqCst);
    if call != 0 {
        // SAFETY: The handler that `signal` returned for this signal, which is not the default.
        let call = unsafe { std::mem::transmute::<usize, extern "C" fn(c_int)>(call) };
        call(signum);
    }
}

/// [`set_signal_handlers`], at the start of `AfterLoadGame`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_set_signal_handlers() {
    set_signal_handlers();
}

/// [`reset_signal_handlers`], where `AfterLoadGame` returns false.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_reset_signal_handlers() {
    reset_signal_handlers();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::industrytype::NativeVec;

    /// The text of the original for a missing `NewGRF` and one that replaces a missing one.
    #[test]
    fn the_message_lists_the_missing_and_the_compatible_newgrfs() {
        let config = |name: &[u8], md5sum| {
            let mut c = GRFConfig::new(NativeVec::from_vec(name.to_vec()));
            c.ident.grfid = 0x0201_534D;
            c.ident.md5sum = [md5sum; 16];
            c
        };
        let good = config(b"good.grf", 1);
        let (message, missing_newgrfs) = crash_message(&[&good]);
        assert!(!missing_newgrfs);
        assert_eq!(
            String::from_utf8(message).expect("UTF-8"),
            "Loading your savegame caused OpenTTD to crash.\n\
             This is probably caused by a corruption in the savegame.\n\
             Please file a bug report and attach this savegame.\n"
        );

        let mut compatible = config(b"other.grf", 2);
        compatible.flags.set(GRFConfigFlag::Compatible);
        compatible.original_md5sum = [0xAB; 16];
        let mut missing = config(b"gone.grf", 3);
        missing.status = GRFStatus::GCS_NOT_FOUND;
        let (message, missing_newgrfs) = crash_message(&[&good, &compatible, &missing]);
        assert!(missing_newgrfs);
        let message = String::from_utf8(message).expect("UTF-8");
        let (text, list) = message
            .split_once("The missing/compatible NewGRFs are:\n")
            .expect("the start of the list");
        assert_eq!(text.lines().count(), 11);
        assert!(text.ends_with(
            "exception.\nPlease load the savegame with the appropriate NewGRFs installed.\n"
        ));
        // Without a gamelog no other checksum is known than the config's own.
        assert_eq!(
            list,
            format!(
                "NewGRF 4D530102 (checksum {}) not found.\n  Loaded NewGRF \"other.grf\" \
                 (checksum {}) with same GRF ID instead.\n\
                 NewGRF 4D530102 (gone.grf) not found; checksum {}.\n",
                "AB".repeat(16),
                "02".repeat(16),
                "03".repeat(16),
            )
        );
    }
}
