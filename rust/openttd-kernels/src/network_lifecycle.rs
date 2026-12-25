/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Session connect, start, reboot and disconnect orchestration. Native pools, address parsing,
//! admin/coordinator protocols, authentication and presentation remain named native operations.
//! All scalar pointers address canonical native fields. Reconnect constructs native strings in
//! call-local u64 arrays whose size/alignment is checked natively; no state borrow spans a leaf.
#![allow(unsafe_code, missing_docs)]
use crate::company_type::CompanyID;
use crate::debug::{Bytes, debug};
use crate::network_action::{Actions, Resume};
use crate::network_command::next_client;
use crate::network_frame::Services as FrameServices;
use crate::network_socket as socket;
use crate::network_type::{ClientID, NetworkRecvStatus, ServerGameType};
use crate::openttd::{GameMode, SwitchMode};
use crate::services::ByteSpan;
use crate::session::Services as SessionServices;
use crate::table::strings::STR_SV_UNNAMED;
use std::ffi::c_void;
#[repr(C)]
pub struct Services {
    pub admin_auth_configured: extern "C" fn() -> bool,
    pub admins_close: extern "C" fn(),
    pub admins_newgame: extern "C" fn(),
    pub admins_shutdown: extern "C" fn(),
    pub admins_welcome: extern "C" fn(),
    pub allocate_server_info: extern "C" fn() -> *mut c_void,
    pub auth_client_key: extern "C" fn(),
    pub check_names: extern "C" fn(),
    pub close_admin_listeners: extern "C" fn(),
    pub close_client_listeners: extern "C" fn(),
    pub connect_text_begin: extern "C" fn(*mut crate::session::Frame, bool) -> *mut c_void,
    pub connect_text_end: extern "C" fn(*mut crate::session::Frame),
    pub coordinator_close_client: extern "C" fn(),
    pub coordinator_close_server: extern "C" fn(),
    pub coordinator_register: extern "C" fn(),
    pub create_client_connecter: extern "C" fn(),
    pub fill_game_info: extern "C" fn(),
    pub initialize_pools: extern "C" fn(bool),
    pub join_connection: extern "C" fn() -> crate::services::ByteSpan,
    pub kill_connecters: extern "C" fn(),
    pub last_joined: extern "C" fn() -> crate::services::ByteSpan,
    pub listen_admins: extern "C" fn(u16) -> bool,
    pub listen_clients: extern "C" fn(u16) -> bool,
    pub parse_connection: extern "C" fn(crate::services::ByteSpan, *mut u8, *mut c_void),
    pub remember_joined_server: extern "C" fn(ByteSpan),
    pub reset_restart_time: extern "C" fn(),
    pub set_info_company: extern "C" fn(*mut c_void, u8),
    pub set_join_info: extern "C" fn(*mut c_void, u8, *const c_void),
    pub set_network_server: extern "C" fn(bool),
    pub set_networking: extern "C" fn(bool),
    pub set_server_info_key: extern "C" fn(*mut c_void),
    pub udp_initialize: extern "C" fn(),
    pub udp_listen: extern "C" fn(),
    pub update_client_info: extern "C" fn(u32),
    pub update_game_info: extern "C" fn(),
    pub validate_client_name: extern "C" fn() -> bool,
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDNetworkLifecycleServices" ["probe"] => Services {
        admin_auth_configured,
        admins_close,
        admins_newgame,
        admins_shutdown,
        admins_welcome,
        allocate_server_info,
        auth_client_key,
        check_names,
        close_admin_listeners,
        close_client_listeners,
        connect_text_begin,
        connect_text_end,
        coordinator_close_client,
        coordinator_close_server,
        coordinator_register,
        create_client_connecter,
        fill_game_info,
        initialize_pools,
        join_connection,
        kill_connecters,
        last_joined,
        listen_admins,
        listen_clients,
        parse_connection,
        remember_joined_server,
        reset_restart_time,
        set_info_company,
        set_join_info,
        set_network_server,
        set_networking,
        set_server_info_key,
        udp_initialize,
        udp_listen,
        update_client_info,
        update_game_info,
        validate_client_name,
    };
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
    (s.kill_connecters)();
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
    disconnect_end(s);
}

