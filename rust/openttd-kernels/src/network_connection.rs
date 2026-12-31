/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Server connection admission, handshake, map-transfer pacing, and teardown
//! (`src/network/network_server.cpp`, with coordinator hooks in
//! `src/network/network_coordinator.cpp`).
//!
//! Process-wide `NETWORK_CLIENT_ID: GameState<ClientID>` owns `_network_client_id`, wrapping on
//! increment without resetting across server restarts. The clients themselves are
//! `network_base.rs`'s records, and what the server says to them is `network_server.rs`'s.
//!
//! `Services` (`OpenTTDNetworkConnectionServices`, declared by `crate::abi::service_table!`) wraps
//! what the admins hear of the clients. The map is saved into `network_server::PacketWriter`, in
//! the middle of `send_map`; a save reaches the scripts, so no borrow of game state spans
//! `send_map` or a close.
//!
//! Calls are serialized by the game-state mutex. The contract of `network_socket.rs` covers every
//! pointer to a socket.
#![allow(unsafe_code, missing_docs)]
use crate::command::PostedCommand;
use crate::company_type::CompanyID;
use crate::console_type::CC_DEFAULT;
use crate::debug::{Bytes, SignedHex, debug};
use crate::error_func::user_error;
use crate::network_base::{ClientInfoRef, NetworkClientInfo};
use crate::network_frame::Services as FrameServices;
use crate::network_frame::{packet_new, packet_recv_text, packet_send, packet_send_string};
use crate::network_game_info;
use crate::network_internal::{MessageName, get_network_error_msg, network_text_message};
use crate::network_server::{self as server, ClientStatus};
use crate::network_socket as socket;
use crate::network_type::{ClientID, NetworkAction, NetworkErrorCode, NetworkRecvStatus};
use crate::openttd::PauseMode;
use crate::packet::{self, State as PacketState};
use crate::raw_field::write_field;
use crate::saveload::SaveOrLoadResult;
use crate::saveload::control::{save_with_filter, wait_till_saved};
use crate::services_assert::{native_assert, native_check};
use crate::settings_type::settings_client;
use crate::strings_func::get_string;
use crate::strings_type::StringParameterData;
use crate::table::strings::{
    STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST, STR_NETWORK_MESSAGE_CLIENT_LEAVING,
};
use crate::tcp_game::PacketGameType;
use crate::timer_game_common::{economy_date, economy_date_fract};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};

crate::abi::service_table! {
    fn abi_service_table;
    /// The admins' part in what happens to the server's clients.
    #[expect(clippy::struct_field_names, reason = "every call left is one of the admins'")]
    "OpenTTDNetworkConnectionServices" ["network_connection"] => pub struct Services {
        /// `NetworkAdminChat(action, desttype, client_id, msg, data, from_admin)`, with the
        /// message's bytes borrowed for the call.
        pub admin_chat: extern "C" fn(u8, u8, u32, crate::services::ByteSpan, i64, bool),
        /// `NetworkAdminClientUpdate(ci)`.
        pub admin_client_update: extern "C" fn(*const NetworkClientInfo),
        /// Tell the admins the error of the client with this ID.
        pub admin_error: extern "C" fn(u32, u8),
        /// Tell the admins that a server socket's client joined.
        pub admin_joined: extern "C" fn(*const server::ServerNetworkGameSocketHandler),
        /// Tell the admins that the client with this ID quit.
        pub admin_quit: extern "C" fn(u32),
        /// `NetworkAdminUpdate(freq)` of an `AdminUpdateFrequency`.
        pub admin_update: extern "C" fn(u8),
    }
}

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

