/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Game packet dispatch and receive iteration. `receive_packets` owns the packet being handled, and
//! during the next receive still the previous one, as in the original. Native retained handlers
//! use the session frame for exceptions.
#![allow(unsafe_code, missing_docs)]
use crate::debug::debug;
use crate::network_frame::Services as Network;
use crate::network_socket::{self as socket, GameSocket, role};
use crate::network_tcp::{self as tcp, CloseConnection};
use crate::network_type::NetworkRecvStatus;
use crate::packet::{self, State};
use crate::raw_field::{read_field, write_field};
use crate::session::{Frame, OpenTTDSessionFrame, Services as Session};
use crate::tcp_game::PacketGameType;
crate::abi::service_table! {
    fn abi_service_table;
    /// The handlers of game packets that C++ still runs, and the resources of a packet's frame.
    "OpenTTDNetworkDispatchServices" ["network_dispatch"] => pub struct Services {
        /// `client_id` of a live server socket.
        pub client_id: extern "C" fn(*mut GameSocket) -> u32,
        /// `QueryNetworkGameSocketHandler::Receive_SERVER_BANNED`, in the frame.
        pub server_banned: extern "C" fn(*mut GameSocket, *mut State, *mut OpenTTDSessionFrame) -> u8,
        /// `QueryNetworkGameSocketHandler::Receive_SERVER_ERROR`, in the frame.
        pub server_error: extern "C" fn(*mut GameSocket, *mut State, *mut OpenTTDSessionFrame) -> u8,
        /// `QueryNetworkGameSocketHandler::Receive_SERVER_FULL`, in the frame.
        pub server_full: extern "C" fn(*mut GameSocket, *mut State, *mut OpenTTDSessionFrame) -> u8,
        /// `QueryNetworkGameSocketHandler::Receive_SERVER_GAME_INFO`, in the frame.
        pub server_game_info: extern "C" fn(*mut GameSocket, *mut State, *mut OpenTTDSessionFrame) -> u8,
    }
}

/// `NetworkGameSocketHandler::ReceiveInvalidPacket`: the base class's handler of every packet
/// type the socket's role does not receive.
fn receive_invalid_packet(
    s: &Network,
    game: *mut GameSocket,
    packet_type: PacketGameType,
) -> NetworkRecvStatus {
    debug!(
        net,
        0,
        "[tcp/game] Received illegal packet type {} from client {}",
        packet_type.to_underlying(),
        (s.dispatch.client_id)(game)
    );
    NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET
}

