/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_stun.cpp` and `.h`: STUN sending part of the network protocol.
//!
//! Safety contract: the game-state mutex serializes every access. A handler is one allocation,
//! which the Game Coordinator's client owns (`network_coordinator.rs`) and which its connecter and
//! its packets name by address. A pointer to one here is live: the connecter is killed before its
//! handler ends. No borrow of a handler lasts over a call that leaves this module, and none into the
//! coordinator frees a handler while this module uses it. Each `SAFETY` line below cites this
//! contract.

use crate::address::{NetworkAddress, get_sock_address};
use crate::debug::{Bytes, debug};
use crate::network_config::{
    COMPAT_MTU, NETWORK_COORDINATOR_VERSION, NETWORK_STUN_SERVER_PORT,
    network_stun_connection_string,
};
use crate::network_coordinator as coordinator;
use crate::network_tcp::{
    self as tcp, CloseConnection, NetworkTCPSocketHandler, OwnedHandler, SendPacketsState,
};
use crate::os_abstraction::Socket;
use crate::os_abstraction::system::AF_UNSPEC;
use crate::packet;
use crate::raw_field::record_accessors;
use crate::services_assert::native_assert;
use crate::session::{Frame, Services as Session};
use crate::tcp_connect::{self, Connecter, TCPConnecter};
use crate::tcp_stun::PacketStunType;
use std::ffi::c_int;
use std::rc::Rc;

/// `ClientNetworkStunSocketHandler`: class for handling the client side of the STUN connection.
pub(crate) struct ClientNetworkStunSocketHandler {
    /// Token of this STUN handler.
    token: Vec<u8>,
    /// Family of this STUN handler.
    family: u8,
    /// Did we sent the result of the STUN connection?
    sent_result: bool,
    /// Connecter instance.
    connecter: Option<Rc<Connecter>>,
    /// Local addresses of the socket.
    local_addr: NetworkAddress,
    /// The base `NetworkTCPSocketHandler`, which ends last.
    socket: NetworkTCPSocketHandler,
}

impl Drop for ClientNetworkStunSocketHandler {
    fn drop(&mut self) {
        if let Some(connecter) = self.connecter.take() {
            connecter.kill();
        }
    }
}

record_accessors! {
    handler: ClientNetworkStunSocketHandler => handler;
    get family: u8;
    @private set family, set_family: u8;
    @private both sent_result, set_sent_result: bool;
}

/// The base `NetworkTCPSocketHandler` of the handler.
#[expect(unsafe_code, reason = "the address of a field of the live handler")]
pub(crate) fn tcp(handler: *mut ClientNetworkStunSocketHandler) -> *mut NetworkTCPSocketHandler {
    // SAFETY: The module's contract; no reference is formed.
    unsafe { &raw mut (*handler).socket }
}

/// Store the handler's `connecter`, and give the last one.
#[expect(unsafe_code, reason = "exchanges a field of the live handler")]
fn replace_connecter(
    handler: *mut ClientNetworkStunSocketHandler,
    connecter: Option<Rc<Connecter>>,
) -> Option<Rc<Connecter>> {
    // SAFETY: The module's contract; the borrow ends with the exchange.
    unsafe { std::mem::replace(&mut (*handler).connecter, connecter) }
}

/// The handler's `token`, which stays as `connect` stored it.
#[expect(unsafe_code, reason = "borrows a field of the live handler")]
pub(crate) fn token<'a>(handler: *mut ClientNetworkStunSocketHandler) -> &'a [u8] {
    // SAFETY: The module's contract; nothing changes the token, and no caller keeps the borrow over
    // a call that can end the handler.
    unsafe { &(*handler).token }
}

/// A copy of the handler's `local_addr`.
#[expect(unsafe_code, reason = "reads a field of the live handler")]
pub(crate) fn local_addr(handler: *mut ClientNetworkStunSocketHandler) -> NetworkAddress {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { (*handler).local_addr.clone() }
}

/// `NetworkStunConnecter`: connect to the STUN server.
#[derive(Debug)]
struct NetworkStunConnecter {
    /// The handler for this request.
    stun_handler: *mut ClientNetworkStunSocketHandler,
    token: Vec<u8>,
    family: u8,
}

impl TCPConnecter for NetworkStunConnecter {
    fn on_failure(&self) {
        debug!(net, 9, "Stun::OnFailure(): family={}", self.family);

        drop(replace_connecter(self.stun_handler, None));

        /* Connection to STUN server failed. For example, the client doesn't
         * support IPv6, which means it will fail that attempt. */

        coordinator::stun_result(&self.token, self.family, false);
    }

    #[expect(unsafe_code, reason = "stores a field of the live handler")]
    fn on_connect(&self, _: &Session, _: *mut Frame, s: Socket) -> Result<(), ()> {
        debug!(net, 9, "Stun::OnConnect(): family={}", self.family);

        drop(replace_connecter(self.stun_handler, None));

        native_assert!(tcp::sock(tcp(self.stun_handler)) == Socket::INVALID_SOCKET);
        tcp::set_sock(tcp(self.stun_handler), s);

        /* Store the local address; later connects will reuse it again.
         * This is what makes STUN work for most NATs. */
        let local_addr = get_sock_address(s);
        // SAFETY: The module's contract; the borrow ends with the store.
        unsafe { (*self.stun_handler).local_addr = local_addr };

        /* We leave the connection open till the real connection is setup later. */
        Ok(())
    }
}

/// `Connect`: connect to the STUN server over either IPv4 or IPv6.
/// - `token`: the token as received from the Game Coordinator.
/// - `family`: what IP family to use.
#[expect(unsafe_code, reason = "stores a field of the live handler")]
fn connect(handler: *mut ClientNetworkStunSocketHandler, token: &[u8], family: u8) {
    // SAFETY: The module's contract; the borrow ends with the store.
    unsafe { (*handler).token = token.to_vec() };
    set_family(handler, family);

    debug!(net, 9, "Stun::Connect(): family={family}");

    let connecter = tcp_connect::create_bound(
        &network_stun_connection_string(),
        NETWORK_STUN_SERVER_PORT,
        NetworkAddress::default(),
        c_int::from(family),
        NetworkStunConnecter {
            stun_handler: handler,
            token: token.to_vec(),
            family,
        },
    );
    drop(replace_connecter(handler, Some(connecter)));
}

/// `Stun`: send a STUN packet to the STUN server. Returns the handler for this STUN request.
/// - `token`: the token as received from the Game Coordinator.
/// - `family`: what IP family this STUN request is for.
#[expect(unsafe_code, reason = "makes a packet of the live handler")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the family in a `uint8_t`"
)]
pub(crate) fn stun(token: &[u8], family: u8) -> OwnedHandler<ClientNetworkStunSocketHandler> {
    let stun_handler = OwnedHandler::new(ClientNetworkStunSocketHandler {
        token: Vec::new(),
        family: AF_UNSPEC as u8,
        sent_result: false,
        connecter: None,
        local_addr: NetworkAddress::default(),
        socket: NetworkTCPSocketHandler::new(Socket::INVALID_SOCKET),
    });
    let handler = stun_handler.get();

    connect(handler, token, family);

    /*
     * PACKET_STUN_SERCLI_STUN: send a STUN request to the STUN server letting the Game
     * Coordinator know what our actually public IP:port is.
     *
     *  uint8_t   Game Coordinator protocol version.
     *  string  Token to track the current STUN request.
     *  uint8_t   Which interface number this is (for example, IPv4 or IPv6).
     *            The Game Coordinator relays this number back in later packets.
     */
    // SAFETY: The module's contract.
    let mut p = unsafe {
        packet::new_outgoing(
            tcp::handler(tcp(handler)),
            PacketStunType::PACKET_STUN_SERCLI_STUN.to_underlying(),
            COMPAT_MTU,
        )
    };
    p.send_uint8(NETWORK_COORDINATOR_VERSION);
    p.send_string(token);
    p.send_uint8(family);

    debug!(net, 9, "Stun::SendStun({}, {family})", Bytes(token));
    tcp::send_packet(tcp(handler), p);

    stun_handler
}

/// `CloseConnection`.
pub(crate) fn close_connection(handler: *mut ClientNetworkStunSocketHandler) {
    tcp::close_connection(tcp(handler));

    /* Also make sure any pending connecter is killed ASAP. */
    if let Some(connecter) = replace_connecter(handler, None) {
        connecter.kill();
    }
}

/// `SendReceive`: check whether we received/can send some data from/to the STUN server and when
/// that's the case handle it appropriately.
pub(crate) fn send_receive(handler: *mut ClientNetworkStunSocketHandler) {
    if !tcp::is_connected(tcp(handler)) {
        return;
    }

    /* We never attempt to receive anything on a STUN socket. After
     * connecting a STUN connection, the local address will be reused to
     * to establish the connection with the real server. If we would be to
     * read this socket, some OSes get confused and deliver us packets meant
     * for the real connection. It appears most OSes play best when we simply
     * never attempt to read it to start with (and the packets will remain
     * available on the other socket).
     * Protocol-wise, the STUN server will never send any packet back anyway. */

    // For its effect on `writable` alone.
    let _ = tcp::can_send_receive(tcp(handler));
    let sent = tcp::send_packets(tcp(handler), false).unwrap_or_else(|CloseConnection| {
        close_connection(handler);
        SendPacketsState::SPS_CLOSED
    });
    if sent == SendPacketsState::SPS_ALL_SENT && !sent_result(handler) {
        /* We delay giving the GC the result this long, as to make sure we
         * have sent the STUN packet first. This means the GC is more likely
         * to have the result ready by the time our StunResult() packet
         * arrives. */
        set_sent_result(handler, true);
        coordinator::stun_result(token(handler), family(handler), true);
    }
}
