/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/tcp_admin.cpp` and `network/core/tcp_admin.h`: basic functions to receive and send
//! TCP packets to and from the admin network.
//!
//! The original's `NetworkAdminSocketHandler` has one derived class, and its virtual `Receive_*`
//! are that class's or refuse the packet. So the two are one record here,
//! [`ServerNetworkAdminSocketHandler`], and [`handle_packet`] names the functions of
//! `network_admin.rs`, whose contract covers this module.

use crate::company_type::CompanyRemoveReason;
use crate::console::Threw;
use crate::debug::{Bytes, debug};
use crate::network_admin::{self as server, NameAndVersion, ServerNetworkAdminSocketHandler};
use crate::network_core;
use crate::network_tcp::{self, CloseConnection};
use crate::network_type::NetworkRecvStatus;
use crate::packet::{self, State};
use crate::session::{Frame, Services as Session};

/// Enum with types of TCP packets specific to the admin network, retaining every underlying byte.
/// This protocol may only be extended to ensure stability.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PacketAdminType(u8);
crate::enum_type::impl_underlying!(PacketAdminType, u8);

impl PacketAdminType {
    /// The admin announces and authenticates itself to the server using an unsecured passwords.
    pub const ADMIN_PACKET_ADMIN_JOIN: Self = Self(0);
    /// The admin tells the server that it is quitting.
    pub const ADMIN_PACKET_ADMIN_QUIT: Self = Self(1);
    /// The admin tells the server the update frequency of a particular piece of information.
    pub const ADMIN_PACKET_ADMIN_UPDATE_FREQUENCY: Self = Self(2);
    /// The admin explicitly polls for a piece of information.
    pub const ADMIN_PACKET_ADMIN_POLL: Self = Self(3);
    /// The admin sends a chat message to be distributed.
    pub const ADMIN_PACKET_ADMIN_CHAT: Self = Self(4);
    /// The admin sends a remote console command.
    pub const ADMIN_PACKET_ADMIN_RCON: Self = Self(5);
    /// The admin sends a JSON string for the `GameScript`.
    pub const ADMIN_PACKET_ADMIN_GAMESCRIPT: Self = Self(6);
    /// The admin sends a ping to the server, expecting a ping-reply (PONG) packet.
    pub const ADMIN_PACKET_ADMIN_PING: Self = Self(7);
    /// The admin sends a chat message from external source.
    pub const ADMIN_PACKET_ADMIN_EXTERNAL_CHAT: Self = Self(8);
    /// The admin announces and starts a secure authentication handshake.
    pub const ADMIN_PACKET_ADMIN_JOIN_SECURE: Self = Self(9);
    /// The admin responds to the authentication request.
    pub const ADMIN_PACKET_ADMIN_AUTH_RESPONSE: Self = Self(10);

    /// The server tells the admin it cannot accept the admin.
    pub const ADMIN_PACKET_SERVER_FULL: Self = Self(100);
    /// The server tells the admin it is banned.
    pub const ADMIN_PACKET_SERVER_BANNED: Self = Self(101);
    /// The server tells the admin an error has occurred.
    pub const ADMIN_PACKET_SERVER_ERROR: Self = Self(102);
    /// The server tells the admin its protocol version.
    pub const ADMIN_PACKET_SERVER_PROTOCOL: Self = Self(103);
    /// The server welcomes the admin to a game.
    pub const ADMIN_PACKET_SERVER_WELCOME: Self = Self(104);
    /// The server tells the admin its going to start a new game.
    pub const ADMIN_PACKET_SERVER_NEWGAME: Self = Self(105);
    /// The server tells the admin its shutting down.
    pub const ADMIN_PACKET_SERVER_SHUTDOWN: Self = Self(106);

    /// The server tells the admin what the current game date is.
    pub const ADMIN_PACKET_SERVER_DATE: Self = Self(107);
    /// The server tells the admin that a client has joined.
    pub const ADMIN_PACKET_SERVER_CLIENT_JOIN: Self = Self(108);
    /// The server gives the admin information about a client.
    pub const ADMIN_PACKET_SERVER_CLIENT_INFO: Self = Self(109);
    /// The server gives the admin an information update on a client.
    pub const ADMIN_PACKET_SERVER_CLIENT_UPDATE: Self = Self(110);
    /// The server tells the admin that a client quit.
    pub const ADMIN_PACKET_SERVER_CLIENT_QUIT: Self = Self(111);
    /// The server tells the admin that a client caused an error.
    pub const ADMIN_PACKET_SERVER_CLIENT_ERROR: Self = Self(112);
    /// The server tells the admin that a new company has started.
    pub const ADMIN_PACKET_SERVER_COMPANY_NEW: Self = Self(113);
    /// The server gives the admin information about a company.
    pub const ADMIN_PACKET_SERVER_COMPANY_INFO: Self = Self(114);
    /// The server gives the admin an information update on a company.
    pub const ADMIN_PACKET_SERVER_COMPANY_UPDATE: Self = Self(115);
    /// The server tells the admin that a company was removed.
    pub const ADMIN_PACKET_SERVER_COMPANY_REMOVE: Self = Self(116);
    /// The server gives the admin some economy related company information.
    pub const ADMIN_PACKET_SERVER_COMPANY_ECONOMY: Self = Self(117);
    /// The server gives the admin some statistics about a company.
    pub const ADMIN_PACKET_SERVER_COMPANY_STATS: Self = Self(118);
    /// The server received a chat message and relays it.
    pub const ADMIN_PACKET_SERVER_CHAT: Self = Self(119);
    /// The server's reply to a remove console command.
    pub const ADMIN_PACKET_SERVER_RCON: Self = Self(120);
    /// The server gives the admin the data that got printed to its console.
    pub const ADMIN_PACKET_SERVER_CONSOLE: Self = Self(121);
    /// The server sends out the names of the `DoCommand`s to the admins.
    pub const ADMIN_PACKET_SERVER_CMD_NAMES: Self = Self(122);
    /// Used to be the type ID of `ADMIN_PACKET_SERVER_CMD_LOGGING` in `NETWORK_GAME_ADMIN_VERSION`
    /// 1.
    pub const ADMIN_PACKET_SERVER_CMD_LOGGING_OLD: Self = Self(123);
    /// The server gives the admin information from the `GameScript` in JSON.
    pub const ADMIN_PACKET_SERVER_GAMESCRIPT: Self = Self(124);
    /// The server indicates that the remote console command has completed.
    pub const ADMIN_PACKET_SERVER_RCON_END: Self = Self(125);
    /// The server replies to a ping request from the admin.
    pub const ADMIN_PACKET_SERVER_PONG: Self = Self(126);
    /// The server gives the admin copies of incoming command packets.
    pub const ADMIN_PACKET_SERVER_CMD_LOGGING: Self = Self(127);
    /// The server gives the admin the used authentication method and required parameters.
    pub const ADMIN_PACKET_SERVER_AUTH_REQUEST: Self = Self(128);
    /// The server tells that authentication has completed and requests to enable encryption with
    /// the keys of the last `ADMIN_PACKET_ADMIN_AUTH_RESPONSE`.
    pub const ADMIN_PACKET_SERVER_ENABLE_ENCRYPTION: Self = Self(129);

    /// An invalid marker for admin packets.
    pub const INVALID_ADMIN_PACKET: Self = Self(0xFF);
}

/// Status of an admin, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdminStatus(u8);
crate::enum_type::impl_underlying!(AdminStatus, u8);

impl AdminStatus {
    /// The admin is not connected nor active.
    pub const ADMIN_STATUS_INACTIVE: Self = Self(0);
    /// The admin is connected and working on authentication.
    pub const ADMIN_STATUS_AUTHENTICATE: Self = Self(1);
    /// The admin is active.
    pub const ADMIN_STATUS_ACTIVE: Self = Self(2);
    /// Must ALWAYS be on the end of this list!! (period)
    pub const ADMIN_STATUS_END: Self = Self(3);
}

/// Update types an admin can register a frequency for, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdminUpdateType(u8);
crate::enum_type::impl_underlying!(AdminUpdateType, u8);

impl AdminUpdateType {
    /// Updates about the date of the game.
    pub const ADMIN_UPDATE_DATE: Self = Self(0);
    /// Updates about the information of clients.
    pub const ADMIN_UPDATE_CLIENT_INFO: Self = Self(1);
    /// Updates about the generic information of companies.
    pub const ADMIN_UPDATE_COMPANY_INFO: Self = Self(2);
    /// Updates about the economy of companies.
    pub const ADMIN_UPDATE_COMPANY_ECONOMY: Self = Self(3);
    /// Updates about the statistics of companies.
    pub const ADMIN_UPDATE_COMPANY_STATS: Self = Self(4);
    /// The admin would like to have chat messages.
    pub const ADMIN_UPDATE_CHAT: Self = Self(5);
    /// The admin would like to have console messages.
    pub const ADMIN_UPDATE_CONSOLE: Self = Self(6);
    /// The admin would like a list of all `DoCommand` names.
    pub const ADMIN_UPDATE_CMD_NAMES: Self = Self(7);
    /// The admin would like to have `DoCommand` information.
    pub const ADMIN_UPDATE_CMD_LOGGING: Self = Self(8);
    /// The admin would like to have gamescript messages.
    pub const ADMIN_UPDATE_GAMESCRIPT: Self = Self(9);
    /// Must ALWAYS be on the end of this list!! (period)
    pub const ADMIN_UPDATE_END: Self = Self(10);
}

/// Update frequencies an admin can register, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdminUpdateFrequency(u8);
crate::enum_type::impl_underlying!(AdminUpdateFrequency, u8);

impl AdminUpdateFrequency {
    /// The admin can poll this.
    pub const Poll: Self = Self(0);
    /// The admin gets information about this on a daily basis.
    pub const Daily: Self = Self(1);
    /// The admin gets information about this on a weekly basis.
    pub const Weekly: Self = Self(2);
    /// The admin gets information about this on a monthly basis.
    pub const Monthly: Self = Self(3);
    /// The admin gets information about this on a quarterly basis.
    pub const Quarterly: Self = Self(4);
    /// The admin gets information about this on a yearly basis.
    pub const Annually: Self = Self(5);
    /// The admin gets information about this when it changes.
    pub const Automatic: Self = Self(6);
}

/// `AdminUpdateFrequencies`: `EnumBitSet<AdminUpdateFrequency, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AdminUpdateFrequencies(u8);
crate::strong_typedef_type::impl_base!(AdminUpdateFrequencies, u8);
openttd_core::impl_enum_bitset!(
    AdminUpdateFrequencies, AdminUpdateFrequency, u8; EMPTY, from_element, test, set, all
);

