/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The messages for the player, on a terminal and elsewhere, and the browser call.

use super::*;
use crate::test_kit::TestDir;
use std::ffi::c_int;
use std::io::Read;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;

/// Checks that `write` writes `expected` to the standard error, when that is `end` and the test
/// reads `other`.
#[expect(
    unsafe_code,
    reason = "exchanges the descriptor of the standard error, and waits for text"
)]
fn assert_written(other: OwnedFd, end: OwnedFd, write: impl FnOnce(), expected: &[u8]) {
    // SAFETY: The descriptors are open, and the C stream has no buffer.
    let saved = unsafe {
        let saved = libc::dup(libc::STDERR_FILENO);
        libc::dup2(end.as_raw_fd(), libc::STDERR_FILENO);
        saved
    };
    write();
    // SAFETY: As above.
    unsafe {
        libc::dup2(saved, libc::STDERR_FILENO);
        libc::close(saved);
    }
    let mut other = std::fs::File::from(other);
    let mut text = Vec::new();
    // A terminal hands a line over in parts, its end last. A text that stays short fails below.
    while text.len() < expected.len() {
        let mut ready = libc::pollfd {
            fd: other.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        // SAFETY: The call takes the one record, which outlives it.
        if unsafe { libc::poll(&raw mut ready, 1, 10_000) } != 1 {
            break;
        }
        let mut part = [0; 200];
        let size = other.read(&mut part).expect("text");
        text.extend_from_slice(&part[..size]);
    }
    // The other end stays open until here, as Linux drops what a closed terminal holds.
    drop(end);
    assert_eq!(text, expected);
}

/// The descriptors that `open` stores.
#[expect(unsafe_code, reason = "takes the new descriptors")]
fn pair(open: impl FnOnce(&mut [c_int; 2]) -> c_int) -> (OwnedFd, OwnedFd) {
    let mut fds = [0; 2];
    assert_eq!(open(&mut fds), 0);
    // SAFETY: The descriptors are new, and nothing else owns them.
    unsafe { (OwnedFd::from_raw_fd(fds[0]), OwnedFd::from_raw_fd(fds[1])) }
}

#[test]
#[expect(unsafe_code, reason = "C library calls that open descriptors")]
fn an_error_has_colours_on_a_terminal_alone() {
    // SAFETY: The array takes both descriptors.
    let (read, write) = pair(|fds| unsafe { libc::pipe(fds.as_mut_ptr()) });
    let write_both = || {
        show_os_error_box(b"no graphics");
        show_info(b"and more");
    };
    assert_written(read, write, write_both, b"Error: no graphics\nand more\n");

    let (terminal, end) = pair(|[terminal, end]| {
        let null = std::ptr::null_mut();
        // SAFETY: The call stores both descriptors, and takes null for all else.
        unsafe { libc::openpty(terminal, end, null, null.cast(), null.cast()) }
    });
    // The terminal adds the carriage return.
    let expected = b"\x1b[1;31mError: no graphics\x1b[0;39m\r\n";
    let write_error = || show_os_error_box(b"no graphics");
    assert_written(terminal, end, write_error, expected);
}

#[test]
#[expect(unsafe_code, reason = "changes the environment of the test's process")]
fn the_browser_gets_the_address() {
    let dir = TestDir::new();
    let program = "#!/bin/sh\nprintf '%s|' \"$#\" \"$1\" > \"$0.address\"\n";
    dir.write("xdg-open", program.as_bytes());
    let path = dir.path().join("xdg-open");
    let executable = std::fs::Permissions::from_mode(0o700);
    std::fs::set_permissions(&path, executable).expect("a program");
    // SAFETY: Each test has its own process, whose one thread this is but for the waiting one.
    unsafe { std::env::set_var("PATH", dir.path()) };

    os_open_browser(b"https://example.org/?a=1&b='2'");
    // SAFETY: The call takes null for the status.
    assert!(unsafe { libc::wait(std::ptr::null_mut()) } > 0);
    let address = std::fs::read(dir.path().join("xdg-open.address")).expect("the arguments");
    assert_eq!(address, b"1|https://example.org/?a=1&b='2'|");
}
