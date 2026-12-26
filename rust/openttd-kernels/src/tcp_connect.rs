/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/core/tcp_connect.cpp`: basic functions to create connections without blocking, and
//! the connecters of `network.cpp` and `network_content.cpp`.
//!
//! # Threads
//! A [`Connecter`] belongs to the game: only a thread that holds the game-state mutex touches it.
//! Its resolver runs on a thread of its own and has the [`Resolution`], a copy of the connection
//! string and nothing else.
//!
//! # Ownership
//! [`CONNECTERS`] owns every connecter. C++ and [`check_callbacks`] share that ownership while
//! they need one connecter. The last owner's drop waits for the resolver, closes the sockets that
//! nobody was given, and then deletes the C++ object of a [`Kind::Native`]. That is
//! - after the walk of [`check_callbacks`] in which the connecter ended,
//! - in [`kill_all`], when the network closes and when the game exits, or
//! - where C++ gives up its handle, if that is later.
//!
//! # Safety contract
//! Every export runs with the game-state mutex held, or at exit, when no other thread is left but
//! resolvers. C++ passes a connecter that one of its handles owns, or, to the two
//! `openttd_rust_server_connecter_*` exports, one whose result is outstanding. The service table
//! is bound before `main` and lives for the process. A native connecter is given to one
//! [`Connecter`], which alone deletes it. No reference into [`CONNECTERS`] and no borrow of a cell
//! is live in a call to C++. Each `SAFETY` line below cites this contract.

use crate::address::{
    AddrInfo, AddrInfoEntry, NetworkAddress, ServerAddress, ServerAddressType,
    address_family_as_string, get_peer_address, socket_type_as_string,
};
use crate::debug::{Bytes, debug, level, lock};
use crate::game_state::{GameState, ServiceSlot};
use crate::network_config::{
    NETWORK_CONTENT_SERVER_PORT, NETWORK_DEFAULT_PORT, network_content_server_connection_string,
};
use crate::network_content::NetworkContentConnecter;
use crate::network_internal::{
    normalize_connection_string, parse_connection_string, show_network_error,
};
use crate::os_abstraction::system::{AF_INET6, AF_UNSPEC, AI_ADDRCONFIG, SOCK_STREAM};
use crate::os_abstraction::{
    FdSet, NetworkError, Socket, get_socket_error, select_write, set_no_delay, set_non_blocking,
    set_reuse_port,
};
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::table::strings::STR_NETWORK_ERROR_NOCONNECTION;
use crate::thread::start_new_thread;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::{CString, c_int};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// Native `TCPConnecter`: the callbacks of a connecter that C++ still has.
#[derive(Debug)]
pub struct TCPConnecter {
    _private: [u8; 0],
}

/// Native `TCPServerConnecter`, a face that C++ never builds: a [`Connecter`].
#[derive(Debug)]
pub struct TCPServerConnecter {
    _private: [u8; 0],
}

crate::abi::service_table! {
    fn abi_service_table;
    /// What a connecter calls that C++ still has. A socket is `(intptr_t)sock`.
    "OpenTTDTcpConnecterServices" ["tcp_connect"] => pub struct Services {
        /// `TCPClientConnecter::OnConnect` after its debug line: build the client's socket, run
        /// `on_client.scr` and start the client.
        pub client_connected: extern "C" fn(isize, ByteSpan),
        /// `_network_coordinator_client.ConnectToServer(invite_code, connecter)`.
        pub connect_to_server: extern "C" fn(ByteSpan, *mut TCPServerConnecter),
        /// `delete connecter`.
        pub destroy: extern "C" fn(*mut TCPConnecter),
        /// `connecter->OnConnect(s)`.
        pub on_connect: extern "C" fn(*mut TCPConnecter, isize),
        /// `connecter->OnFailure()`.
        pub on_failure: extern "C" fn(*mut TCPConnecter),
        /// `QueryNetworkGameSocketHandler::QueryServer(s, connection_string)`.
        pub query_connected: extern "C" fn(isize, ByteSpan),
        /// `TCPQueryConnecter::OnFailure` after its debug line: mark the server offline in the
        /// game list.
        pub query_failed: extern "C" fn(ByteSpan),
    }
}

/// The table C++ binds before `main`.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound table.
#[expect(unsafe_code, reason = "reads the process-wide slot")]
fn services() -> &'static Services {
    // SAFETY: The module's contract.
    unsafe { SERVICES.table() }
}

/// `TCPConnecter::Status`: the current status of the connecter.
///
/// We track the status like this to ensure everything is executed from the game-thread, and not
/// at another random time where we might not have the lock on the game-state.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Status(u8);

impl Status {
    /// `TCPConnecter` is created but resolving hasn't started.
    const INIT: Self = Self(0);
    /// The hostname is being resolved (threaded).
    const RESOLVING: Self = Self(1);
    /// Resolving failed.
    const FAILURE: Self = Self(2);
    /// We are currently connecting.
    const CONNECTING: Self = Self(3);
    /// The connection is established.
    const CONNECTED: Self = Self(4);
}

/// What the game and a connecter's resolver share.
#[derive(Debug)]
struct Resolution {
    /// `status`: the [`Status`], which both store.
    status: AtomicU8,
    /// `addresses`: addresses we can connect to, set before the status that announces them.
    addresses: OnceLock<Vec<AddrInfoEntry>>,
}

impl Resolution {
    fn status(&self) -> Status {
        Status(self.status.load(Ordering::SeqCst))
    }

    fn set_status(&self, status: Status) {
        self.status.store(status.0, Ordering::SeqCst);
    }

    /// `Resolve`: start resolving the hostname.
    ///
    /// This function must change the status to either [`Status::FAILURE`] or
    /// [`Status::CONNECTING`] before returning.
    fn resolve(&self, connection_string: &[u8], family: c_int) {
        /// `getaddrinfo_timeout_error_shown`: the warning is shown once in a process.
        static GETADDRINFO_TIMEOUT_ERROR_SHOWN: AtomicBool = AtomicBool::new(false);

        /* Port is already guaranteed part of the connection_string. */
        let mut address = parse_connection_string(connection_string, 0);

        let port_name = CString::new(address.get_port().to_string()).expect("digits hold no NUL");
        // The name ends at its first NUL, as `c_str()` did. An empty one stays an empty name,
        // which Linux refuses and Windows answers with its own addresses; no name at all would be
        // the loopback address.
        let hostname: Vec<u8> = address
            .get_hostname()
            .iter()
            .copied()
            .take_while(|&c| c != 0)
            .collect();
        let hostname = CString::new(hostname).expect("the name ends before a NUL");

        let start = Instant::now();
        let ai = AddrInfo::lookup(
            Some(&hostname),
            &port_name,
            (AF_UNSPEC, SOCK_STREAM, AI_ADDRCONFIG),
        );
        let duration = start.elapsed();
        if !GETADDRINFO_TIMEOUT_ERROR_SHOWN.load(Ordering::Relaxed)
            && duration >= Duration::from_secs(5)
        {
            debug!(
                net,
                0,
                "getaddrinfo() for address \"{}\" took {} seconds",
                Bytes(connection_string),
                duration.as_secs()
            );
            debug!(
                net,
                0,
                "  This is likely an issue in the DNS name resolver's configuration causing it to time out"
            );
            GETADDRINFO_TIMEOUT_ERROR_SHOWN.store(true, Ordering::Relaxed);
        }

        let Ok(ai) = ai else {
            debug!(
                net,
                0,
                "Failed to resolve DNS for {}",
                Bytes(connection_string)
            );
            self.set_status(Status::FAILURE);
            return;
        };

        let ai = ai.iter().map(AddrInfoEntry::new).collect();
        self.on_resolved(ai, connection_string, family);

        // The game's store of `RESOLVING` can still follow and hide this one (#1016).
        self.set_status(Status::CONNECTING);
    }

    /// `OnResolved`: callback when resolving is done.
    fn on_resolved(&self, ai: Vec<AddrInfoEntry>, connection_string: &[u8], family: c_int) {
        let addresses = order_addresses(ai, family);

        if level(|s| s.net) >= 6 {
            if addresses.is_empty() {
                debug!(net, 6, "{} did not resolve", Bytes(connection_string));
            } else {
                debug!(net, 6, "{} resolved in:", Bytes(connection_string));
                for address in &addresses {
                    let text = address.network_address().get_address_as_string(true);
                    debug!(net, 6, "- {}", Bytes(&text));
                }
            }
        }

        self.addresses
            .set(addresses)
            .expect("a connecter resolves once");
    }
}

/// The addresses of `ai` that a connecter for `family` tries, in its order.
fn order_addresses(ai: Vec<AddrInfoEntry>, family: c_int) -> Vec<AddrInfoEntry> {
    /* Apply "Happy Eyeballs" if it is likely IPv6 is functional. */

    /* Detect if IPv6 is likely to succeed or not: when we see an IPv4 before an IPv6, this most
     * likely means there is no IPv6 available on the system, so keep the order of this list. */
    let resort = ai.first().is_none_or(|runp| runp.ai_family == AF_INET6);

    /* Skip entries if the family is set and it is not matching. */
    let wanted = ai
        .into_iter()
        .filter(|runp| family == AF_UNSPEC || family == runp.ai_family);
    if !resort {
        return wanted.collect();
    }

    /* If we want to resort, make the list like IPv6 / IPv4 / IPv6 / IPv4 / ..
     * for how ever many (round-robin) DNS entries we have. */
    let (mut addresses_ipv6, mut addresses_ipv4): (VecDeque<_>, VecDeque<_>) =
        wanted.partition(|runp| runp.ai_family == AF_INET6);
    let mut addresses = Vec::new();
    while !addresses_ipv4.is_empty() || !addresses_ipv6.is_empty() {
        addresses.extend(addresses_ipv6.pop_front());
        addresses.extend(addresses_ipv4.pop_front());
    }
    addresses
}

/// The subclasses of `TCPConnecter`, which differ in their callbacks.
#[derive(Debug)]
enum Kind {
    /// `TCPClientConnecter`: non blocking connection create to actually connect to servers.
    Client {
        /// The address as the player gave it.
        connection_string: Vec<u8>,
    },
    /// `TCPQueryConnecter`: non blocking connection to query servers for their game info.
    Query {
        /// The address as the game list has it.
        connection_string: Vec<u8>,
    },
    /// `NetworkContentConnecter`: connect to the content server.
    Content(NetworkContentConnecter),
    /// A connecter whose callbacks are C++.
    Native(NativeConnecter),
}

impl Kind {
    /// `OnConnect`: callback when the connection succeeded, with the socket that we opened.
    fn on_connect(&self, s: Socket) {
        match self {
            Self::Client { connection_string } => {
                debug!(
                    net,
                    9,
                    "Client::OnConnect(): connection_string={}",
                    Bytes(connection_string)
                );
                (services().client_connected)(s.to_service(), ByteSpan::of(connection_string));
            }
            Self::Query { connection_string } => {
                debug!(
                    net,
                    9,
                    "Query::OnConnect(): connection_string={}",
                    Bytes(connection_string)
                );
                (services().query_connected)(s.to_service(), ByteSpan::of(connection_string));
            }
            Self::Content(content) => content.on_connect(s),
            Self::Native(native) => (services().on_connect)(native.0, s.to_service()),
        }
    }

    /// `OnFailure`: callback for when the connection attempt failed.
    fn on_failure(&self) {
        match self {
            Self::Client { connection_string } => {
                debug!(
                    net,
                    9,
                    "Client::OnFailure(): connection_string={}",
                    Bytes(connection_string)
                );
                show_network_error(STR_NETWORK_ERROR_NOCONNECTION);
            }
            Self::Query { connection_string } => {
                debug!(
                    net,
                    9,
                    "Query::OnFailure(): connection_string={}",
                    Bytes(connection_string)
                );
                (services().query_failed)(ByteSpan::of(connection_string));
            }
            Self::Content(content) => content.on_failure(),
            Self::Native(native) => (services().on_failure)(native.0),
        }
    }
}

/// The C++ object with the callbacks of a connecter, deleted when dropped.
#[derive(Debug)]
struct NativeConnecter(*mut TCPConnecter);

impl Drop for NativeConnecter {
    fn drop(&mut self) {
        (services().destroy)(self.0);
    }
}

/// What a `TCPServerConnecter` adds to a connecter.
#[derive(Debug)]
struct Server {
    /// `server_address`: address we are connecting to.
    server_address: ServerAddress,
    /// `socket`: the socket when a connection is established.
    socket: Cell<Socket>,
}

/// `TCPConnecter`: "helper" class for creating TCP connections in a non-blocking manner.
#[derive(Debug)]
pub struct Connecter {
    /// `resolve_thread`: thread used during resolving.
    resolve_thread: RefCell<Option<JoinHandle<()>>>,
    /// The status and the addresses.
    resolution: Arc<Resolution>,
    /// `killed`: whether this connecter is marked as killed.
    killed: Cell<bool>,
    /// Whether this connecter has ended, so that the walk that saw it removes it.
    done: Cell<bool>,
    /// `current_address`: current index in addresses we are trying.
    current_address: Cell<usize>,
    /// `sockets`: pending `connect()` attempts, with `sock_to_address`: the real address each is
    /// connecting to, used for debug statements.
    sockets: RefCell<Vec<(Socket, NetworkAddress)>>,
    /// `last_attempt`: time we last tried to connect.
    last_attempt: Cell<Instant>,
    /// `connection_string`: current address we are connecting to (before resolving).
    connection_string: Vec<u8>,
    /// `bind_address`: address we're binding to, if any.
    bind_address: RefCell<NetworkAddress>,
    /// `family`: family we are using to connect with.
    family: c_int,
    /// The part of a `TCPServerConnecter`.
    server: Option<Server>,
    /// The callbacks. Dropped after `Connecter::drop`, so they outlive the resolver.
    kind: Kind,
}

/// Starts the resolver of a connecter.
type StartResolver = fn(&Connecter) -> Option<JoinHandle<()>>;

/// Start [`Resolution::resolve`] on a thread of its own, or `None` if the system starts none.
fn start_resolver(connecter: &Connecter) -> Option<JoinHandle<()>> {
    /// `thread_startup_mutex` of `StartNewThread`.
    static THREAD_STARTUP_MUTEX: Mutex<()> = Mutex::new(());

    let resolution = Arc::clone(&connecter.resolution);
    let connection_string = connecter.connection_string.clone();
    let family = connecter.family;
    // The resolver begins once this has returned from starting it, as in the original. Without
    // the wait it could end before the game's store of `RESOLVING` more often than there (#1016).
    let _startup = lock(&THREAD_STARTUP_MUTEX);
    start_new_thread(shared(), "ottd:resolve", move || {
        drop(lock(&THREAD_STARTUP_MUTEX));
        resolution.resolve(&connection_string, family);
    })
}

impl Connecter {
    /// `TCPConnecter()`: a connecter to `connection_string`, which names its port.
    fn new(connection_string: Vec<u8>, kind: Kind) -> Self {
        Self {
            resolve_thread: RefCell::new(None),
            resolution: Arc::new(Resolution {
                status: AtomicU8::new(Status::INIT.0),
                addresses: OnceLock::new(),
            }),
            killed: Cell::new(false),
            done: Cell::new(false),
            current_address: Cell::new(0),
            sockets: RefCell::new(Vec::new()),
            last_attempt: Cell::new(Instant::now()),
            connection_string,
            bind_address: RefCell::new(NetworkAddress::default()),
            family: AF_UNSPEC,
            server: None,
            kind,
        }
    }

    /// `TCPServerConnecter(connection_string, default_port)`: create a new connecter for the
    /// server.
    /// - `connection_string`: the address to connect to.
    /// - `default_port`: if not indicated in `connection_string`, what port to use.
    fn new_server(connection_string: &[u8], default_port: u16, kind: Kind) -> Rc<Self> {
        let server_address = ServerAddress::parse(connection_string, default_port, None);
        let connection_string = match server_address.r#type {
            ServerAddressType::SERVER_ADDRESS_DIRECT => server_address.connection_string.clone(),
            _ => Vec::new(),
        };
        let mut connecter = Self::new(connection_string, kind);
        connecter.server = Some(Server {
            server_address,
            socket: Cell::new(Socket::INVALID_SOCKET),
        });
        let connecter = Rc::new(connecter);
        connecter.start_server();
        connecter
    }

    /// The part of `TCPServerConnecter(connection_string, default_port)` that needs the connecter
    /// at its final address: the Game Coordinator keeps the pointer, and may answer at once.
    fn start_server(self: &Rc<Self>) {
        let Some(Server { server_address, .. }) = &self.server else {
            return;
        };
        match server_address.r#type {
            ServerAddressType::SERVER_ADDRESS_DIRECT => {}
            ServerAddressType::SERVER_ADDRESS_INVITE_CODE => {
                self.resolution.set_status(Status::CONNECTING);
                (services().connect_to_server)(
                    ByteSpan::of(&server_address.connection_string),
                    Rc::as_ptr(self).cast_mut().cast(),
                );
            }
            _ => not_reached(),
        }
    }

    /// `Kill`: kill this connecter. It will abort as soon as it can and not call any of the
    /// callbacks.
    fn kill(&self) {
        /* Delay the removing of the socket till the next CheckActivity(). */
        self.killed.set(true);
    }

    /// `Connect`: start a connection to the indicated address.
    fn connect(&self, address: &AddrInfoEntry) {
        let sock = Socket::open(address.ai_family, address.ai_socktype, address.ai_protocol);
        if sock == Socket::INVALID_SOCKET {
            let mut error = NetworkError::get_last();
            debug!(
                net,
                0,
                "Could not create {} {} socket: {}",
                socket_type_as_string(address.ai_socktype),
                address_family_as_string(address.ai_family),
                Bytes(error.as_string())
            );
            return;
        }

        if !set_reuse_port(sock) {
            let mut error = NetworkError::get_last();
            debug!(
                net,
                0,
                "Setting reuse-port mode failed: {}",
                Bytes(error.as_string())
            );
        }

        let mut bind_address = self.bind_address.borrow_mut();
        if bind_address.get_port() > 0
            && let Err(mut error) = sock.bind(bind_address.get_address_bytes())
        {
            debug!(
                net,
                1,
                "Could not bind socket on {}: {}",
                Bytes(&bind_address.get_address_as_string(true)),
                Bytes(error.as_string())
            );
            sock.close();
            return;
        }

        if !set_no_delay(sock) {
            let mut error = NetworkError::get_last();
            debug!(
                net,
                1,
                "Setting TCP_NODELAY failed: {}",
                Bytes(error.as_string())
            );
        }
        if !set_non_blocking(sock) {
            let mut error = NetworkError::get_last();
            debug!(
                net,
                0,
                "Setting non-blocking mode failed: {}",
                Bytes(error.as_string())
            );
        }

        let mut network_address = address.network_address();
        debug!(
            net,
            5,
            "Attempting to connect to {}",
            Bytes(&network_address.get_address_as_string(true))
        );

        if let Err(mut error) = sock.connect(network_address.get_address_bytes())
            && !error.is_connect_in_progress()
        {
            sock.close();

            debug!(
                net,
                1,
                "Could not connect to {}: {}",
                Bytes(&network_address.get_address_as_string(true)),
                Bytes(error.as_string())
            );
            return;
        }

        self.sockets.borrow_mut().push((sock, network_address));
    }

    /// `TryNextAddress`: start the `connect()` for the next address in the list. Returns true iff
    /// a new `connect()` is attempted.
    fn try_next_address(&self) -> bool {
        let addresses = self
            .resolution
            .addresses
            .get()
            .map_or(&[][..], Vec::as_slice);
        let Some(address) = addresses.get(self.current_address.get()) else {
            return false;
        };

        self.last_attempt.set(Instant::now());
        self.current_address.set(self.current_address.get() + 1);
        self.connect(address);

        true
    }

    /// `CheckActivity` of the connecter's class: check if there was activity for this connecter.
    /// Returns true iff the connecter is done and can be cleaned up.
    fn check_activity(&self) -> bool {
        if self.killed.get() {
            return true;
        }

        let Some(server) = &self.server else {
            return self.check_connection(start_resolver);
        };
        match server.server_address.r#type {
            ServerAddressType::SERVER_ADDRESS_DIRECT => self.check_connection(start_resolver),

            ServerAddressType::SERVER_ADDRESS_INVITE_CODE => {
                /* Check if a result has come in. */
                match self.resolution.status() {
                    Status::FAILURE => {
                        self.kind.on_failure();
                        true
                    }
                    Status::CONNECTED => {
                        self.kind.on_connect(server.socket.get());
                        true
                    }
                    _ => false,
                }
            }

            _ => not_reached(),
        }
    }

    /// `TCPConnecter::CheckActivity` for a connecter that is not killed.
    fn check_connection(&self, start: StartResolver) -> bool {
        match self.resolution.status() {
            Status::INIT => {
                /* Start the thread delayed, so the vtable is loaded. This allows classes
                 * to overload functions used by Resolve() (in case threading is disabled). */
                if let Some(thread) = start(self) {
                    self.resolve_thread.replace(Some(thread));
                    // This hides the status of a resolver that has already ended, and then the
                    // connecter waits for ever, as in the original (#1016).
                    self.resolution.set_status(Status::RESOLVING);
                    return false;
                }

                /* No threads, do a blocking resolve. */
                self.resolution
                    .resolve(&self.connection_string, self.family);

                /* Continue as we are either failed or can start the first
                 * connection. The rest of this function handles exactly that. */
            }

            /* Wait till Resolve() comes back with an answer (in case it runs threaded). */
            Status::RESOLVING => return false,

            Status::FAILURE => {
                /* Ensure the OnFailure() is called from the game-thread instead of the
                 * resolve-thread, as otherwise we can get into some threading issues. */
                self.kind.on_failure();
                return true;
            }

            _ => {}
        }

        /* If there are no attempts pending, connect to the next. */
        if self.sockets.borrow().is_empty() {
            if !self.try_next_address() {
                /* There were no more addresses to try, so we failed. */
                self.kind.on_failure();
                return true;
            }
            return false;
        }

        let mut write_fd = FdSet::new(self.sockets.borrow().iter().map(|&(socket, _)| socket));
        match select_write(&mut write_fd) {
            /* select() failed; hopefully next try it doesn't. */
            Err(mut error) => {
                /* select() normally never fails; so hopefully it works next try! */
                debug!(net, 1, "select() failed: {}", Bytes(error.as_string()));
                false
            }
            /* No socket updates. */
            Ok(0) => self.no_socket_updates(Instant::now()),
            Ok(_) => self.socket_updates(&write_fd),
        }
    }

    /// The part of `CheckActivity` where no pending socket has news at `now`.
    fn no_socket_updates(&self, now: Instant) -> bool {
        /* Wait 250ms between attempting another address. */
        if now < self.last_attempt.get() + Duration::from_millis(250) {
            return false;
        }

        /* Try the next address in the list. */
        if self.try_next_address() {
            return false;
        }

        /* Wait up to 3 seconds since the last connection we started. */
        if now < self.last_attempt.get() + Duration::from_millis(3000) {
            return false;
        }

        /* More than 3 seconds no socket reported activity, and there are no
         * more address to try. Timeout the attempt. */
        debug!(
            net,
            0,
            "Timeout while connecting to {}",
            Bytes(&self.connection_string)
        );

        self.close_sockets();

        self.kind.on_failure();
        true
    }

    /// The part of `CheckActivity` where some of the pending sockets have news.
    fn socket_updates(&self, write_fd: &FdSet) -> bool {
        /* If a socket is writeable, it is either in error-state or connected.
         * Remove all sockets that are in error-state and mark the first that is
         * not in error-state as the socket we will use for our connection. */
        let mut connected_socket = None;
        self.sockets.borrow_mut().retain_mut(|(socket, address)| {
            let mut socket_error = get_socket_error(*socket);
            if socket_error.has_error() {
                debug!(
                    net,
                    1,
                    "Could not connect to {}: {}",
                    Bytes(&address.get_address_as_string(true)),
                    Bytes(socket_error.as_string())
                );
                socket.close();
                return false;
            }

            /* No error but writeable means connected. */
            if connected_socket.is_none() && write_fd.contains(*socket) {
                connected_socket = Some(*socket);
            }

            true
        });

        /* All the writable sockets were in error state. So nothing is connected yet. */
        let Some(connected_socket) = connected_socket else {
            return false;
        };

        /* Close all sockets except the one we picked for our connection. */
        self.sockets
            .borrow_mut()
            .retain(|&(socket, _)| socket != connected_socket);
        self.close_sockets();

        debug!(net, 3, "Connected to {}", Bytes(&self.connection_string));
        if level(|s| s.net) >= 5 {
            let name = get_peer_address(connected_socket).get_address_as_string(true);
            debug!(net, 5, "- using {}", Bytes(&name));
        }

        self.kind.on_connect(connected_socket);
        self.resolution.set_status(Status::CONNECTED);
        true
    }

    /// Close every pending socket.
    fn close_sockets(&self) {
        for (socket, _) in self.sockets.take() {
            socket.close();
        }
    }
}

impl Drop for Connecter {
    fn drop(&mut self) {
        if let Some(thread) = self.resolve_thread.take() {
            // A panic of the resolver aborts the game, so it always ends by returning.
            let _ = thread.join();
        }

        self.close_sockets();
    }
}

/// `TCPConnecter::connecters`: list of connections that are currently being created.
struct Connecters {
    /// The list.
    connecters: Vec<Rc<Connecter>>,
    /// How often [`kill_all`] has emptied it, which ends a walk of it.
    kills: u64,
}

static CONNECTERS: GameState<Connecters> = GameState::new(Connecters {
    connecters: Vec::new(),
    kills: 0,
});

/// `f` on the list; `f` calls nothing that can reach the list again.
#[expect(unsafe_code, reason = "borrows the process-wide list")]
fn with<R>(f: impl FnOnce(&mut Connecters) -> R) -> R {
    // SAFETY: The module's contract; no caller's `f` runs a callback or drops a connecter.
    f(unsafe { &mut *CONNECTERS.get() })
}

/// `TCPConnecter::Create`: create the connecter, and initiate connecting by putting it in the
/// collection of TCP connections to make.
fn create(connecter: Rc<Connecter>) {
    with(|c| c.connecters.push(connecter));
}

/// `TCPConnecter::Create<TCPClientConnecter>(connection_string)`.
pub(crate) fn create_client(connection_string: &[u8]) {
    create(Connecter::new_server(
        connection_string,
        NETWORK_DEFAULT_PORT,
        Kind::Client {
            connection_string: connection_string.to_vec(),
        },
    ));
}

/// `TCPConnecter::Create<TCPQueryConnecter>(connection_string)`.
fn create_query(connection_string: &[u8]) {
    create(Connecter::new_server(
        connection_string,
        NETWORK_DEFAULT_PORT,
        Kind::Query {
            connection_string: connection_string.to_vec(),
        },
    ));
}

/// `TCPConnecter::Create<NetworkContentConnecter>(NetworkContentServerConnectionString())`.
pub(crate) fn create_content(content: NetworkContentConnecter) {
    create(Rc::new(Connecter::new(
        normalize_connection_string(
            &network_content_server_connection_string(),
            NETWORK_CONTENT_SERVER_PORT,
        ),
        Kind::Content(content),
    )));
}

/// `TCPConnecter::CheckCallbacks`: check whether we need to call the callback, i.e. whether we
/// have connected or aborted and call the appropriate callback for that. It's done this way to
/// ease on the locking that would otherwise be needed everywhere.
///
/// A callback may create a connecter, which the next call visits first, kill one, or empty the
/// list, which ends the walk.
fn check_callbacks() {
    let (count, kills) = with(|c| (c.connecters.len(), c.kills));
    for index in 0..count {
        let connecter = with(|c| {
            if c.kills == kills {
                c.connecters.get(index).cloned()
            } else {
                None
            }
        });
        let Some(connecter) = connecter else { return };
        connecter.done.set(connecter.check_activity());
    }

    let done: Vec<_> = with(|c| {
        c.connecters
            .extract_if(.., |connecter| connecter.done.get())
            .collect()
    });
    // Their drop may wait for a resolver and calls C++.
    drop(done);
}

/// `TCPConnecter::KillAll`: kill all connection attempts.
pub(crate) fn kill_all() {
    let connecters = with(|c| {
        c.kills += 1;
        std::mem::take(&mut c.connecters)
    });
    // As above.
    drop(connecters);
}

/// Bind the C++ table before `main`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_tcp_connecter_bind(services: &'static Services) {
    SERVICES.exchange(services);
}

/// `TCPConnecter::CheckCallbacks` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_tcp_connecter_check_callbacks() {
    check_callbacks();
}

/// `TCPConnecter::Create` for a connecter with C++ callbacks, `native`, which the connecter
/// deletes. Returns a handle, which `openttd_rust_tcp_connecter_release` gives up.
/// - `connection_string`: the address to connect to.
/// - `default_port`: if not indicated in `connection_string`, what port to use.
/// - `bind_address`: the local bind address to use, without a port to let the OS find one.
/// - `family`: the only family to connect with, or `AF_UNSPEC`.
///
/// # Safety
/// The module's contract, and `connection_string` is readable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_tcp_connecter_create(
    native: *mut TCPConnecter,
    connection_string: ByteSpan,
    default_port: u16,
    bind_address: &NetworkAddress,
    family: c_int,
) -> *const Connecter {
    // SAFETY: The caller's contract.
    let connection_string = unsafe { connection_string.bytes() };
    let mut connecter = Connecter::new(
        normalize_connection_string(connection_string, default_port),
        Kind::Native(NativeConnecter(native)),
    );
    connecter.bind_address = RefCell::new(bind_address.clone());
    connecter.family = family;
    let connecter = Rc::new(connecter);
    create(Rc::clone(&connecter));
    Rc::into_raw(connecter)
}

/// `TCPConnecter::Create<TCPQueryConnecter>` for C++.
///
/// # Safety
/// `connection_string` is readable, and stays so in the call of the Game Coordinator.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_tcp_connecter_create_query(connection_string: ByteSpan) {
    // SAFETY: The caller's contract.
    create_query(unsafe { connection_string.bytes() });
}

/// `TCPConnecter::Kill` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_tcp_connecter_kill(connecter: &Connecter) {
    connecter.kill();
}

/// `TCPConnecter::KillAll` for C++, at exit: the destruction of the original's list.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_tcp_connecter_kill_all() {
    kill_all();
}

/// Give up a handle.
///
/// # Safety
/// `openttd_rust_tcp_connecter_create` returned `connecter`, and nothing uses the handle again.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_tcp_connecter_release(connecter: *const Connecter) {
    // SAFETY: The caller's contract; every handle comes from `Rc::into_raw`.
    drop(unsafe { Rc::from_raw(connecter) });
}

/// `TCPServerConnecter::SetConnected` for C++: the connection was successfully established. This
/// socket is fully setup and ready to send/recv game protocol packets.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_server_connecter_set_connected(connecter: &Connecter, sock: Socket) {
    native_assert!(sock != Socket::INVALID_SOCKET);

    if let Some(server) = &connecter.server {
        server.socket.set(sock);
    }
    connecter.resolution.set_status(Status::CONNECTED);
}

/// `TCPServerConnecter::SetFailure` for C++: the connection couldn't be established.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_server_connecter_set_failure(connecter: &Connecter) {
    connecter.resolution.set_status(Status::FAILURE);
}

#[cfg(test)]
pub(crate) mod tests;
