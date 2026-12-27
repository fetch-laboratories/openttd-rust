/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Session connect, start, reboot and disconnect orchestration. Native pools,
//! admin/coordinator protocols, authentication and presentation remain named native operations.
//! All scalar pointers address canonical native fields. Reconnect constructs native strings in
//! call-local u64 arrays whose size/alignment is checked natively; no state borrow spans a leaf.
#![allow(unsafe_code, missing_docs)]
use crate::address::ServerAddress;
use crate::company_type::CompanyID;
use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::http;
use crate::industrytype::NativeVec;
use crate::network_action::{Actions, Resume};
use crate::network_base::ClientInfoRef;
use crate::network_command::next_client;
use crate::network_config::NETWORK_DEFAULT_PORT;
use crate::network_core;
use crate::network_frame::Services as FrameServices;
use crate::network_game_info;
use crate::network_socket as socket;
use crate::network_type::{ClientID, NetworkRecvStatus, ServerGameType};
use crate::network_udp::{network_udp_close, network_udp_initialize, network_udp_server_listen};
use crate::openttd::{GameMode, SwitchMode};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::session::Services as SessionServices;
use crate::settings_type::settings_client;
use crate::string_services::append;
use crate::table::strings::{STR_NETWORK_ERROR_BAD_SERVER_NAME, STR_SV_UNNAMED};
use std::ffi::c_void;
crate::abi::service_table! {
    fn abi_service_table;
    /// Native leaves of the session's connection and server lifecycle. A native string is a
    /// `std::string *`.
    "OpenTTDNetworkLifecycleServices" ["network_lifecycle"] => pub struct Services {
        /// `as->CloseConnection(true)` of every admin socket.
        pub admins_close: extern "C" fn(),
        /// `SendNewGame()` and `SendPackets()` of every active admin.
        pub admins_newgame: extern "C" fn(),
        /// `SendShutdown()` and `SendPackets()` of every active admin.
        pub admins_shutdown: extern "C" fn(),
        /// `ServerNetworkAdminSocketHandler::WelcomeAll()`.
        pub admins_welcome: extern "C" fn(),
        /// `NetworkAuthenticationClientHandler::EnsureValidSecretKeyAndUpdatePublicKey` of the
        /// settings' key pair.
        pub auth_client_key: extern "C" fn(),
        /// `ServerNetworkAdminSocketHandler::CloseListeners()`.
        pub close_admin_listeners: extern "C" fn(),
        /// `ServerNetworkGameSocketHandler::CloseListeners()`.
        pub close_client_listeners: extern "C" fn(),
        /// The frame's native string for the password of a reconnect, or for its resolved
        /// connection string.
        pub connect_text_begin: extern "C" fn(*mut crate::session::OpenTTDSessionFrame, bool) -> *mut c_void,
        /// Destroy both strings of `connect_text_begin`.
        pub connect_text_end: extern "C" fn(*mut crate::session::OpenTTDSessionFrame),
        /// `_network_coordinator_client.CloseAllConnections()`.
        pub coordinator_close_client: extern "C" fn(),
        /// `_network_coordinator_client.CloseConnection()`.
        pub coordinator_close_server: extern "C" fn(),
        /// `_network_coordinator_client.Register()`.
        pub coordinator_register: extern "C" fn(),
        /// `InitializeNetworkPools(close_admins)`.
        pub initialize_pools: extern "C" fn(bool),
        /// `_network_join.connection_string`.
        pub join_connection: extern "C" fn() -> ByteSpan,
        /// `ServerNetworkAdminSocketHandler::Listen(port)`.
        pub listen_admins: extern "C" fn(u16) -> bool,
        /// `ServerNetworkGameSocketHandler::Listen(port)`.
        pub listen_clients: extern "C" fn(u16) -> bool,
        /// Fill `_network_join` from the resolved connection string, the company and the password.
        pub set_join_info: extern "C" fn(*mut c_void, u8, *const c_void),
        /// `_network_server = value`.
        pub set_network_server: extern "C" fn(bool),
        /// `_networking = value`.
        pub set_networking: extern "C" fn(bool),
    }
}

/// `_network_available`: is network mode available? C++ reads it by this name.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_available")]
static NETWORK_AVAILABLE: GameState<bool> = GameState::new(false);

/// `_network_available`.
#[expect(unsafe_code, reason = "a load of a process-wide static")]
pub(crate) fn network_available() -> bool {
    // SAFETY: The game-state mutex serializes the static; one load.
    unsafe { *NETWORK_AVAILABLE.get() }
}

/// `_network_available = available`.
#[expect(unsafe_code, reason = "a store of a process-wide static")]
fn set_network_available(available: bool) {
    // SAFETY: As `network_available`; one store.
    unsafe { *NETWORK_AVAILABLE.get() = available };
}

