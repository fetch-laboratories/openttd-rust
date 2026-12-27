/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/core.cpp`: functions used to initialize/shut down the core network, and the base
//! of every network socket (`network/core/core.h`).
//!
//! Safety contract: a pointer to a [`NetworkSocketHandler`] names a live socket, whose native
//! object starts with the record or holds it as its base. The game-state mutex serializes its
//! use, except that the thread that saves a map for a client reads the send stream as it makes
//! the packets, which the map writer's own mutex orders. The record owns both streams. Each
//! `SAFETY` line below cites this contract.

use crate::auth;
use crate::raw_field::record_accessors;

crate::abi::shared_records! {
    fn abi_record;
    /// `NetworkSocketHandler`: socket handler for all network sockets in `OpenTTD`.
    "OpenTTDNetworkSocketHandler" ["packet"] => pub struct NetworkSocketHandler {
        /// Whether the current client has quit/send a bad packet.
        pub has_quit: bool,
        /// `receive_encryption_handler`: the stream for decrypting received packets, or null.
        pub receive_stream: *mut auth::Stream => "OpenTTDAuthStream *",
        /// `send_encryption_handler`: the stream for encrypting sent packets, or null.
        pub send_stream: *mut auth::Stream => "OpenTTDAuthStream *",
    }
}

impl NetworkSocketHandler {
    /// Create a new unbound socket.
    pub(crate) const fn new() -> Self {
        Self {
            has_quit: false,
            receive_stream: std::ptr::null_mut(),
            send_stream: std::ptr::null_mut(),
        }
    }
}

impl Drop for NetworkSocketHandler {
    fn drop(&mut self) {
        enable_encryption(self, std::ptr::null_mut(), std::ptr::null_mut());
    }
}

record_accessors! {
    socket: NetworkSocketHandler => socket;
    get receive_stream: *mut auth::Stream;
    get send_stream: *mut auth::Stream;
    @private both has_quit, set_has_quit: bool;
    @private set receive_stream, set_receive_stream: *mut auth::Stream;
    @private set send_stream, set_send_stream: *mut auth::Stream;
}

/// `MarkClosed`: mark the connection as closed.
///
/// This doesn't mean the actual connection is closed, but just that we act like it is. This is
/// useful for UDP, which doesn't normally close a socket, but its handler might need to pretend it
/// does.
pub(crate) fn mark_closed(socket: *mut NetworkSocketHandler) {
    set_has_quit(socket, true);
}

/// `HasClientQuit`: whether the current client connected to the socket has quit.
///
/// In the case of UDP, for example, once a client quits (send bad data), the socket in not closed;
/// only the packet is dropped.
pub(crate) fn has_client_quit(socket: *const NetworkSocketHandler) -> bool {
    has_quit(socket)
}

/// `Reopen`: reopen the socket so we can send/receive stuff again.
pub(crate) fn reopen(socket: *mut NetworkSocketHandler) {
    set_has_quit(socket, false);
}

/// Store the streams that decrypt what the socket receives and encrypt what it sends, which the
/// socket then owns, and free those it had.
#[expect(unsafe_code, reason = "frees the streams the socket owned")]
pub(crate) fn enable_encryption(
    socket: *mut NetworkSocketHandler,
    receive: *mut auth::Stream,
    send: *mut auth::Stream,
) {
    let old = [receive_stream(socket), send_stream(socket)];
    set_receive_stream(socket, receive);
    set_send_stream(socket, send);
    for stream in old {
        if !stream.is_null() {
            // SAFETY: The module's contract: the socket owned the stream, and no longer names it.
            unsafe { auth::destroy_stream(stream) };
        }
    }
}

/// `enable_encryption` for C++; two null streams free those of a socket that ends.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_socket_enable_encryption(
    socket: *mut NetworkSocketHandler,
    receive: *mut auth::Stream,
    send: *mut auth::Stream,
) {
    enable_encryption(socket, receive, send);
}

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

/// A socket that lives as long as the test's process, for packets that a test makes.
#[cfg(test)]
pub(crate) fn test_socket() -> *mut NetworkSocketHandler {
    std::ptr::from_mut(Box::leak(Box::new(NetworkSocketHandler::new())))
}
