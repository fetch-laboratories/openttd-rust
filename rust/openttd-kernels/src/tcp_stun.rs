/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/tcp_stun.h`: the packets to the STUN server, which never sends one back.

/// Enum with all types of TCP STUN packets. The order MUST not be changed.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PacketStunType(u8);
crate::enum_type::impl_underlying!(PacketStunType, u8; to_underlying);

impl PacketStunType {
    /// Send a STUN request to the STUN server.
    pub(crate) const PACKET_STUN_SERCLI_STUN: Self = Self(0);
}
