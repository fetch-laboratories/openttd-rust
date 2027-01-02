/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The preloaded library of the `gui-*` scenarios (`tools/simulation/gui.py`).
//!
//! It stands between a game and the system's libraries: it answers the calls for input
//! from a script, keeps a clock that moves on sleep (plus an opt-in stepped `CLOCK_REALTIME`
//! offset when `OPENTTD_GUI_PERF_CLOCK=1`), and records the
//! pixels of every update of the window. No connection leaves the machine: the game reaches the
//! servers of its script and is refused anywhere else. Both games run with the same library and script,
//! so equal records mean equal frames in every round.
//!
//! - [`script`] reads the script and gives each round its events.
//! - [`certs`] hides system certificate stores so HTTP downloads fall back to TCP synchronously.
//! - [`clock`] is the clock.
//! - [`peer`] plays the servers that a script has the game connect to.
//! - [`screen`] finds the pixels that changed.
//! - `exports` holds the replaced functions. They are absent from the test program, which
//!   would otherwise run on this clock.
//!
//! Nothing but Linux x86-64 runs these scenarios, so the crate is empty elsewhere. The
//! harness compiles it with `rustc` alone; it can have no dependencies.

#![cfg(all(target_os = "linux", target_arch = "x86_64"))]

use std::ffi::{CStr, c_char, c_int, c_void};
use std::net::SocketAddrV4;

mod certs;
mod clock;
#[cfg(not(test))]
mod exports;
mod peer;
mod screen;
mod script;
pub(crate) mod sdl_events;

/// IPv4 address family (`AF_INET` on Linux).
pub(crate) const AF_INET: u16 = 2;

/// Encode an IPv4 socket address as a 16-byte Linux `struct sockaddr_in`.
pub(crate) fn encode_ipv4(address: SocketAddrV4) -> [u8; 16] {
    let mut bytes = [0_u8; 16];
    bytes[..2].copy_from_slice(&AF_INET.to_ne_bytes());
    bytes[2..4].copy_from_slice(&address.port().to_be_bytes());
    bytes[4..8].copy_from_slice(&address.ip().octets());
    bytes
}

/// The function that this library's own `name` hides, or one that it only calls (`RTLD_NEXT`).
#[expect(unsafe_code, reason = "a search by name in the loaded libraries")]
pub(crate) fn next_symbol(name: &CStr) -> Result<*mut c_void, String> {
    unsafe extern "C" {
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    }
    let rtld_next = std::ptr::without_provenance_mut(usize::MAX);
    // SAFETY: The name ends with a zero byte, and RTLD_NEXT is a handle that dlsym defines.
    let found = unsafe { dlsym(rtld_next, name.as_ptr()) };
    if found.is_null() {
        return Err(format!("no function {name:?}"));
    }
    Ok(found)
}

/// End the game with a message that the scenario's report quotes from its log.
pub(crate) fn stop(message: &str) -> ! {
    eprintln!("gui-input: {message}");
    std::process::abort();
}

/// The function that this library's own `name` hides, or one that it only calls.
pub(crate) fn next(name: &CStr) -> *mut c_void {
    next_symbol(name).unwrap_or_else(|message| stop(&message))
}

/// Write the C library's thread-local `errno`.
#[expect(unsafe_code, reason = "writes the C library's error number")]
pub(crate) fn set_errno(value: c_int) {
    unsafe extern "C" {
        fn __errno_location() -> *mut c_int;
    }
    // SAFETY: The function gives the place of this thread's number, which lives as long as it.
    unsafe { __errno_location().write(value) };
}