/// `NetworkGameSocketHandler::HandlePacket`: handle the given packet, i.e. pass it to the
/// right parser receive command, dispatched on the socket's role.
#[allow(clippy::too_many_lines)] // The fixed game protocol dispatch table.
fn handle_packet(
    session: &Session,
    s: &Network,
    game: *mut GameSocket,
    p: *mut State,
    frame: *mut Frame,
) -> NetworkRecvStatus {
    let packet_type = PacketGameType::from_underlying(unsafe { packet::recv_uint8(p) });
    if crate::network_frame::socket_has_quit(game) {
        debug!(
            net,
            0,
            "[tcp/game] Received invalid packet from client {}",
            (s.dispatch.client_id)(game)
        );
        socket::close_connection(s, game);
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    socket::set_last_packet(game, crate::misc::steady_clock_nanoseconds());
    match packet_type {
        PacketGameType::PACKET_CLIENT_ACK => match read_field!(game, role) {
            role::SERVER => unsafe {
                crate::network_frame::receive_ack(session, s, game, p, frame)
            },
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_AUTH_RESPONSE => match read_field!(game, role) {
            role::SERVER => crate::network_auth::receive_client_auth_response(s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_CHAT => match read_field!(game, role) {
            role::SERVER => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_server::receive_client_chat(s, game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_COMMAND => match read_field!(game, role) {
            role::SERVER => crate::network_command::receive_client(s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_ERROR => match read_field!(game, role) {
            role::SERVER => crate::network_connection::receive_error(s.connection, s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_GAME_INFO => match read_field!(game, role) {
            role::SERVER => crate::network_connection::receive_game_info(s, game),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_GETMAP => match read_field!(game, role) {
            role::SERVER => crate::network_connection::receive_getmap(s.connection, s, game),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_IDENTIFY => match read_field!(game, role) {
            role::SERVER => crate::network_connection::receive_identify(s.connection, s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_JOIN => match read_field!(game, role) {
            role::SERVER => crate::network_connection::receive_join(s.connection, s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_MAP_OK => match read_field!(game, role) {
            role::SERVER => crate::network_connection::receive_map_ok(s.connection, s, game),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_MOVE => match read_field!(game, role) {
            role::SERVER => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_server::receive_client_move(s, game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_NEWGRFS_CHECKED => match read_field!(game, role) {
            role::SERVER => {
                crate::network_connection::receive_newgrfs_checked(s.connection, s, game)
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_QUIT => match read_field!(game, role) {
            role::SERVER => crate::network_connection::receive_quit(s.connection, s, game),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_RCON => match read_field!(game, role) {
            role::SERVER => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_server::receive_client_rcon(session, s, game, p, frame) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_CLIENT_SET_NAME => match read_field!(game, role) {
            role::SERVER => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_server::receive_client_set_name(s, game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_AUTH_REQUEST => match read_field!(game, role) {
            role::CLIENT => crate::network_auth::receive_server_auth_request(s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_BANNED => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_banned(),
            role::QUERY => {
                NetworkRecvStatus::from_underlying((s.dispatch.server_banned)(game, p, frame))
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_CHAT => match read_field!(game, role) {
            role::CLIENT => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_client::receive_server_chat(s, game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_CHECK_NEWGRFS => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_check_newgrfs(s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_CLIENT_INFO => match read_field!(game, role) {
            role::CLIENT => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_client::receive_server_client_info(s, game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_COMMAND => match read_field!(game, role) {
            role::CLIENT => crate::network_command::receive_server(s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_CONFIG_UPDATE => match read_field!(game, role) {
            role::CLIENT => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_client::receive_server_config_update(game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_ENABLE_ENCRYPTION => match read_field!(game, role) {
            role::CLIENT => crate::network_auth::receive_server_enable_encryption(s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_ERROR => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_error(game, p),
            role::QUERY => {
                NetworkRecvStatus::from_underlying((s.dispatch.server_error)(game, p, frame))
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_ERROR_QUIT => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_error_quit(game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_EXTERNAL_CHAT => match read_field!(game, role) {
            role::CLIENT => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_client::receive_server_external_chat(game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_FRAME => match read_field!(game, role) {
            role::CLIENT => unsafe {
                crate::network_frame::receive_frame(
                    s,
                    crate::network_client::status(game),
                    socket::sync(game),
                    p,
                )
            },
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_FULL => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_full(),
            role::QUERY => {
                NetworkRecvStatus::from_underlying((s.dispatch.server_full)(game, p, frame))
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_GAME_INFO => match read_field!(game, role) {
            role::QUERY => {
                NetworkRecvStatus::from_underlying((s.dispatch.server_game_info)(game, p, frame))
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_JOIN => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_join(game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_MAP_BEGIN => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_map_begin(s.client, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_MAP_DATA => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_map_data(s.client, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_MAP_DONE => match read_field!(game, role) {
            role::CLIENT => {
                crate::network_client::receive_server_map_done(s.client, s, session, game, frame)
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_MAP_SIZE => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_map_size(s.client, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_MOVE => match read_field!(game, role) {
            role::CLIENT => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_client::receive_server_move(s, game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_NEWGAME => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_newgame(s.client, game),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_QUIT => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_quit(game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_RCON => match read_field!(game, role) {
            role::CLIENT => {
                // SAFETY: The live socket of this role, and its packet.
                unsafe { crate::network_client::receive_server_rcon(game, p) }
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_SHUTDOWN => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_shutdown(game),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_SYNC => match read_field!(game, role) {
            role::CLIENT => {
                crate::network_frame::receive_sync(crate::network_client::status(game), p)
            }
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_WAIT => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_wait(s.client, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        PacketGameType::PACKET_SERVER_WELCOME => match read_field!(game, role) {
            role::CLIENT => crate::network_client::receive_server_welcome(s, game, p),
            _ => receive_invalid_packet(s, game, packet_type),
        },
        _ => {
            debug!(
                net,
                0,
                "[tcp/game] Received invalid packet type {} from client {}",
                packet_type.to_underlying(),
                (s.dispatch.client_id)(game)
            );
            socket::close_connection(s, game);
            NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET
        }
    }
}

/// `ReceivePacket` of the socket's role: the server's, which limits what it receives, over that of
/// every TCP socket.
fn receive_packet(s: &Network, game: *mut GameSocket) -> Option<State> {
    let server = read_field!(game, role) == role::SERVER;
    /* Only allow receiving when we have some buffer free; this value
     * can go negative, but eventually it will become positive again. */
    if server && read_field!(socket::sync(game), receive_limit) == 0 {
        return None;
    }
    /* We can receive a packet, so try that and if needed account for
     * the amount of received data. */
    let p = match tcp::receive_packet(socket::tcp(game)) {
        Ok(p) => p?,
        Err(CloseConnection) => {
            socket::close_connection(s, game);
            return None;
        }
    };
    #[cfg(feature = "native-test-support")]
    crate::native_test_support::observe_game_packet(|| (s.dispatch.client_id)(game), &p);
    if server {
        let sync = socket::sync(game);
        let limit = read_field!(sync, receive_limit).wrapping_sub(p.size);
        write_field!(sync, receive_limit, limit);
    }
    Some(p)
}

/// `NetworkGameSocketHandler::ReceivePackets`: do the actual receiving of packets. As long as
/// `HandlePacket` returns OKAY packets are handled. Upon failure, or no more packets to process
/// the last result of `HandlePacket` is returned. `Err` is a recorded exception.
pub(crate) fn receive_packets(
    session: &Session,
    s: &Network,
    game: *mut GameSocket,
    frame: *mut Frame,
) -> Result<NetworkRecvStatus, ()> {
    let mut held = receive_packet(s, game);
    while let Some(p) = &mut held {
        let res = handle_packet(session, s, game, &raw mut *p, frame);
        if (session.failed)(frame) {
            return Err(());
        }
        if res != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
            return Ok(res);
        }
        // The packet is freed once the next one is received.
        held = receive_packet(s, game);
    }
    Ok(NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY)
}

/// [`receive_packets`] for `NetworkGameSocketHandler::ReceivePackets`, which rethrows an exception
/// that the frame holds.
///
/// # Safety
/// Serialized native entry; all sockets, packets, services and the frame are live for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_receive_packets(
    session: &Session,
    s: &Network,
    game: *mut GameSocket,
    frame: *mut Frame,
) -> u8 {
    receive_packets(session, s, game, frame)
        .unwrap_or(NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY)
        .to_underlying()
}

#[cfg(test)]
mod tests;
