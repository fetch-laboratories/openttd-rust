/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Server connection admission, handshake, map-transfer pacing, and teardown
//! (`src/network/network_server.cpp`, with coordinator hooks in
//! `src/network/network_coordinator.cpp`).
//!
//! Process-wide `NETWORK_CLIENT_ID: GameState<ClientID>` owns `_network_client_id`, wrapping on
//! increment without resetting across server restarts. Rust owns `ClientInfo` (non-owning handle
//! over native `NetworkClientInfo *`), `get_client_ip`, `reset_lag`, `check_min_active_clients`,
//! `check_pause_on_join`, `send_welcome`, `send_wait`, `check_next_client_to_send_map`,
//! `update_waiters`, `send_map`, `map_transfer`, `receive_getmap`, `receive_map_ok`,
//! `send_newgrf_check`, `receive_newgrfs_checked`, `receive_game_info`, `next_client_id`,
//! `receive_join`, `receive_identify`, `send_error`, `send_error_quit`, `send_quit`, `send_join`,
//! `send_shutdown`, `send_new_game`, `receive_error`, `receive_quit`, `close_connection`,
//! `close_tail`, and `server_close`. Deferred save and network continuations pass through
//! `network_action::{Actions, Resume}`.
//!
//! `Services` (`OpenTTDNetworkConnectionServices`, declared by `crate::abi::service_table!`) wraps
//! admin callbacks, client-info lookup/allocation/field readers, native socket encryption
//! installation (`enable_encryption`), the hooks of the native `PacketWriter`, into which the save
//! filter `MapWriter` writes the map,
//! `clients_connected`/`clients_on` counters, and packet senders; exports are
//! `openttd_rust_network_next_client_id`, `openttd_rust_network_send_error`, and
//! `openttd_rust_network_server_close`. Authentication handler state and encryption stream
//! creation live in Rust (`crate::auth`, invoked from `crate::network_auth`); native C++ retains
//! socket and `NetworkClientInfo` pools, `PacketWriter`'s packets and queue, and native socket
//! encryption installation hooks.
//!
//! Calls are serialized by the game-state mutex. `ClientInfo` readers require a non-null live
//! record; borrowed `ByteSpan` views (`client_name`, `client_public_key`, `get_client_ip`) are
//! valid only until the record or socket address changes or is deleted, and no borrow survives a
//! leaf call.
#![allow(unsafe_code, missing_docs)]
use crate::command::PostedCommand;
use crate::company_type::CompanyID;
use crate::console_type::CC_DEFAULT;
use crate::debug::{Bytes, debug};
use crate::network_action::{Actions, Resume};
use crate::network_command::next_client;
use crate::network_frame::Services as FrameServices;
use crate::network_frame::{
    packet_new, packet_recv_string, packet_recv_text, packet_send, packet_send_string,
};
use crate::network_game_info;
use crate::network_internal::{get_network_error_msg, network_text_message};
use crate::network_server::{self as server, ClientStatus};
use crate::network_socket as socket;
use crate::network_type::{ClientID, NetworkAction, NetworkErrorCode, NetworkRecvStatus};
use crate::openttd::PauseMode;
use crate::packet::{self, State as PacketState};
use crate::raw_field::write_field;
use crate::saveload::SaveOrLoadResult;
use crate::saveload::control::save_with_filter;
use crate::saveload::saveload_filter::{SaveFilter, SaveLoadError};
use crate::services_assert::native_check;
use crate::settings_type::settings_client;
use crate::strings_func::get_string;
use crate::strings_type::StringParameterData;
use crate::table::strings::{
    STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST, STR_NETWORK_ERROR_LOSTCONNECTION,
    STR_NETWORK_MESSAGE_CLIENT_LEAVING,
};
use crate::tcp_game::PacketGameType;
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};
use std::ffi::c_void;

/// `PacketWriter`, which C++ owns.
#[derive(Debug)]
pub struct PacketWriter {
    _private: [u8; 0],
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The native state and operations of the server's game sockets.
    "OpenTTDNetworkConnectionServices" ["network_connection"] => pub struct Services {
        /// Tell the admins the error of a server socket's client.
        pub admin_error: extern "C" fn(*mut c_void, u8),
        /// Tell the admins that a server socket's client joined.
        pub admin_joined: extern "C" fn(*mut c_void),
        /// Tell the admins that a server socket's client quit.
        pub admin_quit: extern "C" fn(*mut c_void),
        /// Allocate the `NetworkClientInfo` of a server socket, with a `std::string` name and a company.
        pub allocate_info: extern "C" fn(*mut c_void, *mut c_void, u8),
        /// The socket's `authentication_handler`.
        pub auth:
            extern "C" fn(*mut c_void) -> *const crate::network_crypto::NetworkAuthenticationHandler,
        /// Create the `authentication_handler` for the game password and the authorized keys.
        pub auth_create: extern "C" fn(*mut c_void),
        /// `ci->client_id` of a live `NetworkClientInfo`.
        pub client_id: extern "C" fn(*const c_void) -> u32,
        /// `ci->client_name` of a live `NetworkClientInfo`, borrowed until the record changes.
        pub client_name: extern "C" fn(*const c_void) -> crate::services::ByteSpan,
        /// `ci->client_playas` of a live `NetworkClientInfo`.
        pub client_playas: extern "C" fn(*const c_void) -> u8,
        /// `ci->public_key` of a live `NetworkClientInfo`, borrowed until the record changes.
        pub client_public_key: extern "C" fn(*const c_void) -> crate::services::ByteSpan,
        /// `&_network_clients_connected`.
        pub clients_connected: *mut u8,
        /// Keep the peer's public key, and drop the authentication, whose encryption the socket
        /// now has.
        pub enable_encryption: extern "C" fn(*mut c_void, *const u8),
        /// `ServerNetworkGameSocketHandler::GetClientIP`, borrowed until the socket's address
        /// changes.
        pub get_client_ip: extern "C" fn(*mut c_void) -> crate::services::ByteSpan,
        /// `GetInfo()` of a live server socket.
        pub info: extern "C" fn(*mut c_void) -> *mut c_void,
        /// `GetInfo()->join_date` of a live server socket.
        pub join_date: extern "C" fn(*mut c_void) -> i32,
        /// Lock the `savegame` of a server socket, or return null while it has no packet.
        pub map_begin: extern "C" fn(*mut c_void) -> *mut PacketWriter,
        /// `WaitTillSaved()`, then make a new `savegame`.
        pub map_create: extern "C" fn(*mut c_void),
        /// `savegame->Destroy()`, then drop the `savegame`.
        pub map_destroy: extern "C" fn(*mut c_void),
        /// Unlock what `map_begin` returned.
        pub map_end: extern "C" fn(*mut PacketWriter),
        /// Move the first packet to the queue of the socket.
        pub map_enqueue: extern "C" fn(*mut PacketWriter),
        /// `PacketWriter::Finish()` of a counted reference to a `savegame`: 0 where the socket is
        /// closed. It runs on the thread `ottd:savegame`, like the other two that take one.
        pub map_finish: extern "C" fn(*mut c_void) -> u8,
        /// The first packet of the queue, which stays in it; null for an empty queue.
        pub map_front: extern "C" fn(*mut PacketWriter) -> *mut crate::network_tcp::Packet,
        /// Drop a counted reference to a `savegame`. The last one waits for `Destroy()`.
        pub map_release: extern "C" fn(*mut c_void),
        /// `PacketWriter::Write(buf)` of a counted reference to a `savegame`: 0 where the socket
        /// is closed.
        pub map_write: extern "C" fn(*mut c_void, crate::services::ByteSpan) -> u8,
        /// `ServerNetworkGameSocketHandler::GetPeerPublicKey`, borrowed until the socket's key
        /// changes.
        pub peer_public_key: extern "C" fn(*mut c_void) -> crate::services::ByteSpan,
        /// `SendClientInfo(info)` of a server socket.
        pub send_client_info: extern "C" fn(*mut c_void, *mut c_void) -> u8,
        /// `SendConfigUpdate()` of a server socket.
        pub send_config: extern "C" fn(*mut c_void) -> u8,
        /// `NetworkMakeClientNameUnique` of a `std::string`.
        pub unique_name: extern "C" fn(*mut c_void) -> bool,
        /// `NetworkIsValidClientName` of a `std::string`.
        pub valid_name: extern "C" fn(*mut c_void) -> bool,
    }
}

