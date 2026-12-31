/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/tcp_turn.cpp` and `.h`: basic functions to receive packets from the TURN server.
//!
//! As in `tcp_coordinator.rs`, [`handle_packet`] names the functions of the one derived class, in
//! `network_turn.rs`, whose contract covers this module.

use crate::debug::debug;
use crate::network_turn::{self as client, ClientNetworkTurnSocketHandler};
use crate::packet::{self, State};

/// Enum with all types of TCP TURN packets, retaining every underlying byte. The order MUST not be
/// changed.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PacketTurnType(u8);
crate::enum_type::impl_underlying!(PacketTurnType, u8);

impl PacketTurnType {
    /// TURN server is unable to relay.
    const PACKET_TURN_TURN_ERROR: Self = Self(0);
    /// Client or server is connecting to the TURN server.
    pub(crate) const PACKET_TURN_SERCLI_CONNECT: Self = Self(1);
    /// TURN server indicates the socket is now being relayed.
    const PACKET_TURN_TURN_CONNECTED: Self = Self(2);
}

/// `HandlePacket`: handle the given packet, i.e. pass it to the right parser receive command.
/// Returns true if we should immediately handle further packets, false otherwise.
///
/// # Safety
/// `p` is a live packet of the handler's socket that nothing borrows.
#[expect(unsafe_code, reason = "reads the caller's packet")]
unsafe fn handle_packet(handler: *mut ClientNetworkTurnSocketHandler, p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let r#type = PacketTurnType::from_underlying(unsafe { packet::recv_uint8(p) });

    match r#type {
        PacketTurnType::PACKET_TURN_TURN_ERROR => client::receive_turn_error(handler),
        PacketTurnType::PACKET_TURN_SERCLI_CONNECT => receive_invalid_packet(r#type),
        // SAFETY: This function's contract.
        PacketTurnType::PACKET_TURN_TURN_CONNECTED => unsafe {
            client::receive_turn_connected(handler, p)
        },

        _ => {
            debug!(
                net,
                0,
                "[tcp/turn] Received invalid packet type {}",
                r#type.to_underlying()
            );
            false
        }
    }
}

/// `ReceivePackets`: receive a packet at TCP level. Returns whether at least one packet was
/// received.
#[expect(unsafe_code, reason = "hands a received packet on")]
pub(crate) fn receive_packets(handler: *mut ClientNetworkTurnSocketHandler) -> bool {
    const MAX_PACKETS_TO_RECEIVE: i32 = 4;
    let mut i = MAX_PACKETS_TO_RECEIVE;
    loop {
        i -= 1;
        if i == 0 {
            break;
        }
        let Some(mut p) = client::receive_packet(handler) else {
            break;
        };
        // SAFETY: The packet is this function's own.
        let cont = unsafe { handle_packet(handler, &raw mut p) };
        if !cont {
            return true;
        }
    }

    i != MAX_PACKETS_TO_RECEIVE - 1
}

/// `ReceiveInvalidPacket`: helper for logging receiving invalid packets. Always false, as it's an
/// error.
fn receive_invalid_packet(r#type: PacketTurnType) -> bool {
    debug!(
        net,
        0,
        "[tcp/turn] Received illegal packet type {}",
        r#type.to_underlying()
    );
    false
}
