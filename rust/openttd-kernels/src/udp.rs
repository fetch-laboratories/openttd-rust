/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/udp.h` and `.cpp`: basic functions to receive and send UDP packets.
//!
//! Safety contract: a pointer to a [`NetworkUDPSocketHandler`] names a live handler, which the
//! game-state mutex serializes and nothing frees during a call. A packet points at the handler's
//! base, so no reference to a whole handler exists while there is one, and no borrow of a handler
//! spans the handling of a packet, which can reach a window. Each `SAFETY` line below cites this
//! contract.

use crate::address::{NetworkAddress, SocketList};
use crate::debug::{Bytes, debug};
use crate::industrytype::NativeVec;
use crate::network_config::{COMPAT_MTU, UDP_MTU};
use crate::network_core::{self, NetworkSocketHandler};
use crate::os_abstraction::system::{AF_INET, AF_INET6, SOCK_DGRAM};
use crate::os_abstraction::{NetworkError, Socket, set_broadcast, set_non_blocking};
use crate::packet::{self, State as Packet};
use std::convert::Infallible;
use std::ops::ControlFlow;

/// `PacketUDPType`: enum with all types of UDP packets. The order MUST not be changed.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PacketUDPType(u8);

impl PacketUDPType {
    /// Queries a game server for game information
    pub(crate) const PACKET_UDP_CLIENT_FIND_SERVER: Self = Self(0);
    /// Reply of the game server with game information
    pub(crate) const PACKET_UDP_SERVER_RESPONSE: Self = Self(1);
    /// Must ALWAYS be on the end of this list!! (period)
    const PACKET_UDP_END: Self = Self(2);
}

/// Which subclass of `NetworkUDPSocketHandler` a handler is: which packets it handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Side {
    /// `ClientNetworkUDPSocketHandler`: all client side communication.
    Client,
    /// `ServerNetworkUDPSocketHandler`: all server side communication.
    Server,
}

/// `NetworkUDPSocketHandler`: base socket handler for all UDP sockets.
pub(crate) struct NetworkUDPSocketHandler {
    base: NetworkSocketHandler,
    side: Side,
    /// The address to bind to.
    bind: Vec<NetworkAddress>,
    /// The opened sockets.
    sockets: SocketList,
}

impl NetworkUDPSocketHandler {
    /// Create an UDP socket but don't listen yet. `bind` is the addresses to bind to.
    pub(crate) fn new(side: Side, bind: Option<Vec<NetworkAddress>>) -> Self {
        Self {
            base: NetworkSocketHandler::new(),
            side,
            /* As an empty hostname and port 0 don't go well when
             * resolving it we need to add an address for each of
             * the address families we support. */
            bind: bind.unwrap_or_else(|| {
                [AF_INET, AF_INET6]
                    .map(|family| NetworkAddress::new(b"", 0, family))
                    .into()
            }),
            sockets: NativeVec::new(),
        }
    }

    /// `CloseSocket`: close the actual UDP socket.
    fn close_socket(&mut self) {
        for s in &self.sockets {
            s.first.close();
        }
        self.sockets.clear();
    }

    /// `Listen`: start listening on the given host and port; whether at least one port is
    /// listening.
    pub(crate) fn listen(&mut self) -> bool {
        /* Make sure socket is closed */
        self.close_socket();

        for addr in &mut self.bind {
            addr.listen(SOCK_DGRAM, &mut self.sockets);
        }

        !self.sockets.is_empty()
    }
}

impl Drop for NetworkUDPSocketHandler {
    /// On destructing of this class, the socket needs to be closed.
    fn drop(&mut self) {
        self.close_socket();
    }
}

/// `Packet(handler, type)`: a packet to send from the handler.
///
/// # Safety
/// The module's contract, and the handler outlives the packet.
#[expect(unsafe_code, reason = "names the base of a live handler")]
pub(crate) unsafe fn new_packet(
    handler: *mut NetworkUDPSocketHandler,
    packet_type: PacketUDPType,
) -> Packet {
    // SAFETY: The caller's contract.
    unsafe { packet::new_outgoing(&raw mut (*handler).base, packet_type.0, COMPAT_MTU) }
}

/// `SendPacket`: send a packet over UDP.
/// - `p`: the packet to send
/// - `recv`: the receiver (target) of the packet
/// - `all`: send the packet using all sockets that can send it
/// - `broadcast`: whether to send a broadcast message
///
/// # Safety
/// The module's contract.
#[expect(unsafe_code, reason = "a live handler and a packet of it")]
pub(crate) unsafe fn send_packet(
    handler: *mut NetworkUDPSocketHandler,
    p: &mut Packet,
    recv: &NetworkAddress,
    all: bool,
    broadcast: bool,
) {
    // SAFETY: The caller's contract: nothing below but these borrows reaches the addresses and
    // the sockets, and the packet's operations reach the base alone.
    let sockets = unsafe { &(*handler).sockets };
    if sockets.is_empty() {
        // SAFETY: As above; the borrow ends with the statement.
        unsafe { (*handler).listen() };
    }

    // SAFETY: As above.
    for s in unsafe { &mut (*handler).sockets } {
        /* Make a local copy because if we resolve it we cannot
         * easily unresolve it so we can resolve it later again. */
        let mut send = recv.clone();

        /* Not the same type */
        s.second.get_address();
        if !send.is_family(s.second.ss_family()) {
            continue;
        }

        // SAFETY: The packet's socket is null or the live base of a handler.
        unsafe { packet::prepare_to_send(p) };

        if broadcast {
            /* Enable broadcast */
            if !set_broadcast(s.first) {
                debug!(
                    net,
                    1,
                    "Setting broadcast mode failed: {}",
                    Bytes(NetworkError::get_last().as_string())
                );
            }
        }

        /* Send the buffer */
        // SAFETY: As above: the span is the packet's own, and the call does not reach it.
        let Ok(res) = unsafe {
            packet::transfer_out_with_limit(
                p,
                |buffer, size| {
                    let buffer = std::slice::from_raw_parts(buffer, size);
                    Ok::<_, Infallible>(s.first.send_to(buffer, send.get_address_bytes()))
                },
                usize::MAX,
            )
        };
        debug!(
            net,
            7,
            "sendto({})",
            Bytes(&send.get_address_as_string(true))
        );

        /* Check for any errors, but ignore it otherwise */
        if res == -1 {
            debug!(
                net,
                1,
                "sendto({}) failed: {}",
                Bytes(&send.get_address_as_string(true)),
                Bytes(NetworkError::get_last().as_string())
            );
        }

        if !all {
            break;
        }
    }
}

/// Read one datagram of the handler's socket `s`: a packet, ready to read, and its sender. A
/// break ends the socket's turn.
///
/// # Safety
/// The module's contract, and the handler outlives the packet.
#[expect(unsafe_code, reason = "fills a packet of a live handler")]
unsafe fn receive_packet(
    handler: *mut NetworkUDPSocketHandler,
    s: Socket,
) -> ControlFlow<(), Option<(Packet, NetworkAddress)>> {
    /* The limit is UDP_MTU, but also allocate that much as we need to read the whole packet in one go. */
    // SAFETY: The caller's contract; only the address of the base is taken.
    let mut p = Packet::new_receive(UDP_MTU, UDP_MTU, unsafe { &raw mut (*handler).base });
    let mut address = NetworkAddress::default();

    /* Try to receive anything */
    set_non_blocking(s); // Some OSes seem to lose the non-blocking status of the socket
    // SAFETY: The span is the packet's own initialized bytes, and the call does not reach the
    // packet otherwise.
    let Ok(nbytes) = unsafe {
        packet::transfer_in(&raw mut p, |buffer, size| {
            let buffer = std::slice::from_raw_parts_mut(buffer, size);
            let (nbytes, sender) = crate::address::receive_from(s, buffer);
            address = sender;
            Ok::<_, Infallible>(nbytes)
        })
    };

    /* Did we get the bytes for the base header of the packet? */
    if nbytes <= 0 {
        return ControlFlow::Break(()); // No data, i.e. no packet
    }
    if nbytes <= 2 {
        return ControlFlow::Continue(None); // Invalid data; try next packet
    }

    /* If the size does not match the packet must be corrupted.
     * Otherwise it will be marked as corrupted later on. */
    if !p.parse_size() || nbytes.cast_unsigned() != p.size {
        debug!(
            net,
            1,
            "Received a packet with mismatching size from {}",
            Bytes(&address.get_address_as_string(true))
        );
        return ControlFlow::Continue(None);
    }
    // SAFETY: The packet's socket is the live base of the handler.
    if !unsafe { packet::prepare_to_read(&raw mut p) } {
        debug!(
            net,
            1, "Invalid packet received (too small / decryption error)"
        );
        return ControlFlow::Continue(None);
    }
    ControlFlow::Continue(Some((p, address)))
}

/// `ReceivePackets`: receive a packet at UDP level.
///
/// # Safety
/// The module's contract.
#[expect(unsafe_code, reason = "walks the sockets of a live handler")]
pub(crate) unsafe fn receive_packets(handler: *mut NetworkUDPSocketHandler) {
    let mut index = 0;
    // SAFETY: The caller's contract; the borrow ends with the copy of the socket.
    while let Some(s) = unsafe { &(*handler).sockets }.get(index).map(|s| s.first) {
        // Do not infinitely loop when DoSing with UDP
        for _ in 0..1000 {
            // SAFETY: The caller's contract; the packet does not leave the loop.
            match unsafe { receive_packet(handler, s) } {
                ControlFlow::Break(()) => break,
                ControlFlow::Continue(None) => (),
                ControlFlow::Continue(Some((mut p, mut client_addr))) => {
                    /* Handle the packet */
                    // SAFETY: The caller's contract.
                    unsafe { handle_udp_packet(handler, &raw mut p, &mut client_addr) };
                }
            }
        }
        index += 1;
    }
}

/// `HandleUDPPacket`: handle an incoming packets by sending it to the correct function. `p` is the
/// received packet, and `client_addr` its sender.
///
/// # Safety
/// The module's contract, and `p` is a live packet of the handler.
#[expect(unsafe_code, reason = "reads a packet of a live handler")]
unsafe fn handle_udp_packet(
    handler: *mut NetworkUDPSocketHandler,
    p: *mut Packet,
    client_addr: &mut NetworkAddress,
) {
    // SAFETY: The caller's contract; only the address of the base is taken.
    let base = unsafe { &raw mut (*handler).base };

    /* New packet == new client, which has not quit yet */
    network_core::reopen(base);

    // SAFETY: The caller's contract.
    let packet_type = PacketUDPType(unsafe { packet::recv_uint8(p) });

    match if network_core::has_client_quit(base) {
        PacketUDPType::PACKET_UDP_END
    } else {
        packet_type
    } {
        PacketUDPType::PACKET_UDP_CLIENT_FIND_SERVER => {
            // SAFETY: The caller's contract.
            unsafe { receive_client_find_server(handler, client_addr) };
        }
        PacketUDPType::PACKET_UDP_SERVER_RESPONSE => {
            // SAFETY: As above.
            unsafe { receive_server_response(handler, client_addr) };
        }

        _ => {
            if network_core::has_client_quit(base) {
                debug!(
                    net,
                    0,
                    "[udp] Received invalid packet type {} from {}",
                    packet_type.0,
                    Bytes(&client_addr.get_address_as_string(true))
                );
            } else {
                debug!(
                    net,
                    0,
                    "[udp] Received illegal packet from {}",
                    Bytes(&client_addr.get_address_as_string(true))
                );
            }
        }
    }
}

/// `ReceiveInvalidPacket`: helper for logging receiving invalid packets. `packet_type` is the
/// received packet type, and `client_addr` the address we received the packet from.
fn receive_invalid_packet(packet_type: PacketUDPType, client_addr: &mut NetworkAddress) {
    debug!(
        net,
        0,
        "[udp] Received packet type {} on wrong port from {}",
        packet_type.0,
        Bytes(&client_addr.get_address_as_string(true))
    );
}

/// `Receive_CLIENT_FIND_SERVER`: queries to the server for information about the game.
/// `client_addr` is the origin of the packet.
///
/// # Safety
/// The module's contract.
#[expect(unsafe_code, reason = "answers from a live handler")]
unsafe fn receive_client_find_server(
    handler: *mut NetworkUDPSocketHandler,
    client_addr: &mut NetworkAddress,
) {
    // SAFETY: The caller's contract; one load.
    if unsafe { (*handler).side } != Side::Server {
        receive_invalid_packet(PacketUDPType::PACKET_UDP_CLIENT_FIND_SERVER, client_addr);
        return;
    }

    // SAFETY: As above; the packet ends with this call.
    unsafe {
        let mut packet = new_packet(handler, PacketUDPType::PACKET_UDP_SERVER_RESPONSE);
        send_packet(handler, &mut packet, client_addr, false, false);
    }

    debug!(net, 7, "Queried from {}", Bytes(client_addr.get_hostname()));
}

/// `Receive_SERVER_RESPONSE`: response to a query letting the client know we are here.
/// `client_addr` is the origin of the packet.
///
/// # Safety
/// The module's contract.
#[expect(unsafe_code, reason = "reads the side of a live handler")]
unsafe fn receive_server_response(
    handler: *mut NetworkUDPSocketHandler,
    client_addr: &mut NetworkAddress,
) {
    // SAFETY: The caller's contract; one load.
    if unsafe { (*handler).side } != Side::Client {
        receive_invalid_packet(PacketUDPType::PACKET_UDP_SERVER_RESPONSE, client_addr);
        return;
    }

    debug!(
        net,
        3,
        "Server response from {}",
        Bytes(&client_addr.get_address_as_string(true))
    );

    // The original ignores the item too.
    let _ = crate::network_internal::network_add_server(
        &client_addr.get_address_as_string(false),
        false,
        true,
    );
}