pub(crate) fn disconnect_end(s: &Services) {
    /* Reinitialize the UDP stack, i.e. close all existing connections. */
    (s.udp_initialize)();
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
    (s.remember_joined_server)((s.join_connection)());
    debug!(net, 9, "status = CONNECTING");
    crate::network_client::set_join_status(
        f.client,
        crate::network_internal::NetworkJoinStatus::NETWORK_JOIN_STATUS_CONNECTING,
    );
    (f.client.show_join_window)();
    (s.create_client_connecter)();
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
    /// Native `std::string` storage for the resolved connection string.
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
fn connect_game(
    s: &Services,
    f: &FrameServices,
    session: &SessionServices,
    args: ConnectGame,
    work: Actions,
) -> bool {
    let ConnectGame {
        connection_string,
        default_company,
        join_server_password,
        resolved,
    } = args;
    debug!(
        net,
        9,
        "NetworkClientConnectGame(): connection_string={}",
        Bytes(unsafe { connection_string.bytes() })
    );
    // The native parser writes the company through a pointer to its base integer.
    let mut join_as = default_company.base();
    (s.parse_connection)(connection_string, &raw mut join_as, resolved);
    if !(session.network_available)() {
        return false;
    }
    if !(s.validate_client_name)() {
        return false;
    }
    (s.set_join_info)(resolved, join_as, join_server_password);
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

/// `NetworkInitGameInfo`.
fn init_game_info(s: &Services, f: &FrameServices, session: &SessionServices) {
    (s.fill_game_info)();
    /* The server is a client too */
    unsafe {
        f.connection
            .clients_on
            .write(u8::from(!((*(session.world)()).dedicated)()));
    };
    /* There should be always space for the server. */
    let info = (s.allocate_server_info)();
    (s.auth_client_key)();
    (s.set_server_info_key)(info);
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

/// `NetworkServerStart` up to its disconnect; `Err` is a recorded script exception or a
/// pending resumable close.
pub(crate) fn server_start(
    s: &Services,
    f: &FrameServices,
    session: &SessionServices,
    frame: *mut crate::session::Frame,
    work: Actions,
) -> Result<bool, ()> {
    if !(session.network_available)() {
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
        (s.check_names)();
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
    (s.udp_initialize)();
    debug!(net, 5, "Starting listeners for clients");
    if !(s.listen_clients)(f.command.company.shared.settings().server_port()) {
        return Ok(false);
    }
    /* Only listen for admins when the authentication is configured. */
    if (s.admin_auth_configured)() {
        debug!(net, 5, "Starting listeners for admins");
        if !(s.listen_admins)(f.command.company.shared.settings().server_admin_port()) {
            return Ok(false);
        }
    }
    /* Try to start UDP-server */
    debug!(net, 5, "Starting listeners for incoming server queries");
    (s.udp_listen)();
    (s.set_network_server)(true);
    (s.set_networking)(true);
    crate::network_frame::server_started();
    crate::network_client::set_own_client_id(f.client, ClientID::CLIENT_ID_SERVER);
    unsafe { f.connection.clients_connected.write(0) };
    init_game_info(s, f, session);
    if f.command.company.shared.settings().server_game_type()
        != ServerGameType::SERVER_GAME_TYPE_LOCAL
    {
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
    /* Update the static game info to set the values from the new game. */
    (s.update_game_info)();
    (s.reset_restart_time)();
    if (unsafe { &*(session.world)() }.dedicated)() {
        /* welcome possibly still connected admins - this can only happen on a dedicated server. */
        (s.admins_welcome)();
    } else {
        let company_services = f.command.company;
        let id = crate::company::get_first_playable_company_id(company_services);
        let company = crate::company::CompanyRef::get_if_valid(company_services, id);
        let info = crate::network_connection::ClientInfo::get_by_client_id(
            f.command.company.shared,
            ClientID::CLIENT_ID_SERVER,
        );
        if let Some(company) = company
            && !info.is_null()
        {
            (s.set_info_company)(info.as_ptr(), company.index().base());
            /*
             * If the company has not been named yet, the company was just started.
             * Otherwise it would have gotten a name already, so announce it as a new company.
             */
            if company.name_1() == STR_SV_UNNAMED && company.name().size == 0 {
                // SAFETY: `info` is the server's own non-null pool record.
                unsafe { crate::network_server::new_company(s, f, company, info) };
            }
        }
        (f.client.show_client_list)();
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
    session: &SessionServices,
    frame: *mut crate::session::Frame,
    work: Actions,
) {
    let password = (s.connect_text_begin)(frame, false);
    let resolved = (s.connect_text_begin)(frame, true);
    /* This means that we want to reconnect to the last host
     * We do this here, because it means that the network is really closed */
    connect_game(
        s,
        f,
        session,
        ConnectGame {
            connection_string: (s.last_joined)(),
            default_company: CompanyID::COMPANY_SPECTATOR,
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
pub extern "C" fn openttd_rust_network_initialize(
    s: &Services,
    f: &FrameServices,
    close_admins: bool,
) {
    initialize(s, f, close_admins);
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
    session: &SessionServices,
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
        session,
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
    use crate::session::Frame;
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
    extern "C" fn null() -> *mut std::ffi::c_void {
        std::ptr::null_mut()
    }
    extern "C" fn check_names() {
        event(String::from("check_names"));
    }
    extern "C" fn coordinator_close_client() {
        event(String::from("coordinator_close_client"));
    }
    extern "C" fn kill_connecters() {
        event(String::from("kill_connecters"));
    }
    extern "C" fn udp_initialize() {
        event(String::from("udp_initialize"));
    }
    extern "C" fn udp_listen() {
        event(String::from("udp_listen"));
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

    /// The lifecycle, frame and session services of a dedicated local server on port 3979.
    fn fixture() -> (
        Services,
        crate::network_frame::Services,
        crate::session::Services,
    ) {
        let settings = Box::leak(Box::new(crate::settings_type::SettingAddresses {
            server_port: Box::leak(Box::new(3979_u16)),
            server_game_type: Box::leak(Box::new(0_u8)),
            ..crate::settings_type::SettingAddresses::NULL
        }));
        let shared = Box::leak(Box::new(crate::services::Services {
            settings,
            ..crate::test_tables::SHARED
        }));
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
            own_client_id: Box::leak(Box::new(0_u32)),
            reconnect: Box::leak(Box::new(0_u8)),
            ..crate::network_client::Services::TEST_TABLE
        }));
        let connection = Box::leak(Box::new(crate::network_connection::Services {
            clients_connected: Box::leak(Box::new(0_u8)),
            clients_on: Box::leak(Box::new(0_u8)),
            ..crate::test_tables::NETWORK_CONNECTION
        }));
        let s = Services {
            admin_auth_configured: no,
            allocate_server_info: null,
            auth_client_key: nothing,
            check_names,
            coordinator_close_client,
            fill_game_info: nothing,
            initialize_pools: nothing1,
            kill_connecters,
            listen_clients,
            set_network_server: nothing1,
            set_networking: nothing1,
            set_server_info_key: nothing1,
            udp_initialize,
            udp_listen,
            ..crate::test_tables::NETWORK_LIFECYCLE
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
            network_available: yes,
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
        let started: [&str; 8] = [
            "check_names",
            &join_window,
            "coordinator_close_client",
            "kill_connecters",
            "udp_initialize",
            "udp_initialize",
            "listen 3979",
            "udp_listen",
        ];
        let after_pre = |tail: &[&str]| {
            let mut events = pre(2);
            events.extend(started.iter().chain(tail).map(|e| String::from(*e)));
            events
        };
        assert_eq!(run(b"exec scripts/pre_server.scr 0"), (Err(()), pre(1)));
        assert_eq!(run(b"exec scripts/pre_dedicated.scr 0"), (Err(()), pre(2)));
        assert_eq!(
            run(b"exec scripts/on_server.scr 0"),
            (Err(()), after_pre(&["exec scripts/on_server.scr 0"]))
        );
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
        crate::window_func::testing::observe(None);
        crate::window_func::testing::take();
    }
}