/// The map's end of a save: a counted reference to the `savegame` of a server socket.
struct MapWriter {
    s: &'static Services,
    /// A `std::shared_ptr<PacketWriter>` that C++ allocated for this value.
    writer: *mut c_void,
}

// SAFETY: The value alone owns its reference, and the `PacketWriter` behind it locks its mutex in
// every operation that the three slots call.
unsafe impl Send for MapWriter {}

/// The error of a write to a closed socket: we want to abort the saving.
fn lost_connection(written: u8) -> Result<(), SaveLoadError> {
    if written == 0 {
        return Err(SaveLoadError::new(STR_NETWORK_ERROR_LOSTCONNECTION, ""));
    }
    Ok(())
}

impl SaveFilter for MapWriter {
    fn write(&mut self, buf: &[u8]) -> Result<(), SaveLoadError> {
        lost_connection((self.s.map_write)(
            self.writer,
            crate::services::ByteSpan::of(buf),
        ))
    }

    fn finish(&mut self) -> Result<(), SaveLoadError> {
        lost_connection((self.s.map_finish)(self.writer))
    }
}

impl Drop for MapWriter {
    fn drop(&mut self) {
        (self.s.map_release)(self.writer);
    }
}

/// `SaveWithFilter(writer, true) == SL_OK` for the map of a server socket.
///
/// # Safety
/// `writer` is a `std::shared_ptr<PacketWriter>` that the caller gives up. `s` lives for the
/// process.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_save_map(
    s: &'static Services,
    writer: *mut c_void,
) -> u8 {
    let writer = Box::new(MapWriter { s, writer });
    u8::from(save_with_filter(writer, true) == SaveOrLoadResult::SL_OK)
}

/// A `NetworkClientInfo *` of the native pool, null when there is none: `NONE`, `GetInfo()` of a
/// live server socket or `NetworkClientInfo::GetByClientID`. Its readers dereference it as the
/// original's member accesses do.
///
/// # Safety
/// A reader's caller ensures the handle is not null and its record is live, as the original
/// does before the member access; a name or key borrow also requires that nothing renames the
/// client, changes its key or deletes it while the bytes are borrowed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ClientInfo(*mut c_void);

impl ClientInfo {
    /// No client: `nullptr`.
    pub(crate) const NONE: Self = Self(std::ptr::null_mut());

    /// A record the native pool's iteration returned, or null at its end.
    pub(crate) fn from_iteration(info: *mut c_void) -> Self {
        Self(info)
    }

    /// `cs->GetInfo()` of a live server socket.
    pub(crate) fn get_info(s: &Services, cs: *mut socket::GameSocket) -> Self {
        Self((s.info)(socket::server(cs)))
    }

    /// `NetworkClientInfo::GetByClientID(client_id)`.
    pub(crate) fn get_by_client_id(
        shared: &crate::services::Services,
        client_id: ClientID,
    ) -> Self {
        Self((shared.network_client_info)(client_id.to_underlying()))
    }

    pub(crate) fn is_null(self) -> bool {
        self.0.is_null()
    }

    /// The native record, for the services that take it.
    pub(crate) fn as_ptr(self) -> *mut c_void {
        self.0
    }

    /// `ci->client_id`.
    ///
    /// # Safety
    /// The handle is not null and its record is live.
    pub(crate) unsafe fn client_id(self, s: &Services) -> ClientID {
        ClientID::from_underlying((s.client_id)(self.0))
    }

    /// `ci->client_playas`.
    ///
    /// # Safety
    /// The handle is not null and its record is live.
    pub(crate) unsafe fn client_playas(self, s: &Services) -> CompanyID {
        CompanyID::from_base((s.client_playas)(self.0))
    }

    /// `ci->client_name`.
    ///
    /// # Safety
    /// The handle is not null, its record is live, and nothing renames or deletes the client
    /// while the returned bytes are borrowed.
    pub(crate) unsafe fn client_name<'a>(self, s: &Services) -> &'a [u8] {
        unsafe { (s.client_name)(self.0).bytes() }
    }