/// `cs->GetInfo()` of a server socket whose client has identified itself.
fn client_info(cs: *mut socket::GameSocket) -> ClientInfoRef {
    socket::info(cs).expect("a client past its identification has its info")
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
    let mut count = 0_u32;

    for client in server::iterate() {
        if server::status(client) != ClientStatus::STATUS_ACTIVE {
            continue;
        }
        let ci = client_info(client);
        if !crate::company_base::is_valid_id(f.command.company.shared, ci.client_playas()) {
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
fn network_has_joining_client() -> bool {
    for client in server::iterate() {
        if server::status(client) >= ClientStatus::STATUS_AUTHORIZED
            && server::status(client) < ClientStatus::STATUS_ACTIVE
        {
            return true;
        }
    }

    false
}

/// `CheckPauseOnJoin`: check whether we should pause on join.
pub(crate) fn check_pause_on_join(_session: &crate::session::Services) {
    let settings = settings_client();
    let pause_mode = crate::session::pause_mode();
    if pause_mode.test(PauseMode::Error)
        || (!settings.network.pause_on_join.get() && !pause_mode.test(PauseMode::Join))
    {
        return;
    }
    check_pause_helper(network_has_joining_client(), PauseMode::Join);
}

/// `ServerNetworkGameSocketHandler::SendWelcome`: send the client a welcome message with some
/// basic information.
pub(crate) fn send_welcome(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendWelcome()",
        socket::client_id(socket).to_underlying()
    );

    /* Invalid packet when status is anything but STATUS_NEWGRFS_CHECK. */
    if server::status(socket) != ClientStatus::STATUS_NEWGRFS_CHECK {
        return close_connection(
            s,
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET,
        );
    }

    debug!(
        net,
        9,
        "client[{}] status = AUTHORIZED",
        socket::client_id(socket).to_underlying()
    );
    server::set_status(socket, ClientStatus::STATUS_AUTHORIZED);

    /* Reset 'lag' counters */
    reset_lag(socket);

    network_game_info::set_clients_on(network_game_info::clients_on().wrapping_add(1));

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_WELCOME);
    p.send_uint32(socket::client_id(socket).to_underlying());
    packet_send(socket, p);

    /* Transmit info about all the active clients */
    for client in server::iterate() {
        if client != socket && server::status(client) >= ClientStatus::STATUS_AUTHORIZED {
            server::send_client_info(socket, client_info(client));
        }
    }
    /* Also send the info of the server */
    let ci = ClientInfoRef::get_by_client_id(ClientID::CLIENT_ID_SERVER)
        .expect("a running server is one of its own clients");
    server::send_client_info(socket, ci)
}

/// `ServerNetworkGameSocketHandler::SendWait`: tell the client that its put in a waiting queue.
pub(crate) fn send_wait(socket: *mut socket::GameSocket) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendWait()",
        socket::client_id(socket).to_underlying()
    );

    let mut waiting = 1_u32; // current player getting the map counts as 1

    /* Count how many clients are waiting in the queue, in front of you! */
    for client in server::iterate() {
        if server::status(client) != ClientStatus::STATUS_MAP_WAIT {
            continue;
        }
        if client_info(client).join_date() < client_info(socket).join_date()
            || (client_info(client).join_date() == client_info(socket).join_date()
                && socket::client_id(client).to_underlying()
                    < socket::client_id(socket).to_underlying())
        {
            waiting += 1;
        }
    }

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_WAIT);
    #[allow(clippy::cast_possible_truncation)]
    p.send_uint8(waiting as u8);
    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::CheckNextClientToSendMap`.
pub(crate) fn check_next_client_to_send_map(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    ignore_cs: *mut socket::GameSocket,
) {
    debug!(
        net,
        9,
        "client[{}] CheckNextClientToSendMap()",
        socket::client_id(socket).to_underlying()
    );

    /* Find the best candidate for joining, i.e. the first joiner. */
    let mut best: *mut socket::GameSocket = std::ptr::null_mut();
    for client in server::iterate() {
        if ignore_cs == client {
            continue;
        }

        if server::status(client) == ClientStatus::STATUS_MAP_WAIT
            && (best.is_null()
                || client_info(best).join_date() > client_info(client).join_date()
                || (client_info(best).join_date() == client_info(client).join_date()
                    && socket::client_id(best).to_underlying()
                        > socket::client_id(client).to_underlying()))
        {
            best = client;
        }
    }

    /* Is there someone else to join? */
    if !best.is_null() {
        /* Let the first start joining. */
        server::set_status(best, ClientStatus::STATUS_AUTHORIZED);
        send_map(s, f, best);

        /* And update the rest. */
        for client in server::iterate() {
            if server::status(client) == ClientStatus::STATUS_MAP_WAIT {
                send_wait(client);
            }
        }
    }
}

/// `ServerNetworkGameSocketHandler::SendMap`: this sends the map to the client.
#[expect(unsafe_code, reason = "hands the save to the live socket")]
pub(crate) fn send_map(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    if server::status(socket) < ClientStatus::STATUS_AUTHORIZED {
        /* Illegal call, return error and ignore the packet */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_AUTHORIZED,
            EMPTY_TEXT,
        );
    }

    if server::status(socket) == ClientStatus::STATUS_AUTHORIZED {
        debug!(
            net,
            9,
            "client[{}] SendMap(): first_packet",
            socket::client_id(socket).to_underlying()
        );

        // The game thread is never the save thread.
        let _ = wait_till_saved();
        let savegame = server::create_savegame(socket);

        /* Now send the _frame_counter and how many packets are coming */
        let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_MAP_BEGIN);
        p.send_uint32(crate::network_frame::frame_counter());
        packet_send(socket, p);

        // SAFETY: The live socket's queue, which nothing else borrows meanwhile.
        unsafe {
            crate::network_command::sync_command_queue(server::outgoing(socket));
        };
        debug!(
            net,
            9,
            "client[{}] status = MAP",
            socket::client_id(socket).to_underlying()
        );
        server::set_status(socket, ClientStatus::STATUS_MAP);
        /* Mark the start of download */
        reset_lag(socket);

        /* Make a dump of the current game */
        if save_with_filter(Box::new(savegame), true) != SaveOrLoadResult::SL_OK {
            user_error(b"network savedump failed");
        }
    }

    if server::status(socket) == ClientStatus::STATUS_MAP
        && server::transfer_to_network_queue(socket)
    {
        debug!(
            net,
            9,
            "client[{}] SendMap(): last_packet",
            socket::client_id(socket).to_underlying()
        );

        /* Done reading, make sure saving is done as well */
        server::destroy_savegame(socket);

        /* Set the status to DONE_MAP, no we will wait for the client
         *  to send it is ready (maybe that happens like never ;)) */
        debug!(
            net,
            9,
            "client[{}] status = DONE_MAP",
            socket::client_id(socket).to_underlying()
        );
        server::set_status(socket, ClientStatus::STATUS_DONE_MAP);

        check_next_client_to_send_map(s, f, socket, std::ptr::null_mut());
    }
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_GETMAP`.
pub(crate) fn receive_getmap(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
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
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_GETMAP()",
        socket::client_id(socket).to_underlying()
    );

    /* Check if someone else is receiving the map */
    for client in server::iterate() {
        if server::status(client) == ClientStatus::STATUS_MAP {
            /* Tell the new client to wait */
            debug!(
                net,
                9,
                "client[{}] status = MAP_WAIT",
                socket::client_id(socket).to_underlying()
            );
            server::set_status(socket, ClientStatus::STATUS_MAP_WAIT);
            return send_wait(socket);
        }
    }

    /* We receive a request to upload the map.. give it to the client! */
    send_map(s, f, socket)
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_MAP_OK`.
#[expect(unsafe_code, reason = "reads the live socket and tells the admins")]
pub(crate) fn receive_map_ok(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    /* Client has the map, now start syncing */
    if server::status(socket) == ClientStatus::STATUS_DONE_MAP
        && !crate::network_frame::socket_has_quit(socket)
    {
        debug!(
            net,
            9,
            "client[{}] Receive_CLIENT_MAP_OK()",
            socket::client_id(socket).to_underlying()
        );

        let client_name = server::get_client_name(socket);

        network_text_message(
            NetworkAction::NETWORK_ACTION_JOIN,
            CC_DEFAULT,
            false,
            MessageName::Text(&client_name),
            b"",
            StringParameterData::Integer(u64::from(socket::client_id(socket).to_underlying())),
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
            socket::client_id(socket).to_underlying(),
            // SAFETY: The live socket; the text is used before anything changes its address.
            Bytes(unsafe { server::get_client_ip(socket) }),
            Bytes(&client_name)
        );

        /* Mark the client as pre-active, and wait for an ACK
         *  so we know it is done loading and in sync with us */
        debug!(
            net,
            9,
            "client[{}] status = PRE_ACTIVE",
            socket::client_id(socket).to_underlying()
        );
        server::set_status(socket, ClientStatus::STATUS_PRE_ACTIVE);
        // SAFETY: The live socket's queue, which nothing else borrows meanwhile.
        unsafe {
            crate::network_command::handle_command_queue(socket, server::outgoing(socket));
        };
        // SAFETY: The live socket and its counters.
        unsafe { crate::network_frame::send_frame(socket, socket::sync(socket)) };
        crate::network_frame::send_sync(socket);

        /* This is the frame the client receives
         *  we need it later on to make sure the client is not too slow */
        reset_lag(socket);

        for client in server::iterate() {
            if server::status(client) >= ClientStatus::STATUS_AUTHORIZED {
                server::send_client_info(client, client_info(socket));
                send_join(client, socket::client_id(socket));
            }
        }

        (s.admin_joined)(socket.cast());

        /* also update the new client with our max values */
        return server::send_config_update(socket);
    }

    /* Wrong status for this packet, give a warning to client, and close connection */
    send_error(
        s,
        f,
        socket,
        NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
        EMPTY_TEXT,
    )
}

/// `ServerNetworkGameSocketHandler::SendNewGRFCheck`: send the check for the `NewGRFs`.
#[expect(
    unsafe_code,
    reason = "reads the live configurations and writes the packet"
)]
pub(crate) fn send_newgrf_check(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendNewGRFCheck()",
        socket::client_id(socket).to_underlying()
    );

    /* Invalid packet when status is anything but STATUS_IDENTIFY. */
    if server::status(socket) != ClientStatus::STATUS_IDENTIFY {
        return close_connection(
            s,
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET,
        );
    }

    debug!(
        net,
        9,
        "client[{}] status = NEWGRFS_CHECK",
        socket::client_id(socket).to_underlying()
    );
    server::set_status(socket, ClientStatus::STATUS_NEWGRFS_CHECK);

    let configs = crate::newgrf_config::grfconfig();
    if crate::newgrf_config::list_len(configs) == 0 {
        /* There are no NewGRFs, so they're welcome. */
        return send_welcome(s, f, socket);
    }

    // SAFETY: The live socket, which outlives its packet.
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

    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_NEWGRFS_CHECKED`.
