/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_turn.cpp` and `.h`: TURN sending/receiving part of the network protocol.
//!
//! Safety contract: that of `network_stun.rs`, for the TURN handlers. A handler outlives the
//! [`receive_turn_connected`] that closes it by way of the Game Coordinator's client, which frees a
//! closed one only later. Each `SAFETY` line below cites this contract.

use crate::address::NetworkAddress;
use crate::debug::{Bytes, debug};
use crate::network_config::{
    COMPAT_MTU, NETWORK_COORDINATOR_VERSION, NETWORK_DEFAULT_PORT, NETWORK_HOSTNAME_LENGTH,
    NETWORK_TURN_SERVER_PORT,
};
use crate::network_coordinator as coordinator;
use crate::network_frame::packet_recv_text;
use crate::network_tcp::{self as tcp, CloseConnection, NetworkTCPSocketHandler, OwnedHandler};
use crate::os_abstraction::Socket;
use crate::os_abstraction::system::AF_UNSPEC;
use crate::packet::{self, State};
use crate::raw_field::record_accessors;
use crate::session::{Frame, Services as Session};
use crate::tcp_connect::{self, Connecter, TCPConnecter};
use crate::tcp_turn::{self, PacketTurnType};
use std::rc::Rc;

/// `ClientNetworkTurnSocketHandler`: class for handling the client side of the TURN connection.
pub(crate) struct ClientNetworkTurnSocketHandler {
    /// Token of this connection.
    token: Vec<u8>,
    /// Tracking number of this connection.
    tracking_number: u8,
    /// The connection string of the TURN server we are connecting to.
    connection_string: Vec<u8>,
    /// Connecter instance.
    connecter: Option<Rc<Connecter>>,
    /// Whether we started the connection.
    connect_started: bool,
    /// The base `NetworkTCPSocketHandler`, which ends last.
    socket: NetworkTCPSocketHandler,
}

impl Drop for ClientNetworkTurnSocketHandler {
    fn drop(&mut self) {
        if let Some(connecter) = self.connecter.take() {
            connecter.kill();
        }
    }
}

record_accessors! {
    handler: ClientNetworkTurnSocketHandler => handler;
    @private get tracking_number: u8;
    @private both connect_started, set_connect_started: bool;
}

/// The base `NetworkTCPSocketHandler` of the handler.
#[expect(unsafe_code, reason = "the address of a field of the live handler")]
pub(crate) fn tcp(handler: *mut ClientNetworkTurnSocketHandler) -> *mut NetworkTCPSocketHandler {
    // SAFETY: The module's contract; no reference is formed.
    unsafe { &raw mut (*handler).socket }
}

/// Store the handler's `connecter`, and give the last one.
#[expect(unsafe_code, reason = "exchanges a field of the live handler")]
fn replace_connecter(
    handler: *mut ClientNetworkTurnSocketHandler,
    connecter: Option<Rc<Connecter>>,
) -> Option<Rc<Connecter>> {
    // SAFETY: The module's contract; the borrow ends with the exchange.
    unsafe { std::mem::replace(&mut (*handler).connecter, connecter) }
}

/// Whether the handler is not connecting nor connected, once it has started to connect.
#[expect(unsafe_code, reason = "reads a field of the live handler")]
pub(crate) fn has_ended(handler: *mut ClientNetworkTurnSocketHandler) -> bool {
    // SAFETY: The module's contract; the borrow ends with the comparison.
    let connecting = unsafe { (*handler).connecter.is_some() };
    connect_started(handler) && !connecting && !tcp::is_connected(tcp(handler))
}

/// The handler's `token`, which stays as `turn` stored it.
#[expect(unsafe_code, reason = "borrows a field of the live handler")]
pub(crate) fn token<'a>(handler: *mut ClientNetworkTurnSocketHandler) -> &'a [u8] {
    // SAFETY: The module's contract; nothing changes the token, and a call that closes the handler
    // does not free it.
    unsafe { &(*handler).token }
}

/// `NetworkTurnConnecter`: connect to the TURN server.
#[derive(Debug)]
struct NetworkTurnConnecter {
    handler: *mut ClientNetworkTurnSocketHandler,
}

impl TCPConnecter for NetworkTurnConnecter {
    fn on_failure(&self) {
        debug!(net, 9, "Turn::OnFailure()");

        drop(replace_connecter(self.handler, None));

        connect_failure(self.handler);
    }

    fn on_connect(&self, _: &Session, _: *mut Frame, s: Socket) -> Result<(), ()> {
        debug!(net, 9, "Turn::OnConnect()");

        drop(replace_connecter(self.handler, None));

        tcp::set_sock(tcp(self.handler), s);
        Ok(())
    }
}

/// `Receive_TURN_ERROR`: TURN server was unable to connect the client or server based on the
/// token. Most likely cause is an invalid token or the other side that hasn't connected in a
/// reasonable amount of time. The packet has no payload.
pub(crate) fn receive_turn_error(handler: *mut ClientNetworkTurnSocketHandler) -> bool {
    debug!(net, 9, "Receive_TURN_ERROR()");

    connect_failure(handler);

    false
}

/// `Receive_TURN_CONNECTED`: TURN server has connected client and server together and will now relay
/// all TCP packets to each other. No further TURN packets are send over this socket, and the socket
/// should be handed over to the game protocol.
///
/// - `string`: hostname of the peer. This is the host:ip of the remote client or server.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_turn_connected(
    handler: *mut ClientNetworkTurnSocketHandler,
    p: *mut State,
) -> bool {
    // SAFETY: This function's contract.
    let hostname = unsafe { packet_recv_text(p, NETWORK_HOSTNAME_LENGTH) };
    debug!(net, 9, "Turn::Receive_TURN_CONNECTED({})", Bytes(&hostname));

    /* Act like we no longer have a socket, as we are handing it over to the
     * game handler. */
    let game_sock = tcp::sock(tcp(handler));
    tcp::set_sock(tcp(handler), Socket::INVALID_SOCKET);

    let mut address = NetworkAddress::new(&hostname, NETWORK_DEFAULT_PORT, AF_UNSPEC);
    coordinator::connect_success(token(handler), game_sock, &mut address);

    false
}

/// `Connect`: connect to the TURN server.
#[expect(unsafe_code, reason = "reads a field of the live handler")]
pub(crate) fn connect(handler: *mut ClientNetworkTurnSocketHandler) {
    debug!(net, 9, "Turn::Connect()");

    set_connect_started(handler, true);
    // SAFETY: The module's contract; the borrow ends with the copy.
    let connection_string = unsafe { (*handler).connection_string.clone() };
    let connecter = tcp_connect::create_bound(
        &connection_string,
        NETWORK_TURN_SERVER_PORT,
        NetworkAddress::default(),
        AF_UNSPEC,
        NetworkTurnConnecter { handler },
    );
    drop(replace_connecter(handler, Some(connecter)));
}

/// `Turn`: prepare a TURN connection. Not until you run [`connect`] on the resulting instance will
/// it start setting up the TURN connection. Returns the handler for this TURN connection.
/// - `token`: the token as received from the Game Coordinator.
/// - `tracking_number`: the tracking number as received from the Game Coordinator.
/// - `ticket`: the ticket as received from the Game Coordinator.
/// - `connection_string`: connection string of the TURN server.
#[expect(unsafe_code, reason = "makes a packet of the live handler")]
pub(crate) fn turn(
    token: &[u8],
    tracking_number: u8,
    ticket: &[u8],
    connection_string: &[u8],
) -> OwnedHandler<ClientNetworkTurnSocketHandler> {
    let turn_handler = OwnedHandler::new(ClientNetworkTurnSocketHandler {
        token: token.to_vec(),
        tracking_number,
        connection_string: connection_string.to_vec(),
        connecter: None,
        connect_started: false,
        socket: NetworkTCPSocketHandler::new(Socket::INVALID_SOCKET),
    });
    let handler = turn_handler.get();

    /*
     * PACKET_TURN_SERCLI_CONNECT: client or servers wants to connect to the TURN server (on
     * request by the Game Coordinator).
     *
     *  uint8_t   Game Coordinator protocol version.
     *  string  Token to track the current TURN request.
     */
    // SAFETY: The module's contract.
    let mut p = unsafe {
        packet::new_outgoing(
            tcp::handler(tcp(handler)),
            PacketTurnType::PACKET_TURN_SERCLI_CONNECT.to_underlying(),
            COMPAT_MTU,
        )
    };
    p.send_uint8(NETWORK_COORDINATOR_VERSION);
    p.send_string(ticket);

    debug!(net, 9, "Turn::SendTurn({})", Bytes(ticket));
    tcp::send_packet(tcp(handler), p);

    turn_handler
}

/// `ConnectFailure`.
fn connect_failure(handler: *mut ClientNetworkTurnSocketHandler) {
    coordinator::connect_failure(token(handler), tracking_number(handler));
}

/// `CloseConnection`.
pub(crate) fn close_connection(handler: *mut ClientNetworkTurnSocketHandler) {
    tcp::close_connection(tcp(handler));

    /* Also make sure any pending connecter is killed ASAP. */
    if let Some(connecter) = replace_connecter(handler, None) {
        connecter.kill();
    }
}

/// `ReceivePacket`, with this handler's virtual `CloseConnection`.
pub(crate) fn receive_packet(handler: *mut ClientNetworkTurnSocketHandler) -> Option<State> {
    tcp::receive_packet(tcp(handler)).unwrap_or_else(|CloseConnection| {
        close_connection(handler);
        None
    })
}

/// `SendReceive`: check whether we received/can send some data from/to the TURN server and when
/// that's the case handle it appropriately.
pub(crate) fn send_receive(handler: *mut ClientNetworkTurnSocketHandler) {
    if !tcp::is_connected(tcp(handler)) {
        return;
    }

    if tcp::can_send_receive(tcp(handler)) {
        tcp_turn::receive_packets(handler);
    }

    if let Err(CloseConnection) = tcp::send_packets(tcp(handler), false) {
        close_connection(handler);
    }
}