/// `NetworkStartUp`: this tries to launch the network for a given OS.
pub(crate) fn start_up(s: &Services, f: &FrameServices) {
    debug!(net, 3, "Starting network");

    /* Network is available */
    set_network_available(network_core::network_core_initialize());
    crate::console::services().clear_network_dedicated();

    network_game_info::reset_network_game_info();

    initialize(s, f, true);
    network_udp_initialize();
    debug!(net, 3, "Network online, multiplayer available");
    crate::host::find_broadcast_ips();
    http::network_http_initialize(network_game_info::get_network_revision_string(
        f.command.company.shared,
    ));
}

/// `NetworkShutDown`: this shuts the network down.
pub(crate) fn shut_down(s: &Services, f: &FrameServices, work: Actions) {
    disconnect(s, f, true, work);
    if work.pending() {
        work.push(Resume::ShutDownEnd);
        return;
    }
    shut_down_end();
}

/// `NetworkShutDown` after its disconnect.
pub(crate) fn shut_down_end() {
    http::network_http_uninitialize();
    network_udp_close();

    debug!(net, 3, "Shutting down network");

    set_network_available(false);

    network_core::network_core_shutdown();
}

/// `NetworkClose`: close current connections. `close_admins` says whether the admin
/// connections have to be closed as well.
pub(crate) fn close(s: &Services, f: &FrameServices, close_admins: bool, work: Actions) {
    work.network(f);
    if (f.command.company.network_server)() {
        if close_admins {
            (s.admins_close)();
        }
        close_clients(s, f, close_admins, 0, work);
        return;
    }
    close_client(s, f);
    close_end(s, f, close_admins);
}

/// `NetworkClose`'s server branch from the client sockets on, resumable after each close.
pub(crate) fn close_clients(
    s: &Services,
    f: &FrameServices,
    close_admins: bool,
    mut cursor: usize,
    work: Actions,
) {
    while let Some(client) = next_client(f.command, &mut cursor) {
        crate::network_connection::server_close(
            f.connection,
            f,
            client.socket,
            NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
            work,
        );
        if work.pending() {
            work.push(Resume::CloseClients(cursor, close_admins));
            return;
        }
    }
    (s.close_client_listeners)();
    (s.close_admin_listeners)();
    (s.coordinator_close_server)();
    close_end(s, f, close_admins);
}

/// `NetworkClose`'s client branch.
fn close_client(s: &Services, f: &FrameServices) {
    if !(f.client_game)().is_null() {
        crate::network_client::send_quit(f);
        crate::network_client::close_connection(
            f.client,
            f,
            (f.client_game)(),
            NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
        );
    }
    (s.coordinator_close_client)();
}

/// The tail `NetworkClose` runs on both branches.
fn close_end(s: &Services, f: &FrameServices, close_admins: bool) {
    socket::process_deferred(f);
    crate::tcp_connect::kill_all();
    (s.set_networking)(false);
    (s.set_network_server)(false);
    crate::network_command::free_local_command_queue();
    (s.initialize_pools)(close_admins);
}

/* Initializes the network (cleans sockets and stuff) */
fn initialize(s: &Services, f: &FrameServices, close_admins: bool) {
    (s.initialize_pools)(close_admins);
    crate::network_frame::initialize();
    unsafe { f.client.reconnect.write(0) };
}

/// `NetworkDisconnect`: we want to disconnect from the host/clients. `close_admins` says
/// whether the admin sockets need to be closed as well.
pub(crate) fn disconnect(s: &Services, f: &FrameServices, close_admins: bool, work: Actions) {
    if (f.command.company.network_server)() {
        disconnect_send(s, f, close_admins, 0, work);
    } else {
        disconnect_close(s, f, close_admins, work);
    }
}

/// `NetworkDisconnect`'s shutdown sends, resumable after each client.
pub(crate) fn disconnect_send(
    s: &Services,
    f: &FrameServices,
    close_admins: bool,
    mut cursor: usize,
    work: Actions,
) {
    while let Some(client) = next_client(f.command, &mut cursor) {
        crate::network_connection::send_shutdown(f, client.socket);
        socket::send(f, client.socket, work);
        if work.pending() {
            work.push(Resume::DisconnectSend(cursor, close_admins));
            return;
        }
    }
    if close_admins {
        (s.admins_shutdown)();
    }
    disconnect_close(s, f, close_admins, work);
}

fn disconnect_close(s: &Services, f: &FrameServices, close_admins: bool, work: Actions) {
    crate::window_func::close_window_by_id(
        crate::window_type::WindowClass::WC_NETWORK_STATUS_WINDOW,
        crate::window_type::WindowNumber::from(
            crate::window_type::WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN,
        ),
        true,
        0,
    );
    close(s, f, close_admins, work);
    if work.pending() {
        work.push(Resume::DisconnectEnd);
        return;
    }
    disconnect_end();
}

pub(crate) fn disconnect_end() {
    /* Reinitialize the UDP stack, i.e. close all existing connections. */
    network_udp_initialize();
}

/* The server is rebooting...
 * The only difference with NetworkDisconnect, is the packets that is sent */
