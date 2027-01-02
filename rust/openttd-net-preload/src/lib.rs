/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The preloaded library of network protocol scenarios (`tools/simulation/content_protocol.py`,
//! `coordinator_protocol.py`, and sibling protocol scenarios).
//!
//! Each interposition is gated by an environment variable so unused hooks stay pure `RTLD_NEXT`
//! pass-throughs:
//! - [`clock`]: `OPENTTD_NET_CLOCK_FILE` maps an 8-byte little-endian `AtomicI64` offset in
//!   seconds applied to `clock_gettime(CLOCK_MONOTONIC)`.
//! - [`loopback`]: `OPENTTD_NET_LOOPBACK=1` keeps `connect`/`sendto` on loopback (with optional
//!   `OPENTTD_NET_UDP_PORT` broadcast redirection), resolves `getaddrinfo` numerically (`localhost`
//!   as `::1` then `127.0.0.1`), and orders `"ottd:resolve"` behind a post-spawn turn of the
//!   actual game-loop thread (`"ottd:game"` when present, else the process main thread, #1016).
//! - [`lifecycle`]: `OPENTTD_NET_LOG_THREADS=1` logs `THREAD506 started <name>` after
//!   `pthread_setname_np`; `OPENTTD_NET_HOLD_SAVE_DIR` holds `"ottd:savegame"` via FIFOs and logs
//!   `NET574 save awaited` on `pthread_join`; `OPENTTD_NET_HOLD_TICKS_DIR` holds server frames 4
//!   and 9 after unpause (`commands-out.log` `"Game unpaused"`); `OPENTTD_NET_CLIENT_SYNC_LOG=1`
//!   emits `NET574 synced <F>` / `NET574 confirmed <F>` across stderr `Receive_SERVER_SYNC`,
//!   trailing `Receive_SERVER_MOVE` probe completion, and game-thread `select()` calls.
//! - [`sdl_control`]: `OPENTTD_NET_SDL_CMD_FILE` injects SDL 2 keyboard/text console and
//!   `SDL_StartTextInput`-gated password actions through `SDL_PollEvent`;
//!   `OPENTTD_NET_FAST_FORWARD=1` holds `SDL_SCANCODE_TAB` in `SDL_GetKeyboardState`.
//! - [`sdl_quit`]: `OPENTTD_NET_SDL_QUIT_FILE` injects one `SDL_QUIT` event through
//!   `SDL_PollEvent` when the trigger file appears.
//! - `exports` holds the replaced C library and SDL symbols. It is omitted from unit-test builds
//!   so Cargo's test runner does not run under the interposed hooks.
//!
//! Nothing but Linux x86-64 runs these scenarios, so the crate is empty elsewhere. The harness
//! compiles it offline with `rustc` alone (`tools/simulation/preload.py`), so it has no external
//! crate dependencies.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::ffi::{CStr, c_char, c_int, c_long, c_void};

mod clock;
#[cfg(not(test))]
mod exports;
mod lifecycle;
mod loopback;
mod sdl_control;
#[path = "../../openttd-gui-input/src/sdl_events.rs"]
pub(crate) mod sdl_events;
mod sdl_quit;

/// Linux `CLOCK_MONOTONIC` (`time.h`).
pub(crate) const CLOCK_MONOTONIC: c_int = 1;

/// Linux `struct timespec`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct TimeSpec {
    /// Whole seconds.
    pub(crate) tv_sec: i64,
    /// Nanoseconds (`0..1_000_000_000`).
    pub(crate) tv_nsec: c_long,
}

/// Look up the next symbol named `name` in the dynamic link order (`RTLD_NEXT`).
#[expect(unsafe_code, reason = "a search by name in the loaded libraries")]
pub(crate) fn next_symbol(name: &CStr) -> Result<*mut c_void, String> {
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    let rtld_next = std::ptr::without_provenance_mut(usize::MAX);
    // SAFETY: `name` is NUL-terminated and `RTLD_NEXT` is a valid `dlsym` pseudo-handle.
    let found = unsafe { dlsym(rtld_next, name.as_ptr()) };
    if found.is_null() {
        return Err(format!("no function {name:?}"));
    }
    Ok(found)
}

/// Look up the next symbol named `name`, aborting if missing.
#[cfg(not(test))]
pub(crate) fn next(name: &CStr) -> *mut c_void {
    next_symbol(name).unwrap_or_else(|message| stop(&message))
}

/// Write `bytes` directly to stderr (`fd = 2`) without taking Rust's stdio lock.
#[expect(
    unsafe_code,
    reason = "writes an abort or diagnostic line directly to stderr"
)]
pub(crate) fn write_stderr(bytes: &[u8]) {
    unsafe extern "C" {
        fn write(fd: c_int, buf: *const c_void, count: usize) -> isize;
    }
    // SAFETY: `bytes` is a live readable buffer of length `bytes.len()`.
    let _ = unsafe { write(2, bytes.as_ptr().cast(), bytes.len()) };
}

/// End the process with a diagnostic line on stderr.
pub(crate) fn stop(message: &str) -> ! {
    write_stderr(format!("net-preload: {message}\n").as_bytes());
    std::process::abort();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn next_symbol_finds_libc_and_reports_missing() {
        let _ = next_symbol(c"clock_gettime").expect("libc clock_gettime exists");
        let _ = next_symbol(c"openttd_net_preload_missing_symbol_xyz")
            .expect_err("unknown symbol must fail");
    }
}