pub(crate) fn receive_newgrfs_checked(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    if server::status(socket) != ClientStatus::STATUS_NEWGRFS_CHECK {
        /* Illegal call, return error and ignore the packet */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
            EMPTY_TEXT,
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_NEWGRFS_CHECKED()",
        socket::client_id(socket).to_underlying()
    );

    send_welcome(s, f, socket)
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
        socket::client_id(socket).to_underlying()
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
        socket::client_id(socket).to_underlying()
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

    packet_send(socket, p);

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

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_JOIN`.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) fn receive_join(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if server::status(socket) != ClientStatus::STATUS_INACTIVE {
        /* Illegal call, return error and ignore the packet */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
            EMPTY_TEXT,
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
        );
    }

    let client_revision =
        // SAFETY: The live packet being handled.
        unsafe { packet_recv_text(p, crate::network_config::NETWORK_REVISION_LENGTH) };
    // SAFETY: The live packet being handled.
    let newgrf_version = unsafe { packet::recv_uint32(p) };

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_JOIN(): client_revision={}, newgrf_version={}",
        socket::client_id(socket).to_underlying(),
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
        );
    }

    crate::network_auth::send_auth_request(f, socket)
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_IDENTIFY`.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) fn receive_identify(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if server::status(socket) != ClientStatus::STATUS_IDENTIFY {
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NOT_EXPECTED,
            EMPTY_TEXT,
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_IDENTIFY()",
        socket::client_id(socket).to_underlying()
    );

    // SAFETY: The packet being handled is live.
    let mut client_name =
        unsafe { packet_recv_text(p, crate::network_config::NETWORK_CLIENT_NAME_LENGTH) };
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
                );
            }

            let c = crate::company::CompanyRef::get(f.command.company.shared, playas);
            // SAFETY: The socket's live key, which nothing changes before the check returns.
            if !c.allow_list_contains(unsafe { server::peer_public_key(socket) }) {
                /* When we're not authorized, just bump us to a spectator. */
                playas = CompanyID::COMPANY_SPECTATOR;
            }
        }
    }

    if !crate::network_client::network_is_valid_client_name(&client_name) {
        /* An invalid client name was given. However, the client ensures the name
         * is valid before it is sent over the network, so something went horribly
         * wrong. This is probably someone trying to troll us. */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_INVALID_CLIENT_NAME,
            EMPTY_TEXT,
        );
    }

    if !server::network_make_client_name_unique(&mut client_name) {
        // Change name if duplicate
        /* We could not create a name for this client */
        return send_error(
            s,
            f,
            socket,
            NetworkErrorCode::NETWORK_ERROR_NAME_IN_USE,
            EMPTY_TEXT,
        );
    }

    native_assert!(ClientInfoRef::can_allocate_item());
    let client_id = socket::client_id(socket);
    let ci = ClientInfoRef::allocate(client_id);
    socket::set_info(socket, ci);
    ci.set_join_date(economy_date());
    ci.set_client_name(client_name);
    ci.set_client_playas(playas);
    // SAFETY: The socket's live key, copied at once.
    ci.set_public_key(unsafe { server::peer_public_key(socket) }.to_vec());
    debug!(
        desync,
        1,
        "client: {:08x}; {:02x}; {:02x}; {:02x}",
        SignedHex(economy_date().base()),
        economy_date_fract(),
        ci.client_playas().base(),
        ci.index().base()
    );

    /* Make sure companies to which people try to join are not autocleaned */
    if let Some(c) = crate::company::CompanyRef::get_if_valid(f.command.company.finance, playas) {
        c.set_months_empty(0);
    }

    send_newgrf_check(s, f, socket)
}