pub(crate) fn reboot(s: &Services, f: &FrameServices, session: &SessionServices, work: Actions) {
    if (f.command.company.network_server)() {
        reboot_send(s, f, session, 0, work);
    } else {
        reboot_close(s, f, session, work);
    }
}

/// `NetworkReboot`'s new-game sends, resumable after each client.
pub(crate) fn reboot_send(
    s: &Services,
    f: &FrameServices,
    session: &SessionServices,
    mut cursor: usize,
    work: Actions,
) {
    while let Some(client) = next_client(f.command, &mut cursor) {
        crate::network_connection::send_new_game(f, client.socket);
        socket::send(f, client.socket, work);
        if work.pending() {
            work.push(Resume::RebootSend(cursor));
            return;
        }
    }
    (s.admins_newgame)();
    reboot_close(s, f, session, work);
}

fn reboot_close(s: &Services, f: &FrameServices, session: &SessionServices, work: Actions) {
    /* For non-dedicated servers we have to kick the admins as we are not
     * certain that we will end up in a new network game. */
    close(s, f, !(unsafe { &*(session.world)() }.dedicated)(), work);
}

/// `NetworkClientJoinGame`: actually perform the joining to the server. Use
/// `NetworkClientConnectGame` when you want to connect to a specific server/company. This
/// function assumes `_network_join` is already fully set up.
pub(crate) fn join_game(s: &Services, f: &FrameServices, work: Actions) {
    disconnect(s, f, true, work);
    if work.pending() {
        work.push(Resume::JoinEnd);
        return;
    }
    join_end(s, f);
}

/// `NetworkClientJoinGame` after its disconnect.
pub(crate) fn join_end(s: &Services, f: &FrameServices) {
    initialize(s, f, true);
    // SAFETY: The setting is live Rust storage without a view, and the connection string is
    // another object's.
    unsafe {
        crate::owned_bytes::assign(
            settings_client().network.last_joined.as_ptr(),
            (s.join_connection)(),
        );
    }
    debug!(net, 9, "status = CONNECTING");
    crate::network_client::set_join_status(
        f.client,
        crate::network_internal::NetworkJoinStatus::NETWORK_JOIN_STATUS_CONNECTING,
    );
    (f.client.show_join_window)();
    // SAFETY: The connection string is live native storage, copied at once.
    crate::tcp_connect::create_client(unsafe { (s.join_connection)().bytes() });
}

/// `NetworkClientConnectGame`'s arguments.
#[derive(Clone, Copy)]
pub(crate) struct ConnectGame {
    /// The IP address, port and company number to join as.
    pub connection_string: ByteSpan,
    /// The company number to join as when none is given.
    pub default_company: CompanyID,
    /// The password for the server: a native `const std::string *`.
    pub join_server_password: *const c_void,
    /// Empty native `std::string` storage for the resolved connection string.
    pub resolved: *mut c_void,
}

/// `NetworkClientConnectGame`: join a client to the server at with the given connection
/// string. The default for the passwords is `nullptr`. When the server needs a password and
/// none is given, the user is asked to enter the password in the GUI. This function will
/// return false whenever some information required to join is not correct such as the
/// company number or the client's name, or when there is not networking avalabile at all. If
/// the function returns false the connection with the existing server is not disconnected.
/// It will return true when it starts the actual join process, i.e. when it actually shows
/// the join status window.
fn connect_game(s: &Services, f: &FrameServices, args: ConnectGame, work: Actions) -> bool {
    let ConnectGame {
        connection_string,
        default_company,
        join_server_password,
        resolved,
    } = args;
    // SAFETY: The caller's connection string is readable, and nothing changes it before its last
    // use here, in `ServerAddress::parse`; joining the game may.
    let connection_string = unsafe { connection_string.bytes() };
    debug!(
        net,
        9,
        "NetworkClientConnectGame(): connection_string={}",
        Bytes(connection_string)
    );
    let mut join_as = default_company;
    let address = ServerAddress::parse(connection_string, NETWORK_DEFAULT_PORT, Some(&mut join_as));
    // SAFETY: `resolved` is the caller's live, empty string.
    unsafe { append(resolved, &address.connection_string) };
    if !network_available() {
        return false;
    }
    if !crate::network_client::network_validate_our_client_name() {
        return false;
    }
    (s.set_join_info)(resolved, join_as.base(), join_server_password);
    if crate::session::game_mode() == GameMode::GM_MENU {
        /* From the menu we can immediately continue with the actual join. */
        join_game(s, f, work);
    } else {
        /* When already playing a game, first go back to the main menu. This
         * disconnects the user from the current game, meaning we can safely
         * load in the new. After all, there is little point in continuing to
         * play on a server if we are connecting to another one.
         */
        crate::session::set_switch_mode(SwitchMode::SM_JOIN_GAME);
    }
    true
}

/// The bytes of a setting.
#[expect(unsafe_code, reason = "borrows a live setting for its copy")]
fn copy(setting: &std::cell::Cell<NativeVec<u8>>) -> Vec<u8> {
    // SAFETY: The live setting, which nothing changes before the copy ends.
    unsafe { crate::owned_bytes::span(setting).bytes() }.to_vec()
}

