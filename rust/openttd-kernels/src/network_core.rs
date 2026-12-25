/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/core.cpp`: functions used to initialize/shut down the core network.

/// `NetworkCoreInitialize`: initializes the network core (as that is needed for some platforms);
/// whether the core has been initialized.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call over a local record")]
pub(crate) fn network_core_initialize() -> bool {
    use crate::debug::debug;
    use windows_sys::Win32::Networking::WinSock::{WSADATA, WSAStartup};
    /// `MAKEWORD(2, 0)`.
    const VERSION: u16 = 2;

    /* Let's load the network in windows */
    debug!(net, 5, "Loading windows socket library");
    let mut wsa = WSADATA::default();
    // SAFETY: `wsa` is writable for the call.
    if unsafe { WSAStartup(VERSION, &raw mut wsa) } != 0 {
        debug!(net, 0, "WSAStartup failed, network unavailable");
        return false;
    }

    true
}

/// `NetworkCoreInitialize`: initializes the network core (as that is needed for some platforms);
/// whether the core has been initialized.
#[cfg(unix)]
pub(crate) fn network_core_initialize() -> bool {
    true
}

/// `NetworkCoreShutdown`: shuts down the network core (as that is needed for some platforms).
#[cfg(windows)]
#[expect(unsafe_code, reason = "a system call without arguments")]
fn network_core_shutdown() {
    // SAFETY: The call takes nothing, and fails where no start came before.
    unsafe { windows_sys::Win32::Networking::WinSock::WSACleanup() };
}

/// `NetworkCoreShutdown`: shuts down the network core (as that is needed for some platforms).
#[cfg(unix)]
fn network_core_shutdown() {}

/// `NetworkCoreInitialize` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_core_initialize() -> u8 {
    u8::from(network_core_initialize())
}

/// `NetworkCoreShutdown` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_core_shutdown() {
    network_core_shutdown();
}
