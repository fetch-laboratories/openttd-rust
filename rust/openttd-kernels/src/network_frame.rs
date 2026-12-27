/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NetworkGameLoop`, `NetworkServer_Tick`, `NetworkCalculateLag` and the frame, sync and ack
//! packets. The frame counters and sync seeds are process-wide state that C++ aliases in place;
//! each game socket shell holds its `SocketSync` record in place as a base subobject.
//! Packets and sockets stay native leaves; console messages print through `console_func`.
//! No borrow of either record survives a leaf: fields are read and written by raw place access.
//! `RANDOM_DEBUG` builds (`ENABLE_NETWORK_SYNC_EVERY_FRAME`, `NETWORK_SEND_DOUBLE_SEED`) are
//! developer-only and outside this owner.
#![allow(unsafe_code, missing_docs)]

use crate::console_func::iconsole_print;
use crate::console_type::CC_WARNING;
use crate::debug::{Bytes, SignedHex, debug};
use crate::game_state::GameState;
use crate::gfx_type::MILLISECONDS_PER_TICK;
use crate::network_action::{Actions, Resume};
use crate::network_client::ServerStatus;
use crate::network_command::next_client;
use crate::network_core;
use crate::network_internal::show_network_error;
use crate::network_server::{self as server, ClientStatus};
use crate::network_socket as socket;
use crate::network_type::{NetworkErrorCode, NetworkRecvStatus};
use crate::packet::{self, State as PacketState};
use crate::random_func;
use crate::raw_field::{read_field, write_field};
use crate::session::Frame;
use crate::settings_type::settings_client;
use crate::table::strings::STR_NETWORK_ERROR_DESYNC;
use crate::tcp_game::PacketGameType;
use crate::timer_game_common::{economy_date, economy_date_fract};
use crate::timer_game_economy::EconomyDate;
use crate::timer_game_tick::DAY_TICKS;
use std::ffi::c_void;

const NANOSECONDS_PER_MILLISECOND: i64 = 1_000_000;

crate::abi::shared_records! {
    fn abi_record;
    /// The frame globals of `network.cpp` and `network_client.cpp`.
    "OpenTTDNetworkFrameState" ["probe"] => pub struct NetworkFrameState {
        pub frame_counter_server: u32,
        pub frame_counter_max: u32,
        pub frame_counter: u32,
        pub last_sync_frame: u32,
        pub sync_seed_1: u32,
        pub sync_seed_2: u32,
        pub sync_frame: u32,
        /// `network_client.cpp`'s `last_ack_frame`.
        pub last_ack_frame: u32,
        pub network_first_time: bool,
    }
    /// Frame and lag fields of a game socket; the server-side fields are unused by the client.
    "OpenTTDNetworkSocketSync" ["probe"] => pub struct SocketSync {
        /// Server: bytes that may be received now.
        pub receive_limit: usize,
        pub last_frame: u32,
        pub last_frame_server: u32,
        /// Server: the last frame the right token came back.
        pub last_token_frame: u32,
        /// Server: whether the slow-client warning was printed.
        pub lag_test: u8,
        /// Server: the token sent and awaited; 0 requests a new one.
        pub last_token: u8,
        /// Client: the token to send back.
        pub token: u8,
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// Native leaves of the frame protocol; `game` is a `NetworkGameSocketHandler *`, `socket` a
    /// `NetworkClientSocket *`, and packets are `Packet *` owned until `packet_send`.
    "OpenTTDNetworkFrameServices" ["network_frame"] => pub struct Services {
        /// `ServerNetworkAdminSocketHandler::Receive()`; false when it threw.
        pub admins_receive: extern "C" fn(*mut crate::session::OpenTTDSessionFrame) -> bool,
        /// `ServerNetworkAdminSocketHandler::Send()`; false when it threw.
        pub admins_send: extern "C" fn(*mut crate::session::OpenTTDSessionFrame) -> bool,
        /// The Rust handler of a native authentication handler.
        pub auth_owner: extern "C" fn(*const crate::network_crypto::NetworkAuthenticationHandler) -> *mut crate::auth::OpenTTDAuthHandler,
        /// The client table.
        pub client: &'static crate::network_client::Services = &crate::network_client::Services::TEST_TABLE,
        /// `my_client` as a `NetworkGameSocketHandler *`.
        pub client_game: extern "C" fn() -> *mut socket::GameSocket,
        /// The network command table.
        pub command: &'static crate::network_command::Services = &crate::test_tables::NETWORK_COMMAND,
        /// The server connection table.
        pub connection: &'static crate::network_connection::Services = &crate::test_tables::NETWORK_CONNECTION,
        /// The packet dispatch table.
        pub dispatch: &'static crate::network_dispatch::Services = &crate::test_tables::NETWORK_DISPATCH,
        /// The network start and stop table.
        pub lifecycle: &'static crate::network_lifecycle::Services = &crate::network_lifecycle::Services::TEST_TABLE,
        /// `CloseConnection(status)`, returning the receive status.
        pub query_close: extern "C" fn(*mut c_void, u8) -> u8,
        /// The developer-only `DEBUG_DUMP_COMMANDS` replay.
        pub replay_commands: extern "C" fn(),
        /// Accept the connection `server_accept_next` found, under the given client ID.
        pub server_accept: extern "C" fn(*mut crate::session::OpenTTDSessionFrame, u32) -> bool,
        /// Whether another connection waits on the listener.
        pub server_accept_next: extern "C" fn(*mut crate::session::OpenTTDSessionFrame) -> socket::Poll,
        /// `NetworkClientSocket::SelectReceive`: whether any socket is ready.
        pub server_poll: extern "C" fn(*mut crate::session::OpenTTDSessionFrame) -> socket::Poll,
        /// Whether `SelectReceive` found this client readable; stores whether it is writable.
        pub server_poll_client: extern "C" fn(*mut crate::session::OpenTTDSessionFrame, *mut socket::GameSocket) -> bool,
        /// Release the frame's poll results.
        pub server_poll_end: extern "C" fn(*mut crate::session::OpenTTDSessionFrame),
        /// Delete a native socket handler.
        pub socket_delete: extern "C" fn(*mut c_void),
        /// The TCP table.
        pub tcp: &'static crate::network_tcp::Services = &crate::network_tcp::Services::TEST_TABLE,
    }
}

impl Services {
    /// `handler->GetRustHandler()`.
    pub(crate) fn auth_owner(
        &self,
        handler: *const crate::network_crypto::NetworkAuthenticationHandler,
    ) -> *mut crate::auth::Handler {
        (self.auth_owner)(handler).cast()
    }
}

pub(crate) fn socket_has_quit(game: *mut socket::GameSocket) -> bool {
    network_core::has_client_quit(socket::base(game))
}
pub(crate) fn packet_new(game: *mut socket::GameSocket, kind: PacketGameType) -> PacketState {
    unsafe {
        packet::new_outgoing(
            socket::base(game),
            kind.to_underlying(),
            crate::network_config::COMPAT_MTU,
        )
    }
}
pub(crate) fn packet_send(s: &Services, game: *mut socket::GameSocket, p: &mut PacketState) {
    unsafe {
        packet::prepare_to_send(p);
    }
    (s.tcp.packet_enqueue)(socket::tcp(game), p);
}
pub(crate) fn packet_send_string(p: &mut PacketState, text: crate::services::ByteSpan) {
    let bytes = unsafe { crate::utf8::borrow(text.data, text.size) };
    p.send_string(bytes);
}
/// `Packet::Recv_string(length)` with the default validation: at most `length - 1` bytes, up to the
/// first NUL.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads a live packet")]
pub(crate) unsafe fn packet_recv_text(p: *mut PacketState, length: usize) -> Vec<u8> {
    let mut text = Vec::new();
    // SAFETY: The caller's contract; the validated bytes do not come from `text`.
    unsafe {
        packet::recv_string_into(
            p,
            length,
            crate::string_type::StringValidationSettings::from_element(
                crate::string_type::StringValidationSetting::ReplaceWithQuestionMark,
            ),
            |bytes| text.extend_from_slice(bytes),
        );
    }
    text
}

static STATE: GameState<NetworkFrameState> = GameState::new(NetworkFrameState {
    frame_counter_server: 0,
    frame_counter_max: 0,
    frame_counter: 0,
    last_sync_frame: 0,
    sync_seed_1: 0,
    sync_seed_2: 0,
    sync_frame: 0,
    last_ack_frame: 0,
    network_first_time: false,
});

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_frame_storage() -> *mut NetworkFrameState {
    STATE.get()
}

macro_rules! state {
    ($field:ident) => {
        read_field!(STATE.get(), $field)
    };
    ($field:ident = $value:expr) => {
        write_field!(STATE.get(), $field, $value)
    };
}

pub(crate) fn frame_counter() -> u32 {
    state!(frame_counter)
}
pub(crate) fn frame_counter_max() -> u32 {
    state!(frame_counter_max)
}

/// `_random.state[index]`.
fn random_state(index: usize) -> u32 {
    random_func::random_state().state[index]
}

/// `NetworkCalculateLag`.
///
/// # Safety
/// `sync` is the live record of a server-side client socket.
pub(crate) unsafe fn calculate_lag(sync: *const SocketSync) -> u32 {
    let last_frame_server = read_field!(sync, last_frame_server);
    // The original stores the unsigned difference in an int, then returns it as uint.
    let mut lag = last_frame_server.wrapping_sub(read_field!(sync, last_frame));
    /* This client has missed their ACK packet after 1 DAY_TICKS..
     *  so we increase their lag for every frame that passes!
     * The packet can be out by a max of _net_frame_freq */
    let limit = last_frame_server
        .wrapping_add(DAY_TICKS as u32)
        .wrapping_add(u32::from(settings_client().network.frame_freq.get()));
    if limit < frame_counter() {
        lag = lag.wrapping_add(frame_counter().wrapping_sub(limit));
    }
    lag
}

/// `ServerNetworkGameSocketHandler::SendFrame`: tell the client that they may run to a
/// particular frame.
///
/// # Safety
/// `game` is a live server-side socket and `sync` its record.
pub(crate) unsafe fn send_frame(
    s: &Services,
    game: *mut socket::GameSocket,
    sync: *mut SocketSync,
) -> NetworkRecvStatus {
    let mut p = packet_new(game, PacketGameType::PACKET_SERVER_FRAME);
    p.send_uint32(frame_counter());
    p.send_uint32(frame_counter_max());

    /* If token equals 0, we need to make a new token and send that. */
    if read_field!(sync, last_token) == 0 {
        // The uint8_t store truncates, as the original's.
        #[allow(clippy::cast_possible_truncation)]
        let token = (random_func::interactive_random_range(u32::from(u8::MAX - 1)) + 1) as u8;
        write_field!(sync, last_token, token);
        p.send_uint8(read_field!(sync, last_token));
    }

    packet_send(s, game, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendSync`: request the client to sync.