/// `NetworkInitGameInfo`.
fn init_game_info(s: &Services, f: &FrameServices, session: &SessionServices) {
    let dedicated = (unsafe { &*(session.world)() }.dedicated)();
    network_game_info::fill_static_network_server_game_info(f.command.company.shared, dedicated);
    /* The server is a client too */
    network_game_info::set_clients_on(u8::from(!dedicated));
    /* There should be always space for the server. */
    native_assert!(ClientInfoRef::can_allocate_item());
    let ci = ClientInfoRef::allocate(ClientID::CLIENT_ID_SERVER);
    ci.set_client_playas(CompanyID::COMPANY_SPECTATOR);

    let network = &settings_client().network;
    ci.set_client_name(copy(&network.client_name));

    (s.auth_client_key)();
    ci.set_public_key(copy(&network.client_public_key));
}

/// `IConsoleCmdExec(command_string)`, which leaves what a command throws in the frame.
fn exec(
    session: &SessionServices,
    frame: *mut crate::session::Frame,
    command_string: &[u8],
) -> Result<(), crate::console::Threw> {
    let exception = (session.console_exception)(frame);
    crate::console_func::iconsole_cmd_exec(command_string, 0, exception)
}

/// `CheckClientAndServerName`: check whether the client and server name are set, for a dedicated
/// server and if not set them to some default value and tell the user to change this as soon as
/// possible. If the saved name is the default value, then the user is told to override this value
/// too. This is only meant dedicated servers, as for the other servers the GUI ensures a name has
/// been entered.
fn check_client_and_server_name() {
    let network = &settings_client().network;

    let fallback_client_name = b"Unnamed Client";
    if trimmed_or(&network.client_name, fallback_client_name) {
        debug!(
            net,
            1,
            "No \"client_name\" has been set, using \"{}\" instead. Please set this now using the \"name <new name>\" command",
            Bytes(fallback_client_name)
        );
    }

    let fallback_server_name = b"Unnamed Server";
    if trimmed_or(&network.server_name, fallback_server_name) {
        debug!(
            net,
            1,
            "No \"server_name\" has been set, using \"{}\" instead. Please set this now using the \"server_name <new name>\" command",
            Bytes(fallback_server_name)
        );
    }
}

/// Trim the name in the setting, and store `fallback` where nothing is left. Returns whether the
/// setting now holds the fallback.
fn trimmed_or(setting: &std::cell::Cell<NativeVec<u8>>, fallback: &[u8]) -> bool {
    let mut name = setting.take().into_vec();
    crate::network_client::str_trim_in_place(&mut name);
    let unset = name.is_empty() || name == fallback;
    if unset {
        name = fallback.to_vec();
    }
    setting.set(NativeVec::from_vec(name));
    unset
}

/// `NetworkValidateServerName`: trim the given server name in place, i.e. remove leading and
/// trailing spaces. After the trim check whether the server name is not empty. When the server
/// name is empty a GUI error message is shown telling the user to set the servername and this
/// function returns false.
pub(crate) fn network_validate_server_name(server_name: &mut Vec<u8>) -> bool {
    crate::network_client::str_trim_in_place(server_name);
    network_check_server_name(server_name)
}

/// `NetworkValidateServerName` after its trim, which the C++ face does in its own string.
fn network_check_server_name(server_name: &[u8]) -> bool {
    if !server_name.is_empty() {
        return true;
    }

    crate::network_client::show_name_error(STR_NETWORK_ERROR_BAD_SERVER_NAME);
    false
}

/// `NetworkUpdateServerGameType`: the setting `server_game_type` was updated; possibly we need to
/// take some action.
pub(crate) fn network_update_server_game_type() {
    if !crate::command_post::networking() {
        return;
    }

    let s = crate::command_post::network_frame().lifecycle;
    match settings_client().network.server_game_type.get() {
        ServerGameType::SERVER_GAME_TYPE_LOCAL => (s.coordinator_close_server)(),
        ServerGameType::SERVER_GAME_TYPE_INVITE_ONLY | ServerGameType::SERVER_GAME_TYPE_PUBLIC => {
            (s.coordinator_register)();
        }
        _ => crate::services_assert::not_reached(),
    }
}

/// `NetworkValidateServerName` for C++, of a name that its face has trimmed.
///
/// # Safety
/// `server_name` is readable for the call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_validate_server_name(server_name: ByteSpan) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(network_check_server_name(unsafe { server_name.bytes() }))
}

/// `NetworkUpdateServerGameType` for C++.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_update_server_game_type() {
    network_update_server_game_type();
}