/// `ServerNetworkGameSocketHandler::SendError`: send an error to the client, and close its
/// connection. `error` is the error to disconnect for; in case of kicking a client, `reason`
/// specifies the reason for kicking the client.
#[expect(unsafe_code, reason = "writes the packet")]
pub(crate) fn send_error(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    mut error: NetworkErrorCode,
    reason: crate::services::ByteSpan,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendError(): error={}",
        socket::client_id(socket).to_underlying(),
        error.to_underlying()
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_ERROR);

    p.send_uint8(error.to_underlying());
    if reason.size != 0 {
        packet_send_string(&mut p, reason);
    }
    packet_send(socket, p);

    let strid = get_network_error_msg(error);

    /* Only send when the current client was in game */
    if server::status(socket) >= ClientStatus::STATUS_AUTHORIZED {
        let client_name = server::get_client_name(socket);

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
                MessageName::Text(&client_name),
                // SAFETY: The caller's reason lives for this call.
                unsafe { reason.bytes() },
                StringParameterData::Integer(u64::from(strid.base())),
            );
        } else {
            network_text_message(
                NetworkAction::NETWORK_ACTION_LEAVE,
                CC_DEFAULT,
                false,
                MessageName::Text(&client_name),
                b"",
                StringParameterData::Integer(u64::from(strid.base())),
            );
        }

        for client in server::iterate() {
            if server::status(client) >= ClientStatus::STATUS_AUTHORIZED && client != socket {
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
                send_error_quit(client, socket::client_id(socket), error);
            }
        }

        (s.admin_error)(
            socket::client_id(socket).to_underlying(),
            error.to_underlying(),
        );
    } else {
        debug!(
            net,
            1,
            "Client {} made an error and has been disconnected: {}",
            socket::client_id(socket).to_underlying(),
            Bytes(&get_string(strid, []))
        );
    }

    /* The client made a mistake, so drop the connection now! */
    close_connection(
        s,
        f,
        socket,
        NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR,
    )
}