pub(crate) fn send_sync(s: &Services, game: *mut socket::GameSocket) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendSync(), frame_counter={}, sync_seed_1={}",
        (s.dispatch.client_id)(game),
        frame_counter(),
        state!(sync_seed_1)
    );
    let mut p = packet_new(game, PacketGameType::PACKET_SERVER_SYNC);
    p.send_uint32(frame_counter());
    p.send_uint32(state!(sync_seed_1));
    packet_send(s, game, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_ACK`.
///
/// # Safety
/// `socket` is a live server-side record; `p` is the packet being handled.
pub(crate) unsafe fn receive_ack(
    session: &crate::session::Services,
    s: &Services,
    socket: *mut socket::GameSocket,
    p: *mut PacketState,
    session_frame: *mut Frame,
    work: Actions,
) -> NetworkRecvStatus {
    work.network(s);
    let sync = socket::sync(socket);
    if server::status(socket) < ClientStatus::STATUS_AUTHORIZED {
        /* Illegal call, return error and ignore the packet */
        return send_error(
            s,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_AUTHORIZED,
            work,
        );
    }

    let frame = unsafe { packet::recv_uint32(p) };
    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_ACK(): frame={}",
        (s.dispatch.client_id)(socket),
        frame
    );

    /* The client is trying to catch up with the server */
    if server::status(socket) == ClientStatus::STATUS_PRE_ACTIVE {
        /* The client is not yet caught up? */
        if frame.wrapping_add(DAY_TICKS as u32) < frame_counter() {
            return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
        }

        /* Now it is! Unpause the game */
        debug!(
            net,
            9,
            "client[{}] status = ACTIVE",
            (s.dispatch.client_id)(socket)
        );
        server::set_status(socket, ClientStatus::STATUS_ACTIVE);
        write_field!(sync, last_token_frame, frame_counter());

        /* Execute script for, e.g. MOTD */
        let exception = (session.console_exception)(session_frame);
        if crate::console_func::iconsole_cmd_exec(
            b"exec scripts/on_server_connect.scr 0",
            0,
            exception,
        )
        .is_err()
        {
            return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
        }
    }

    /* Get, and validate the token. */
    let token = unsafe { packet::recv_uint8(p) };
    if token == read_field!(sync, last_token) {
        /* We differentiate between last_token_frame and last_frame so the lag
         * test uses the actual lag of the client instead of the lag for getting
         * the token back and forth; after all, the token is only sent every
         * time we receive a PACKET_CLIENT_ACK, after which we will send a new
         * token to the client. If the lag would be one day, then we would not
         * be sending the new token soon enough for the new daily scheduled
         * PACKET_CLIENT_ACK. This would then register the lag of the client as
         * two days, even when it's only a single day. */
        write_field!(sync, last_token_frame, frame_counter());
        /* Request a new token. */
        write_field!(sync, last_token, 0);
    }

    /* The client received the frame, make note of it */
    write_field!(sync, last_frame, frame);
    /* With those 2 values we can calculate the lag realtime */
    write_field!(sync, last_frame_server, frame_counter());
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendAck`: send an acknowledgement from the server's ticks.
fn send_ack(s: &Services) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendAck()");
    let game = (s.client_game)();
    let mut p = packet_new(game, PacketGameType::PACKET_CLIENT_ACK);

    p.send_uint32(frame_counter());
    let sync = socket::sync((s.client_game)());
    p.send_uint8(read_field!(sync, token));
    packet_send(s, game, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_FRAME`.
///
/// # Safety
/// `sync` is the live client socket's record and `p` the packet being handled.
pub(crate) unsafe fn receive_frame(
    s: &Services,
    status: ServerStatus,
    sync: *mut SocketSync,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status != ServerStatus::STATUS_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    state!(frame_counter_server = unsafe { packet::recv_uint32(p) });
    state!(frame_counter_max = unsafe { packet::recv_uint32(p) });
    /* Receive the token. */
    if unsafe { packet::can_read(p, 1, false) } {
        write_field!(sync, token, unsafe { packet::recv_uint8(p) });
    }

    /* Let the server know that we received this frame correctly
     *  We do this only once per day, to save some bandwidth ;) */
    if !state!(network_first_time) && state!(last_ack_frame) < frame_counter() {
        state!(last_ack_frame = frame_counter().wrapping_add(DAY_TICKS as u32));
        debug!(net, 7, "Sent ACK at {}", frame_counter());
        send_ack(s);
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_SYNC`.
pub(crate) fn receive_sync(status: ServerStatus, p: *mut PacketState) -> NetworkRecvStatus {
    if status != ServerStatus::STATUS_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    state!(sync_frame = unsafe { packet::recv_uint32(p) });
    state!(sync_seed_1 = unsafe { packet::recv_uint32(p) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_SYNC(): sync_frame={}, sync_seed_1={}",
        state!(sync_frame),
        state!(sync_seed_1)
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `NetworkClient_Connected`'s reset of the client frame state.
pub(crate) fn client_connected() {
    state!(frame_counter = 0);
    state!(frame_counter_server = 0);
    state!(last_ack_frame = 0);
}
/// Reset all three map-transfer frame counters, in native assignment order.
pub(crate) fn map_begin(frame: u32) {
    state!(frame_counter_max = frame);
    state!(frame_counter_server = frame);
    state!(frame_counter = frame);
}

fn state_loop(session: &crate::session::Services, frame: *mut Frame) -> Result<(), ()> {
    if crate::session::state_game_loop(session, frame) {
        Ok(())
    } else {
        Err(())
    }
}

/// `NetworkInitialize`'s sync reset.
pub(crate) fn initialize() {
    state!(sync_frame = 0);
    state!(network_first_time = true);
}
/// `NetworkServerStart`'s counter reset.
pub(crate) fn server_started() {
    state!(frame_counter = 0);
    state!(frame_counter_server = 0);
    state!(frame_counter_max = 0);
    state!(last_sync_frame = 0);
}

/// `ClientNetworkGameSocketHandler::GameLoop`; `Ok(false)` when the client must stop.
fn client_game_loop(
    session: &crate::session::Services,
    s: &Services,
    frame: *mut Frame,
) -> Result<bool, ()> {
    state!(frame_counter = frame_counter().wrapping_add(1));

    crate::network_command::execute_local_command_queue(session, s.command);

    state_loop(session, frame)?;

    /* Check if we are in sync! */
    let sync_frame = state!(sync_frame);
    if sync_frame != 0 {
        if sync_frame == frame_counter() {
            if state!(sync_seed_1) != random_state(0) {
                show_network_error(STR_NETWORK_ERROR_DESYNC);
                debug!(
                    desync,
                    1,
                    "sync_err: {:08x}; {:02x}",
                    SignedHex(crate::timer_game_common::economy_date().base()),
                    crate::timer_game_common::economy_date_fract()
                );
                debug!(net, 0, "Sync error detected");
                crate::network_client::client_error(
                    s.client,
                    s,
                    (s.client_game)(),
                    NetworkRecvStatus::NETWORK_RECV_STATUS_DESYNC,
                );
                return Ok(false);
            }

            /* If this is the first time we have a sync-frame, we
             *   need to let the server know that we are ready and at the same
             *   frame as it is.. so we can start playing! */
            if state!(network_first_time) {
                state!(network_first_time = false);
                send_ack(s);
            }

            state!(sync_frame = 0);
        } else if sync_frame < frame_counter() {
            debug!(
                net,
                1,
                "Missed frame for sync-test: {} / {}",
                sync_frame,
                frame_counter()
            );
            state!(sync_frame = 0);
        }
    }

    Ok(true)
}

/// `ServerNetworkGameSocketHandler::SendError` with an empty reason.
fn send_error(
    s: &Services,
    socket: *mut socket::GameSocket,
    error: NetworkErrorCode,
    work: Actions,
) -> NetworkRecvStatus {
    crate::network_connection::send_error(
        s.connection,
        s,
        socket,
        error,
        crate::network_connection::EMPTY_TEXT,
        work,
    )
}

/// `NetworkServer_Tick`: this is called every tick if this is a `_network_server`.
fn server_tick(s: &Services, send_frame: bool, work: Actions) {
    let mut send_sync = false;

    if frame_counter()
        >= state!(last_sync_frame)
            .wrapping_add(u32::from(settings_client().network.sync_freq.get()))
    {
        state!(last_sync_frame = frame_counter());
        send_sync = true;
    }

    server_tick_clients(s, send_frame, send_sync, 0, work);
}

/// `NetworkServer_Tick`'s client loop from `cursor`, resumed after a deferred close.
#[allow(clippy::too_many_lines)]
pub(crate) fn server_tick_clients(
    s: &Services,
    send_frame: bool,
    send_sync: bool,
    mut cursor: usize,
    work: Actions,
) {
    /* Now we are done with the frame, inform the clients that they can
     *  do their frame! */
    while let Some(client) = next_client(s.command, &mut cursor) {
        let socket = client.socket;
        let game = socket;
        let sync = socket::sync(socket);
        let last_packet = socket::last_packet(socket);
        let status = server::status(socket);
        /* We allow a number of bytes per frame, but only to the burst amount
         * to be available for packet receiving at any particular time. */
        let limit = read_field!(sync, receive_limit)
            .wrapping_add(usize::from(settings_client().network.bytes_per_frame.get()))
            .min(usize::from(
                settings_client().network.bytes_per_frame_burst.get(),
            ));
        write_field!(sync, receive_limit, limit);

        /* Check if the speed of the client is what we can expect from a client */
        let lag = unsafe { calculate_lag(sync) };
        let within = |milliseconds: u32| {
            last_packet + i64::from(milliseconds) * NANOSECONDS_PER_MILLISECOND > (s.tcp.now)()
        };
        match status {
            ClientStatus::STATUS_ACTIVE => {
                if lag > u32::from(settings_client().network.max_lag_time.get()) {
                    /* Client did still not report in within the specified limit. */

                    if within(lag.wrapping_mul(MILLISECONDS_PER_TICK)) {
                        /* A packet was received in the last three game days, so the client is likely lagging behind. */
                        iconsole_print!(
                            CC_WARNING,
                            "Client #{} (IP: {}) is dropped because the client's game state is more than {} ticks behind.",
                            (s.dispatch.client_id)(socket),
                            Bytes(unsafe { crate::network_connection::get_client_ip(s, socket) }),
                            lag
                        );
                    } else {
                        /* No packet was received in the last three game days; sounds like a lost connection. */
                        iconsole_print!(
                            CC_WARNING,
                            "Client #{} (IP: {}) is dropped because the client did not respond for more than {} ticks.",
                            (s.dispatch.client_id)(socket),
                            Bytes(unsafe { crate::network_connection::get_client_ip(s, socket) }),
                            lag
                        );
                    }
                    send_error(
                        s,
                        socket,
                        NetworkErrorCode::NETWORK_ERROR_TIMEOUT_COMPUTER,
                        work,
                    );
                    if work.pending() {
                        work.push(Resume::ServerTick(cursor, send_frame, send_sync));
                        return;
                    }
                    continue;
                }

                /* Report once per time we detect the lag, and only when we
                 * received a packet in the last 2 seconds. If we
                 * did not receive a packet, then the client is not just
                 * slow, but the connection is likely severed. Mentioning
                 * frame_freq is not useful in this case. */
                if lag > DAY_TICKS as u32 && read_field!(sync, lag_test) == 0 && within(2000) {
                    iconsole_print!(
                        CC_WARNING,
                        "[{}] Client #{} is slow, try increasing [network.]frame_freq to a higher value!",
                        frame_counter(),
                        (s.dispatch.client_id)(socket)
                    );
                    write_field!(sync, lag_test, 1);
                }

                let token_age = read_field!(sync, last_frame_server)
                    .wrapping_sub(read_field!(sync, last_token_frame));
                if token_age >= u32::from(settings_client().network.max_lag_time.get()) {
                    /* This is a bad client! It didn't send the right token back within time. */
                    iconsole_print!(
                        CC_WARNING,
                        "Client #{} (IP: {}) is dropped because it fails to send valid acks.",
                        (s.dispatch.client_id)(socket),
                        Bytes(unsafe { crate::network_connection::get_client_ip(s, socket) })
                    );
                    send_error(
                        s,
                        socket,
                        NetworkErrorCode::NETWORK_ERROR_TIMEOUT_COMPUTER,
                        work,
                    );
                    if work.pending() {
                        work.push(Resume::ServerTick(cursor, send_frame, send_sync));
                        return;
                    }
                    continue;
                }
            }

            ClientStatus::STATUS_INACTIVE
            | ClientStatus::STATUS_IDENTIFY
            | ClientStatus::STATUS_NEWGRFS_CHECK
            | ClientStatus::STATUS_AUTHORIZED => {
                /* NewGRF check and authorized states should be handled almost instantly.
                 * So give them some lee-way, likewise for the query with inactive. */
                if lag > u32::from(settings_client().network.max_init_time.get()) {
                    iconsole_print!(
                        CC_WARNING,
                        "Client #{} (IP: {}) is dropped because it took longer than {} ticks to start the joining process.",
                        (s.dispatch.client_id)(socket),
                        Bytes(unsafe { crate::network_connection::get_client_ip(s, socket) }),
                        settings_client().network.max_init_time.get()
                    );
                    send_error(
                        s,
                        socket,
                        NetworkErrorCode::NETWORK_ERROR_TIMEOUT_COMPUTER,
                        work,
                    );
                    if work.pending() {
                        work.push(Resume::ServerTick(cursor, send_frame, send_sync));
                        return;
                    }
                    continue;
                }
            }

            ClientStatus::STATUS_MAP_WAIT => {
                /* Send every two seconds a packet to the client, to make sure
                 * it knows the server is still there; just someone else is
                 * still receiving the map. */
                if (s.tcp.now)() > last_packet + 2000 * NANOSECONDS_PER_MILLISECOND {
                    crate::network_connection::send_wait(s, socket);
                    /* We need to reset the timer, as otherwise we will be
                     * spamming the client. Strictly speaking this variable
                     * tracks when we last received a packet from the client,
                     * but as it is waiting, it will not send us any till we
                     * start sending them data. */
                    socket::set_last_packet(socket, (s.tcp.now)());
                }
            }

            ClientStatus::STATUS_MAP => {
                /* Downloading the map... this is the amount of time since starting the saving. */
                if lag > u32::from(settings_client().network.max_download_time.get()) {
                    iconsole_print!(
                        CC_WARNING,
                        "Client #{} (IP: {}) is dropped because it took longer than {} ticks to download the map.",
                        (s.dispatch.client_id)(socket),
                        Bytes(unsafe { crate::network_connection::get_client_ip(s, socket) }),
                        settings_client().network.max_download_time.get()
                    );
                    send_error(s, socket, NetworkErrorCode::NETWORK_ERROR_TIMEOUT_MAP, work);
                    if work.pending() {
                        work.push(Resume::ServerTick(cursor, send_frame, send_sync));
                        return;
                    }
                    continue;
                }
            }

            ClientStatus::STATUS_DONE_MAP | ClientStatus::STATUS_PRE_ACTIVE => {
                /* The map has been sent, so this is for loading the map and syncing up. */
                if lag > u32::from(settings_client().network.max_join_time.get()) {
                    iconsole_print!(
                        CC_WARNING,
                        "Client #{} (IP: {}) is dropped because it took longer than {} ticks to join.",
                        (s.dispatch.client_id)(socket),
                        Bytes(unsafe { crate::network_connection::get_client_ip(s, socket) }),
                        settings_client().network.max_join_time.get()
                    );
                    send_error(
                        s,
                        socket,
                        NetworkErrorCode::NETWORK_ERROR_TIMEOUT_JOIN,
                        work,
                    );
                    if work.pending() {
                        work.push(Resume::ServerTick(cursor, send_frame, send_sync));
                        return;
                    }
                    continue;
                }
            }

            ClientStatus::STATUS_AUTH_GAME => {
                /* These don't block? */
                if lag > u32::from(settings_client().network.max_password_time.get()) {
                    iconsole_print!(
                        CC_WARNING,
                        "Client #{} (IP: {}) is dropped because it took longer than {} ticks to enter the password.",
                        (s.dispatch.client_id)(socket),
                        Bytes(unsafe { crate::network_connection::get_client_ip(s, socket) }),
                        settings_client().network.max_password_time.get()
                    );
                    send_error(
                        s,
                        socket,
                        NetworkErrorCode::NETWORK_ERROR_TIMEOUT_PASSWORD,
                        work,
                    );
                    if work.pending() {
                        work.push(Resume::ServerTick(cursor, send_frame, send_sync));
                        return;
                    }
                    continue;
                }
            }

            ClientStatus::STATUS_END => {
                /* Bad server/code. */
                crate::services_assert::not_reached();
            }

            // A value outside the enumeration matches no case of the original switch.
            _ => {}
        }

        if status >= ClientStatus::STATUS_PRE_ACTIVE {
            /* Check if we can send command, and if we have anything in the queue */
            unsafe {
                crate::network_command::handle_command_queue(
                    s.command,
                    socket,
                    socket::outgoing(client.socket),
                );
            }

            /* Send an updated _frame_counter_max to the client */
            if send_frame {
                unsafe { self::send_frame(s, game, sync) };
            }

            /* Send a sync-check packet */
            if send_sync {
                self::send_sync(s, game);
            }
        }
    }
}

/// `NetworkGameLoop`, entered from the session loop while networking.
pub(crate) fn game_loop(
    session: &crate::session::Services,
    s: &Services,
    frame: *mut Frame,
    work: Actions,
) -> Result<(), ()> {
    if !(unsafe { &*session.company }.finance.networking)() {
        return Ok(());
    }
    let result = socket::receive_all(session, s, frame, work);
    if work.pending() {
        work.push(Resume::FrameReceived);
        return Err(());
    }
    game_loop_received(session, s, frame, result?, work)
}

/// `last_log` of `NetworkSyncLog`.
static LAST_LOG: GameState<EconomyDate> = GameState::new(EconomyDate::from_base(0));

/// `NetworkSyncLog`: log the sync state to check for in-syncedness of replays.
#[expect(unsafe_code, reason = "a load and a store of the serialized static")]
fn network_sync_log() {
    let date = economy_date();
    if economy_date_fract() == 0 {
        /* We don't want to log multiple times if paused. */
        // SAFETY: The game-state mutex serializes the static.
        if unsafe { LAST_LOG.get().read() } != date {
            debug!(
                desync,
                1,
                "sync: {:08x}; {:02x}; {:08x}; {:08x}",
                SignedHex(date.base()),
                economy_date_fract(),
                random_state(0),
                random_state(1)
            );
            // SAFETY: As above.
            unsafe { LAST_LOG.get().write(date) };
        }
    }
}

/// `NetworkGameLoop` after `NetworkReceive`, resumed after a deferred close.
pub(crate) fn game_loop_received(
    session: &crate::session::Services,
    s: &Services,
    frame: *mut Frame,
    received: bool,
    work: Actions,
) -> Result<(), ()> {
    if !received {
        return Ok(());
    }

    if (s.command.company.network_server)() {
        /* Log the sync state to check for in-syncedness of replays. */
        network_sync_log();
        (s.replay_commands)();

        if frame_counter() >= frame_counter_max() {
            /* Only check for active clients just before we're going to send out
             * the commands so we don't send multiple pause/unpause commands when
             * the frame_freq is more than 1 tick. Same with distributing commands. */
            crate::network_connection::check_pause_on_join(session, s);
            crate::network_connection::check_min_active_clients(session, s);
            crate::network_command::distribute_commands(s.command);
        }

        let mut send_frame = false;

        /* We first increase the _frame_counter */
        state!(frame_counter = frame_counter().wrapping_add(1));
        /* Update max-frame-counter */
        if frame_counter() > frame_counter_max() {
            state!(
                frame_counter_max = frame_counter()
                    .wrapping_add(u32::from(settings_client().network.frame_freq.get()))
            );
            send_frame = true;
        }

        crate::network_command::execute_local_command_queue(session, s.command);

        /* Then we make the frame */
        state_loop(session, frame)?;

        state!(sync_seed_1 = random_state(0));

        server_tick(s, send_frame, work);
        if work.pending() {
            work.push(Resume::FrameSend);
            return Err(());
        }
    } else {
        /* Client */

        /* Make sure we are at the frame were the server is (quick-frames) */
        if state!(frame_counter_server) > frame_counter() {
            /* Run a number of frames; when things go bad, get out. */
            while state!(frame_counter_server) > frame_counter() {
                if !client_game_loop(session, s, frame)? {
                    return Ok(());
                }
            }
        } else {
            /* Else, keep on going till _frame_counter_max */
            if frame_counter_max() > frame_counter() {
                /* Run one frame; if things went bad, get out. */
                if !client_game_loop(session, s, frame)? {
                    return Ok(());
                }
            }
        }
    }

    send(s, frame, work)
}

/// `NetworkSend`.
pub(crate) fn send(s: &Services, frame: *mut Frame, work: Actions) -> Result<(), ()> {
    socket::send_all(s, frame, work)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timer_game_common::{set_economy_date, set_economy_date_fract};

    /// `NetworkSyncLog` writes one line at the start of each day, also where a pause stops the
    /// clock there, and none during the day.
    #[test]
    fn a_day_is_logged_once() {
        crate::debug::tests::take();
        let logged = |date, fract| {
            set_economy_date(EconomyDate::from_base(date));
            set_economy_date_fract(fract);
            network_sync_log();
            crate::debug::tests::take()
                .into_iter()
                .map(|(_, _, line)| String::from_utf8(line).unwrap())
                .collect::<Vec<_>>()
        };
        let line = |date: &str| {
            let (first, second) = (random_state(0), random_state(1));
            vec![format!("sync: {date}; 00; {first:08x}; {second:08x}")]
        };
        assert_eq!(logged(0x000a_bcde, 0), line("000abcde"));
        assert_eq!(logged(0x000a_bcde, 0), [""; 0]);
        assert_eq!(logged(0x000a_bcdf, 1), [""; 0]);
        assert_eq!(logged(0x000a_bcdf, 0), line("000abcdf"));
    }
}