/// `NetworkServerStart` up to its disconnect; `Err` is a recorded script exception or a
/// pending resumable close.
pub(crate) fn server_start(
    s: &Services,
    f: &FrameServices,
    session: &SessionServices,
    frame: *mut crate::session::Frame,
    work: Actions,
) -> Result<bool, ()> {
    if !network_available() {
        return Ok(false);
    }
    /* Call the pre-scripts */
    if exec(session, frame, b"exec scripts/pre_server.scr 0").is_err() {
        return Err(());
    }
    if (unsafe { &*(session.world)() }.dedicated)()
        && exec(session, frame, b"exec scripts/pre_dedicated.scr 0").is_err()
    {
        return Err(());
    }
    /* Check for the client and server names to be set, but only after the scripts had a chance to set them.*/
    if (unsafe { &*(session.world)() }.dedicated)() {
        check_client_and_server_name();
    }
    disconnect(s, f, false, work);
    if work.pending() {
        work.push(Resume::ServerStart);
        return Err(());
    }
    server_start_after_close(s, f, session, frame)
}

/// `NetworkServerStart` after its disconnect.
pub(crate) fn server_start_after_close(
    s: &Services,
    f: &FrameServices,
    session: &SessionServices,
    frame: *mut crate::session::Frame,
) -> Result<bool, ()> {
    initialize(s, f, false);
    network_udp_initialize();
    debug!(net, 5, "Starting listeners for clients");
    if !(s.listen_clients)(settings_client().network.server_port.get()) {
        return Ok(false);
    }
    /* Only listen for admins when the authentication is configured. */
    if settings_client().network.admin_authentication_configured() {
        debug!(net, 5, "Starting listeners for admins");
        if !(s.listen_admins)(settings_client().network.server_admin_port.get()) {
            return Ok(false);
        }
    }
    /* Try to start UDP-server */
    debug!(net, 5, "Starting listeners for incoming server queries");
    network_udp_server_listen();
    (s.set_network_server)(true);
    (s.set_networking)(true);
    crate::network_frame::server_started();
    crate::network_client::set_own_client_id(ClientID::CLIENT_ID_SERVER);
    unsafe { f.connection.clients_connected.write(0) };
    init_game_info(s, f, session);
    if settings_client().network.server_game_type.get() != ServerGameType::SERVER_GAME_TYPE_LOCAL {
        (s.coordinator_register)();
    }
    /* execute server initialization script */
    if exec(session, frame, b"exec scripts/on_server.scr 0").is_err() {
        return Err(());
    }
    /* if the server is dedicated ... add some other script */
    if (unsafe { &*(session.world)() }.dedicated)()
        && exec(session, frame, b"exec scripts/on_dedicated.scr 0").is_err()
    {
        return Err(());
    }
    Ok(true)
}

/// `NetworkOnGameStart`: perform tasks when the server is started. This consists of things
/// like putting the server's client in a valid company and resetting the restart time.
pub(crate) fn on_game_start(s: &Services, f: &FrameServices, session: &SessionServices) {
    if !(f.command.company.network_server)() {
        return;
    }
    // SAFETY: The session table's world services live for the process.
    let dedicated = (unsafe { &*(session.world)() }.dedicated)();
    /* Update the static game info to set the values from the new game. */
    network_game_info::fill_static_network_server_game_info(f.command.company.shared, dedicated);
    crate::network_server::change_network_restart_time(true);
    if dedicated {
        /* welcome possibly still connected admins - this can only happen on a dedicated server. */
        (s.admins_welcome)();
    } else {
        let company_services = f.command.company;
        let id = crate::company::get_first_playable_company_id(company_services);
        let company = crate::company::CompanyRef::get_if_valid(company_services, id);
        if let Some(company) = company
            && let Some(ci) = ClientInfoRef::get_by_client_id(ClientID::CLIENT_ID_SERVER)
        {
            ci.set_client_playas(company.index());
            /*
             * If the company has not been named yet, the company was just started.
             * Otherwise it would have gotten a name already, so announce it as a new company.
             */
            if company.name_1() == STR_SV_UNNAMED && company.name().size == 0 {
                crate::network_server::new_company(company, Some(ci));
            }
        }
        crate::window_openers::show_client_list();
    }
}

/// The reconnect countdown of `GameLoop`: `_network_reconnect > 0 && --_network_reconnect == 0`.
pub(crate) fn reconnect_due(f: &FrameServices) -> bool {
    let count = unsafe { f.client.reconnect.read() };
    if count == 0 {
        return false;
    }
    let next = count.wrapping_sub(1);
    unsafe { f.client.reconnect.write(next) };
    next == 0
}

/// `GameLoop`'s reconnect, with the default empty password.
pub(crate) fn reconnect(
    s: &Services,
    f: &FrameServices,
    frame: *mut crate::session::Frame,
    work: Actions,
) {
    /* This means that we want to reconnect to the last host
     * We do this here, because it means that the network is really closed */
    let last_joined = crate::owned_bytes::span(&settings_client().network.last_joined);
    connect_in_frame(
        s,
        f,
        frame,
        last_joined,
        CompanyID::COMPANY_SPECTATOR,
        b"",
        work,
    );
}

