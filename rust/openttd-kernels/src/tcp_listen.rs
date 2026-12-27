/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/tcp_listen.h`: basic functions to listen for TCP connections.
//!
//! The original is a template over the class that it creates sockets for; here that is a
//! [`TCPListenHandler`].
//!
//! Safety contract: the game-state mutex serializes every access to the statics that this module
//! reads. No borrow of the ban list or of a list of listening sockets spans the line that names a
//! ban, the acceptance of a client or the handling of a packet. Matching an address may print its
//! own debug lines while the ban list is borrowed; those change no list. Each `SAFETY` line below
//! cites this contract.

use crate::address::{self, NetworkAddress, SocketList};
use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::network_internal::{NETWORK_BAN_LIST, get_bind_addresses, show_network_error};
use crate::network_tcp::{self as tcp, NetworkTCPSocketHandler};
use crate::os_abstraction::system::SOCK_STREAM;
use crate::os_abstraction::{FdSet, NetworkError, Socket, select, set_no_delay, set_non_blocking};
use crate::packet::{self, PacketType};
use crate::services_assert::native_assert;
use crate::table::strings::STR_NETWORK_ERROR_SERVER_START;
use std::convert::Infallible;

/// The parameters of the template `TCPListenHandler`.
pub(crate) trait TCPListenHandler {
    /// `Tsocket *`: a client that has been accepted.
    type Client: Copy;
    /// `Tfull_packet`: the packet type to return when we don't allow more sockets.
    const FULL_PACKET: PacketType;
    /// `Tban_packet`: the packet type to return when the client is banned.
    const BAN_PACKET: PacketType;

    /// `sockets`: list of sockets we listen on.
    fn sockets() -> &'static GameState<SocketList>;
    /// `Tsocket::GetName`: the name to show in debug logs and the like.
    fn get_name() -> &'static str;
    /// `Tsocket::AllowConnection`: whether a connection is allowed or not at this moment.
    fn allow_connection(&self) -> bool;
    /// `Tsocket::AcceptConnection`: handle the accepting of a connection to the server.
    fn accept_connection(&self, s: Socket, address: &NetworkAddress);
    /// `Tsocket::Iterate`: the client at `cursor` or the next one, and the place behind it.
    fn next(&self, cursor: &mut usize) -> Option<Self::Client>;
    /// The client's socket handler.
    fn tcp(client: Self::Client) -> *mut NetworkTCPSocketHandler;
}

/// The place in the ban list of the first entry whose netmask holds the address.
#[expect(unsafe_code, reason = "reads the process-wide list")]
fn banned_by(address: &mut NetworkAddress) -> Option<usize> {
    // SAFETY: The module's contract; the borrow ends with this function, and matching an address
    // changes no list.
    let ban_list = unsafe { &*NETWORK_BAN_LIST.get() };
    ban_list
        .iter()
        .position(|entry| address.is_in_netmask(entry))
}

/// A copy of the entry at this place of the ban list, for a debug line that is printed.
#[expect(unsafe_code, reason = "reads the process-wide list")]
fn ban_entry(index: usize) -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { (&*NETWORK_BAN_LIST.get())[index].to_vec() }
}

/// Send the packet of this type, which only tells why we refuse, and close the connection.
#[expect(unsafe_code, reason = "sends the bytes of a local packet")]
fn refuse<T: TCPListenHandler>(s: Socket, packet_type: PacketType) {
    // SAFETY: The packet has no socket, and ends with this function.
    let Ok(res) = unsafe {
        let mut p = packet::new_outgoing(
            std::ptr::null_mut(),
            packet_type,
            crate::network_config::COMPAT_MTU,
        );
        packet::prepare_to_send(&raw mut p);
        packet::transfer_out_with_limit(
            &raw mut p,
            |data, amount| Ok::<_, Infallible>(s.send(std::slice::from_raw_parts(data, amount))),
            usize::MAX,
        )
    };
    if res < 0 {
        debug!(
            net,
            0,
            "[{}] send failed: {}",
            T::get_name(),
            Bytes(NetworkError::get_last().as_string())
        );
    }
    s.close();
}

/// `ValidateClient`: whether the client may join; if not, it is told why and `s` is closed.
pub(crate) fn validate_client<T: TCPListenHandler>(
    handler: &T,
    s: Socket,
    address: &mut NetworkAddress,
) -> bool {
    /* Check if the client is banned. */
    if let Some(index) = banned_by(address) {
        debug!(
            net,
            2,
            "[{}] Banned ip tried to join ({}), refused",
            T::get_name(),
            Bytes(&ban_entry(index))
        );
        refuse::<T>(s, T::BAN_PACKET);
        return false;
    }

    /* Can we handle a new client? */
    if !handler.allow_connection() {
        /* No more clients allowed?
         * Send to the client that we are full! */
        refuse::<T>(s, T::FULL_PACKET);
        return false;
    }

    true
}

/// `AcceptClient`: accepts clients from the sockets. `ls` is the socket to accept clients from.
fn accept_client<T: TCPListenHandler>(handler: &T, ls: Socket) {
    while let Some((s, mut address)) = address::accept(ls) {
        set_non_blocking(s); // XXX error handling?

        debug!(
            net,
            3,
            "[{}] Client connected from {} on frame {}",
            T::get_name(),
            Bytes(address.get_hostname()),
            crate::network_frame::frame_counter()
        );

        set_no_delay(s); // XXX error handling?

        if !validate_client(handler, s, &mut address) {
            continue;
        }
        handler.accept_connection(s, &address);
    }
}

/// The socket at this place of the list of sockets we listen on.
#[expect(unsafe_code, reason = "reads the process-wide list")]
fn listening<T: TCPListenHandler>(index: usize) -> Option<Socket> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { (&*T::sockets().get()).get(index) }.map(|entry| entry.first)
}

/// `Receive`: handle the receiving of packets, each client's by `receive_packets`. False when the
/// system's `select` failed, where the original returns; it ends with `_networking`, which the
/// caller reads. An error of `receive_packets` ends the walk.
pub(crate) fn receive<T: TCPListenHandler, E>(
    handler: &T,
    mut receive_packets: impl FnMut(T::Client) -> Result<(), E>,
) -> Result<bool, E> {
    let listeners = || (0..).map_while(listening::<T>);
    let mut read_fd = FdSet::new([]);
    let mut write_fd = FdSet::new([]);

    let mut cursor = 0;
    while let Some(cs) = handler.next(&mut cursor) {
        let sock = tcp::sock(T::tcp(cs));
        read_fd.insert(sock);
        write_fd.insert(sock);
    }

    /* take care of listener port */
    for s in listeners() {
        read_fd.insert(s);
    }

    // Don't block at all.
    if select(&mut read_fd, &mut write_fd).is_err() {
        return Ok(false);
    }

    /* accept clients.. */
    for s in listeners() {
        if read_fd.contains(s) {
            accept_client(handler, s);
        }
    }

    /* read stuff from clients */
    let mut cursor = 0;
    while let Some(cs) = handler.next(&mut cursor) {
        let socket = T::tcp(cs);
        tcp::set_writable(socket, write_fd.contains(tcp::sock(socket)));
        if read_fd.contains(tcp::sock(socket)) {
            receive_packets(cs)?;
        }
    }
    Ok(true)
}

/// `Listen`: listen on a particular port; true if listening succeeded.
pub(crate) fn listen<T: TCPListenHandler>(port: u16) -> bool {
    let mut sockets = T::sockets().take();
    native_assert!(sockets.is_empty());

    for mut address in get_bind_addresses(port) {
        address.listen(SOCK_STREAM, &mut sockets);
    }

    let listening = !sockets.is_empty();
    T::sockets().put(sockets);
    if !listening {
        debug!(
            net,
            0, "Could not start network: could not create listening socket"
        );
        show_network_error(STR_NETWORK_ERROR_SERVER_START);
        return false;
    }

    true
}

/// `CloseListeners`: close the sockets we're listening on.
pub(crate) fn close_listeners<T: TCPListenHandler>() {
    for s in &*T::sockets().take() {
        s.first.close();
    }
    debug!(net, 5, "[{}] Closed listeners", T::get_name());
}

#[cfg(test)]
mod tests;