    /// `ci->public_key`.
    ///
    /// # Safety
    /// The handle is not null, its record is live, and nothing changes the key or deletes the
    /// client while the returned bytes are borrowed.
    pub(crate) unsafe fn public_key<'a>(self, s: &Services) -> &'a [u8] {
        // SAFETY: The type's contract: the record is live and its key unchanged while the bytes
        // are borrowed, so the span denotes them.
        unsafe { (s.client_public_key)(self.0).bytes() }
    }
}

/// `ServerNetworkGameSocketHandler::GetClientIP`: get the IP address/hostname of the
/// connected client.
///
/// # Safety
/// `cs` is a live server socket whose address does not change while the returned bytes are
/// borrowed.
pub(crate) unsafe fn get_client_ip<'a>(f: &FrameServices, cs: *mut socket::GameSocket) -> &'a [u8] {
    unsafe { (f.connection.get_client_ip)(socket::server(cs)).bytes() }
}

// Native sockets and their fields remain live until their original deferred-deletion point.

/// Reset 'lag' counters: `last_frame = last_frame_server = _frame_counter`.
pub(crate) fn reset_lag(socket: *mut socket::GameSocket) {
    let sync = socket::sync(socket);
    write_field!(sync, last_frame, crate::network_frame::frame_counter());
    write_field!(
        sync,
        last_frame_server,
        crate::network_frame::frame_counter()
    );
}

/// `CheckPauseHelper`: helper function for the pause checkers. If pause is true and the
/// current pause mode isn't set the game will be paused, if it it false
/// and the pause mode is set the game will be unpaused. In the other
/// cases nothing happens to the pause state.
/// `pause` is whether we'd like to pause and `pm` the mode which we would like to pause with.
fn check_pause_helper(pause: bool, pm: PauseMode) {
    if pause == crate::session::pause_mode().test(pm) {
        return;
    }

    crate::session::CmdPause { mode: pm, pause }.post(
        crate::strings_type::StringID::from_base(0),
        crate::network_command::CommandCallback::NONE,
    );
}

/// `NetworkCountActiveClients`: counts the number of active clients connected.
/// It has to be in `STATUS_ACTIVE` and not a spectator.
fn network_count_active_clients(f: &FrameServices) -> u32 {
    let s = f.connection;
    let mut count = 0_u32;

    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if server::status(client.socket) != ClientStatus::STATUS_ACTIVE {
            continue;
        }
        if !crate::company_base::is_valid_id(
            f.command.company.shared,
            crate::company_type::CompanyID::from_base(
                // SAFETY: An active client's socket has its client info, as the original assumes.
                unsafe { ClientInfo::get_info(s, client.socket).client_playas(s) }.base(),
            ),
        ) {
            continue;
        }
        count += 1;
    }

    count
}

/// `CheckMinActiveClients`: check if the minimum number of active clients has been reached and
/// pause or unpause the game as appropriate.
pub(crate) fn check_min_active_clients(session: &crate::session::Services, f: &FrameServices) {
    let settings = settings_client();
    let pause_mode = crate::session::pause_mode();
    if pause_mode.test(PauseMode::Error)
        || !(unsafe { &*(session.world)() }.dedicated)()
        || (settings.network.min_active_clients.get() == 0
            && !pause_mode.test(PauseMode::ActiveClients))
    {
        return;
    }
    check_pause_helper(
        network_count_active_clients(f) < u32::from(settings.network.min_active_clients.get()),
        PauseMode::ActiveClients,
    );
}

/// `NetworkHasJoiningClient`: whether one client is joining (but not authorizing).
fn network_has_joining_client(f: &FrameServices) -> bool {
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if server::status(client.socket) >= ClientStatus::STATUS_AUTHORIZED
            && server::status(client.socket) < ClientStatus::STATUS_ACTIVE
        {
            return true;
        }
    }

    false
}

/// `CheckPauseOnJoin`: check whether we should pause on join.
pub(crate) fn check_pause_on_join(_session: &crate::session::Services, f: &FrameServices) {
    let settings = settings_client();
    let pause_mode = crate::session::pause_mode();
    if pause_mode.test(PauseMode::Error)
        || (!settings.network.pause_on_join.get() && !pause_mode.test(PauseMode::Join))
    {
        return;
    }
    check_pause_helper(network_has_joining_client(f), PauseMode::Join);
}

/// `ServerNetworkGameSocketHandler::SendWelcome`: send the client a welcome message with some
/// basic information.
pub(crate) fn send_welcome(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    work: Actions,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendWelcome()",
        (f.dispatch.client_id)(socket)
    );

    /* Invalid packet when status is anything but STATUS_NEWGRFS_CHECK. */
    if server::status(socket) != ClientStatus::STATUS_NEWGRFS_CHECK {
        return close_connection(
            s,
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET,
            work,
        );
    }

    debug!(
        net,
        9,
        "client[{}] status = AUTHORIZED",
        (f.dispatch.client_id)(socket)
    );
    server::set_status(socket, ClientStatus::STATUS_AUTHORIZED);

    /* Reset 'lag' counters */
    reset_lag(socket);

    network_game_info::set_clients_on(network_game_info::clients_on().wrapping_add(1));

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_WELCOME);
    p.send_uint32((f.dispatch.client_id)(socket));
    packet_send(f, socket, &mut p);

    /* Transmit info about all the active clients */
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if client.socket != socket
            && server::status(client.socket) >= ClientStatus::STATUS_AUTHORIZED
        {
            (s.send_client_info)(
                socket::server(socket),
                (s.info)(socket::server(client.socket)),
            );
        }
    }
    /* Also send the info of the server */
    NetworkRecvStatus::from_underlying((s.send_client_info)(
        socket::server(socket),
        ClientInfo::get_by_client_id(f.command.company.shared, ClientID::CLIENT_ID_SERVER).0,
    ))
}