/// `NetworkClientConnectGame` for a caller in Rust, with its native strings in `frame`. Where
/// `work` is pending after it, the frame's owner goes on.
pub(crate) fn connect_in_frame(
    s: &Services,
    f: &FrameServices,
    frame: *mut crate::session::Frame,
    connection_string: ByteSpan,
    default_company: CompanyID,
    join_server_password: &[u8],
    work: Actions,
) {
    let password = (s.connect_text_begin)(frame, false);
    let resolved = (s.connect_text_begin)(frame, true);
    // SAFETY: `password` is the frame's live, empty string.
    unsafe { append(password, join_server_password) };
    connect_game(
        s,
        f,
        ConnectGame {
            connection_string,
            default_company,
            join_server_password: password,
            resolved,
        },
        work,
    );
    if work.pending() {
        work.push(Resume::ReconnectEnd);
        return;
    }
    reconnect_end(s, frame);
}

pub(crate) fn reconnect_end(s: &Services, frame: *mut crate::session::Frame) {
    (s.connect_text_end)(frame);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_disconnect(
    s: &Services,
    f: &FrameServices,
    close_admins: bool,
    work: Actions,
) {
    work.network(f);
    disconnect(s, f, close_admins, work);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_connect_game(
    s: &Services,
    f: &FrameServices,
    connection: ByteSpan,
    company: u8,
    password: *const c_void,
    resolved: *mut c_void,
    work: Actions,
) -> u8 {
    work.network(f);
    u8::from(connect_game(
        s,
        f,
        ConnectGame {
            connection_string: connection,
            default_company: CompanyID::from_base(company),
            join_server_password: password,
            resolved,
        },
        work,
    ))
}

#[cfg(test)]
mod tests {
    use super::{Services, server_start};
    use crate::console::{IConsoleCmdProc, Threw};
    use crate::network_action::Actions;
    use crate::network_type::ServerGameType;
    use crate::session::Frame;
    use crate::settings_type::settings_client;
    use crate::timer_game_common::ConsoleException;
    use std::cell::{Cell, RefCell};

    thread_local! {
        static EVENTS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
        /// The one console command that throws.
        static THROWING: Cell<&'static [u8]> = const { Cell::new(b"") };
    }
    fn event(text: String) {
        EVENTS.with(|events| events.borrow_mut().push(text));
    }
    /// The console command `exec`, which records its line.
    fn exec(argv: &[&[u8]], _: *mut ConsoleException) -> Result<bool, Threw> {
        let command = argv.join(&b' ');
        event(String::from_utf8_lossy(&command).into_owned());
        if command == THROWING.with(Cell::get) {
            Err(Threw)
        } else {
            Ok(true)
        }
    }
    extern "C" fn console_exception(_: *mut Frame) -> *mut ConsoleException {
        std::ptr::null_mut()
    }
    extern "C" fn yes() -> bool {
        true
    }
    extern "C" fn no() -> bool {
        false
    }
    extern "C" fn nothing() {}
    extern "C" fn nothing1<A>(_: A) {}
    /// The end of the connection, with the names that the server has by then.
    extern "C" fn coordinator_close_client() {
        let network = &settings_client().network;
        let names = [&network.client_name, &network.server_name].map(super::copy);
        event(format!(
            "coordinator_close_client {}",
            String::from_utf8_lossy(&names.join(&b", "[..]))
        ));
    }
    /// The end of the connecter that is pending when the server starts.
    extern "C" fn destroy(_: *mut crate::tcp_connect::TCPConnecter) {
        event(String::from("kill_connecters"));
    }
    /// The debug lines of the UDP stack and of the shutdown join the events.
    fn debug_line(line: &[u8]) {
        for (text, name) in [
            (&b"Initializing UDP listeners"[..], "udp_initialize"),
            (
                b"Starting listeners for incoming server queries",
                "udp_listen",
            ),
            (b"Closed UDP listeners", "udp_close"),
            (b"Shutting down network", "shutting down"),
        ] {
            if line == text {
                event(String::from(name));
            }
        }
    }
    extern "C" fn revision() -> *const crate::rev::RevisionVariables {
        crate::test_kit::leak(crate::rev::RevisionVariables {
            build_date: crate::services::ByteSpan::EMPTY,
            content_version: crate::services::ByteSpan::EMPTY,
            newgrf_version: 0,
            revision: crate::services::ByteSpan::of(b"15.3"),
            revision_hash: crate::services::ByteSpan::EMPTY,
            revision_modified: 0,
            revision_tagged: 1,
        })
    }
    extern "C" fn no_game() -> *mut crate::network_socket::GameSocket {
        std::ptr::null_mut()
    }
    fn window(effect: &crate::window_func::testing::Effect) {
        event(format!("{effect:?}"));
    }
    extern "C" fn listen_clients(port: u16) -> bool {
        event(format!("listen {port}"));
        true
    }
    extern "C" fn world() -> *const crate::genworld::WorldServices {
        const WORLD: crate::genworld::WorldServices = crate::genworld::WorldServices {
            dedicated: yes,
            ..crate::test_tables::WORLD
        };
        &WORLD
    }

    /// The lifecycle, frame and session services of a dedicated local server, on a port of
    /// the loopback address that was free.
    #[expect(unsafe_code, reason = "the bind list of the test's process")]
    fn fixture() -> (
        Services,
        crate::network_frame::Services,
        crate::session::Services,
    ) {
        let network = &settings_client().network;
        let port = std::net::UdpSocket::bind("127.0.0.1:0")
            .and_then(|socket| socket.local_addr())
            .unwrap()
            .port();
        network.server_port.set(port);
        // SAFETY: The process runs one test, and nothing reads the list yet.
        unsafe {
            (*crate::network_internal::NETWORK_BIND_LIST.get()).push(
                crate::industrytype::NativeVec::from_vec(b"127.0.0.1".to_vec()),
            );
        }
        assert!(crate::network_core::network_core_initialize());
        super::set_network_available(true);
        network
            .server_game_type
            .set(ServerGameType::SERVER_GAME_TYPE_LOCAL);
        let shared = crate::test_kit::leak(crate::services::Services {
            revision,
            ..crate::services::fixture()
        });
        let company = Box::leak(Box::new(crate::company::Services {
            network_server: no,
            shared,
            ..crate::test_tables::COMPANY
        }));
        let command = Box::leak(Box::new(crate::network_command::Services {
            company,
            ..crate::test_tables::NETWORK_COMMAND
        }));
        let client = Box::leak(Box::new(crate::network_client::Services {
            reconnect: Box::leak(Box::new(0_u8)),
            ..crate::network_client::Services::TEST_TABLE
        }));
        let connection = Box::leak(Box::new(crate::network_connection::Services {
            clients_connected: Box::leak(Box::new(0_u8)),
            ..crate::test_tables::NETWORK_CONNECTION
        }));
        let s = Services {
            auth_client_key: nothing,
            coordinator_close_client,
            initialize_pools: nothing1,
            listen_clients,
            set_network_server: nothing1,
            set_networking: nothing1,
            ..Services::TEST_TABLE
        };
        let f = crate::network_frame::Services {
            client,
            client_game: no_game,
            command,
            connection,
            ..crate::test_tables::NETWORK_FRAME
        };
        let session = crate::session::Services {
            console_exception,
            world,
            ..crate::test_tables::SESSION
        };
        (s, f, session)
    }

    /// `NetworkServerStart` runs `pre_server` and `pre_dedicated`'s scripts, the name check,
    /// the disconnect, the listeners and `on_server` and `on_dedicated`'s scripts, in the
    /// original's order on a dedicated server. A script that throws stops the start where the
    /// exception leaves it: before the next script, the name check and the listeners.
    #[test]
    #[allow(unsafe_code, reason = "initializes a test-local network action owner")]
    fn server_start_runs_the_four_scripts_in_order_and_stops_at_a_throw() {
        let (s, f, session) = fixture();
        crate::console::cmd_register(b"exec", IConsoleCmdProc::RustCaller(exec), None);
        let frame = std::ptr::null_mut();
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(window));
        // `NetworkStartUp` did this before any server starts.
        super::network_udp_initialize();
        crate::debug::tests::take();
        crate::debug::tests::observe(Some(debug_line));
        let listen = format!("listen {}", settings_client().network.server_port.get());
        let run = |throwing: &'static [u8]| {
            THROWING.with(|t| t.set(throwing));
            let mut storage = crate::network_action::Storage { words: [0; 64] };
            // SAFETY: Test-local storage, initialized before the owner is made from it.
            let work = unsafe {
                crate::network_action::openttd_rust_network_actions_init(&raw mut storage);
                Actions::from_storage(&raw mut storage)
            };
            let result = server_start(&s, &f, &session, frame, work);
            (result, EVENTS.with(RefCell::take))
        };
        let pre = |n: usize| {
            [
                "exec scripts/pre_server.scr 0",
                "exec scripts/pre_dedicated.scr 0",
            ][..n]
                .iter()
                .map(|e| String::from(*e))
                .collect::<Vec<_>>()
        };
        // Name check and disconnect (`NetworkDisconnect` on a client: the join window, the
        // client close and `NetworkClose`'s tail), then the UDP reset and the listeners.
        let join_window = format!(
            "{:?}",
            crate::window_func::testing::Effect::CloseWindowById(
                crate::window_type::WindowClass::WC_NETWORK_STATUS_WINDOW,
                crate::window_type::WindowNumber::from(
                    crate::window_type::WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN
                ),
                true,
                0,
            )
        );
        let started: [&str; 9] = [
            &join_window,
            "coordinator_close_client Unnamed Client, Unnamed Server",
            "kill_connecters",
            "udp_close",
            "udp_initialize",
            "udp_close",
            "udp_initialize",
            &listen,
            "udp_listen",
        ];
        let after_pre = |tail: &[&str]| {
            let mut events = pre(2);
            events.extend(started.iter().chain(tail).map(|e| String::from(*e)));
            events
        };
        // It outlives the two starts that stop before the disconnect.
        crate::tcp_connect::tests::create_idle(destroy);
        assert_eq!(run(b"exec scripts/pre_server.scr 0"), (Err(()), pre(1)));
        assert_eq!(run(b"exec scripts/pre_dedicated.scr 0"), (Err(()), pre(2)));
        assert_eq!(
            run(b"exec scripts/on_server.scr 0"),
            (Err(()), after_pre(&["exec scripts/on_server.scr 0"]))
        );
        crate::tcp_connect::tests::create_idle(destroy);
        assert_eq!(
            run(b""),
            (
                Ok(true),
                after_pre(&[
                    "exec scripts/on_server.scr 0",
                    "exec scripts/on_dedicated.scr 0",
                ])
            )
        );
        assert!(crate::network_udp::is_udp_server_started());
        assert_eq!(crate::network_game_info::clients_on(), 0);
        crate::network_udp::network_udp_close();
        crate::debug::tests::observe(None);
        crate::window_func::testing::observe(None);
        crate::window_func::testing::take();
    }

    /// `ShutdownGame` whose disconnect stops for a save, as a server's does when a client that
    /// waits for the map gets it from the one that leaves: the network stays available and its
    /// UDP sockets open until the disconnect has ended, and what follows the network's shutdown
    /// runs once after it.
    #[test]
    #[expect(unsafe_code, reason = "drives a test-local network action owner")]
    fn a_shutdown_goes_on_at_the_end_of_its_disconnect() {
        crate::services_assert::isolate_test!(isolate_test_record);
        thread_local! {
            static WORK: Cell<Option<(Actions, *mut crate::network_socket::GameSocket)>> =
                const { Cell::new(None) };
            static STORAGE: Cell<*mut crate::network_action::Storage> =
                const { Cell::new(std::ptr::null_mut()) };
        }
        extern "C" fn network_actions(_: *mut Frame) -> *mut crate::network_action::Storage {
            STORAGE.get()
        }
        extern "C" fn unwind(_: *mut Frame) -> *mut crate::script_instance::ScriptUnwind {
            std::ptr::null_mut()
        }
        extern "C" fn no_exception(_: *mut Frame) -> bool {
            false
        }
        extern "C" fn clean_pools(pt: crate::pool::PoolTypes) {
            assert_eq!(pt, crate::pool::PoolTypes::ALL);
            event(String::from("clean_pools"));
        }
        /// The disconnect's save, once.
        extern "C" fn stop_for_save() {
            let (work, socket) = WORK.take().expect("one close");
            work.save(socket);
        }
        let (s, f, session) = fixture();
        let s = crate::test_kit::leak(Services {
            coordinator_close_client: stop_for_save,
            ..s
        });
        let f = crate::test_kit::leak(crate::network_frame::Services { lifecycle: s, ..f });
        let session = crate::session::Services {
            failed: no_exception,
            network: f,
            network_actions,
            script_unwind: unwind,
            ..session
        };
        let mut socket = crate::network_socket::GameSocket {
            ..crate::network_socket::test_socket()
        };
        let mut storage = crate::network_action::Storage { words: [0; 64] };
        // SAFETY: Test-local storage, initialized before the owner is made from it.
        let work = unsafe {
            crate::network_action::openttd_rust_network_actions_init(&raw mut storage);
            Actions::from_storage(&raw mut storage)
        };
        STORAGE.set(&raw mut storage);
        WORK.set(Some((work, &raw mut socket)));
        crate::script_instance::tests::bind();
        // SAFETY: Both tables are leaked.
        unsafe {
            crate::openttd::openttd_rust_startup_bind(crate::test_kit::leak(
                crate::openttd::StartupServices {
                    clean_pools,
                    ..crate::openttd::StartupServices::TEST_TABLE
                },
            ));
            crate::console::openttd_rust_console_bind(crate::test_kit::leak(
                crate::console::Services {
                    ..crate::console::Services::TEST_TABLE
                },
            ));
        }
        crate::window_func::testing::bind();
        crate::window::installed::install(&crate::window::installed::NO_WINDOWS);
        // No NewGRF was loaded.
        crate::session::set_game_mode(crate::openttd::GameMode::GM_BOOTSTRAP);
        super::network_udp_initialize();
        crate::debug::tests::take();
        crate::debug::tests::observe(Some(debug_line));

        let session = crate::session::Session::new(&session, std::ptr::null_mut());
        assert_eq!(crate::openttd::shutdown::shutdown_game(&session), Err(()));
        assert!(work.pending());
        assert!(super::network_available());
        assert_eq!(EVENTS.with(RefCell::take), [""; 0]);

        // SAFETY: The storage, the services and the socket are live, and the save is over.
        unsafe { crate::network_action::openttd_rust_network_actions_resume(&raw mut storage) };
        assert!(!work.pending());
        assert!(!super::network_available());
        assert_eq!(
            EVENTS.with(RefCell::take),
            [
                "udp_close",
                "udp_initialize",
                "udp_close",
                "shutting down",
                "clean_pools"
            ]
        );
        crate::debug::tests::observe(None);
    }
}