/// `ServerNetworkGameSocketHandler::SendErrorQuit`: tell the client another client quit with an
/// error. `client_id` is the client that quit and `errorno` the reason the client quit.
pub(crate) fn send_error_quit(
    socket: *mut socket::GameSocket,
    client_id: ClientID,
    errorno: NetworkErrorCode,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendErrorQuit(): client_id={}, errorno={}",
        socket::client_id(socket).to_underlying(),
        client_id.to_underlying(),
        errorno.to_underlying()
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_ERROR_QUIT);

    p.send_uint32(client_id.to_underlying());
    p.send_uint8(errorno.to_underlying());

    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendQuit`: tell the client another client quit.
/// `client_id` is the client that quit.
pub(crate) fn send_quit(socket: *mut socket::GameSocket, client_id: ClientID) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendQuit(): client_id={}",
        socket::client_id(socket).to_underlying(),
        client_id.to_underlying()
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_QUIT);

    p.send_uint32(client_id.to_underlying());

    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendJoin`: tell that a client joined.
/// `client_id` is the client that joined.
pub(crate) fn send_join(socket: *mut socket::GameSocket, client_id: ClientID) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendJoin(): client_id={}",
        socket::client_id(socket).to_underlying(),
        client_id.to_underlying()
    );

    let mut p = packet_new(socket, PacketGameType::PACKET_SERVER_JOIN);

    p.send_uint32(client_id.to_underlying());

    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendShutdown`: tell the client we're shutting down.
pub(crate) fn send_shutdown(socket: *mut socket::GameSocket) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendShutdown()",
        socket::client_id(socket).to_underlying()
    );

    let p = packet_new(socket, PacketGameType::PACKET_SERVER_SHUTDOWN);
    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::SendNewGame`: tell the client we're starting a new game.