/// `ServerNetworkGameSocketHandler::SendWait`: tell the client that its put in a waiting queue.
pub(crate) fn send_wait(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendWait()",
        (f.dispatch.client_id)(socket)
    );

    let mut waiting = 1_u32; // current player getting the map counts as 1

    /* Count how many clients are waiting in the queue, in front of you! */
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if server::status(client.socket) != ClientStatus::STATUS_MAP_WAIT {
            continue;
        }
        if (s.join_date)(socket::server(client.socket)) < (s.join_date)(socket::server(socket))
            || ((s.join_date)(socket::server(client.socket))
                == (s.join_date)(socket::server(socket))
                && (f.dispatch.client_id)(client.socket) < (f.dispatch.client_id)(socket))
        {
            waiting += 1;
        }
    }

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_WAIT);
    #[allow(clippy::cast_possible_truncation)]
    p.send_uint8(waiting as u8);
    packet_send(f, socket, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::CheckNextClientToSendMap`.
pub(crate) fn check_next_client_to_send_map(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    ignore_cs: *mut socket::GameSocket,
    work: Actions,
) {
    debug!(
        net,
        9,
        "client[{}] CheckNextClientToSendMap()",
        (f.dispatch.client_id)(socket)
    );

    /* Find the best candidate for joining, i.e. the first joiner. */
    let mut best: *mut socket::GameSocket = std::ptr::null_mut();
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if ignore_cs == client.socket {
            continue;
        }

        if server::status(client.socket) == ClientStatus::STATUS_MAP_WAIT
            && (best.is_null()
                || (s.join_date)(socket::server(best))
                    > (s.join_date)(socket::server(client.socket))
                || ((s.join_date)(socket::server(best))
                    == (s.join_date)(socket::server(client.socket))
                    && (f.dispatch.client_id)(best) > (f.dispatch.client_id)(client.socket)))
        {
            best = client.socket;
        }
    }

    /* Is there someone else to join? */
    if !best.is_null() {
        /* Let the first start joining. */
        server::set_status(best, ClientStatus::STATUS_AUTHORIZED);
        send_map(s, f, best, work);
        if work.pending() {
            work.push(Resume::Waits(1));
            return;
        }

        /* And update the rest. */
        let mut cursor = 0;
        while let Some(client) = next_client(f.command, &mut cursor) {
            if server::status(client.socket) == ClientStatus::STATUS_MAP_WAIT {
                send_wait(s, f, client.socket);
            }
        }
    }
}

/// `CheckNextClientToSendMap`'s resumed "update the rest" loop, `count` times.
pub(crate) fn update_waiters(f: &FrameServices, count: usize) {
    for _ in 0..count {
        let mut cursor = 0;
        while let Some(client) = next_client(f.command, &mut cursor) {
            if server::status(client.socket) == ClientStatus::STATUS_MAP_WAIT {
                send_wait(f.connection, f, client.socket);
            }
        }
    }
}

/// `ServerNetworkGameSocketHandler::SendMap`: this sends the map to the client. The save runs
/// as a deferred action after the first packet, which then resumes in `map_transfer`.
pub(crate) fn send_map(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    if server::status(socket) < ClientStatus::STATUS_AUTHORIZED {
        /* Illegal call, return error and ignore the packet */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_AUTHORIZED,
            EMPTY_TEXT,
            work,
        );
    }

    if server::status(socket) == ClientStatus::STATUS_AUTHORIZED {
        debug!(
            net,
            9,
            "client[{}] SendMap(): first_packet",
            (f.dispatch.client_id)(socket)
        );

        (s.map_create)(socket::server(socket));

        /* Now send the _frame_counter and how many packets are coming */
        let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_MAP_BEGIN);
        p.send_uint32(crate::network_frame::frame_counter());
        packet_send(f, socket, &mut p);

        unsafe {
            crate::network_command::sync_command_queue(socket::outgoing(socket));
        };
        debug!(
            net,
            9,
            "client[{}] status = MAP",
            (f.dispatch.client_id)(socket)
        );
        server::set_status(socket, ClientStatus::STATUS_MAP);
        /* Mark the start of download */
        reset_lag(socket);

        /* Make a dump of the current game */
        work.save(socket);
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }

    map_transfer(f, socket, work);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `PacketWriter::TransferToNetworkQueue`: transfer all packets from here to the network's queue
/// while holding the lock on our mutex; its native mutex remains locked until `map_end`.
/// True iff the last packet of the map has been sent.
fn transfer_to_network_queue(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> bool {
    /* Unsafe check for the queue being empty or not. */
    let writer = (s.map_begin)(socket::server(socket));
    if writer.is_null() {
        return false;
    }

    let mut last_packet = false;
    loop {
        let packet = (s.map_front)(writer);
        if packet.is_null() {
            break;
        }
        let record = (f.tcp.packet_record)(packet);
        last_packet = PacketGameType::from_underlying(unsafe { packet::get_type(record) })
            == PacketGameType::PACKET_SERVER_MAP_DONE;
        unsafe {
            packet::prepare_to_send(record);
        }
        (s.map_enqueue)(writer);

        if last_packet {
            break;
        }
    }
    (s.map_end)(writer);

    last_packet
}

/// `ServerNetworkGameSocketHandler::SendMap`'s `STATUS_MAP` transfer step.
pub(crate) fn map_transfer(f: &FrameServices, socket: *mut socket::GameSocket, work: Actions) {
    let s = f.connection;
    if server::status(socket) == ClientStatus::STATUS_MAP && transfer_to_network_queue(s, f, socket)
    {
        debug!(
            net,
            9,
            "client[{}] SendMap(): last_packet",
            (f.dispatch.client_id)(socket)
        );

        /* Done reading, make sure saving is done as well */
        (s.map_destroy)(socket::server(socket));

        /* Set the status to DONE_MAP, no we will wait for the client
         *  to send it is ready (maybe that happens like never ;)) */
        debug!(
            net,
            9,
            "client[{}] status = DONE_MAP",
            (f.dispatch.client_id)(socket)
        );
        server::set_status(socket, ClientStatus::STATUS_DONE_MAP);

        check_next_client_to_send_map(s, f, socket, std::ptr::null_mut(), work);
    }
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_GETMAP`.
pub(crate) fn receive_getmap(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    /* The client was never joined.. so this is impossible, right?
     *  Ignore the packet, give the client a warning, and close the connection */
    if server::status(socket) < ClientStatus::STATUS_AUTHORIZED
        || crate::network_frame::socket_has_quit(socket)
    {
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_AUTHORIZED,
            EMPTY_TEXT,
            work,
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_GETMAP()",
        (f.dispatch.client_id)(socket)
    );

    /* Check if someone else is receiving the map */
    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if server::status(client.socket) == ClientStatus::STATUS_MAP {
            /* Tell the new client to wait */
            debug!(
                net,
                9,
                "client[{}] status = MAP_WAIT",
                (f.dispatch.client_id)(socket)
            );
            server::set_status(socket, ClientStatus::STATUS_MAP_WAIT);
            return send_wait(s, f, socket);
        }
    }

    /* We receive a request to upload the map.. give it to the client! */
    send_map(s, f, socket, work)
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_MAP_OK`.
pub(crate) fn receive_map_ok(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    /* Client has the map, now start syncing */
    if server::status(socket) == ClientStatus::STATUS_DONE_MAP
        && !crate::network_frame::socket_has_quit(socket)
    {
        debug!(
            net,
            9,
            "client[{}] Receive_CLIENT_MAP_OK()",
            (f.dispatch.client_id)(socket)
        );

        let client_name = // SAFETY: The entry's socket is live.
        unsafe { server::get_client_name(f, socket) };

        network_text_message(
            NetworkAction::NETWORK_ACTION_JOIN,
            CC_DEFAULT,
            false,
            &client_name,
            b"",
            StringParameterData::Integer(u64::from((f.dispatch.client_id)(socket))),
        );
        invalidate_window_data(
            WindowClass::WC_CLIENT_LIST,
            WindowNumber::from_base(0),
            0,
            false,
        );

        debug!(
            net,
            3,
            "[{}] Client #{} ({}) joined as {}",
            server::get_name(),
            (f.dispatch.client_id)(socket),
            Bytes(unsafe { get_client_ip(f, socket) }),
            Bytes(&client_name)
        );

        /* Mark the client as pre-active, and wait for an ACK
         *  so we know it is done loading and in sync with us */
        debug!(
            net,
            9,
            "client[{}] status = PRE_ACTIVE",
            (f.dispatch.client_id)(socket)
        );
        server::set_status(socket, ClientStatus::STATUS_PRE_ACTIVE);
        unsafe {
            crate::network_command::handle_command_queue(
                f.command,
                socket,
                socket::outgoing(socket),
            );
        };
        unsafe { crate::network_frame::send_frame(f, socket, socket::sync(socket)) };
        crate::network_frame::send_sync(f, socket);

        /* This is the frame the client receives
         *  we need it later on to make sure the client is not too slow */
        reset_lag(socket);

        let mut cursor = 0;
        while let Some(client) = next_client(f.command, &mut cursor) {
            if server::status(client.socket) >= ClientStatus::STATUS_AUTHORIZED {
                (s.send_client_info)(
                    socket::server(client.socket),
                    (s.info)(socket::server(socket)),
                );
                send_join(
                    f,
                    client.socket,
                    ClientID::from_underlying((f.dispatch.client_id)(socket)),
                );
            }
        }

        (s.admin_joined)(socket::server(socket));

        /* also update the new client with our max values */
        return NetworkRecvStatus::from_underlying((s.send_config)(socket::server(socket)));
    }

    /* Wrong status for this packet, give a warning to client, and close connection */
    send_error(
        s,
        f,
        socket,
        NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
        EMPTY_TEXT,
        work,
    )
}

/// `ServerNetworkGameSocketHandler::SendNewGRFCheck`: send the check for the `NewGRFs`.
pub(crate) fn send_newgrf_check(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    work: Actions,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendNewGRFCheck()",
        (f.dispatch.client_id)(socket)
    );

    /* Invalid packet when status is anything but STATUS_IDENTIFY. */
    if server::status(socket) != ClientStatus::STATUS_IDENTIFY {
        return close_connection(
            s,
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET,
            work,
        );
    }

    debug!(
        net,
        9,
        "client[{}] status = NEWGRFS_CHECK",
        (f.dispatch.client_id)(socket)
    );
    server::set_status(socket, ClientStatus::STATUS_NEWGRFS_CHECK);

    let configs = crate::newgrf_config::grfconfig();
    if crate::newgrf_config::list_len(configs) == 0 {
        /* There are no NewGRFs, so they're welcome. */
        return send_welcome(s, f, socket, work);
    }

    let mut p = unsafe {
        packet::new_outgoing(
            socket::base(socket),
            PacketGameType::PACKET_SERVER_CHECK_NEWGRFS.to_underlying(),
            crate::network_config::TCP_MTU,
        )
    };
    // SAFETY: The current configs are live while the server sends the check, which changes
    // none of them; each read ends with its statement.
    let is_static = |config: *const crate::newgrf_config::GRFConfig| unsafe {
        (*config)
            .flags
            .test(crate::newgrf_config::GRFConfigFlag::Static)
    };

    let mut grf_count = 0_u32;
    for cursor in 0..crate::newgrf_config::list_len(configs) {
        if !is_static(crate::newgrf_config::list_at(configs, cursor)) {
            grf_count += 1;
        }
    }
    #[allow(clippy::cast_possible_truncation)]
    p.send_uint8(grf_count as u8);

    for cursor in 0..crate::newgrf_config::list_len(configs) {
        let c = crate::newgrf_config::list_at(configs, cursor);
        if !is_static(c) {
            // SAFETY: As above; the borrow ends with the packet writes.
            crate::network_game_info::serialize_grf_identifier(&mut p, unsafe { &(*c).ident });
        }
    }

    packet_send(f, socket, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_NEWGRFS_CHECKED`.
pub(crate) fn receive_newgrfs_checked(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    if server::status(socket) != ClientStatus::STATUS_NEWGRFS_CHECK {
        /* Illegal call, return error and ignore the packet */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
            EMPTY_TEXT,
            work,
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_NEWGRFS_CHECKED()",
        (f.dispatch.client_id)(socket)
    );

    send_welcome(s, f, socket, work)
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_GAME_INFO`.
pub(crate) fn receive_game_info(
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_GAME_INFO()",
        (f.dispatch.client_id)(socket)
    );
    send_game_info(f, socket)
}

/// `ServerNetworkGameSocketHandler::SendGameInfo`: send the client information about the server.
#[expect(unsafe_code, reason = "a packet of a live socket")]
fn send_game_info(f: &FrameServices, socket: *mut socket::GameSocket) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendGameInfo()",
        (f.dispatch.client_id)(socket)
    );

    // SAFETY: The entry's socket is live, and its base outlives the packet.
    let mut p = unsafe {
        packet::new_outgoing(
            socket::base(socket),
            PacketGameType::PACKET_SERVER_GAME_INFO.to_underlying(),
            crate::network_config::TCP_MTU,
        )
    };
    network_game_info::serialize_current_network_game_info(f, &mut p, true);

    packet_send(f, socket, &mut p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// An empty `std::string_view` reason.
pub(crate) const EMPTY_TEXT: crate::services::ByteSpan = crate::services::ByteSpan {
    data: std::ptr::null(),
    size: 0,
};

/// `_network_client_id`: the identifier counter used to assign client identities.
static NETWORK_CLIENT_ID: crate::game_state::GameState<ClientID> =
    crate::game_state::GameState::new(ClientID::CLIENT_ID_FIRST);

/// `_network_client_id++` in the `ServerNetworkGameSocketHandler` constructor.
pub(crate) fn next_client_id() -> ClientID {
    // The native ClientID increment wraps without resetting when the server restarts.
    unsafe {
        let id = NETWORK_CLIENT_ID.get().read();
        let mut next = id;
        next.increment();
        NETWORK_CLIENT_ID.get().write(next);
        id
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_next_client_id() -> u32 {
    next_client_id().to_underlying()
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_JOIN`.
pub(crate) fn receive_join(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    p: *mut PacketState,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    if server::status(socket) != ClientStatus::STATUS_INACTIVE {
        /* Illegal call, return error and ignore the packet */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
            EMPTY_TEXT,
            work,
        );
    }

    if network_game_info::clients_on() >= settings_client().network.max_clients.get() {
        /* Turns out we are full. Inform the user about this. */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_FULL,
            EMPTY_TEXT,
            work,
        );
    }

    let client_revision =
        unsafe { packet_recv_text(p, crate::network_config::NETWORK_REVISION_LENGTH) };
    let newgrf_version = unsafe { packet::recv_uint32(p) };

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_JOIN(): client_revision={}, newgrf_version={}",
        (f.dispatch.client_id)(socket),
        Bytes(&client_revision),
        newgrf_version
    );

    /* Check if the client has revision control enabled */
    if !network_game_info::is_network_compatible_version(f.command.company.shared, &client_revision)
        || crate::rev::revision(f.command.company.shared).newgrf_version != newgrf_version
    {
        /* Different revisions!! */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_WRONG_REVISION,
            EMPTY_TEXT,
            work,
        );
    }

    crate::network_auth::send_auth_request(f, socket, work)
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_IDENTIFY`.
pub(crate) fn receive_identify(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    p: *mut PacketState,
    client_name: *mut c_void,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    if server::status(socket) != ClientStatus::STATUS_IDENTIFY {
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
            EMPTY_TEXT,
            work,
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_IDENTIFY()",
        (f.dispatch.client_id)(socket)
    );

    packet_recv_string(
        f,
        p,
        client_name,
        crate::network_config::NETWORK_CLIENT_NAME_LENGTH,
    );
    let mut playas = CompanyID::from_base(unsafe { packet::recv_uint8(p) });

    if crate::network_frame::socket_has_quit(socket) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT;
    }

    /* join another company does not affect these values */
    match playas {
        CompanyID::COMPANY_NEW_COMPANY => {
            // New company
            if crate::company_base::get_num_items(f.command.company)
                >= usize::from(settings_client().network.max_companies.get())
            {
                return send_error(
                    s,
                    f,
                    socket,
                    NetworkErrorCode::NETWORK_ERROR_FULL,
                    EMPTY_TEXT,
                    work,
                );
            }
        }
        CompanyID::COMPANY_SPECTATOR => {} // Spectator
        _ => {
            // Join another company (companies 1..MAX_COMPANIES (index 0..(MAX_COMPANIES-1)))
            if !crate::company_base::is_valid_human_id(f.command.company.shared, playas) {
                return send_error(
                    s,
                    f,
                    socket,
                    NetworkErrorCode::NETWORK_ERROR_COMPANY_MISMATCH,
                    EMPTY_TEXT,
                    work,
                );
            }

            let key = (s.peer_public_key)(socket::server(socket));
            let c = crate::company::CompanyRef::get(f.command.company.shared, playas);
            // SAFETY: The socket's live key, which nothing changes before the check returns.
            if !c.allow_list_contains(unsafe { key.bytes() }) {
                /* When we're not authorized, just bump us to a spectator. */
                playas = CompanyID::COMPANY_SPECTATOR;
            }
        }
    }

    if !(s.valid_name)(client_name) {
        /* An invalid client name was given. However, the client ensures the name
         * is valid before it is sent over the network, so something went horribly
         * wrong. This is probably someone trying to troll us. */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_INVALID_CLIENT_NAME,
            EMPTY_TEXT,
            work,
        );
    }

    if !(s.unique_name)(client_name) {
        // Change name if duplicate
        /* We could not create a name for this client */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NAME_IN_USE,
            EMPTY_TEXT,
            work,
        );
    }

    (s.allocate_info)(socket::server(socket), client_name, playas.base());

    /* Make sure companies to which people try to join are not autocleaned */
    let c = crate::company::finances_if_valid(f.command.company.finance, playas);
    if !c.is_null() {
        write_field!(c, months_empty, 0);
    }

    send_newgrf_check(s, f, socket, work)
}

/// `ServerNetworkGameSocketHandler::SendError`: send an error to the client, and close its
/// connection. `error` is the error to disconnect for; in case of kicking a client, `reason`
/// specifies the reason for kicking the client.
pub(crate) fn send_error(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    mut error: NetworkErrorCode,
    reason: crate::services::ByteSpan,
    work: Actions,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendError(): error={}",
        (f.dispatch.client_id)(socket),
        error.to_underlying()
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_ERROR);

    p.send_uint8(error.to_underlying());
    if reason.size != 0 {
        packet_send_string(&mut p, reason);
    }
    packet_send(f, socket, &mut p);

    let strid = get_network_error_msg(error);

    /* Only send when the current client was in game */
    if server::status(socket) >= ClientStatus::STATUS_AUTHORIZED {
        let client_name = // SAFETY: The entry's socket is live.
        unsafe { server::get_client_name(f, socket) };

        debug!(
            net,
            1,
            "'{}' made an error and has been disconnected: {}",
            Bytes(&client_name),
            Bytes(&get_string(strid, []))
        );

        if error == NetworkErrorCode::NETWORK_ERROR_KICKED && reason.size != 0 {
            network_text_message(
                NetworkAction::NETWORK_ACTION_KICKED,
                CC_DEFAULT,
                false,
                &client_name,
                // SAFETY: The caller's reason lives for this call.
                unsafe { reason.bytes() },
                StringParameterData::Integer(u64::from(strid.base())),
            );
        } else {
            network_text_message(
                NetworkAction::NETWORK_ACTION_LEAVE,
                CC_DEFAULT,
                false,
                &client_name,
                b"",
                StringParameterData::Integer(u64::from(strid.base())),
            );
        }

        let mut cursor = 0;
        while let Some(client) = next_client(f.command, &mut cursor) {
            if server::status(client.socket) >= ClientStatus::STATUS_AUTHORIZED
                && client.socket != socket
            {
                /* Some errors we filter to a more general error. Clients don't have to know the real
                 *  reason a joining failed. */
                if matches!(
                    error,
                    NetworkErrorCode::NETWORK_ERROR_NOT_AUTHORIZED
                        | NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED
                        | NetworkErrorCode::NETWORK_ERROR_WRONG_REVISION
                ) {
                    error = NetworkErrorCode::NETWORK_ERROR_ILLEGAL_PACKET;
                }
                send_error_quit(
                    f,
                    client.socket,
                    ClientID::from_underlying((f.dispatch.client_id)(socket)),
                    error,
                );
            }
        }

        (s.admin_error)(socket::server(socket), error.to_underlying());
    } else {
        debug!(
            net,
            1,
            "Client {} made an error and has been disconnected: {}",
            (f.dispatch.client_id)(socket),
            Bytes(&get_string(strid, []))
        );
    }

    /* The client made a mistake, so drop the connection now! */
    close_connection(
        s,
        f,
        socket,
        NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR,
        work,
    )
}

/// `ServerNetworkGameSocketHandler::SendError` for the native socket handler.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_send_error(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    error: u8,
    reason: crate::services::ByteSpan,
    work: Actions,
) -> u8 {
    work.network(f);
    send_error(
        s,
        f,
        socket,
        NetworkErrorCode::from_underlying(error),
        reason,
        work,
    )
    .to_underlying()
}

/// `ServerNetworkGameSocketHandler::SendErrorQuit`: tell the client another client quit with an
/// error. `client_id` is the client that quit and `errorno` the reason the client quit.
pub(crate) fn send_error_quit(
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    client_id: ClientID,
    errorno: NetworkErrorCode,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendErrorQuit(): client_id={}, errorno={}",
        (f.dispatch.client_id)(socket),
        client_id.to_underlying(),
        errorno.to_underlying()
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_ERROR_QUIT);

    p.send_uint32(client_id.to_underlying());
    p.send_uint8(errorno.to_underlying());

    packet_send(f, socket, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendQuit`: tell the client another client quit.