/// Reasons for removing a company - communicated to admins, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdminCompanyRemoveReason(u8);
crate::enum_type::impl_underlying!(AdminCompanyRemoveReason, u8);

impl AdminCompanyRemoveReason {
    /// The company is manually removed.
    pub const ADMIN_CRR_MANUAL: Self = Self(0);
    /// The company is removed due to autoclean.
    pub const ADMIN_CRR_AUTOCLEAN: Self = Self(1);
    /// The company went belly-up.
    pub const ADMIN_CRR_BANKRUPT: Self = Self(2);

    /// Sentinel for end.
    pub const ADMIN_CRR_END: Self = Self(3);
}

/* Make sure that these enums match. */
const _: () = {
    assert!(
        CompanyRemoveReason::CRR_MANUAL.to_underlying()
            == AdminCompanyRemoveReason::ADMIN_CRR_MANUAL.0
    );
    assert!(
        CompanyRemoveReason::CRR_AUTOCLEAN.to_underlying()
            == AdminCompanyRemoveReason::ADMIN_CRR_AUTOCLEAN.0
    );
    assert!(
        CompanyRemoveReason::CRR_BANKRUPT.to_underlying()
            == AdminCompanyRemoveReason::ADMIN_CRR_BANKRUPT.0
    );
    assert!(
        CompanyRemoveReason::CRR_END.to_underlying() == AdminCompanyRemoveReason::ADMIN_CRR_END.0
    );
};

