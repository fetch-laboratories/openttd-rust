/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/tcp_coordinator.cpp` and `.h`: basic functions to receive TCP packets from the
//! Game Coordinator server.
//!
//! The original's `NetworkCoordinatorSocketHandler` has one derived class, and its virtual
//! `Receive_*` are that class's or refuse the packet. So [`handle_packet`] names the functions of
//! `network_coordinator.rs`, whose contract covers this module. The packets are described at the
//! functions that send or receive them.

use crate::debug::debug;
use crate::network_coordinator as client;
use crate::packet::{self, State};

/// Enum with all types of TCP Game Coordinator packets, retaining every underlying byte. The order
/// MUST not be changed.
///
/// - `GC`: packets from Game Coordinator to either Client or Server.
/// - `SERVER`: packets from Server to Game Coordinator.
/// - `CLIENT`: packets from Client to Game Coordinator.
/// - `SERCLI`: packets from either the Server or Client to Game Coordinator.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PacketCoordinatorType(u8);
crate::enum_type::impl_underlying!(PacketCoordinatorType, u8);

impl PacketCoordinatorType {
    /// Game Coordinator indicates there was an error.
    const PACKET_COORDINATOR_GC_ERROR: Self = Self(0);
    /// Server registration.
    pub(crate) const PACKET_COORDINATOR_SERVER_REGISTER: Self = Self(1);
    /// Game Coordinator accepts the registration.
    const PACKET_COORDINATOR_GC_REGISTER_ACK: Self = Self(2);
    /// Server sends an set intervals an update of the server.
    pub(crate) const PACKET_COORDINATOR_SERVER_UPDATE: Self = Self(3);
    /// Client is requesting a listing of all public servers.
    pub(crate) const PACKET_COORDINATOR_CLIENT_LISTING: Self = Self(4);
    /// Game Coordinator returns a listing of all public servers.
    const PACKET_COORDINATOR_GC_LISTING: Self = Self(5);
    /// Client wants to connect to a server based on an invite code.
    pub(crate) const PACKET_COORDINATOR_CLIENT_CONNECT: Self = Self(6);
    /// Game Coordinator informs the client of the token assigned to the connection attempt.
    const PACKET_COORDINATOR_GC_CONNECTING: Self = Self(7);
    /// Client/server tells the Game Coordinator the current connection attempt failed.
    pub(crate) const PACKET_COORDINATOR_SERCLI_CONNECT_FAILED: Self = Self(8);
    /// Game Coordinator informs client/server it has given up on the connection attempt.
    const PACKET_COORDINATOR_GC_CONNECT_FAILED: Self = Self(9);
    /// Client informs the Game Coordinator the connection with the server is established.
    pub(crate) const PACKET_COORDINATOR_CLIENT_CONNECTED: Self = Self(10);
    /// Game Coordinator tells client to directly connect to the hostname:port of the server.
    const PACKET_COORDINATOR_GC_DIRECT_CONNECT: Self = Self(11);
    /// Game Coordinator tells client/server to initiate a STUN request.
    const PACKET_COORDINATOR_GC_STUN_REQUEST: Self = Self(12);
    /// Client/server informs the Game Coordinator of the result of the STUN request.
    pub(crate) const PACKET_COORDINATOR_SERCLI_STUN_RESULT: Self = Self(13);
    /// Game Coordinator tells client/server to `connect()` reusing the STUN local address.
    const PACKET_COORDINATOR_GC_STUN_CONNECT: Self = Self(14);
    /// Game Coordinator informs client about `NewGRF` lookup table updates needed for
    /// `GC_LISTING`.
    const PACKET_COORDINATOR_GC_NEWGRF_LOOKUP: Self = Self(15);
    /// Game Coordinator tells client/server to connect to a specific TURN server.
    const PACKET_COORDINATOR_GC_TURN_CONNECT: Self = Self(16);
}

/// `ConnectionType`: the type of connection the Game Coordinator can detect we have.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ConnectionType(u8);
crate::enum_type::impl_underlying!(ConnectionType, u8);

impl ConnectionType {
    /// The Game Coordinator hasn't informed us yet what type of connection we have.
    pub(crate) const CONNECTION_TYPE_UNKNOWN: Self = Self(0);
    /// The Game Coordinator failed to find a way to connect to your server. Nobody will be able to
    /// join.
    pub(crate) const CONNECTION_TYPE_ISOLATED: Self = Self(1);
    /// The Game Coordinator can directly connect to your server.
    pub(crate) const CONNECTION_TYPE_DIRECT: Self = Self(2);
    /// The Game Coordinator can connect to your server via a STUN request.
    pub(crate) const CONNECTION_TYPE_STUN: Self = Self(3);
    /// The Game Coordinator needs you to connect to a relay.
    pub(crate) const CONNECTION_TYPE_TURN: Self = Self(4);
}

/// `NetworkCoordinatorErrorType`: the type of error from the Game Coordinator.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct NetworkCoordinatorErrorType(u8);
crate::enum_type::impl_underlying!(NetworkCoordinatorErrorType, u8);

impl NetworkCoordinatorErrorType {
    /// There was an unknown error.
    pub(crate) const NETWORK_COORDINATOR_ERROR_UNKNOWN: Self = Self(0);
    /// Your request for registration failed.
    pub(crate) const NETWORK_COORDINATOR_ERROR_REGISTRATION_FAILED: Self = Self(1);
    /// The invite code given is invalid.
    pub(crate) const NETWORK_COORDINATOR_ERROR_INVALID_INVITE_CODE: Self = Self(2);
    /// The invite code is used by another (newer) server.
    pub(crate) const NETWORK_COORDINATOR_ERROR_REUSE_OF_INVITE_CODE: Self = Self(3);
}

/// `HandlePacket`: handle the given packet, i.e. pass it to the right parser receive command.
/// Returns true iff we should immediately handle further packets.
///
/// # Safety
/// `p` is a live packet of the coordinator's socket that nothing borrows.
#[expect(unsafe_code, reason = "reads the caller's packet")]
unsafe fn handle_packet(p: *mut State) -> bool {
    use PacketCoordinatorType as Type;

    // SAFETY: This function's contract, for every call here.
    unsafe {
        let r#type = Type::from_underlying(packet::recv_uint8(p));

        match r#type {
            Type::PACKET_COORDINATOR_GC_ERROR => client::receive_gc_error(p),
            Type::PACKET_COORDINATOR_GC_REGISTER_ACK => client::receive_gc_register_ack(p),
            Type::PACKET_COORDINATOR_GC_LISTING => client::receive_gc_listing(p),
            Type::PACKET_COORDINATOR_GC_CONNECTING => client::receive_gc_connecting(p),
            Type::PACKET_COORDINATOR_GC_CONNECT_FAILED => client::receive_gc_connect_failed(p),
            Type::PACKET_COORDINATOR_GC_DIRECT_CONNECT => client::receive_gc_direct_connect(p),
            Type::PACKET_COORDINATOR_GC_STUN_REQUEST => client::receive_gc_stun_request(p),
            Type::PACKET_COORDINATOR_GC_STUN_CONNECT => client::receive_gc_stun_connect(p),
            Type::PACKET_COORDINATOR_GC_NEWGRF_LOOKUP => client::receive_gc_newgrf_lookup(p),
            Type::PACKET_COORDINATOR_GC_TURN_CONNECT => client::receive_gc_turn_connect(p),

            Type::PACKET_COORDINATOR_SERVER_REGISTER
            | Type::PACKET_COORDINATOR_SERVER_UPDATE
            | Type::PACKET_COORDINATOR_CLIENT_LISTING
            | Type::PACKET_COORDINATOR_CLIENT_CONNECT
            | Type::PACKET_COORDINATOR_SERCLI_CONNECT_FAILED
            | Type::PACKET_COORDINATOR_CLIENT_CONNECTED
            | Type::PACKET_COORDINATOR_SERCLI_STUN_RESULT => receive_invalid_packet(r#type),

            _ => {
                debug!(
                    net,
                    0,
                    "[tcp/coordinator] Received invalid packet type {}",
                    r#type.to_underlying()
                );
                false
            }
        }
    }
}

/// `ReceivePackets`: receive a packet at TCP level. Returns whether at least one packet was
/// received.
#[expect(unsafe_code, reason = "hands a received packet on")]
pub(crate) fn receive_packets() -> bool {
    /*
     * We read only a few of the packets. This allows the GUI to update when
     * a large set of servers is being received. Otherwise the interface
     * "hangs" while the game is updating the server-list.
     *
     * What arbitrary number to choose is the ultimate question though.
     */
    const MAX_PACKETS_TO_RECEIVE: i32 = 42;
    let mut i = MAX_PACKETS_TO_RECEIVE;
    loop {
        i -= 1;
        if i == 0 {
            break;
        }
        let Some(mut p) = client::receive_packet() else {
            break;
        };
        // SAFETY: The packet is this function's own.
        let cont = unsafe { handle_packet(&raw mut p) };
        if !cont {
            return true;
        }
    }

    i != MAX_PACKETS_TO_RECEIVE - 1
}

/// `ReceiveInvalidPacket`: helper for logging receiving invalid packets. Always false, as it's an
/// error.
fn receive_invalid_packet(r#type: PacketCoordinatorType) -> bool {
    debug!(
        net,
        0,
        "[tcp/coordinator] Received illegal packet type {}",
        r#type.to_underlying()
    );
    false
}