/// `client_id` is the client that quit.
pub(crate) fn send_quit(
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    client_id: ClientID,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendQuit(): client_id={}",
        (f.dispatch.client_id)(socket),
        client_id.to_underlying()
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_QUIT);

    p.send_uint32(client_id.to_underlying());

    packet_send(f, socket, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendJoin`: tell that a client joined.
/// `client_id` is the client that joined.
pub(crate) fn send_join(
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    client_id: ClientID,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendJoin(): client_id={}",
        (f.dispatch.client_id)(socket),
        client_id.to_underlying()
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_JOIN);

    p.send_uint32(client_id.to_underlying());

    packet_send(f, socket, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendShutdown`: tell the client we're shutting down.
pub(crate) fn send_shutdown(
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendShutdown()",
        (f.dispatch.client_id)(socket)
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_SHUTDOWN);
    packet_send(f, socket, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendNewGame`: tell the client we're starting a new game.
pub(crate) fn send_new_game(
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendNewGame()",
        (f.dispatch.client_id)(socket)
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_NEWGAME);
    packet_send(f, socket, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_ERROR`.
pub(crate) fn receive_error(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    p: *mut PacketState,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    /* This packets means a client noticed an error and is reporting this
     *  to us. Display the error and report it to the other clients */
    let errorno = NetworkErrorCode::from_underlying(unsafe { packet::recv_uint8(p) });

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_ERROR(): errorno={}",
        (f.dispatch.client_id)(socket),
        errorno.to_underlying()
    );

    /* The client was never joined.. thank the client for the packet, but ignore it */
    if server::status(socket) < ClientStatus::STATUS_DONE_MAP
        || crate::network_frame::socket_has_quit(socket)
    {
        return close_connection(
            s,
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
            work,
        );
    }

    let client_name = // SAFETY: The entry's socket is live.
        unsafe { server::get_client_name(f, socket) };
    let strid = get_network_error_msg(errorno);

    debug!(
        net,
        1,
        "'{}' reported an error and is closing its connection: {}",
        Bytes(&client_name),
        Bytes(&get_string(strid, []))
    );

    network_text_message(
        NetworkAction::NETWORK_ACTION_LEAVE,
        CC_DEFAULT,
        false,
        &client_name,
        b"",
        StringParameterData::Integer(u64::from(strid.base())),
    );

    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if server::status(client.socket) >= ClientStatus::STATUS_AUTHORIZED {
            send_error_quit(
                f,
                client.socket,
                ClientID::from_underlying((f.dispatch.client_id)(socket)),
                errorno,
            );
        }
    }

    (s.admin_error)(socket::server(socket), errorno.to_underlying());

    close_connection(
        s,
        f,
        socket,
        NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
        work,
    )
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_QUIT`.
pub(crate) fn receive_quit(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    /* The client was never joined.. thank the client for the packet, but ignore it */
    if server::status(socket) < ClientStatus::STATUS_DONE_MAP
        || crate::network_frame::socket_has_quit(socket)
    {
        return close_connection(
            s,
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
            work,
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_QUIT()",
        (f.dispatch.client_id)(socket)
    );

    /* The client wants to leave. Display this and report it to the other clients. */
    let client_name = // SAFETY: The entry's socket is live.
        unsafe { server::get_client_name(f, socket) };
    network_text_message(
        NetworkAction::NETWORK_ACTION_LEAVE,
        CC_DEFAULT,
        false,
        &client_name,
        b"",
        StringParameterData::Integer(u64::from(STR_NETWORK_MESSAGE_CLIENT_LEAVING.base())),
    );

    let mut cursor = 0;
    while let Some(client) = next_client(f.command, &mut cursor) {
        if server::status(client.socket) >= ClientStatus::STATUS_AUTHORIZED
            && client.socket != socket
        {
            send_quit(
                f,
                client.socket,
                ClientID::from_underlying((f.dispatch.client_id)(socket)),
            );
        }
    }

    (s.admin_quit)(socket::server(socket));

    close_connection(
        s,
        f,
        socket,
        NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
        work,
    )
}

/// `ServerNetworkGameSocketHandler::CloseConnection`.
pub(crate) fn close_connection(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    status: NetworkRecvStatus,
    work: Actions,
) -> NetworkRecvStatus {
    native_check!(status != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY);
    /*
     * Sending a message just before leaving the game calls cs->SendPackets.
     * This might invoke this function, which means that when we close the
     * connection after cs->SendPackets we will close an already closed
     * connection. This handles that case gracefully without having to make
     * that code any more complex or more aware of the validity of the socket.
     */
    if socket::pending(socket) || !(f.tcp.valid)(socket::tcp(socket)) {
        return status;
    }

    if status != NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT
        && status != NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
        && !crate::network_frame::socket_has_quit(socket)
        && server::status(socket) >= ClientStatus::STATUS_AUTHORIZED
    {
        /* We did not receive a leave message from this client... */
        let client_name = // SAFETY: The entry's socket is live.
        unsafe { server::get_client_name(f, socket) };

        network_text_message(
            NetworkAction::NETWORK_ACTION_LEAVE,
            CC_DEFAULT,
            false,
            &client_name,
            b"",
            StringParameterData::Integer(u64::from(
                STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST.base(),
            )),
        );

        /* Inform other clients of this... strange leaving ;) */
        let mut cursor = 0;
        while let Some(client) = next_client(f.command, &mut cursor) {
            if server::status(client.socket) >= ClientStatus::STATUS_AUTHORIZED
                && socket != client.socket
            {
                send_error_quit(
                    f,
                    client.socket,
                    ClientID::from_underlying((f.dispatch.client_id)(socket)),
                    NetworkErrorCode::NETWORK_ERROR_CONNECTION_LOST,
                );
            }
        }
    }

    /* If we were transferring a map to this client, stop the savegame creation
     * process and queue the next client to receive the map. */
    if server::status(socket) == ClientStatus::STATUS_MAP {
        /* Ensure the saving of the game is stopped too. */
        (s.map_destroy)(socket::server(socket));

        check_next_client_to_send_map(s, f, socket, socket, work);
        if work.pending() {
            work.push(Resume::CloseTail(socket, status));
            return status;
        }
    }

    close_tail(s, f, socket, status)
}

/// `ServerNetworkGameSocketHandler::CloseConnection` after the next map client is queued,
/// resumed after a deferred save.
pub(crate) fn close_tail(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    status: NetworkRecvStatus,
) -> NetworkRecvStatus {
    (s.admin_error)(
        socket::server(socket),
        NetworkErrorCode::NETWORK_ERROR_CONNECTION_LOST.to_underlying(),
    );
    debug!(
        net,
        3,
        "[{}] Client #{} closed connection",
        server::get_name(),
        (f.dispatch.client_id)(socket)
    );

    /* We just lost one client :( */
    if server::status(socket) >= ClientStatus::STATUS_AUTHORIZED {
        network_game_info::set_clients_on(network_game_info::clients_on().wrapping_sub(1));
    }
    unsafe {
        s.clients_connected
            .write(s.clients_connected.read().wrapping_sub(1));
    };

    socket::send_closing(f, socket);

    socket::defer(socket);

    status
}

/// `ServerNetworkGameSocketHandler::CloseConnection` entered from a socket handler.
pub(crate) fn server_close(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    status: NetworkRecvStatus,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(f);
    close_connection(s, f, socket, status, work)
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_server_close(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    result: u8,
    work: Actions,
) -> u8 {
    let status = NetworkRecvStatus::from_underlying(result);
    server_close(s, f, socket, status, work).to_underlying()
}

#[cfg(test)]
mod client_name_tests {
    use crate::network_socket::GameSocket;
    use crate::services::ByteSpan;
    use std::ffi::c_void;

    /// A named client's name, else `Client #<socket client_id>` for an empty name or a null
    /// info.
    #[test]
    fn get_client_name_falls_back_to_the_socket_client_id() {
        // The test sockets are tags: 1 has a named info, 2 an unnamed one and 3 none.
        extern "C" fn info(socket: *mut c_void) -> *mut c_void {
            match socket.addr() {
                1 => b"n\xE4me".as_ptr().cast_mut().cast(),
                2 => b"".as_ptr().cast_mut().cast(),
                _ => std::ptr::null_mut(),
            }
        }
        extern "C" fn client_name(ci: *const c_void) -> ByteSpan {
            let name: &[u8] = if ci == b"n\xE4me".as_ptr().cast() {
                b"n\xE4me"
            } else {
                b""
            };
            ByteSpan {
                data: name.as_ptr(),
                size: name.len(),
            }
        }
        extern "C" fn client_id(socket: *mut GameSocket) -> u32 {
            u32::try_from(crate::network_socket::server(socket).addr()).unwrap() + 40
        }
        const CONNECTION: crate::network_connection::Services =
            crate::network_connection::Services {
                client_name,
                info,
                ..crate::test_tables::NETWORK_CONNECTION
            };
        const DISPATCH: crate::network_dispatch::Services = crate::network_dispatch::Services {
            client_id,
            ..crate::test_tables::NETWORK_DISPATCH
        };
        let f = crate::network_frame::Services {
            connection: &CONNECTION,
            dispatch: &DISPATCH,
            ..crate::test_tables::NETWORK_FRAME
        };
        let name = |tag: usize| {
            let mut socket = GameSocket {
                base: std::ptr::null_mut(),
                game: std::ptr::null_mut(),
                incoming: std::ptr::null_mut(),
                last_packet_ns: 0,
                outgoing: std::ptr::null_mut(),
                pending: false,
                role: 0,
                server: std::ptr::without_provenance_mut(tag),
                status: 0,
                sync: std::ptr::null_mut(),
                tcp: std::ptr::null_mut(),
            };
            // SAFETY: The test socket lives for the call.
            unsafe { crate::network_server::get_client_name(&f, &raw mut socket) }
        };
        assert_eq!(name(1), b"n\xE4me");
        assert_eq!(name(2), b"Client #42");
        assert_eq!(name(3), b"Client #43");
    }
}