/// `NetworkAdminSocketHandler::CloseConnection`, which deletes the admin at once: `this` is freed
/// memory afterwards, and the answer tells the callers so.
pub(crate) fn close_connection(this: *mut ServerNetworkAdminSocketHandler) -> NetworkRecvStatus {
    server::delete(this);
    NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT
}

/// `HandlePacket`: handle the given packet, i.e. pass it to the right parser receive command.
/// `Err` is an exception of a console command, which the frame holds.
#[expect(unsafe_code, reason = "reads the packet being handled")]
fn handle_packet(
    session: &Session,
    frame: *mut Frame,
    this: *mut ServerNetworkAdminSocketHandler,
    p: *mut State,
) -> Result<NetworkRecvStatus, Threw> {
    // SAFETY: The packet that `receive_packets` holds, which nothing borrows.
    let r#type = PacketAdminType::from_underlying(unsafe { packet::recv_uint8(p) });

    if network_core::has_client_quit(network_tcp::handler(server::tcp(this))) {
        debug!(
            net,
            0,
            "[tcp/admin] Received invalid packet from {}",
            NameAndVersion(this)
        );
        close_connection(this);
        return Ok(NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET);
    }

    // SAFETY: The live admin and the packet being handled, for each arm that takes both.
    Ok(unsafe {
        match r#type {
            PacketAdminType::ADMIN_PACKET_ADMIN_JOIN => server::receive_admin_join(this, p),
            PacketAdminType::ADMIN_PACKET_ADMIN_QUIT => server::receive_admin_quit(this),
            PacketAdminType::ADMIN_PACKET_ADMIN_UPDATE_FREQUENCY => {
                server::receive_admin_update_frequency(this, p)
            }
            PacketAdminType::ADMIN_PACKET_ADMIN_POLL => server::receive_admin_poll(this, p),
            PacketAdminType::ADMIN_PACKET_ADMIN_CHAT => server::receive_admin_chat(this, p),
            PacketAdminType::ADMIN_PACKET_ADMIN_EXTERNAL_CHAT => {
                server::receive_admin_external_chat(this, p)
            }
            PacketAdminType::ADMIN_PACKET_ADMIN_RCON => {
                return server::receive_admin_rcon(session, frame, this, p);
            }
            PacketAdminType::ADMIN_PACKET_ADMIN_GAMESCRIPT => {
                server::receive_admin_gamescript(this, p)
            }
            PacketAdminType::ADMIN_PACKET_ADMIN_PING => server::receive_admin_ping(this, p),
            PacketAdminType::ADMIN_PACKET_ADMIN_JOIN_SECURE => {
                server::receive_admin_join_secure(this, p)
            }
            PacketAdminType::ADMIN_PACKET_ADMIN_AUTH_RESPONSE => {
                server::receive_admin_auth_response(this, p)
            }

            PacketAdminType::ADMIN_PACKET_SERVER_FULL
            | PacketAdminType::ADMIN_PACKET_SERVER_BANNED
            | PacketAdminType::ADMIN_PACKET_SERVER_ERROR
            | PacketAdminType::ADMIN_PACKET_SERVER_PROTOCOL
            | PacketAdminType::ADMIN_PACKET_SERVER_WELCOME
            | PacketAdminType::ADMIN_PACKET_SERVER_NEWGAME
            | PacketAdminType::ADMIN_PACKET_SERVER_SHUTDOWN
            | PacketAdminType::ADMIN_PACKET_SERVER_DATE
            | PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_JOIN
            | PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_INFO
            | PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_UPDATE
            | PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_QUIT
            | PacketAdminType::ADMIN_PACKET_SERVER_CLIENT_ERROR
            | PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_NEW
            | PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_INFO
            | PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_UPDATE
            | PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_REMOVE
            | PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_ECONOMY
            | PacketAdminType::ADMIN_PACKET_SERVER_COMPANY_STATS
            | PacketAdminType::ADMIN_PACKET_SERVER_CHAT
            | PacketAdminType::ADMIN_PACKET_SERVER_RCON
            | PacketAdminType::ADMIN_PACKET_SERVER_CONSOLE
            | PacketAdminType::ADMIN_PACKET_SERVER_CMD_NAMES
            | PacketAdminType::ADMIN_PACKET_SERVER_CMD_LOGGING
            | PacketAdminType::ADMIN_PACKET_SERVER_RCON_END
            | PacketAdminType::ADMIN_PACKET_SERVER_PONG
            | PacketAdminType::ADMIN_PACKET_SERVER_AUTH_REQUEST
            | PacketAdminType::ADMIN_PACKET_SERVER_ENABLE_ENCRYPTION => {
                receive_invalid_packet(this, r#type)
            }

            _ => {
                debug!(
                    net,
                    0,
                    "[tcp/admin] Received invalid packet type {} from {}",
                    r#type.to_underlying(),
                    NameAndVersion(this)
                );
                close_connection(this);
                NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET
            }
        }
    })
}