pub(crate) fn send_new_game(socket: *mut socket::GameSocket) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "client[{}] SendNewGame()",
        socket::client_id(socket).to_underlying()
    );

    let p = packet_new(socket, PacketGameType::PACKET_SERVER_NEWGAME);
    packet_send(socket, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_ERROR`.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) fn receive_error(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    /* This packets means a client noticed an error and is reporting this
     *  to us. Display the error and report it to the other clients */
    // SAFETY: The live packet being handled.
    let errorno = NetworkErrorCode::from_underlying(unsafe { packet::recv_uint8(p) });

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_ERROR(): errorno={}",
        socket::client_id(socket).to_underlying(),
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
        );
    }

    let client_name = server::get_client_name(socket);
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
        MessageName::Text(&client_name),
        b"",
        StringParameterData::Integer(u64::from(strid.base())),
    );

    for client in server::iterate() {
        if server::status(client) >= ClientStatus::STATUS_AUTHORIZED {
            send_error_quit(client, socket::client_id(socket), errorno);
        }
    }

    (s.admin_error)(
        socket::client_id(socket).to_underlying(),
        errorno.to_underlying(),
    );

    close_connection(
        s,
        f,
        socket,
        NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
    )
}

/// `ServerNetworkGameSocketHandler::Receive_CLIENT_QUIT`.
pub(crate) fn receive_quit(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    /* The client was never joined.. thank the client for the packet, but ignore it */
    if server::status(socket) < ClientStatus::STATUS_DONE_MAP
        || crate::network_frame::socket_has_quit(socket)
    {
        return close_connection(
            s,
            f,
            socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
        );
    }

    debug!(
        net,
        9,
        "client[{}] Receive_CLIENT_QUIT()",
        socket::client_id(socket).to_underlying()
    );

    /* The client wants to leave. Display this and report it to the other clients. */
    let client_name = server::get_client_name(socket);
    network_text_message(
        NetworkAction::NETWORK_ACTION_LEAVE,
        CC_DEFAULT,
        false,
        MessageName::Text(&client_name),
        b"",
        StringParameterData::Integer(u64::from(STR_NETWORK_MESSAGE_CLIENT_LEAVING.base())),
    );

    for client in server::iterate() {
        if server::status(client) >= ClientStatus::STATUS_AUTHORIZED && client != socket {
            send_quit(client, socket::client_id(socket));
        }
    }

    (s.admin_quit)(socket::client_id(socket).to_underlying());

    close_connection(
        s,
        f,
        socket,
        NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
    )
}

/// `ServerNetworkGameSocketHandler::CloseConnection`.
pub(crate) fn close_connection(
    s: &Services,
    f: &FrameServices,
    socket: *mut socket::GameSocket,
    status: NetworkRecvStatus,
) -> NetworkRecvStatus {
    native_check!(status != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY);
    /*
     * Sending a message just before leaving the game calls cs->SendPackets.
     * This might invoke this function, which means that when we close the
     * connection after cs->SendPackets we will close an already closed
     * connection. This handles that case gracefully without having to make
     * that code any more complex or more aware of the validity of the socket.
     */
    if socket::pending(socket) || !crate::network_tcp::is_connected(socket::tcp(socket)) {
        return status;
    }

    if status != NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT
        && status != NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
        && !crate::network_frame::socket_has_quit(socket)
        && server::status(socket) >= ClientStatus::STATUS_AUTHORIZED
    {
        /* We did not receive a leave message from this client... */
        let client_name = server::get_client_name(socket);

        network_text_message(
            NetworkAction::NETWORK_ACTION_LEAVE,
            CC_DEFAULT,
            false,
            MessageName::Text(&client_name),
            b"",
            StringParameterData::Integer(u64::from(
                STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST.base(),
            )),
        );

        /* Inform other clients of this... strange leaving ;) */
        for client in server::iterate() {
            if server::status(client) >= ClientStatus::STATUS_AUTHORIZED && socket != client {
                send_error_quit(
                    client,
                    socket::client_id(socket),
                    NetworkErrorCode::NETWORK_ERROR_CONNECTION_LOST,
                );
            }
        }
    }

    /* If we were transferring a map to this client, stop the savegame creation
     * process and queue the next client to receive the map. */
    if server::status(socket) == ClientStatus::STATUS_MAP {
        /* Ensure the saving of the game is stopped too. */
        server::destroy_savegame(socket);

        check_next_client_to_send_map(s, f, socket, socket);
    }

    (s.admin_error)(
        socket::client_id(socket).to_underlying(),
        NetworkErrorCode::NETWORK_ERROR_CONNECTION_LOST.to_underlying(),
    );
    debug!(
        net,
        3,
        "[{}] Client #{} closed connection",
        server::get_name(),
        socket::client_id(socket).to_underlying()
    );

    /* We just lost one client :( */
    if server::status(socket) >= ClientStatus::STATUS_AUTHORIZED {
        network_game_info::set_clients_on(network_game_info::clients_on().wrapping_sub(1));
    }
    server::set_network_clients_connected(server::network_clients_connected().wrapping_sub(1));

    socket::send_closing(socket);

    socket::defer(socket);

    status
}

#[cfg(test)]
mod client_name_tests {
    use crate::company_type::CompanyID;
    use crate::network_base::testing;

    /// A named client's name, else `Client #<socket client_id>` for an empty name or a null
    /// info.
    #[test]
    fn get_client_name_falls_back_to_the_socket_client_id() {
        let name = |client_id: u32, info: Option<&[u8]>| {
            let socket = crate::network_server::testing::client(client_id);
            if let Some(name) = info {
                let ci = testing::client(client_id, name, CompanyID::COMPANY_SPECTATOR);
                crate::network_socket::set_info(socket, ci);
            }
            crate::network_server::get_client_name(socket)
        };
        assert_eq!(name(41, Some(b"n\xE4me")), b"n\xE4me");
        assert_eq!(name(42, Some(b"")), b"Client #42");
        assert_eq!(name(43, None), b"Client #43");
    }
}
