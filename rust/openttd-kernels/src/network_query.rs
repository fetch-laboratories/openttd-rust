/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_query.cpp`: query part of the network protocol.
//!
//! Safety contract: the game-state mutex serializes every access. [`QUERIES`] owns the pending
//! queries, one allocation each, so a query keeps its address; [`send_receive`] ends one and
//! [`shutdown`] the rest, and nothing else holds one. No borrow of the list lasts over a call. An
//! item of the game list is live from its lookup on, as nothing below removes one. Each `SAFETY`
//! line below cites this contract, or that of `network_socket.rs`.

use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::misc::steady_clock_nanoseconds;
use crate::network_frame::{Services, packet_new, packet_send};
use crate::network_game_info::{check_game_compatibility, deserialize_network_game_info};
use crate::network_gamelist::{
    NetworkGame, NetworkGameStatus, network_game_list_add_item, refreshing, set_refreshing,
    set_status,
};
use crate::network_internal::update_network_game_window;
use crate::network_socket::{self as socket, GameSocket, role};
use crate::network_tcp as tcp;
use crate::network_type::{NetworkErrorCode, NetworkRecvStatus};
use crate::newgrf_config::clear_grf_config_list;
use crate::os_abstraction::Socket;
use crate::packet::{self, State};
use crate::services_assert::native_assert;
use crate::session::{Frame, Services as Session};
use crate::tcp_game::PacketGameType;

/// `QueryNetworkGameSocketHandler`: class for handling the client side of querying a game server.
#[repr(C)]
pub(crate) struct QueryNetworkGameSocketHandler {
    /// The base `NetworkGameSocketHandler`, which comes first.
    game: GameSocket,
    /// Address we are connected to.
    connection_string: Vec<u8>,
}

impl Drop for QueryNetworkGameSocketHandler {
    /// The member goes first, and then those of the base class.
    fn drop(&mut self) {
        self.connection_string = Vec::new();
        self.game.incoming = Vec::new();
    }
}

/// `queries`: pending queries.
static QUERIES: GameState<Vec<*mut QueryNetworkGameSocketHandler>> = GameState::new(Vec::new());

/// The query at `index`, if there is one.
#[expect(unsafe_code, reason = "borrows the process-wide list")]
fn query_at(index: usize) -> Option<*mut GameSocket> {
    // SAFETY: The module's contract; the borrow ends with the statement.
    let query = unsafe { (&*QUERIES.get()).get(index).copied() };
    query.map(<*mut _>::cast)
}

/// `queries.erase(it)`.
#[expect(unsafe_code, reason = "shrinks the process-wide list")]
fn erase(index: usize) {
    // SAFETY: The module's contract; the borrow ends with the removal, and the list owned the box.
    unsafe {
        let query = (&mut *QUERIES.get()).remove(index);
        drop(Box::from_raw(query));
    }
}

/// `NetworkGameListAddItem(this->connection_string)`.
#[expect(unsafe_code, reason = "borrows a field of the live record")]
fn game_list_item(game: *mut GameSocket) -> *mut NetworkGame {
    let query = game.cast::<QueryNetworkGameSocketHandler>();
    // SAFETY: The module's contract; the borrow ends with the call, which ends no query.
    network_game_list_add_item(unsafe { &(*query).connection_string })
}

/// `QueryServer`: start to query a server based on an open socket.
/// - `s`: the socket to connect with.
/// - `connection_string`: the connection string of the server.
#[expect(unsafe_code, reason = "grows the process-wide list")]
pub(crate) fn query_server(s: Socket, connection_string: &[u8]) {
    let query = Box::into_raw(Box::new(QueryNetworkGameSocketHandler {
        game: GameSocket::new(s, role::QUERY),
        connection_string: connection_string.to_vec(),
    }));
    send_game_info(query.cast());

    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { (&mut *QUERIES.get()).push(query) };
}

/// `CloseConnection`.
pub(crate) fn close_connection(
    game: *mut GameSocket,
    status: NetworkRecvStatus,
) -> NetworkRecvStatus {
    native_assert!(status != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY);
    native_assert!(tcp::is_connected(socket::tcp(game)));

    /* Connection is closed, but we never received a packet. Must be offline. */
    let item = game_list_item(game);
    if refreshing(item) {
        set_status(item, NetworkGameStatus::NGLS_OFFLINE);
        set_refreshing(item, false);

        update_network_game_window();
    }

    status
}

/// `CheckConnection`: check the connection's state, i.e. is the connection still up?
#[expect(unsafe_code, reason = "borrows a field of the live record")]
fn check_connection(game: *mut GameSocket) -> bool {
    /// `std::chrono::seconds(5)` in `steady_clock` nanoseconds.
    const FIVE_SECONDS: i64 = 5_000_000_000;

    let lag = steady_clock_nanoseconds().wrapping_sub(socket::last_packet(game));

    /* If there was no response in 5 seconds, terminate the query. */
    if lag > FIVE_SECONDS {
        let query = game.cast::<QueryNetworkGameSocketHandler>();
        debug!(
            net,
            0,
            "Timeout while waiting for response from {}",
            // SAFETY: The module's contract; the borrow ends with the line.
            Bytes(unsafe { &(*query).connection_string })
        );
        close_connection(game, NetworkRecvStatus::NETWORK_RECV_STATUS_CONNECTION_LOST);
        return false;
    }

    true
}

/// `Receive`: check whether we received/can send some data from/to the server and when that's the
/// case handle it appropriately. True when everything went okay. `Err` is a recorded exception.
fn receive(
    session: &Session,
    s: &Services,
    game: *mut GameSocket,
    frame: *mut Frame,
) -> Result<bool, ()> {
    if tcp::can_send_receive(socket::tcp(game)) {
        let res = crate::network_dispatch::receive_packets(session, s, game, frame)?;
        if res != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
            close_connection(game, res);
            return Ok(false);
        }
    }
    Ok(true)
}

/// `SendGameInfo`: query the server for server information.
fn send_game_info(game: *mut GameSocket) {
    debug!(net, 9, "Query::SendGameInfo()");

    packet_send(
        game,
        packet_new(game, PacketGameType::PACKET_CLIENT_GAME_INFO),
    );
}

/// What each answer of a server ends with: the item has its new status, and the query is over.
fn answered(item: *mut NetworkGame, status: NetworkGameStatus) -> NetworkRecvStatus {
    set_status(item, status);
    set_refreshing(item, false);

    update_network_game_window();

    NetworkRecvStatus::NETWORK_RECV_STATUS_CLOSE_QUERY
}

/// `Receive_SERVER_FULL`.
pub(crate) fn receive_server_full(game: *mut GameSocket) -> NetworkRecvStatus {
    debug!(net, 9, "Query::Receive_SERVER_FULL()");

    answered(game_list_item(game), NetworkGameStatus::NGLS_FULL)
}

/// `Receive_SERVER_BANNED`.
pub(crate) fn receive_server_banned(game: *mut GameSocket) -> NetworkRecvStatus {
    debug!(net, 9, "Query::Receive_SERVER_BANNED()");

    answered(game_list_item(game), NetworkGameStatus::NGLS_BANNED)
}

/// `Receive_SERVER_GAME_INFO`.
///
/// # Safety
/// `game` is a live query and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet into the live item")]
pub(crate) unsafe fn receive_server_game_info(
    s: &Services,
    game: *mut GameSocket,
    p: *mut State,
) -> NetworkRecvStatus {
    debug!(net, 9, "Query::Receive_SERVER_GAME_INFO()");

    let item = game_list_item(game);

    // SAFETY: The module's contract; nothing below reaches the item but through this borrow, which
    // ends before the window hears of the change.
    let info = unsafe { &mut (*item).info };
    /* Clear any existing GRFConfig chain. */
    clear_grf_config_list(&raw mut info.grfconfig);
    /* Retrieve the NetworkGameInfo from the packet. */
    // SAFETY: This function's contract.
    unsafe { deserialize_network_game_info(p, info, false) };
    /* Check for compatibility with the client. */
    check_game_compatibility(s.command.company.shared, info);
    /* Ensure we consider the server online. */
    answered(item, NetworkGameStatus::NGLS_ONLINE)
}

/// `Receive_SERVER_ERROR`.
///
/// # Safety
/// `game` is a live query and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_server_error(
    game: *mut GameSocket,
    p: *mut State,
) -> NetworkRecvStatus {
    // SAFETY: This function's contract.
    let error = NetworkErrorCode::from_underlying(unsafe { packet::recv_uint8(p) });

    debug!(
        net,
        9,
        "Query::Receive_SERVER_ERROR(): error={}",
        error.to_underlying()
    );

    let status = if error == NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED {
        /* If we query a server that is 1.11.1 or older, we get an
         * NETWORK_ERROR_NOT_EXPECTED on requesting the game info. Show to the
         * user this server is too old to query.
         */
        NetworkGameStatus::NGLS_TOO_OLD
    } else {
        NetworkGameStatus::NGLS_OFFLINE
    };
    answered(game_list_item(game), status)
}

/// `SendReceive`: check if any query needs to send or receive. `Err` is a recorded exception.
pub(crate) fn send_receive(session: &Session, s: &Services, frame: *mut Frame) -> Result<(), ()> {
    let mut index = 0;
    while let Some(query) = query_at(index) {
        if !receive(session, s, query, frame)? || !check_connection(query) {
            erase(index);
        } else {
            index += 1;
        }
    }

    for query in (0..).map_while(query_at) {
        socket::send(s, query);
    }
    Ok(())
}

/// The destruction of `queries` at exit: each query that still waits closes its connection.
#[expect(unsafe_code, reason = "empties the process-wide list")]
pub(crate) fn shutdown() {
    // SAFETY: The module's contract; the borrow ends with the exchange, and the list owned the
    // boxes.
    unsafe {
        for query in std::mem::take(&mut *QUERIES.get()) {
            drop(Box::from_raw(query));
        }
    }
}

/// A query for the tests.
#[cfg(test)]
pub(crate) mod testing {
    use super::{GameSocket, Socket, query_at, query_server};

    /// A query of `connection_string` over this connection, the only one.
    pub(crate) fn query(s: Socket, connection_string: &[u8]) -> *mut GameSocket {
        super::shutdown();
        query_server(s, connection_string);
        query_at(0).expect("the new query")
    }
}
