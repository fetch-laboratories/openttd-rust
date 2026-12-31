/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `network/core/tcp_game.cpp`: the socket of a game connection, and what every role of it shares.
//!
//! [`GameSocket`] is the first field of the record of each role: the server's
//! ([`crate::network_server::ServerNetworkGameSocketHandler`]), the client's
//! ([`crate::network_client::ClientNetworkGameSocketHandler`]) and the query's
//! ([`crate::network_query::QueryNetworkGameSocketHandler`]).
//!
//! Safety contract: a `*mut GameSocket` was made from the whole record of the socket's role, so a
//! module casts it back once it knows the role. The record is live and does not move until its
//! deletion: a server's and a client's by [`process_deferred`] or at exit, a query's where its
//! loop ends it. The game-state mutex serializes every access. A field is read and written alone,
//! and no reference to one lasts over a callback or a deletion.
#![allow(unsafe_code, missing_docs)]
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::network_base::{ClientInfoRef, NetworkClientInfo};
use crate::network_client::my_client;
use crate::network_command::CommandQueue;
use crate::network_core::NetworkSocketHandler;
use crate::network_frame::SocketSync;
use crate::network_tcp::{self, CloseConnection, NetworkTCPSocketHandler, SendPacketsState};
use crate::os_abstraction::Socket;
use crate::raw_field::{read_field, write_field};
use crate::services_assert::native_assert;
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::table::strings::STR_NETWORK_ERROR_LOSTCONNECTION;
crate::abi::shared_records! {
    fn abi_record;
    /// `NetworkGameSocketHandler`: base socket handler for all TCP sockets of the game.
    ///
    /// The destructor of a role releases its own fields and the incoming queue first; then the
    /// TCP record closes the connection.
    "OpenTTDNetworkGameSocket" ["network_server"] => pub struct GameSocket {
        /// The base `NetworkTCPSocketHandler`.
        pub tcp: NetworkTCPSocketHandler => "OpenTTDNetworkTCPSocketHandler",
        /// The frames, the lag and the token of the connection.
        pub sync: SocketSync => "OpenTTDNetworkSocketSync",
        /// The command-queue awaiting handling, which only Rust reads.
        pub incoming: CommandQueue => "std::array<uintptr_t, 3>",
        /// Client identifier
        pub client_id: ClientID => "ClientID",
        /// Client info related to this socket, which its destruction deletes.
        pub info: *mut NetworkClientInfo => "NetworkClientInfo *",
        /// `last_packet`: time we received the last frame, in nanoseconds of the steady clock.
        pub last_packet_ns: i64,
        /// `is_pending_deletion`: whether this socket is pending deletion.
        pub pending: bool,
        /// Which class of socket this is, for the original's virtual calls.
        pub role: u8,
        /// The status, whose meaning depends on the role.
        pub status: u8,
    }
}
impl GameSocket {
    /// Create a new socket for the game connection. `s` is the socket to connect with.
    pub(crate) fn new(s: Socket, role: u8) -> Self {
        let frame = crate::network_frame::frame_counter();
        Self {
            tcp: NetworkTCPSocketHandler::new(s),
            sync: SocketSync {
                receive_limit: 0,
                last_frame: frame,
                last_frame_server: frame,
                last_token_frame: 0,
                lag_test: 0,
                last_token: 0,
                token: 0,
            },
            incoming: CommandQueue::new(),
            client_id: ClientID::INVALID_CLIENT_ID,
            info: std::ptr::null_mut(),
            last_packet_ns: crate::misc::steady_clock_nanoseconds(),
            pending: false,
            role,
            status: 0,
        }
    }
}
/// The address of a field of the live record.
macro_rules! address {
    ($socket:expr, $($field:ident).+) => {
        // SAFETY: The module's contract; no reference is formed.
        unsafe { &raw mut (*$socket).$($field).+ }
    };
}
pub(crate) fn base(socket: *mut GameSocket) -> *mut NetworkSocketHandler {
    network_tcp::handler(tcp(socket))
}
#[expect(unsafe_code, reason = "names a field of the live record")]
pub(crate) fn tcp(socket: *mut GameSocket) -> *mut NetworkTCPSocketHandler {
    address!(socket, tcp)
}
#[expect(unsafe_code, reason = "names a field of the live record")]
pub(crate) fn sync(socket: *mut GameSocket) -> *mut SocketSync {
    address!(socket, sync)
}
#[expect(unsafe_code, reason = "names a field of the live record")]
pub(crate) fn incoming(socket: *mut GameSocket) -> *mut CommandQueue {
    address!(socket, incoming)
}
/// `GetInfo()`: the client info of this socket handler.
pub(crate) fn info(socket: *mut GameSocket) -> Option<ClientInfoRef> {
    ClientInfoRef::from_ptr(read_field!(socket, info))
}
/// `SetInfo(info)`: sets the client info for this socket handler.
pub(crate) fn set_info(socket: *mut GameSocket, info: ClientInfoRef) {
    native_assert!(read_field!(socket, info).is_null());
    write_field!(socket, info, info.as_ptr());
}
crate::raw_field::record_accessors! {
    socket: GameSocket => socket;
    /// `client_id`: client identifier.
    get client_id: ClientID;
    /// The status byte: `network_client::status` and `network_server::status` are its typed forms.
    both status, set_status: u8;
    get pending: bool;
}
pub(crate) fn last_packet(socket: *mut GameSocket) -> i64 {
    read_field!(socket, last_packet_ns)
}
pub(crate) fn set_last_packet(socket: *mut GameSocket, time: i64) {
    write_field!(socket, last_packet_ns, time);
}

