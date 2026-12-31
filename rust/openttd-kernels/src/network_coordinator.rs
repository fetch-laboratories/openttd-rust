/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network/network_coordinator.cpp` and `.h`: Game Coordinator sending/receiving part of the
//! network protocol. For more detail about what the Game Coordinator does, please see
//! `docs/game_coordinator.md`.
//!
//! For servers:
//!  - Server sends `SERVER_REGISTER`.
//!  - Game Coordinator probes server to check if it can directly connect.
//!  - Game Coordinator sends `GC_REGISTER_ACK` with type of connection.
//!  - Server sends every 30 seconds `SERVER_UPDATE`.
//!
//! For clients (listing):
//!  - Client sends `CLIENT_LISTING`.
//!  - Game Coordinator returns the full list of public servers via `GC_LISTING` (multiple packets).
//!
//! For clients (connecting):
//!  - Client sends `CLIENT_CONNECT`.
//!  - Game Coordinator checks what type of connections the servers supports:
//!    1. Direct connect?
//!        - Send the client a `GC_CONNECT` with the peer address.
//!        - a) Client connects, client sends `CLIENT_CONNECTED` to Game Coordinator.
//!        - b) Client connect fails, client sends `CLIENT_CONNECT_FAILED` to Game Coordinator.
//!    2. STUN?
//!        - Game Coordinator sends `GC_STUN_REQUEST` to server/client (asking for both IPv4 and
//!          IPv6 STUN requests).
//!        - Game Coordinator collects what combination works and sends `GC_STUN_CONNECT` to
//!          server/client.
//!        - a) Server/client connect, client sends `CLIENT_CONNECTED` to Game Coordinator.
//!        - b) Server/client connect fails, both send `SERCLI_CONNECT_FAILED` to Game Coordinator.
//!        - Game Coordinator tries other combination if available.
//!    3. TURN?
//!        - Game Coordinator sends `GC_TURN_CONNECT` to server/client.
//!        - a) Server/client connect, client sends `CLIENT_CONNECTED` to Game Coordinator.
//!        - b) Server/client connect fails, both send `SERCLI_CONNECT_FAILED` to Game Coordinator.
//!  - If all fails, Game Coordinator sends `GC_CONNECT_FAILED` to indicate no connection is
//!    possible.
//!
//! # Ownership
//! The one client is process-wide. Its state is borrowed only inside [`with`], whose closures call
//! nothing that leaves this module but the drop of a STUN or TURN handler, which reaches no state
//! here. Its socket is a static of its own, which only the functions of `network_tcp.rs` reach, by
//! its address. It owns the STUN and TURN handlers, and shares each connecter with the list of
//! `tcp_connect.rs`.
//!
//! # Safety contract
//! The game-state mutex serializes every access. Each `SAFETY` line below cites this contract.

use crate::address::{NetworkAddress, get_peer_address};
use crate::company_type::CompanyID;
use crate::debug::{Bytes, debug};
use crate::error::{WarningLevel, show_error_message};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::misc::steady_clock_nanoseconds;
use crate::network::{network_dedicated, network_server};
use crate::network_config::{
    COMPAT_MTU, NETWORK_COORDINATOR_SERVER_PORT, NETWORK_COORDINATOR_VERSION,
    NETWORK_ERROR_DETAIL_LENGTH, NETWORK_GAME_INFO_VERSION, NETWORK_HOSTNAME_LENGTH,
    NETWORK_HOSTNAME_PORT_LENGTH, NETWORK_INVITE_CODE_LENGTH, NETWORK_INVITE_CODE_SECRET_LENGTH,
    NETWORK_TOKEN_LENGTH, TCP_MTU, network_coordinator_connection_string,
};
use crate::network_core;
use crate::network_frame::packet_recv_text;
use crate::network_game_info::{
    NamedGRFIdentifier, NewGRFLookupTable, check_game_compatibility,
    deserialize_grf_identifier_with_name, deserialize_network_game_info,
    serialize_current_network_game_info,
};
use crate::network_gamelist::{self, NetworkGameStatus, network_game_list_add_item};
use crate::network_gui::NetworkRelayWindowCloseData;
use crate::network_internal::update_network_game_window;
use crate::network_server::ClientListener;
use crate::network_stun::{self as stun, ClientNetworkStunSocketHandler};
use crate::network_tcp::{self as tcp, CloseConnection, NetworkTCPSocketHandler, OwnedHandler};
use crate::network_turn::{self as turn, ClientNetworkTurnSocketHandler};
use crate::network_type::ServerGameType;
use crate::newgrf_config::clear_grf_config_list;
use crate::os_abstraction::Socket;
use crate::os_abstraction::system::{AF_INET, AF_INET6, AF_UNSPEC};
use crate::owned_bytes;
use crate::packet::{self, State};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::session::{Frame, Services as Session};
use crate::settings_type::{UseRelayService, settings_client};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID};
use crate::table::strings::{
    STR_NETWORK_ERROR_COORDINATOR_ISOLATED, STR_NETWORK_ERROR_COORDINATOR_ISOLATED_DETAIL,
    STR_NETWORK_ERROR_COORDINATOR_REGISTRATION_FAILED,
    STR_NETWORK_ERROR_COORDINATOR_REUSE_OF_INVITE_CODE,
};
use crate::tcp_connect::{self, Connecter, TCPConnecter};
use crate::tcp_coordinator::{
    self, ConnectionType, NetworkCoordinatorErrorType, PacketCoordinatorType,
};
use crate::tcp_listen::{TCPListenHandler as _, validate_client};
use crate::window_func::{close_window_by_class, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber};
use std::collections::BTreeMap;
use std::ffi::c_int;
use std::ops::Bound::{Excluded, Unbounded};
use std::rc::Rc;

/// A second of `steady_clock`, in nanoseconds.
const SECOND: i64 = 1_000_000_000;
/// `NETWORK_COORDINATOR_DELAY_BETWEEN_UPDATES`: how many time between updates the server sends to
/// the Game Coordinator.
const NETWORK_COORDINATOR_DELAY_BETWEEN_UPDATES: i64 = 30 * SECOND;
/// `IDLE_TIMEOUT`: the idle timeout; when to close the connection because it's idle.
const IDLE_TIMEOUT: i64 = 60 * SECOND;

/// `_network_server_connection_type`: what type of connection the Game Coordinator detected we are
/// on. C++ reads it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_server_connection_type")]
static NETWORK_SERVER_CONNECTION_TYPE: GameState<ConnectionType> =
    GameState::new(ConnectionType::CONNECTION_TYPE_UNKNOWN);
/// `_network_server_invite_code`: our invite code as indicated by the Game Coordinator. C++ reads
/// it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_server_invite_code")]
static NETWORK_SERVER_INVITE_CODE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// A copy of `_network_server_invite_code`.
#[expect(unsafe_code, reason = "a copy of the serialized static")]
pub(crate) fn network_server_invite_code() -> Vec<u8> {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { (&*NETWORK_SERVER_INVITE_CODE.get()).to_vec() }
}

/// `_network_server_connection_type`.
#[expect(unsafe_code, reason = "a load of a process-wide static")]
fn network_server_connection_type() -> ConnectionType {
    // SAFETY: The module's contract; one load.
    unsafe { *NETWORK_SERVER_CONNECTION_TYPE.get() }
}

/// `_network_server_connection_type = connection_type`.
#[expect(unsafe_code, reason = "a store of a process-wide static")]
fn set_network_server_connection_type(connection_type: ConnectionType) {
    // SAFETY: The module's contract; one store.
    unsafe { *NETWORK_SERVER_CONNECTION_TYPE.get() = connection_type };
}

/// A pending (invite-code, connecter).
type PendingConnecter = (Vec<u8>, Rc<Connecter>);

/// `ClientNetworkCoordinatorSocketHandler`: class for handling the client side of the Game
/// Coordinator connection. Times are of `steady_clock`, in nanoseconds.
struct ClientNetworkCoordinatorSocketHandler {
    /// When to send the next update (if server and public).
    next_update: i64,
    /// Based on tokens, the current (invite-code, connecter) that are pending.
    connecter: BTreeMap<Rc<[u8]>, PendingConnecter>,
    /// Based on invite codes, the current connecters that are pending.
    connecter_pre: BTreeMap<Rc<[u8]>, Rc<Connecter>>,
    /// All pending STUN handlers, stored by token:family.
    stun_handlers: BTreeMap<Vec<u8>, BTreeMap<c_int, OwnedHandler<ClientNetworkStunSocketHandler>>>,
    /// Pending TURN handler (if any), stored by token.
    turn_handlers: BTreeMap<Vec<u8>, OwnedHandler<ClientNetworkTurnSocketHandler>>,
    /// Pending connecter to the game server.
    game_connecter: Option<Rc<Connecter>>,
    /// Last received cursor for the [`newgrf_lookup_table`](Self::newgrf_lookup_table) updates.
    newgrf_lookup_table_cursor: u32,
    /// Table to look up `NewGRF`s in the `GC_LISTING` packets.
    newgrf_lookup_table: NewGRFLookupTable,
    /// The last time there was network activity.
    last_activity: i64,
    /// Are we connecting to the Game Coordinator?
    connecting: bool,
    /// `last_attempt_backoff` of `SendReceive`, in seconds.
    last_attempt_backoff: i64,
    /// `first_reconnect` of `SendReceive`.
    first_reconnect: bool,
    /// `last_attempt` of `SendReceive`.
    last_attempt: i64,
}

/// `_network_coordinator_client`: the connection to the Game Coordinator.
static CLIENT: GameState<ClientNetworkCoordinatorSocketHandler> =
    GameState::new(ClientNetworkCoordinatorSocketHandler {
        next_update: 0,
        connecter: BTreeMap::new(),
        connecter_pre: BTreeMap::new(),
        stun_handlers: BTreeMap::new(),
        turn_handlers: BTreeMap::new(),
        game_connecter: None,
        newgrf_lookup_table_cursor: 0,
        newgrf_lookup_table: NewGRFLookupTable::new(),
        last_activity: 0,
        connecting: false,
        last_attempt_backoff: 1,
        first_reconnect: true,
        last_attempt: 0,
    });
/// The base `NetworkTCPSocketHandler` of `_network_coordinator_client`.
static SOCKET: GameState<NetworkTCPSocketHandler> =
    GameState::new(NetworkTCPSocketHandler::new(Socket::INVALID_SOCKET));

/// `f` on the client's state.
#[expect(unsafe_code, reason = "borrows the process-wide state")]
fn with<R>(f: impl FnOnce(&mut ClientNetworkCoordinatorSocketHandler) -> R) -> R {
    // SAFETY: The module's contract; no `f` reaches the state again.
    f(unsafe { &mut *CLIENT.get() })
}

/// `_network_coordinator_client` as a `NetworkTCPSocketHandler`.
fn socket() -> *mut NetworkTCPSocketHandler {
    SOCKET.get()
}

/// `connecting`: are we connecting to the Game Coordinator?
pub(crate) fn connecting() -> bool {
    with(|c| c.connecting)
}

/// `std::make_unique<Packet>(this, type, limit)`.
#[expect(unsafe_code, reason = "a packet of the coordinator's socket")]
fn new_packet(r#type: PacketCoordinatorType, limit: usize) -> State {
    // SAFETY: The handler is that of the static socket, which is live and stays where it is.
    unsafe { packet::new_outgoing(tcp::handler(socket()), r#type.to_underlying(), limit) }
}

/// `ShowErrorMessage(GetEncodedString(summary_msg), detailed_msg, WL_ERROR)`.
fn show_error(summary_msg: StringID, detailed_msg: &EncodedString) {
    show_error_message(
        &get_encoded_string(summary_msg, &[]),
        detailed_msg,
        WarningLevel::WL_ERROR,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `NetworkDirectConnecter`: connect to a game server by IP:port.
#[derive(Debug)]
struct NetworkDirectConnecter {
    /// Token of this connection.
    token: Vec<u8>,
    /// Tracking number of this connection.
    tracking_number: u8,
}

impl TCPConnecter for NetworkDirectConnecter {
    fn on_failure(&self) {
        connect_failure(&self.token, self.tracking_number);
    }

    fn on_connect(&self, _: &Session, _: *mut Frame, s: Socket) -> Result<(), ()> {
        let mut address = get_peer_address(s);
        connect_success(&self.token, s, &mut address);
        Ok(())
    }
}

/// `NetworkReuseStunConnecter`: connecter used after STUN exchange to connect from both sides to
/// each other.
#[derive(Debug)]
struct NetworkReuseStunConnecter {
    /// Token of this connection.
    token: Vec<u8>,
    /// Tracking number of this connection.
    tracking_number: u8,
    /// Family of this connection.
    family: u8,
}

impl TCPConnecter for NetworkReuseStunConnecter {
    fn on_failure(&self) {
        /* Close the STUN connection too, as it is no longer of use. */
        close_stun_handler(&self.token, self.family.into());

        connect_failure(&self.token, self.tracking_number);
    }

    fn on_connect(&self, _: &Session, _: *mut Frame, s: Socket) -> Result<(), ()> {
        let mut address = get_peer_address(s);
        connect_success(&self.token, s, &mut address);
        Ok(())
    }
}

/// `NetworkCoordinatorConnecter`: connect to the Game Coordinator server.
#[derive(Debug)]
struct NetworkCoordinatorConnecter;

impl TCPConnecter for NetworkCoordinatorConnecter {
    fn on_failure(&self) {
        with(|c| c.connecting = false);
        close_connection();
    }

    fn on_connect(&self, _: &Session, _: *mut Frame, s: Socket) -> Result<(), ()> {
        native_assert!(!tcp::is_connected(socket()));

        tcp::set_sock(socket(), s);
        let now = steady_clock_nanoseconds();
        with(|c| {
            c.last_activity = now;
            c.connecting = false;
        });
        Ok(())
    }
}

/// `Receive_GC_ERROR`: Game Coordinator indicates there was an error. This can either be a
/// permanent error causing the connection to be dropped, or in response to a request that is
/// invalid.
///
///  - `uint8_t`: type of error (see [`NetworkCoordinatorErrorType`]).
///  - `string`: details of the error.
///
/// Returns true upon success, otherwise false, as every receiver here.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_gc_error(p: *mut State) -> bool {
    use NetworkCoordinatorErrorType as Error;

    // SAFETY: This function's contract.
    let (error, detail) = unsafe {
        (
            Error::from_underlying(packet::recv_uint8(p)),
            packet_recv_text(p, NETWORK_ERROR_DETAIL_LENGTH),
        )
    };
    debug!(
        net,
        9,
        "Coordinator::Receive_GC_ERROR({}, {})",
        error.to_underlying(),
        Bytes(&detail)
    );

    match error {
        Error::NETWORK_COORDINATOR_ERROR_UNKNOWN => {
            close_connection();
            false
        }

        Error::NETWORK_COORDINATOR_ERROR_REGISTRATION_FAILED => {
            show_error(
                STR_NETWORK_ERROR_COORDINATOR_REGISTRATION_FAILED,
                &EncodedString::default(),
            );

            /* To prevent that we constantly try to reconnect, switch to local game. */
            settings_client()
                .network
                .server_game_type
                .set(ServerGameType::SERVER_GAME_TYPE_LOCAL);

            close_connection();
            false
        }

        Error::NETWORK_COORDINATOR_ERROR_INVALID_INVITE_CODE => {
            if let Some(connecter) = with(|c| c.connecter_pre.remove(detail.as_slice())) {
                connecter.set_failure();
            }

            /* Mark the server as offline. */
            let item = network_game_list_add_item(&detail);
            network_gamelist::set_status(item, NetworkGameStatus::NGLS_OFFLINE);

            update_network_game_window();
            true
        }

        Error::NETWORK_COORDINATOR_ERROR_REUSE_OF_INVITE_CODE => {
            show_error(
                STR_NETWORK_ERROR_COORDINATOR_REUSE_OF_INVITE_CODE,
                &EncodedString::default(),
            );

            /* To prevent that we constantly battle for the same invite-code, switch to local game. */
            settings_client()
                .network
                .server_game_type
                .set(ServerGameType::SERVER_GAME_TYPE_LOCAL);

            close_connection();
            false
        }

        _ => {
            debug!(
                net,
                0,
                "Invalid error type {} received from Game Coordinator",
                error.to_underlying()
            );
            close_connection();
            false
        }
    }
}

/// `Receive_GC_REGISTER_ACK`: Game Coordinator acknowledges the registration.
///
///  - `string`: invite code that can be used to join this server.
///  - `string`: secret that belongs to the invite code (only needed if reusing the invite code on
///    next `SERVER_REGISTER`).
///  - `uint8_t`: type of connection was detected (see [`ConnectionType`]).
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet, and stores two settings")]
pub(crate) unsafe fn receive_gc_register_ack(p: *mut State) -> bool {
    /* Schedule sending an update. */
    let now = steady_clock_nanoseconds();
    with(|c| c.next_update = now);

    let network = &settings_client().network;
    // SAFETY: This function's contract; and each setting is live Rust storage without a view, which
    // takes the bytes of a local string.
    unsafe {
        let invite_code = packet_recv_text(p, NETWORK_INVITE_CODE_LENGTH);
        owned_bytes::assign(
            network.server_invite_code.as_ptr(),
            ByteSpan::of(&invite_code),
        );
        let secret = packet_recv_text(p, NETWORK_INVITE_CODE_SECRET_LENGTH);
        owned_bytes::assign(
            network.server_invite_code_secret.as_ptr(),
            ByteSpan::of(&secret),
        );
    }
    // SAFETY: This function's contract.
    let connection_type = ConnectionType::from_underlying(unsafe { packet::recv_uint8(p) });
    set_network_server_connection_type(connection_type);
    debug!(
        net,
        9,
        "Coordinator::Receive_GC_REGISTER_ACK({}, {})",
        // SAFETY: The module's contract; the live setting, for this line alone.
        Bytes(unsafe { owned_bytes::span(&network.server_invite_code).bytes() }),
        connection_type.to_underlying()
    );

    if connection_type == ConnectionType::CONNECTION_TYPE_ISOLATED {
        show_error(
            STR_NETWORK_ERROR_COORDINATOR_ISOLATED,
            &get_encoded_string(STR_NETWORK_ERROR_COORDINATOR_ISOLATED_DETAIL, &[]),
        );
    }

    /* Users can change the invite code in the settings, but this has no effect
     * on the invite code as assigned by the server. So
     * _network_server_invite_code contains the current invite code,
     * and _settings_client.network.server_invite_code contains the one we will
     * attempt to re-use when registering again. */
    // SAFETY: The module's contract; one store of a copy of the live setting.
    unsafe {
        *NETWORK_SERVER_INVITE_CODE.get() = NativeVec::from_vec(
            owned_bytes::span(&network.server_invite_code)
                .bytes()
                .to_vec(),
        );
    }

    set_window_dirty(WindowClass::WC_CLIENT_LIST, WindowNumber::from_base(0));

    if network_dedicated() {
        log_registration(connection_type);
    } else {
        debug!(
            net,
            3,
            "Game Coordinator registered our server with invite code '{}'",
            // SAFETY: The module's contract; the published code, for this line alone.
            Bytes(unsafe { (*NETWORK_SERVER_INVITE_CODE.get()).as_slice() })
        );
    }

    true
}

/// The lines of a dedicated server on its registration.
#[expect(unsafe_code, reason = "reads the published invite code")]
fn log_registration(connection_type: ConnectionType) {
    let connection_type = match connection_type {
        ConnectionType::CONNECTION_TYPE_ISOLATED => "Remote players can't connect",
        ConnectionType::CONNECTION_TYPE_DIRECT => "Public",
        ConnectionType::CONNECTION_TYPE_STUN => "Behind NAT",
        ConnectionType::CONNECTION_TYPE_TURN => "Via relay",

        // CONNECTION_TYPE_UNKNOWN: Never returned from Game Coordinator.
        _ => "Unknown", // Should never happen, but don't fail if it does.
    };

    let game_type = match settings_client().network.server_game_type.get() {
        ServerGameType::SERVER_GAME_TYPE_INVITE_ONLY => "Invite only",
        ServerGameType::SERVER_GAME_TYPE_PUBLIC => "Public",

        // SERVER_GAME_TYPE_LOCAL: Impossible to register local servers.
        _ => "Unknown", // Should never happen, but don't fail if it does.
    };

    debug!(net, 3, "----------------------------------------");
    debug!(
        net,
        3, "Your server is now registered with the Game Coordinator:"
    );
    debug!(net, 3, "  Game type:       {game_type}");
    debug!(net, 3, "  Connection type: {connection_type}");
    debug!(
        net,
        3,
        "  Invite code:     {}",
        // SAFETY: The module's contract; the published code, for this line alone.
        Bytes(unsafe { (*NETWORK_SERVER_INVITE_CODE.get()).as_slice() })
    );
    debug!(net, 3, "----------------------------------------");
}

/// `Receive_GC_LISTING`: Game Coordinator replies with a list of all public servers. Multiple of
/// these packets are received after a request till all servers are sent over. Last packet will have
/// server count of 0.
///
///  - `uint16_t`: amount of public servers in this packet.
///  - For each server:
///    - `string`: connection string for this server.
///    - Serialized `NetworkGameInfo`. See `network_game_info.h` for details.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet into live items")]
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores the number of servers in a `uint8_t`"
)]
pub(crate) unsafe fn receive_gc_listing(p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let servers = unsafe { packet::recv_uint16(p) } as u8;
    debug!(net, 9, "Coordinator::Receive_GC_LISTING({servers})");

    /* End of list; we can now remove all expired items from the list. */
    if servers == 0 {
        network_gamelist::network_game_list_remove_expired();
        return true;
    }

    // The table is out of the state for the loop, whose calls reach no other packet.
    let newgrf_lookup_table = with(|c| std::mem::take(&mut c.newgrf_lookup_table));
    for _ in 0..servers {
        // SAFETY: This function's contract.
        let connection_string = unsafe { packet_recv_text(p, NETWORK_HOSTNAME_PORT_LENGTH) };

        /* Now we know the connection string, we can add it to our list. */
        let item = network_game_list_add_item(&connection_string);

        // SAFETY: The list's item is live; no reference is formed.
        let info = unsafe { &raw mut (*item).info };
        // SAFETY: As above, and this function's contract for the packet.
        unsafe {
            /* Clear any existing GRFConfig chain. */
            clear_grf_config_list(&raw mut (*info).grfconfig);
            /* Read the NetworkGameInfo from the packet. */
            deserialize_network_game_info(p, info, Some(&newgrf_lookup_table));
            /* Check for compatibility with the client. */
            check_game_compatibility(crate::command_post::shared(), info);
        }
        /* Mark server as online. */
        network_gamelist::set_status(item, NetworkGameStatus::NGLS_ONLINE);
        /* Mark the item as up-to-date. */
        network_gamelist::set_version(item, network_gamelist::network_game_list_version());
    }
    with(|c| c.newgrf_lookup_table = newgrf_lookup_table);

    update_network_game_window();
    true
}

/// `Receive_GC_CONNECTING`: Game Coordinator informs the Client under what token it will start the
/// attempt to connect the Server and Client together.
///
///  - `string`: token to track the current connect request.
///  - `string`: invite code of the Server to join.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_gc_connecting(p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let (token, invite_code) = unsafe {
        (
            packet_recv_text(p, NETWORK_TOKEN_LENGTH),
            packet_recv_text(p, NETWORK_INVITE_CODE_LENGTH),
        )
    };
    debug!(
        net,
        9,
        "Coordinator::Receive_GC_CONNECTING({}, {})",
        Bytes(&token),
        Bytes(&invite_code)
    );

    /* Find the connecter based on the invite code. */
    let Some(connecter) = with(|c| c.connecter_pre.remove(invite_code.as_slice())) else {
        close_connection();
        return false;
    };

    /* Now store it based on the token. */
    drop(with(|c| {
        c.connecter.insert(token.into(), (invite_code, connecter))
    }));

    true
}

/// `Receive_GC_CONNECT_FAILED`: Game Coordinator informs the Client that it failed to find a way to
/// connect the Client to the Server. Any open connections for this token should be closed now.
///
///  - `string`: token to track the current connect request.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_gc_connect_failed(p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let token = unsafe { packet_recv_text(p, NETWORK_TOKEN_LENGTH) };
    debug!(
        net,
        9,
        "Coordinator::Receive_GC_CONNECT_FAILED({})",
        Bytes(&token)
    );
    close_token(&token);

    true
}

/// Ensure all other pending connection attempts are killed.
fn kill_game_connecter() {
    if let Some(connecter) = with(|c| c.game_connecter.take()) {
        connecter.kill();
    }
}

/// `Receive_GC_DIRECT_CONNECT`: Game Coordinator requests that the Client makes a direct connection
/// to the indicated peer, which is a Server.
///
///  - `string`: token to track the current connect request.
///  - `uint8_t`: tracking number to track current connect request.
///  - `string`: hostname of the peer.
///  - `uint16_t`: port of the peer.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_gc_direct_connect(p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let (token, tracking_number, hostname, port) = unsafe {
        (
            packet_recv_text(p, NETWORK_TOKEN_LENGTH),
            packet::recv_uint8(p),
            packet_recv_text(p, NETWORK_HOSTNAME_LENGTH),
            packet::recv_uint16(p),
        )
    };
    debug!(
        net,
        9,
        "Coordinator::Receive_GC_DIRECT_CONNECT({}, {tracking_number}, {}, {port})",
        Bytes(&token),
        Bytes(&hostname)
    );

    /* Ensure all other pending connection attempts are killed. */
    kill_game_connecter();

    let game_connecter = tcp_connect::create_bound(
        &hostname,
        port,
        NetworkAddress::default(),
        AF_UNSPEC,
        NetworkDirectConnecter {
            token,
            tracking_number,
        },
    );
    with(|c| c.game_connecter = Some(game_connecter));
    true
}

/// `Receive_GC_STUN_REQUEST`: Game Coordinator requests the client/server to do a STUN request to
/// the STUN server. Important is to remember the local port these STUN requests are sent from, as
/// this will be needed for later connections too. The client/server should do multiple STUN
/// requests for every available interface that connects to the Internet (e.g., once for IPv4 and
/// once for IPv6).
///
///  - `string`: token to track the current connect request.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original passes the family as a `uint8_t`"
)]
pub(crate) unsafe fn receive_gc_stun_request(p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let token = unsafe { packet_recv_text(p, NETWORK_TOKEN_LENGTH) };
    debug!(
        net,
        9,
        "Coordinator::Receive_GC_STUN_REQUEST({})",
        Bytes(&token)
    );

    for family in [AF_INET6, AF_INET] {
        let stun_handler = stun::stun(&token, family as u8);
        drop(with(|c| {
            c.stun_handlers
                .entry(token.clone())
                .or_default()
                .insert(family, stun_handler)
        }));
    }
    true
}

/// `Receive_GC_STUN_CONNECT`: Game Coordinator informs the client/server of its STUN peer (the
/// host:ip of the other side). It should start a `connect()` to this peer ASAP with the local
/// address as used with the STUN request.
///
///  - `string`: token to track the current connect request.
///  - `uint8_t`: tracking number to track current connect request.
///  - `uint8_t`: interface number, as given during STUN request.
///  - `string`: host of the peer.
///  - `uint16_t`: port of the peer.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_gc_stun_connect(p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let (token, tracking_number, family, host, port) = unsafe {
        (
            packet_recv_text(p, NETWORK_TOKEN_LENGTH),
            packet::recv_uint8(p),
            packet::recv_uint8(p),
            packet_recv_text(p, NETWORK_HOSTNAME_PORT_LENGTH),
            packet::recv_uint16(p),
        )
    };

    /* Check if we know this token. */
    let Some(stun_handler) = with(|c| {
        let families = c.stun_handlers.get(&token)?;
        families.get(&c_int::from(family)).map(OwnedHandler::get)
    }) else {
        return true;
    };

    /* Ensure all other pending connection attempts are killed. */
    kill_game_connecter();

    /* We now mark the connection as closed, but we do not really close the
     * socket yet. We do this when the NetworkReuseStunConnecter is connected.
     * This prevents any NAT to already remove the route while we create the
     * second connection on top of the first. */
    stun::close_connection(stun_handler);

    /* Connect to our peer from the same local address as we use for the
     * STUN server. This means that if there is any NAT in the local network,
     * the public ip:port is still pointing to the local address, and as such
     * a connection can be established. */
    let game_connecter = tcp_connect::create_bound(
        &host,
        port,
        stun::local_addr(stun_handler),
        AF_UNSPEC,
        NetworkReuseStunConnecter {
            token,
            tracking_number,
            family,
        },
    );
    with(|c| c.game_connecter = Some(game_connecter));
    true
}

/// `Receive_GC_NEWGRF_LOOKUP`: Game Coordinator informs the client of updates for the `NewGRF`s
/// lookup table as used by the `NewGRF` deserialization in `GC_LISTING`. This packet is sent after
/// a `CLIENT_LISTING` request, but before `GC_LISTING`.
///
///  - `uint32_t`: lookup table cursor.
///  - `uint16_t`: number of `NewGRF`s in the packet, with for each of the `NewGRF`s:
///    - `uint32_t`: lookup table index for the `NewGRF`.
///    - `uint32_t`: unique `NewGRF` ID.
///    - `uint8_t[16]`: MD5 checksum of the `NewGRF`
///    - `string`: name of the `NewGRF`.
///
/// The lookup table built using these packets are used by the deserialisation of the `NewGRF`s for
/// servers in the `GC_LISTING`. These updates are additive, i.e. each update will add `NewGRF`s but
/// never remove them. However, this lookup table is specific to the connection with the Game
/// Coordinator, and should be considered invalid after disconnecting from the Game Coordinator.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_gc_newgrf_lookup(p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let (cursor, newgrfs) = unsafe { (packet::recv_uint32(p), packet::recv_uint16(p)) };
    with(|c| c.newgrf_lookup_table_cursor = cursor);
    debug!(
        net,
        9, "Coordinator::Receive_GC_NEWGRF_LOOKUP({cursor}, {newgrfs})"
    );

    // Reading a packet reaches no state here.
    with(|c| {
        for _ in 0..newgrfs {
            // SAFETY: This function's contract.
            let index = unsafe { packet::recv_uint32(p) };
            let grf = c
                .newgrf_lookup_table
                .entry(index)
                .or_insert(NamedGRFIdentifier::new());
            // SAFETY: This function's contract.
            unsafe { deserialize_grf_identifier_with_name(p, grf) };
        }
    });
    true
}

/// `Receive_GC_TURN_CONNECT`: Game Coordinator requests that we make a connection to the indicated
/// peer, which is a TURN server.
///
///  - `string`: token to track the current connect request.
///  - `uint8_t`: tracking number to track current connect request.
///  - `string`: ticket to hand over to the TURN server.
///  - `string`: connection string of the TURN server.
///
/// # Safety
/// `p` is a live packet that nothing borrows.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_gc_turn_connect(p: *mut State) -> bool {
    // SAFETY: This function's contract.
    let (token, tracking_number, ticket, connection_string) = unsafe {
        (
            packet_recv_text(p, NETWORK_TOKEN_LENGTH),
            packet::recv_uint8(p),
            packet_recv_text(p, NETWORK_TOKEN_LENGTH),
            packet_recv_text(p, NETWORK_HOSTNAME_PORT_LENGTH),
        )
    };
    debug!(
        net,
        9,
        "Coordinator::Receive_GC_TURN_CONNECT({}, {tracking_number}, {}, {})",
        Bytes(&token),
        Bytes(&ticket),
        Bytes(&connection_string)
    );

    /* Ensure all other pending connection attempts are killed. */
    kill_game_connecter();

    let turn_handler = turn::turn(&token, tracking_number, &ticket, &connection_string);
    drop(with(|c| {
        c.turn_handlers.insert(token.clone(), turn_handler)
    }));

    if network_server() {
        start_turn_connection(&token);
        return true;
    }

    if !with(|c| c.connecter.contains_key(token.as_slice())) {
        /* Make sure we are still interested in connecting to this server. */
        connect_failure(&token, 0);
        return true;
    }

    match UseRelayService::from_underlying(settings_client().network.use_relay_service.get()) {
        UseRelayService::URS_NEVER => connect_failure(&token, 0),

        UseRelayService::URS_ASK => {
            // A copy, as the borrow of the map ends before the call of the window.
            let invite_code = with(|c| c.connecter[token.as_slice()].0.clone());
            crate::window_openers::show_network_ask_relay(&invite_code, &connection_string, &token);
        }

        UseRelayService::URS_ALLOW => start_turn_connection(&token),

        _ => {}
    }

    true
}

/// The TURN handler of the token.
fn turn_handler(token: &[u8]) -> Option<*mut ClientNetworkTurnSocketHandler> {
    with(|c| c.turn_handlers.get(token).map(OwnedHandler::get))
}

/// `StartTurnConnection`.
fn start_turn_connection(token: &[u8]) {
    let Some(turn_handler) = turn_handler(token) else {
        return;
    };

    turn::connect(turn_handler);
}

/// `Connect`.
fn connect() {
    /* We are either already connected or are trying to connect. */
    if tcp::is_connected(socket()) || connecting() {
        return;
    }

    network_core::reopen(tcp::handler(socket()));

    let now = steady_clock_nanoseconds();
    with(|c| {
        c.connecting = true;
        c.last_activity = now;
    });

    tcp_connect::create_bound(
        &network_coordinator_connection_string(),
        NETWORK_COORDINATOR_SERVER_PORT,
        NetworkAddress::default(),
        AF_UNSPEC,
        NetworkCoordinatorConnecter,
    );
}

/// `CloseConnection`.
pub(crate) fn close_connection() {
    tcp::close_connection(socket());

    tcp::close_socket(socket());
    with(|c| c.connecting = false);

    set_network_server_connection_type(ConnectionType::CONNECTION_TYPE_UNKNOWN);
    with(|c| c.next_update = 0);

    close_all_connections();

    set_window_dirty(WindowClass::WC_CLIENT_LIST, WindowNumber::from_base(0));
}

/// `Register`: register our server to receive our invite code.
#[expect(unsafe_code, reason = "reads live settings in place")]
pub(crate) fn register() {
    set_network_server_connection_type(ConnectionType::CONNECTION_TYPE_UNKNOWN);
    with(|c| c.next_update = 0);

    set_window_dirty(WindowClass::WC_CLIENT_LIST, WindowNumber::from_base(0));

    connect();

    let network = &settings_client().network;
    let game_type = network.server_game_type.get().to_underlying();
    let port = network.server_port.get();
    let invite_code = owned_bytes::span(&network.server_invite_code);
    let secret = owned_bytes::span(&network.server_invite_code_secret);

    /*
     * Server is starting a multiplayer game and wants to let the Game Coordinator know.
     *
     *  uint8_t   Game Coordinator protocol version.
     *  uint8_t   Type of game (see ServerGameType).
     *  uint16_t  Local port of the server.
     *  string  Invite code the server wants to use (can be empty; coordinator will assign a new invite code).
     *  string  Secret that belongs to the invite code (empty if invite code is empty).
     */
    let mut p = new_packet(
        PacketCoordinatorType::PACKET_COORDINATOR_SERVER_REGISTER,
        COMPAT_MTU,
    );
    p.send_uint8(NETWORK_COORDINATOR_VERSION);
    p.send_uint8(game_type);
    p.send_uint16(port);
    if invite_code.size == 0 || secret.size == 0 {
        p.send_string(b"");
        p.send_string(b"");
    } else {
        // SAFETY: The module's contract; the live settings, which no call since `span` changes. Each
        // slice ends with its statement, which copies it into the packet.
        unsafe {
            p.send_string(invite_code.bytes());
            p.send_string(secret.bytes());
        }
    }

    debug!(
        net,
        9,
        "Coordinator::SendRegister({game_type}, {port}, {})",
        // SAFETY: As above; the slice ends with the line.
        Bytes(unsafe { invite_code.bytes() })
    );
    tcp::send_packet(socket(), p);
}

/// `SendServerUpdate`: send an update of our server status to the Game Coordinator.
fn send_server_update() {
    debug!(net, 6, "Sending server update to Game Coordinator");

    /*
     * Send an update of the current state of the server to the Game Coordinator.
     *
     *  uint8_t   Game Coordinator protocol version.
     *  Serialized NetworkGameInfo. See game_info.hpp for details.
     */
    let mut p = new_packet(
        PacketCoordinatorType::PACKET_COORDINATOR_SERVER_UPDATE,
        TCP_MTU,
    );
    p.send_uint8(NETWORK_COORDINATOR_VERSION);
    serialize_current_network_game_info(
        crate::command_post::network_frame(),
        &mut p,
        with(|c| c.next_update) != 0,
    );

    debug!(net, 9, "Coordinator::SendServerUpdate()");
    tcp::send_packet(socket(), p);

    let now = steady_clock_nanoseconds();
    with(|c| c.next_update = now + NETWORK_COORDINATOR_DELAY_BETWEEN_UPDATES);
}

/// `GetListing`: request a listing of all public servers.
fn get_listing() {
    connect();

    network_gamelist::increment_network_game_list_version();

    let revision = crate::rev::openttd_revision();
    let cursor = with(|c| c.newgrf_lookup_table_cursor);

    /*
     * Client requests a list of all public servers.
     *
     *  uint8_t   Game Coordinator protocol version.
     *  uint8_t   Game-info version used by this client.
     *  string  Revision of the client.
     *  uint32_t  (Game Coordinator protocol >= 4) Cursor as received from GC_NEWGRF_LOOKUP, or zero.
     */
    let mut p = new_packet(
        PacketCoordinatorType::PACKET_COORDINATOR_CLIENT_LISTING,
        COMPAT_MTU,
    );
    p.send_uint8(NETWORK_COORDINATOR_VERSION);
    p.send_uint8(NETWORK_GAME_INFO_VERSION);
    p.send_string(revision);
    p.send_uint32(cursor);

    debug!(
        net,
        9,
        "Coordinator::SendGetListing({}, {cursor})",
        Bytes(revision)
    );
    tcp::send_packet(socket(), p);
}

/// `ConnectToServer`: join a server based on an invite code.
/// - `invite_code`: the invite code of the server to connect to.
/// - `connecter`: the connecter of the request.
pub(crate) fn connect_to_server(invite_code: &[u8], connecter: Rc<Connecter>) {
    native_assert!(invite_code.starts_with(b"+"));

    if with(|c| c.connecter_pre.contains_key(invite_code)) {
        /* If someone is hammering the refresh key, one can sent out two
         * requests for the same invite code. There isn't really a great way
         * of handling this, so just ignore this request. */
        connecter.set_failure();
        return;
    }

    /* Initially we store based on invite code; on first reply we know the
     * token, and will start using that key instead. */
    drop(with(|c| {
        c.connecter_pre.insert(invite_code.into(), connecter)
    }));

    connect();

    /*
     * Client wants to connect to a Server.
     *
     *  uint8_t   Game Coordinator protocol version.
     *  string  Invite code of the Server to join.
     */
    let mut p = new_packet(
        PacketCoordinatorType::PACKET_COORDINATOR_CLIENT_CONNECT,
        COMPAT_MTU,
    );
    p.send_uint8(NETWORK_COORDINATOR_VERSION);
    p.send_string(invite_code);

    debug!(
        net,
        9,
        "Coordinator::SendConnectToClient({})",
        Bytes(invite_code)
    );
    tcp::send_packet(socket(), p);
}

/// `ConnectFailure`: callback from a Connecter to let the Game Coordinator know the connection
/// failed.
/// - `token`: token of the connecter that failed.
/// - `tracking_number`: tracking number of the connecter that failed.
pub(crate) fn connect_failure(token: &[u8], tracking_number: u8) {
    /* Connecter will destroy itself. */
    drop(with(|c| c.game_connecter.take()));

    /*
     * Client or Server failed to connect to the remote side.
     *
     *  uint8_t   Game Coordinator protocol version.
     *  string  Token to track the current connect request.
     *  uint8_t   Tracking number to track current connect request.
     */
    let mut p = new_packet(
        PacketCoordinatorType::PACKET_COORDINATOR_SERCLI_CONNECT_FAILED,
        COMPAT_MTU,
    );
    p.send_uint8(NETWORK_COORDINATOR_VERSION);
    p.send_string(token);
    p.send_uint8(tracking_number);

    debug!(
        net,
        9,
        "Coordinator::SendConnectFailure({}, {tracking_number})",
        Bytes(token)
    );
    tcp::send_packet(socket(), p);

    /* We do not close the associated connecter here yet, as the
     * Game Coordinator might have other methods of connecting available. */
}

/// `ConnectSuccess`: callback from a Connecter to let the Game Coordinator know the connection to
/// the game server is established.
/// - `token`: token of the connecter that succeeded.
/// - `sock`: the socket that the connecter can now use.
/// - `address`: the address of the peer.
pub(crate) fn connect_success(token: &[u8], sock: Socket, address: &mut NetworkAddress) {
    native_assert!(sock != Socket::INVALID_SOCKET);

    /* Connecter will destroy itself. */
    drop(with(|c| c.game_connecter.take()));

    if network_server() {
        if !validate_client(&ClientListener, sock, address) {
            return;
        }
        debug!(
            net,
            3,
            "[{}] Client connected from {} on frame {}",
            ClientListener::get_name(),
            Bytes(address.get_hostname()),
            crate::network_frame::frame_counter()
        );
        ClientListener.accept_connection(sock, address);
    } else {
        /*
         * The client informs the Game Coordinator about the success. The server
         * doesn't have to, as it is implied by the client telling.
         *
         *  uint8_t   Game Coordinator protocol version.
         *  string  Token to track the current connect request.
         */
        let mut p = new_packet(
            PacketCoordinatorType::PACKET_COORDINATOR_CLIENT_CONNECTED,
            COMPAT_MTU,
        );
        p.send_uint8(NETWORK_COORDINATOR_VERSION);
        p.send_string(token);
        debug!(net, 9, "Coordinator::SendConnectSuccess({})", Bytes(token));
        tcp::send_packet(socket(), p);

        /* Find the connecter; it can happen it no longer exist, in cases where
         * we aborted the connect but the Game Coordinator was already in the
         * processes of connecting us. */
        if let Some((_, connecter)) = with(|c| c.connecter.remove(token)) {
            connecter.set_connected(sock);
        }
    }

    /* Close all remaining connections. */
    close_token(token);
}

/// `StunResult`: callback from the STUN connecter to inform the Game Coordinator about the result of
/// the STUN.
///
/// This helps the Game Coordinator not to wait for a timeout on its end, but rather react as soon as
/// the client/server knows the result.
pub(crate) fn stun_result(token: &[u8], family: u8, result: bool) {
    /*
     * Client/server informs the Game Coordinator the result of a STUN request.
     *
     *  uint8_t   Game Coordinator protocol version.
     *  string  Token to track the current connect request.
     *  uint8_t   Interface number, as given during STUN request.
     *  bool    Whether the STUN connection was successful.
     */
    let mut p = new_packet(
        PacketCoordinatorType::PACKET_COORDINATOR_SERCLI_STUN_RESULT,
        COMPAT_MTU,
    );
    p.send_uint8(NETWORK_COORDINATOR_VERSION);
    p.send_string(token);
    p.send_uint8(family);
    p.send_bool(result);
    debug!(
        net,
        9,
        "Coordinator::SendStunResult({}, {family}, {result})",
        Bytes(token)
    );
    tcp::send_packet(socket(), p);
}

/// `CloseStunHandler`: close the STUN handler.
/// - `token`: the token used for the STUN handlers.
/// - `family`: the family of STUN handlers to close. [`AF_UNSPEC`] to close all STUN handlers for
///   this token.
fn close_stun_handler(token: &[u8], family: c_int) {
    let close = |stun_handler: OwnedHandler<ClientNetworkStunSocketHandler>| {
        stun::close_connection(stun_handler.get());
        tcp::close_socket(stun::tcp(stun_handler.get()));
    };
    if family == AF_UNSPEC {
        with(|c| c.stun_handlers.remove(token))
            .into_iter()
            .flat_map(BTreeMap::into_values)
            .for_each(close);
    } else if let Some(stun_handler) = with(|c| c.stun_handlers.get_mut(token)?.remove(&family)) {
        close(stun_handler);
    }
}

/// `CloseTurnHandler`: close the TURN handler. `token` is the token used for the TURN handler.
fn close_turn_handler(token: &[u8]) {
    close_window_by_class(
        WindowClass::WC_NETWORK_ASK_RELAY,
        NetworkRelayWindowCloseData::NRWCD_HANDLED
            .to_underlying()
            .into(),
    );

    let Some(turn_handler) = turn_handler(token) else {
        return;
    };

    turn::close_connection(turn_handler);
    tcp::close_socket(turn::tcp(turn_handler));

    /* We don't remove turn_handler here, as we can be called from within that
     * turn_handler instance, so our object cannot be freed yet. Instead, we
     * check later if the connection is closed, and free the object then. */
}

/// `CloseToken`: close everything related to this connection token.
fn close_token(token: &[u8]) {
    /* Close all remaining STUN / TURN connections. */
    close_stun_handler(token, AF_UNSPEC);
    close_turn_handler(token);

    /* Close the caller of the connection attempt. */
    if let Some((_, connecter)) = with(|c| c.connecter.remove(token)) {
        connecter.set_failure();
    }
}

/// `CloseAllConnections`: close all pending connection tokens.
pub(crate) fn close_all_connections() {
    /* Ensure all other pending connection attempts are also killed. */
    kill_game_connecter();

    /* Mark any pending connecters as failed. */
    let mut last = None;
    while let Some((token, connecter)) = with(|c| {
        entry_after(&c.connecter, last.as_deref()).map(|(token, it)| (token, Rc::clone(&it.1)))
    }) {
        close_stun_handler(&token, AF_UNSPEC);
        close_turn_handler(&token);
        connecter.set_failure();

        /* Inform the Game Coordinator he can stop trying to connect us to the server. */
        connect_failure(&token, 0);
        last = Some(token);
    }
    drop(with(|c| std::mem::take(&mut c.stun_handlers)));
    drop(with(|c| std::mem::take(&mut c.turn_handlers)));
    drop(with(|c| std::mem::take(&mut c.connecter)));

    /* Also close any pending invite-code requests. */
    let mut last = None;
    while let Some((invite_code, connecter)) = with(|c| {
        entry_after(&c.connecter_pre, last.as_deref()).map(|(code, it)| (code, Rc::clone(it)))
    }) {
        connecter.set_failure();
        last = Some(invite_code);
    }
    drop(with(|c| std::mem::take(&mut c.connecter_pre)));
}

/// The first entry, or the one after the key `last`. The caller shares the key, so that the map is
/// not borrowed while the entry is handled.
fn entry_after<'a, T>(
    map: &'a BTreeMap<Rc<[u8]>, T>,
    last: Option<&[u8]>,
) -> Option<(Rc<[u8]>, &'a T)> {
    let (key, value) = match last {
        None => map.first_key_value(),
        Some(last) => map.range::<[u8], _>((Excluded(last), Unbounded)).next(),
    }?;
    Some((Rc::clone(key), value))
}

/// `ReceivePacket`, with this client's virtual `CloseConnection`.
pub(crate) fn receive_packet() -> Option<State> {
    tcp::receive_packet(socket()).unwrap_or_else(|CloseConnection| {
        close_connection();
        None
    })
}

/// Whether the last attempt to reconnect is not yet `backoff` seconds ago.
fn is_throttled(now: i64, last_attempt: i64, backoff: i64) -> bool {
    now < last_attempt + SECOND * backoff
}

/// Whether the next update of a server is due.
fn is_update_due(now: i64, next_update: i64) -> bool {
    now > next_update
}

/// Whether a client's connection has been idle for too long.
fn is_idle(now: i64, last_activity: i64) -> bool {
    now > last_activity + IDLE_TIMEOUT
}

/// The part of `SendReceive` without a connection: a server looks for the Game Coordinator again.
fn reconnect() {
    /* Don't auto-reconnect when we are not a server. */
    if !network_server() {
        return;
    }
    /* Don't reconnect if we are connecting. */
    if connecting() {
        return;
    }
    /* Throttle how often we try to reconnect. */
    let now = steady_clock_nanoseconds();
    if with(|c| is_throttled(now, c.last_attempt, c.last_attempt_backoff)) {
        return;
    }

    let now = steady_clock_nanoseconds();
    let first_reconnect = with(|c| {
        c.last_attempt = now;
        /* Delay reconnecting with up to 32 seconds. */
        if c.last_attempt_backoff < 32 {
            c.last_attempt_backoff *= 2;
        }

        /* Do not reconnect on the first attempt, but only initialize the
         * last_attempt variables.  Otherwise after an outage all servers
         * reconnect at the same time, potentially overwhelming the
         * Game Coordinator. */
        std::mem::replace(&mut c.first_reconnect, false)
    });
    if first_reconnect {
        return;
    }

    debug!(
        net,
        1, "Connection with Game Coordinator lost; reconnecting..."
    );
    register();
}

/// The first STUN handler, or the one after `last` in the order of tokens and families.
fn stun_handler_after(
    last: Option<*mut ClientNetworkStunSocketHandler>,
) -> Option<*mut ClientNetworkStunSocketHandler> {
    with(|c| {
        let Some(last) = last else {
            let mut handlers = c.stun_handlers.values().flat_map(BTreeMap::values);
            return handlers.next().map(OwnedHandler::get);
        };
        let token = stun::token(last);
        let families = c.stun_handlers.get(&*token).into_iter();
        let rest = (Excluded(c_int::from(stun::family(last))), Unbounded);
        let others = c
            .stun_handlers
            .range::<[u8], _>((Excluded(&*token), Unbounded));
        families
            .flat_map(|families| families.range(rest))
            .chain(others.flat_map(|(_, families)| families))
            .next()
            .map(|(_, stun_handler)| stun_handler.get())
    })
}

/// The first TURN handler, or the one after `last` in the order of tokens.
fn turn_handler_after(
    last: Option<*mut ClientNetworkTurnSocketHandler>,
) -> Option<*mut ClientNetworkTurnSocketHandler> {
    with(|c| {
        let next = match last {
            None => c.turn_handlers.first_key_value(),
            Some(last) => {
                let token = turn::token(last);
                let rest = (Excluded(&*token), Unbounded);
                c.turn_handlers.range::<[u8], _>(rest).next()
            }
        };
        next.map(|(_, turn_handler)| turn_handler.get())
    })
}

/// `SendReceive`: check whether we received/can send some data from/to the Game Coordinator server
/// and when that's the case handle it appropriately.
pub(crate) fn send_receive() {
    let is_server = network_server();
    /* Private games are not listed via the Game Coordinator. */
    if is_server
        && settings_client().network.server_game_type.get()
            == ServerGameType::SERVER_GAME_TYPE_LOCAL
    {
        if tcp::is_connected(socket()) {
            close_connection();
        }
        return;
    }

    if !tcp::is_connected(socket()) {
        reconnect();
        return;
    }

    with(|c| {
        c.last_attempt_backoff = 1;
        c.first_reconnect = true;
    });

    if is_server
        && network_server_connection_type() != ConnectionType::CONNECTION_TYPE_UNKNOWN
        && is_update_due(steady_clock_nanoseconds(), with(|c| c.next_update))
    {
        send_server_update();
    }

    if !is_server && is_idle(steady_clock_nanoseconds(), with(|c| c.last_activity)) {
        close_connection();
        return;
    }

    if tcp::can_send_receive(socket()) && tcp_coordinator::receive_packets() {
        let now = steady_clock_nanoseconds();
        with(|c| c.last_activity = now);
    }

    if let Err(CloseConnection) = tcp::send_packets(socket(), false) {
        close_connection();
    }

    // As in the original's walk, no call below removes the handler it is at.
    let mut last = None;
    while let Some(stun_handler) = stun_handler_after(last) {
        stun::send_receive(stun_handler);
        last = Some(stun_handler);
    }

    /* Check for handlers that are not connecting nor connected. Destroy those objects. */
    with(|c| {
        c.turn_handlers
            .retain(|_, turn_handler| !turn::has_ended(turn_handler.get()));
    });

    let mut last = None;
    while let Some(turn_handler) = turn_handler_after(last) {
        turn::send_receive(turn_handler);
        last = Some(turn_handler);
    }
}

/// The destruction of `_network_server_invite_code` at exit, and then of
/// `_network_coordinator_client`, which is defined before it.
#[expect(unsafe_code, reason = "ends the process-wide state")]
pub(crate) fn shutdown() {
    // SAFETY: The module's contract; nothing borrows the code.
    drop(unsafe { NETWORK_SERVER_INVITE_CODE.get().replace(NativeVec::new()) });
    drop(with(|c| {
        (
            std::mem::take(&mut c.newgrf_lookup_table),
            c.game_connecter.take(),
            std::mem::take(&mut c.turn_handlers),
            std::mem::take(&mut c.stun_handlers),
            std::mem::take(&mut c.connecter_pre),
            std::mem::take(&mut c.connecter),
        )
    }));
    let ended = NetworkTCPSocketHandler::new(Socket::INVALID_SOCKET);
    // SAFETY: The module's contract. The record closes its socket and drops its packets, which
    // reach nothing by the address of their handler when they end.
    drop(unsafe { socket().replace(ended) });
}

/// `_network_coordinator_client.GetListing()` for C++.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_coordinator_get_listing() {
    get_listing();
}

/// `_network_coordinator_client.ConnectFailure(token, tracking_number)` for C++.
///
/// # Safety
/// `token` is readable for the call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_coordinator_connect_failure(
    token: ByteSpan,
    tracking_number: u8,
) {
    // SAFETY: The caller's contract.
    connect_failure(unsafe { token.bytes() }, tracking_number);
}

/// `_network_coordinator_client.StartTurnConnection(token)` for C++.
///
/// # Safety
/// `token` is readable for the call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_coordinator_start_turn_connection(token: ByteSpan) {
    // SAFETY: The caller's contract.
    start_turn_connection(unsafe { token.bytes() });
}

#[cfg(test)]
mod tests {
    use super::{is_idle, is_throttled, is_update_due};

    /// At the moment itself the pause between two attempts has ended, and neither the next update
    /// nor the end of an idle connection is due. No scenario's clock stands still on a moment.
    #[test]
    fn a_moment_ends_a_pause_and_nothing_else_is_due_at_it() {
        const NOW: i64 = 1_000_000_000_000;
        const BACKOFF: i64 = 32_000_000_000;
        const IDLE: i64 = 60_000_000_000;
        assert!(is_throttled(NOW + BACKOFF - 1, NOW, 32));
        assert!(!is_throttled(NOW + BACKOFF, NOW, 32));

        assert!(!is_update_due(NOW, NOW));
        assert!(is_update_due(NOW + 1, NOW));

        assert!(!is_idle(NOW + IDLE, NOW));
        assert!(is_idle(NOW + IDLE + 1, NOW));
    }
}
