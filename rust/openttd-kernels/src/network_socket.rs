/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Canonical game-socket protocol fields. Native shells install stable identity and resource
//! links at construction. They live until deferred destruction; raw field access ends before
//! callbacks or deletion. The game-state mutex serializes visits and pool mutation.
#![allow(unsafe_code, missing_docs)]
use crate::company_type::CompanyID;
use crate::error::{WarningLevel, show_error_message};
use crate::network_base::{ClientInfoRef, NetworkClientInfo};
use crate::network_command::CommandQueue;
use crate::network_core::NetworkSocketHandler;
use crate::network_frame::SocketSync;
use crate::network_tcp::NetworkTCPSocketHandler;
use crate::raw_field::{read_field, write_field};
use crate::services_assert::native_assert;
use crate::strings_func::get_encoded_string;
use crate::strings_type::EncodedString;
use crate::table::strings::STR_NETWORK_ERROR_LOSTCONNECTION;
use std::ffi::c_void;
crate::abi::shared_records! {
    fn abi_record;
    "OpenTTDNetworkGameSocket" ["probe"] => pub struct GameSocket {
        pub base: *mut NetworkSocketHandler,
        pub game: *mut c_void,
        pub incoming: *mut CommandQueue,
        /// Client info related to this socket, which its destruction deletes.
        pub info: *mut NetworkClientInfo,
        pub last_packet_ns: i64,
        pub outgoing: *mut CommandQueue,
        pub pending: bool,
        pub role: u8,
        /// Server: the reference to the writer used to write the savegame, or null.
        pub savegame: *const crate::network_server::PacketWriter => "const void *",
        pub server: *mut c_void,
        pub status: u8,
        pub sync: *mut SocketSync,
        pub tcp: *mut NetworkTCPSocketHandler => class,
    }
}
pub(crate) fn shell(socket: *mut GameSocket) -> *mut c_void {
    read_field!(socket, game)
}
pub(crate) fn server(socket: *mut GameSocket) -> *mut c_void {
    read_field!(socket, server)
}
pub(crate) fn base(socket: *mut GameSocket) -> *mut NetworkSocketHandler {
    read_field!(socket, base)
}
pub(crate) fn tcp(socket: *mut GameSocket) -> *mut NetworkTCPSocketHandler {
    read_field!(socket, tcp)
}
pub(crate) fn sync(socket: *mut GameSocket) -> *mut SocketSync {
    read_field!(socket, sync)
}
pub(crate) fn incoming(socket: *mut GameSocket) -> *mut CommandQueue {
    read_field!(socket, incoming)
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
/// `savegame`: the reference to the writer used to write the savegame, or null.
pub(crate) fn savegame(socket: *mut GameSocket) -> *const crate::network_server::PacketWriter {
    read_field!(socket, savegame)
}
pub(crate) fn set_savegame(
    socket: *mut GameSocket,
    savegame: *const crate::network_server::PacketWriter,
) {
    write_field!(socket, savegame, savegame);
}
pub(crate) fn outgoing(socket: *mut GameSocket) -> *mut CommandQueue {
    read_field!(socket, outgoing)
}
/// The status byte, whose meaning depends on the role: `network_client::status` and
/// `network_server::status` are its typed forms.
pub(crate) fn status(socket: *mut GameSocket) -> u8 {
    read_field!(socket, status)
}
/// Stores the status byte; `network_client::set_status` and `network_server::set_status` are
/// its typed forms.
pub(crate) fn set_status(socket: *mut GameSocket, value: u8) {
    write_field!(socket, status, value);
}
pub(crate) fn pending(socket: *mut GameSocket) -> bool {
    read_field!(socket, pending)
}
pub(crate) fn last_packet(socket: *mut GameSocket) -> i64 {
    read_field!(socket, last_packet_ns)
}
pub(crate) fn set_last_packet(socket: *mut GameSocket, time: i64) {
    write_field!(socket, last_packet_ns, time);
}

use crate::game_state::GameState;
use crate::network_frame::Services;
use crate::network_type::NetworkRecvStatus;

/// The `role` byte: which `NetworkGameSocketHandler` subclass the native shell is, standing for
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

/// The native deleter may reenter Rust; no vector borrow crosses it. `clear` retains capacity.
fn delete_deferred(delete: extern "C" fn(*mut c_void)) {
    /* Calls deleter on all items */
    let count = unsafe { (*DEFERRED.get()).len() };
    for index in 0..count {
        let socket = unsafe { *(*DEFERRED.get()).as_ptr().add(index) };
        delete(shell(socket));
    }
    unsafe { (*DEFERRED.get()).clear() };
}

/// `NetworkGameSocketHandler::ProcessDeferredDeletions`.
pub(crate) fn process_deferred(s: &Services) {
    delete_deferred(s.socket_delete);
}

/// The destruction of `_deferred_deletions` at exit: delete the remaining sockets, then release
/// the vector's capacity.
fn deferred_shutdown(delete: extern "C" fn(*mut c_void)) {
    delete_deferred(delete);
    unsafe { *DEFERRED.get() = Vec::new() };
}

/// The virtual `NetworkGameSocketHandler::CloseConnection(NetworkRecvStatus)`, dispatched on
/// the socket's role; the query socket's override stays native.
pub(crate) fn specialized_close(
    s: &Services,
    socket: *mut GameSocket,
    status: NetworkRecvStatus,
) -> NetworkRecvStatus {
    match read_field!(socket, role) {
        role::CLIENT => crate::network_client::close_connection(s.client, s, socket, status),
        role::SERVER => {
            crate::network_connection::close_connection(s.connection, s, socket, status)
        }
        _ => NetworkRecvStatus::from_underlying((s.query_close)(
            shell(socket),
            status.to_underlying(),
        )),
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

/// Direct common TCP send; virtual game close stays in this owner.
pub(crate) fn send(s: &Services, socket: *mut GameSocket) -> crate::network_tcp::Send {
    let result = unsafe {
        crate::network_tcp::send_packets(
            crate::network_tcp::Context {
                services: s.tcp,
                socket: tcp(socket),
            },
            false,
        )
    };
    if result == crate::network_tcp::Send::Close {
        close_connection(s, socket);
        return crate::network_tcp::Send::Closed;
    }
    result
}

pub(crate) fn send_closing(s: &Services, socket: *mut GameSocket) {
    unsafe {
        crate::network_tcp::send_packets(
            crate::network_tcp::Context {
                services: s.tcp,
                socket: tcp(socket),
            },
            true,
        )
    };
}

/// # Safety
/// `socket` is live for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_game_close(
    s: &Services,
    socket: *mut GameSocket,
) -> u8 {
    close_connection(s, socket).to_underlying()
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_process_deferred(s: &Services) {
    process_deferred(s);
}
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_deferred_shutdown(delete: extern "C" fn(*mut c_void)) {
    deferred_shutdown(delete);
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
        send(s, (s.client_game)());
        let client = (s.client_game)();
        if !client.is_null() {
            crate::network_client::check_connection(s, client);
        }
    }
    process_deferred(s);
    Ok(())
}

/// `ServerNetworkGameSocketHandler::Send`: send the packets for the server sockets.
fn send_clients(s: &Services) {
    let mut cursor = 0;
    while let Some(client) = crate::network_command::next_client(s.command, &mut cursor) {
        if (s.tcp.writable)(tcp(client.socket))
            && send(s, client.socket) != crate::network_tcp::Send::Closed
            && crate::network_server::status(client.socket)
                == crate::network_server::ClientStatus::STATUS_MAP
        {
            /* This client is in the middle of a map-send, call the function for that */
            crate::network_connection::send_map(s.connection, s, client.socket);
        }
    }
}

/// `OpenTTDNetworkPoll`: the answer of a select callback, `Error`, `Exception` or else `Ready`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Poll(u8);
impl Poll {
    /// No socket is ready, or the select failed.
    pub const ERROR: Self = Self(0);
    /// The callback threw; the exception is in the frame.
    pub const EXCEPTION: Self = Self(2);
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
    process_deferred(s);
    Ok(result)
}

/// `ServerNetworkGameSocketHandler::Receive`, the `Receive` of its listener: accept the clients
/// that wait, and receive the packets of all.
fn receive_clients(
    session: &crate::session::Services,
    s: &Services,
    frame: *mut crate::session::Frame,
) -> Result<bool, ()> {
    match (s.server_poll)(frame) {
        Poll::EXCEPTION => return Err(()),
        Poll::ERROR => {
            (s.server_poll_end)(frame);
            return Ok(false);
        }
        _ => (),
    }

    /* accept clients.. */
    loop {
        match (s.server_accept_next)(frame) {
            Poll::EXCEPTION => return Err(()),
            Poll::ERROR => break,
            _ => {
                let id = crate::network_connection::next_client_id().to_underlying();
                if !(s.server_accept)(frame, id) {
                    return Err(());
                }
            }
        }
    }

    /* read stuff from clients */
    let mut cursor = 0;
    while let Some(client) = crate::network_command::next_client(s.command, &mut cursor) {
        if (s.server_poll_client)(frame, client.socket) {
            crate::network_dispatch::receive_packets(session, s, client.socket, frame)?;
        }
    }
    let networking = (s.command.company.finance.networking)();
    (s.server_poll_end)(frame);
    Ok(networking)
}

/// `ClientNetworkGameSocketHandler::Receive`: check whether we received/can send some data
/// from/to the server and when that's the case handle it appropriately. True when everything went
/// okay.
fn receive_client(
    session: &crate::session::Services,
    s: &Services,
    frame: *mut crate::session::Frame,
) -> Result<bool, ()> {
    let game = (s.client_game)();
    if (s.tcp.can_send_receive)(tcp(game)) {
        let res = crate::network_dispatch::receive_packets(session, s, game, frame)?;
        if res != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
            /* The client made an error of which we can not recover.
             * Close the connection and drop back to the main menu. */
            crate::network_client::client_error(s.client, s, (s.client_game)(), res);
            return Ok(false);
        }
    }
    Ok((s.command.company.finance.networking)())
}

/// The fields of a socket with no shell, for a test to set its own.
#[cfg(test)]
pub(crate) fn test_socket() -> GameSocket {
    GameSocket {
        base: crate::network_core::test_socket(),
        game: std::ptr::null_mut(),
        incoming: std::ptr::null_mut(),
        info: std::ptr::null_mut(),
        last_packet_ns: 0,
        outgoing: std::ptr::null_mut(),
        pending: false,
        role: 0,
        savegame: std::ptr::null(),
        server: std::ptr::null_mut(),
        status: 0,
        sync: std::ptr::null_mut(),
        tcp: std::ptr::null_mut(),
    }
}
