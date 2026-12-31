/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `network.cpp`: connecting to a server, starting, rebooting and closing one, and the background
//! loop. The Game Coordinator's protocol remains named native operations. No borrow of state spans a
//! leaf.
#![allow(unsafe_code, missing_docs)]
use crate::address::ServerAddress;
use crate::company_type::CompanyID;
use crate::debug::{Bytes, debug};
use crate::game_state::GameState;
use crate::http;
use crate::industrytype::NativeVec;
use crate::network_admin::{self, AdminListener};
use crate::network_base::ClientInfoRef;
use crate::network_config::NETWORK_DEFAULT_PORT;
use crate::network_core;
use crate::network_frame::Services as FrameServices;
use crate::network_game_info;
use crate::network_server::{self as server, ClientListener};
use crate::network_socket as socket;
use crate::network_type::{ClientID, NetworkRecvStatus, ServerGameType};
use crate::network_udp::{network_udp_close, network_udp_initialize, network_udp_server_listen};
use crate::openttd::{GameMode, SwitchMode};
use crate::os_abstraction::Socket;
use crate::pool::{PoolType, PoolTypes};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::session::Services as SessionServices;
use crate::settings_type::settings_client;
use crate::table::strings::{STR_NETWORK_ERROR_BAD_SERVER_NAME, STR_SV_UNNAMED};
use crate::tcp_admin::close_connection;
use crate::tcp_listen;
crate::abi::service_table! {
    fn abi_service_table;
    /// Native leaves of the session's connection and server lifecycle. A native string is a
    /// `std::string *`.
    "OpenTTDNetworkLifecycleServices" ["network_lifecycle"] => pub struct Services {
        /// `_network_coordinator_client.CloseAllConnections()`.
        pub coordinator_close_client: extern "C" fn(),
        /// `_network_coordinator_client.CloseConnection()`.
        pub coordinator_close_server: extern "C" fn(),
        /// `_network_coordinator_client.Register()`.
        pub coordinator_register: extern "C" fn(),
        /// `_network_coordinator_client.SendReceive()`.
        pub coordinator_send_receive: extern "C" fn(),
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
pub(crate) fn start_up(f: &FrameServices) {
    debug!(net, 3, "Starting network");

    /* Network is available */
    set_network_available(network_core::network_core_initialize());
    crate::console::services().clear_network_dedicated();

    network_game_info::reset_network_game_info();

    initialize(true);
    network_udp_initialize();
    debug!(net, 3, "Network online, multiplayer available");
    crate::host::find_broadcast_ips();
    http::network_http_initialize(network_game_info::get_network_revision_string(
        f.command.company.shared,
    ));
}

/// `NetworkShutDown`: this shuts the network down.
pub(crate) fn shut_down(s: &Services, f: &FrameServices) {
    disconnect(s, f, true);
    http::network_http_uninitialize();
    network_udp_close();

    debug!(net, 3, "Shutting down network");

    set_network_available(false);

    network_core::network_core_shutdown();
}

/// `NetworkClose`: close current connections. `close_admins` says whether the admin
/// connections have to be closed as well.
pub(crate) fn close(s: &Services, f: &FrameServices, close_admins: bool) {
    if (f.command.company.network_server)() {
        if close_admins {
            for admin in network_admin::iterate() {
                close_connection(admin);
            }
        }

        for client in crate::network_server::iterate() {
            crate::network_connection::close_connection(
                f,
                client,
                NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
            );
        }
        tcp_listen::close_listeners::<ClientListener>();
        tcp_listen::close_listeners::<AdminListener>();

        (s.coordinator_close_server)();
    } else {
        if !crate::network_client::my_client().is_null() {
            crate::network_client::send_quit();
            crate::network_client::close_connection(
                crate::network_client::my_client(),
                NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT,
            );
        }

        (s.coordinator_close_client)();
    }
    socket::process_deferred();

    crate::tcp_connect::kill_all();

    (s.set_networking)(false);
    (s.set_network_server)(false);

    crate::network_command::free_local_command_queue();

    initialize_network_pools(close_admins);
}

/// `InitializeNetworkPools`: resets the pools used for network clients, and the admin pool if
/// needed. `close_admins` says whether the admin pool has to be cleared as well.
fn initialize_network_pools(close_admins: bool) {
    let mut to_clean = PoolTypes::from_element(PoolType::NetworkClient);
    if close_admins {
        to_clean = to_clean.set(PoolType::NetworkAdmin);
    }
    crate::openttd::clean_pools(to_clean);
}

/* Initializes the network (cleans sockets and stuff) */
fn initialize(close_admins: bool) {
    initialize_network_pools(close_admins);
    crate::network_frame::initialize();
    crate::network_client::set_network_reconnect(0);
}

/// `NetworkDisconnect`: we want to disconnect from the host/clients. `close_admins` says
/// whether the admin sockets need to be closed as well.
pub(crate) fn disconnect(s: &Services, f: &FrameServices, close_admins: bool) {
    if (f.command.company.network_server)() {
        for client in crate::network_server::iterate() {
            crate::network_connection::send_shutdown(client);
            socket::send(f, client);
        }

        if close_admins {
            for admin in network_admin::iterate_active() {
                network_admin::send_shutdown(admin);
                network_admin::send_packets(admin);
            }
        }
    }

    crate::window_func::close_window_by_id(
        crate::window_type::WindowClass::WC_NETWORK_STATUS_WINDOW,
        crate::window_type::WindowNumber::from(
            crate::window_type::WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN,
        ),
        true,
        0,
    );

    close(s, f, close_admins);

    /* Reinitialize the UDP stack, i.e. close all existing connections. */
    network_udp_initialize();
}

/* The server is rebooting...
 * The only difference with NetworkDisconnect, is the packets that is sent */
#[expect(unsafe_code, reason = "reads the process-lifetime world table")]
pub(crate) fn reboot(s: &Services, f: &FrameServices, session: &SessionServices) {
    if (f.command.company.network_server)() {
        for client in crate::network_server::iterate() {
            crate::network_connection::send_new_game(client);
            socket::send(f, client);
        }

        for admin in network_admin::iterate_active() {
            network_admin::send_new_game(admin);
            network_admin::send_packets(admin);
        }
    }

    /* For non-dedicated servers we have to kick the admins as we are not
     * certain that we will end up in a new network game. */
    // SAFETY: The session table's world services live for the process.
    close(s, f, !(unsafe { &*(session.world)() }.dedicated)());
}

/// `NetworkClientJoinGame`: actually perform the joining to the server. Use
/// `NetworkClientConnectGame` when you want to connect to a specific server/company. This
/// function assumes `_network_join` is already fully set up.
#[expect(unsafe_code, reason = "stores a setting")]
pub(crate) fn join_game(s: &Services, f: &FrameServices) {
    disconnect(s, f, true);
    initialize(true);
    let connection_string = crate::network_client::join_connection_string();
    // SAFETY: The setting is live Rust storage without a view, and the connection string is
    // another object's.
    unsafe {
        crate::owned_bytes::assign(
            settings_client().network.last_joined.as_ptr(),
            ByteSpan::of(&connection_string),
        );
    }
    debug!(net, 9, "status = CONNECTING");
    crate::network_client::set_join_status(
        crate::network_internal::NetworkJoinStatus::NETWORK_JOIN_STATUS_CONNECTING,
    );
    (f.client.show_join_window)();
    crate::tcp_connect::create_client(&connection_string);
}

/// `NetworkClientConnectGame`: join a client to the server at with the given connection
/// string. The default for the passwords is `nullptr`. When the server needs a password and
/// none is given, the user is asked to enter the password in the GUI. This function will
/// return false whenever some information required to join is not correct such as the
/// company number or the client's name, or when there is not networking avalabile at all. If
/// the function returns false the connection with the existing server is not disconnected.
/// It will return true when it starts the actual join process, i.e. when it actually shows
/// the join status window.
///
/// - `connection_string`: the IP address, port and company number to join as.
/// - `default_company`: the company number to join as when none is given.
/// - `join_server_password`: the password for the server.
pub(crate) fn connect_game(
    s: &Services,
    f: &FrameServices,
    connection_string: &[u8],
    default_company: CompanyID,
    join_server_password: &[u8],
) -> bool {
    let ready = prepare_join(connection_string, default_company, join_server_password);
    if ready {
        start_join(s, f);
    }
    ready
}

/// The first part of [`connect_game`], which copies what it keeps: false when the join cannot start.
fn prepare_join(
    connection_string: &[u8],
    default_company: CompanyID,
    join_server_password: &[u8],
) -> bool {
    debug!(
        net,
        9,
        "NetworkClientConnectGame(): connection_string={}",
        Bytes(connection_string)
    );
    let mut join_as = default_company;
    let address = ServerAddress::parse(connection_string, NETWORK_DEFAULT_PORT, Some(&mut join_as));
    if !network_available() {
        return false;
    }
    if !crate::network_client::network_validate_our_client_name() {
        return false;
    }
    crate::network_client::set_join_info(
        address.connection_string,
        join_as,
        join_server_password.to_vec(),
    );
    true
}

/// The rest of [`connect_game`], which may store `network.last_joined` anew.
fn start_join(s: &Services, f: &FrameServices) {
    if crate::session::game_mode() == GameMode::GM_MENU {
        /* From the menu we can immediately continue with the actual join. */
        join_game(s, f);
    } else {
        /* When already playing a game, first go back to the main menu. This
         * disconnects the user from the current game, meaning we can safely
         * load in the new. After all, there is little point in continuing to
         * play on a server if we are connecting to another one.
         */
        crate::session::set_switch_mode(SwitchMode::SM_JOIN_GAME);
    }
}

/// The bytes of a setting.
#[expect(unsafe_code, reason = "borrows a live setting for its copy")]
fn copy(setting: &std::cell::Cell<NativeVec<u8>>) -> Vec<u8> {
    // SAFETY: The live setting, which nothing changes before the copy ends.
    unsafe { crate::owned_bytes::span(setting).bytes() }.to_vec()
}

/// `NetworkInitGameInfo`.
#[expect(unsafe_code, reason = "stores the process-wide game info")]
fn init_game_info(f: &FrameServices, session: &SessionServices) {
    // SAFETY: The session table's world services live for the process.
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

    crate::network_crypto::ensure_valid_secret_key_and_update_public_key();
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

/// `NetworkServerStart`: start a server, which false says it did not. `Err` is a recorded script
/// exception.
#[expect(unsafe_code, reason = "reads live settings")]
pub(crate) fn server_start(
    s: &Services,
    f: &FrameServices,
    session: &SessionServices,
    frame: *mut crate::session::Frame,
) -> Result<bool, ()> {
    if !network_available() {
        return Ok(false);
    }
    // SAFETY: The session table's world services live for the process.
    let network_dedicated = unsafe { &*(session.world)() }.dedicated;

    /* Call the pre-scripts */
    if exec(session, frame, b"exec scripts/pre_server.scr 0").is_err() {
        return Err(());
    }
    if network_dedicated() && exec(session, frame, b"exec scripts/pre_dedicated.scr 0").is_err() {
        return Err(());
    }
    /* Check for the client and server names to be set, but only after the scripts had a chance to set them.*/
    if network_dedicated() {
        check_client_and_server_name();
    }
    disconnect(s, f, false);
    initialize(false);
    network_udp_initialize();
    debug!(net, 5, "Starting listeners for clients");
    let port = settings_client().network.server_port.get();
    if !tcp_listen::listen::<ClientListener>(port) {
        return Ok(false);
    }
    /* Only listen for admins when the authentication is configured. */
    if settings_client().network.admin_authentication_configured() {
        debug!(net, 5, "Starting listeners for admins");
        if !tcp_listen::listen::<AdminListener>(settings_client().network.server_admin_port.get()) {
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
    server::set_network_clients_connected(0);
    init_game_info(f, session);
    if settings_client().network.server_game_type.get() != ServerGameType::SERVER_GAME_TYPE_LOCAL {
        (s.coordinator_register)();
    }
    /* execute server initialization script */
    if exec(session, frame, b"exec scripts/on_server.scr 0").is_err() {
        return Err(());
    }
    /* if the server is dedicated ... add some other script */
    if network_dedicated() && exec(session, frame, b"exec scripts/on_dedicated.scr 0").is_err() {
        return Err(());
    }
    Ok(true)
}

/// `NetworkOnGameStart`: perform tasks when the server is started. This consists of things
/// like putting the server's client in a valid company and resetting the restart time.
pub(crate) fn on_game_start(f: &FrameServices, session: &SessionServices) {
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
        network_admin::welcome_all();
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
pub(crate) fn reconnect_due() -> bool {
    let count = crate::network_client::network_reconnect();
    if count == 0 {
        return false;
    }
    let next = count.wrapping_sub(1);
    crate::network_client::set_network_reconnect(next);
    next == 0
}

/// `GameLoop`'s reconnect, with the default empty password.
pub(crate) fn reconnect(s: &Services, f: &FrameServices) {
    /* This means that we want to reconnect to the last host
     * We do this here, because it means that the network is really closed */
    // The game may be joined at once, which stores the setting anew.
    let last_joined = copy(&settings_client().network.last_joined);
    connect_game(s, f, &last_joined, CompanyID::COMPANY_SPECTATOR, b"");
}

/// `TCPClientConnecter::OnConnect` after its debug line: the client has its connection `s` to the
/// server at `connection_string`. `Err` is a recorded exception of the script, after which nothing
/// here runs.
pub(crate) fn client_connected(
    session: &SessionServices,
    frame: *mut crate::session::Frame,
    s: Socket,
    connection_string: &[u8],
) -> Result<(), ()> {
    let f = session.network();
    (f.lifecycle.set_networking)(true);
    crate::network_client::set_own_client_id(ClientID::from_underlying(0));
    crate::network_client::create(s, connection_string);
    if exec(session, frame, b"exec scripts/on_client.scr 0").is_err() {
        return Err(());
    }
    crate::network_client::network_client_connected(f);
    Ok(())
}

/// `NetworkBackgroundLoop`: we have to do some (simple) background stuff that runs normally, even
/// when we are not in multiplayer. For example stuff needed for finding servers or downloading
/// content. `Err` is a recorded exception, after which the rest does not run.
pub(crate) fn network_background_loop(
    session: &SessionServices,
    frame: *mut crate::session::Frame,
) -> Result<(), ()> {
    let f = session.network();
    crate::network_content::send_receive(f.content);
    (f.lifecycle.coordinator_send_receive)();
    crate::tcp_connect::check_callbacks(session, frame)?;
    http::http_receive();
    crate::network_query::send_receive(session, f, frame)?;
    socket::process_deferred();

    crate::network_udp::network_background_udp_loop();
    #[cfg(feature = "native-test-support")]
    crate::native_test_support::background_loop_ended();
    Ok(())
}

/// `NetworkBackgroundLoop` for C++, which rethrows an exception that the frame holds.
///
/// # Safety
/// `frame` is live for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the shim under its C name")]
pub unsafe extern "C" fn openttd_rust_network_background_loop(
    session: &SessionServices,
    frame: *mut crate::session::Frame,
) {
    // The frame says the same.
    let _ = network_background_loop(session, frame);
}

#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the shim under its C name")]
pub extern "C" fn openttd_rust_network_disconnect(
    s: &Services,
    f: &FrameServices,
    close_admins: bool,
) {
    disconnect(s, f, close_admins);
}

/// `NetworkClientConnectGame` for C++.
///
/// # Safety
/// Both texts are readable until the join starts, which may store `connection_string`'s setting anew
/// (`network.last_joined`).
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the shim under its C name")]
pub unsafe extern "C" fn openttd_rust_network_connect_game(
    connection_string: ByteSpan,
    default_company: u8,
    join_server_password: ByteSpan,
) -> u8 {
    let f = crate::command_post::network_frame();
    // SAFETY: The caller's contract; both borrows end with the call, before the join starts.
    let ready = unsafe {
        prepare_join(
            connection_string.bytes(),
            CompanyID::from_base(default_company),
            join_server_password.bytes(),
        )
    };
    if ready {
        start_join(f.lifecycle, f);
    }
    ready.into()
}

#[cfg(test)]
mod tests {
    use super::{ClientListener, Services, server_start, tcp_listen};
    use crate::console::{IConsoleCmdProc, Threw};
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
        if let Some(address) = line.strip_prefix(b"Listening on ") {
            event(format!("listen {}", String::from_utf8_lossy(address)));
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
            revision_year: crate::services::ByteSpan::EMPTY,
            revision_tagged: 1,
        })
    }
    fn window(effect: &crate::window_func::testing::Effect) {
        event(format!("{effect:?}"));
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
        // The clients' TCP listener and the UDP server share the port.
        let port = std::iter::repeat_with(|| std::net::TcpListener::bind("127.0.0.1:0").unwrap())
            .map(|listener| (listener.local_addr().unwrap(), listener))
            .find(|(address, _)| std::net::UdpSocket::bind(address).is_ok())
            .unwrap()
            .0
            .port();
        network.server_port.set(port);
        // SAFETY: The process runs one test, and nothing reads the list yet.
        unsafe {
            (*crate::network_internal::NETWORK_BIND_LIST.get()).push(
                crate::industrytype::NativeVec::from_vec(b"127.0.0.1".to_vec()),
            );
        }
        crate::openttd::bind_startup_services_for_test(crate::test_kit::leak(
            crate::openttd::StartupServices {
                clean_pools: nothing1,
                ..crate::openttd::StartupServices::TEST_TABLE
            },
        ));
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
        let s = Services {
            coordinator_close_client,
            set_network_server: nothing1,
            set_networking: nothing1,
            ..Services::TEST_TABLE
        };
        let f = crate::network_frame::Services {
            command,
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
        let listen = format!(
            "listen 127.0.0.1:{} (IPv4)",
            settings_client().network.server_port.get()
        );
        let run = |throwing: &'static [u8]| {
            THROWING.with(|t| t.set(throwing));
            let result = server_start(&s, &f, &session, frame);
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
        let started: [&str; 10] = [
            &join_window,
            "coordinator_close_client Unnamed Client, Unnamed Server",
            "kill_connecters",
            "udp_close",
            "udp_initialize",
            "udp_close",
            "udp_initialize",
            &listen,
            "udp_listen",
            &listen,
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
        // The fixture is no server for `NetworkClose`, which so leaves this to the test.
        let close_listeners = tcp_listen::close_listeners::<ClientListener>;
        close_listeners();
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
        close_listeners();
        crate::network_udp::network_udp_close();
        crate::debug::tests::observe(None);
        crate::window_func::testing::observe(None);
        crate::window_func::testing::take();
    }
}