/// `ReceivePacket`, with the virtual `CloseConnection` of an admin.
fn receive_packet(this: *mut ServerNetworkAdminSocketHandler) -> Option<State> {
    network_tcp::receive_packet(server::tcp(this)).unwrap_or_else(|CloseConnection| {
        close_connection(this);
        None
    })
}

/// `ReceivePackets`: do the actual receiving of packets. As long as `HandlePacket` returns OKAY
/// packets are handled. Upon failure, or no more packets to process the last result of
/// `HandlePacket` is returned. `Err` is an exception of a console command, which the frame holds.
pub(crate) fn receive_packets(
    session: &Session,
    frame: *mut Frame,
    this: *mut ServerNetworkAdminSocketHandler,
) -> Result<NetworkRecvStatus, Threw> {
    while let Some(mut p) = receive_packet(this) {
        let res = handle_packet(session, frame, this, &raw mut p)?;
        if res != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
            return Ok(res);
        }
    }

    Ok(NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY)
}

/// `ReceiveInvalidPacket`: helper for logging receiving invalid packets. `type` is the received
/// packet type. Returns the status the network should have, in this case: "malformed packet error".
#[expect(unsafe_code, reason = "borrows the live admin's name")]
fn receive_invalid_packet(
    this: *mut ServerNetworkAdminSocketHandler,
    r#type: PacketAdminType,
) -> NetworkRecvStatus {
    // SAFETY: The live admin, whose name nothing changes before the line is printed.
    let (name, version) = unsafe { server::name_and_version(this) };
    debug!(
        net,
        0,
        "[tcp/admin] Received illegal packet type {} from admin {} ({})",
        r#type.to_underlying(),
        Bytes(name),
        Bytes(version)
    );
    NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET
}