use crate::game_state::GameState;
use crate::network_frame::Services;
use crate::network_type::{ClientID, NetworkRecvStatus};

/// The `role` byte: which `NetworkGameSocketHandler` subclass the record is, standing for
/// the original's virtual `CloseConnection(NetworkRecvStatus)` and receive handlers.
pub(crate) mod role {
    /// `ClientNetworkGameSocketHandler`.
    pub(crate) const CLIENT: u8 = 0;
    /// `ServerNetworkGameSocketHandler`.
    pub(crate) const SERVER: u8 = 1;
    /// `QueryNetworkGameSocketHandler`.
    pub(crate) const QUERY: u8 = 2;
}

/// `_deferred_deletions`: the original's file-static vector of sockets awaiting deletion.
static DEFERRED: GameState<Vec<*mut GameSocket>> = GameState::new(Vec::new());

/// `DeferDeletion`: queue ownership before publishing the pending flag.
pub(crate) fn defer(socket: *mut GameSocket) {
    unsafe { (*DEFERRED.get()).push(socket) };
    write_field!(socket, pending, true);
}

/// `NetworkGameSocketHandler::ProcessDeferredDeletions`. A deletion may reach a window, so no
/// vector borrow crosses it. `clear` retains capacity.
#[expect(unsafe_code, reason = "walks the process-wide list")]
pub(crate) fn process_deferred() {
    /* Calls deleter on all items */
    // SAFETY: The module's contract; the borrow ends with the statement.
    let count = unsafe { (*DEFERRED.get()).len() };
    for index in 0..count {
        // SAFETY: As above; a deletion adds nothing to the list, which keeps its length until the
        // end.
        let socket = unsafe { *(*DEFERRED.get()).as_ptr().add(index) };
        // A query is erased by its own loop, and never deferred.
        if read_field!(socket, role) == role::SERVER {
            crate::network_server::delete(socket);
        } else {
            crate::network_client::delete(socket);
        }
    }
    // SAFETY: As above.
    unsafe { (*DEFERRED.get()).clear() };
}

/// The virtual `NetworkGameSocketHandler::CloseConnection(NetworkRecvStatus)`, dispatched on
/// the socket's role.
pub(crate) fn specialized_close(
    s: &Services,
    socket: *mut GameSocket,
    status: NetworkRecvStatus,
) -> NetworkRecvStatus {
    match read_field!(socket, role) {
        role::CLIENT => crate::network_client::close_connection(socket, status),
        role::SERVER => {
            crate::network_connection::close_connection(s.connection, s, socket, status)
        }
        _ => crate::network_query::close_connection(socket, status),
    }
}

/// `NetworkGameSocketHandler::CloseConnection(bool)`: a socket can make errors. When that
/// happens this handles what to do. For clients: close connection and drop back to main-menu.
/// For servers: close connection and that is it.
pub(crate) fn close_connection(s: &Services, socket: *mut GameSocket) -> NetworkRecvStatus {
    /* Clients drop back to the main menu */
    if !(s.command.company.network_server)() && (s.command.company.finance.networking)() {
        crate::network_client::client_network_emergency_save();
        crate::session::set_switch_mode(crate::openttd::SwitchMode::SM_MENU);
        (s.lifecycle.set_networking)(false);
        show_error_message(
            &get_encoded_string(STR_NETWORK_ERROR_LOSTCONNECTION, &[]),
            &EncodedString::default(),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );

        return specialized_close(
            s,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
        );
    }

    specialized_close(
        s,
        socket,
        NetworkRecvStatus::NETWORK_RECV_STATUS_CONNECTION_LOST,
    )
}

/// `SendPackets()`, with this owner's virtual close.
pub(crate) fn send(s: &Services, socket: *mut GameSocket) -> SendPacketsState {
    network_tcp::send_packets(tcp(socket), false).unwrap_or_else(|CloseConnection| {
        close_connection(s, socket);
        SendPacketsState::SPS_CLOSED
    })
}

/// `SendPackets(true)`, which closes nothing itself.
pub(crate) fn send_closing(socket: *mut GameSocket) {
    let _ = network_tcp::send_packets(tcp(socket), true);
}

/// `NetworkSend`: this sends all buffered commands (used by the server) or packets. `Err` is a
/// recorded exception.
pub(crate) fn send_all(s: &Services, frame: *mut crate::session::Frame) -> Result<(), ()> {
    if (s.command.company.network_server)() {
        if !(s.admins_send)(frame) {
            return Err(());
        }
        send_clients(s);
    } else {
        send(s, my_client());
        let client = my_client();
        if !client.is_null() {
            crate::network_client::check_connection(s, client);
        }
    }
    process_deferred();
    Ok(())
}

/// `ServerNetworkGameSocketHandler::Send`: send the packets for the server sockets.
fn send_clients(s: &Services) {
    for client in crate::network_server::iterate() {
        if network_tcp::writable(tcp(client))
            && send(s, client) != SendPacketsState::SPS_CLOSED
            && crate::network_server::status(client)
                == crate::network_server::ClientStatus::STATUS_MAP
        {
            /* This client is in the middle of a map-send, call the function for that */
            crate::network_connection::send_map(s.connection, s, client);
        }
    }
}

/// `NetworkReceive`: receives something from the network. False when the game has to stop, `Err` a
/// recorded exception.
pub(crate) fn receive_all(
    session: &crate::session::Services,
    s: &Services,
    frame: *mut crate::session::Frame,
) -> Result<bool, ()> {
    let result = if (s.command.company.network_server)() {
        if !(s.admins_receive)(frame) {
            return Err(());
        }
        receive_clients(session, s, frame)?
    } else {
        receive_client(session, s, frame)?
    };
    process_deferred();
    Ok(result)
}

/// `ServerNetworkGameSocketHandler::Receive`, the `Receive` of its listener: accept the clients
/// that wait, and receive the packets of all.
fn receive_clients(
    session: &crate::session::Services,
    s: &Services,
    frame: *mut crate::session::Frame,
) -> Result<bool, ()> {
    let handler = crate::network_server::ClientListener;
    let okay = crate::tcp_listen::receive(&handler, |client| {
        crate::network_dispatch::receive_packets(session, s, client, frame).map(drop)
    })?;
    Ok(okay && (s.command.company.finance.networking)())
}

/// `ClientNetworkGameSocketHandler::Receive`: check whether we received/can send some data
/// from/to the server and when that's the case handle it appropriately. True when everything went
/// okay.
fn receive_client(
    session: &crate::session::Services,
    s: &Services,
    frame: *mut crate::session::Frame,
) -> Result<bool, ()> {
    let game = my_client();
    if network_tcp::can_send_receive(tcp(game)) {
        let res = crate::network_dispatch::receive_packets(session, s, game, frame)?;
        if res != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
            /* The client made an error of which we can not recover.
             * Close the connection and drop back to the main menu. */
            crate::network_client::client_error(s, my_client(), res);
            return Ok(false);
        }
    }
    Ok((s.command.company.finance.networking)())
}

/// The destruction of the original's statics at exit, as no static of Rust is dropped: the
/// connecters, the sockets that still wait for their deletion, and the queries that still wait
/// for an answer.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the shim under its C name")]
pub extern "C" fn openttd_rust_network_sockets_shutdown() {
    crate::tcp_connect::kill_all();
    process_deferred();
    crate::network_query::shutdown();
}
