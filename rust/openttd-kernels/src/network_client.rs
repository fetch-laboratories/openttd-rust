/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The client's connection to its server (`network_client.cpp`): its socket, what it sends and
//! receives, and the filter that loads the received map. The contract of `network_socket.rs`
//! covers every pointer to the socket; field accesses end before callbacks, map loads included.
#![allow(unsafe_code, missing_docs)]
use crate::command::PostedCommand;
use crate::company_type::CompanyID;
use crate::console_type::CC_DEFAULT;
use crate::debug::{Bytes, debug};
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_type::{FiosType, SaveLoadOperation};
use crate::fios::FiosNumberedSaveName;
use crate::game_state::GameState;
use crate::gfx_type::TextColour;
use crate::industrytype::NativeVec;
use crate::network_base::ClientInfoRef;
use crate::network_frame::Services as FrameServices;
use crate::network_frame::{packet_new, packet_recv_text, packet_send, packet_send_string};
use crate::network_game_info;
use crate::network_internal::{
    MessageName, NetworkJoinStatus, get_network_error_msg, network_text_message,
};
use crate::network_server::{
    company_or_spectators, invalidate_client_list, network_make_client_name_unique,
    network_update_client_info, show_name_change,
};
use crate::network_socket as socket;
use crate::network_type::{ClientID, DestType, NetworkAction, NetworkErrorCode, NetworkRecvStatus};
use crate::newgrf_config::{FindGRFConfigMode, GRFIdentifier, find_grf_config, format_md5sum};
use crate::openttd::{GameMode, SwitchMode};
use crate::os_abstraction::Socket;
use crate::packet::{self, State as PacketState};
use crate::saveload::control::{do_auto_or_netsave, file_to_saveload};
use crate::saveload::saveload_filter::{LoadFilter, SaveLoadError};
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, native_check};
use crate::settings_type::settings_client;
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_NETWORK_ERROR_BAD_PLAYER_NAME, STR_NETWORK_ERROR_CHEATER,
    STR_NETWORK_ERROR_CLIENT_GUI_LOST_CONNECTION,
    STR_NETWORK_ERROR_CLIENT_GUI_LOST_CONNECTION_CAPTION, STR_NETWORK_ERROR_INVALID_CLIENT_NAME,
    STR_NETWORK_ERROR_KICK_MESSAGE, STR_NETWORK_ERROR_KICKED, STR_NETWORK_ERROR_LOSTCONNECTION,
    STR_NETWORK_ERROR_NEWGRF_MISMATCH, STR_NETWORK_ERROR_NOT_ON_ALLOW_LIST,
    STR_NETWORK_ERROR_SAVEGAMEERROR, STR_NETWORK_ERROR_SERVER_BANNED,
    STR_NETWORK_ERROR_SERVER_ERROR, STR_NETWORK_ERROR_SERVER_FULL,
    STR_NETWORK_ERROR_TIMEOUT_COMPUTER, STR_NETWORK_ERROR_TIMEOUT_JOIN,
    STR_NETWORK_ERROR_TIMEOUT_MAP, STR_NETWORK_ERROR_TIMEOUT_PASSWORD,
    STR_NETWORK_ERROR_TOO_MANY_COMMANDS, STR_NETWORK_ERROR_WRONG_PASSWORD,
    STR_NETWORK_ERROR_WRONG_REVISION, STR_NETWORK_MESSAGE_CLIENT_LEAVING,
    STR_NETWORK_MESSAGE_SERVER_REBOOT, STR_NETWORK_MESSAGE_SERVER_SHUTDOWN,
};
use crate::tcp_game::PacketGameType;
use crate::window_func::set_window_dirty;
use crate::window_type::{WindowClass, WindowNumber, WindowNumberEnum};
use openttd_core::byte_strings::{WHITESPACE_NO_NEWLINE, trim_view_offsets};
crate::abi::service_table! {
    fn abi_service_table;
    /// The native state and operations of the client game socket.
    "OpenTTDNetworkClientServices" ["network_client"] => pub struct Services {
        /// `ClearErrorMessages()`.
        pub clear_error_messages: extern "C" fn(),
        /// `ShowJoinStatusWindow()`.
        pub show_join_window: extern "C" fn(),
        /// `ShowNetworkNeedPassword(request)`, whose request answers by
        /// [`openttd_rust_network_client_reply_password`].
        pub show_need_password: extern "C" fn(),
    }
}

/// `ClientNetworkGameSocketHandler`: class for handling the client side of the game connection.
#[repr(C)]
pub(crate) struct ClientNetworkGameSocketHandler {
    /// The base `NetworkGameSocketHandler`, which comes first.
    game: socket::GameSocket,
    /// The handler for the authentication.
    authentication_handler: Option<Box<crate::auth::Handler>>,
    /// Address we are connected to.
    connection_string: Vec<u8>,
    /// Packet reader for reading the savegame: its bytes, while the server sends them.
    savegame: Option<Vec<u8>>,
}

/// `my_client`: this is us!
static MY_CLIENT: GameState<*mut ClientNetworkGameSocketHandler> =
    GameState::new(std::ptr::null_mut());

/// `my_client`, or null while there is no connection.
#[expect(unsafe_code, reason = "loads the process-wide socket")]
pub(crate) fn my_client() -> *mut socket::GameSocket {
    // SAFETY: The game-state mutex serializes the static; one load.
    unsafe { MY_CLIENT.get().read() }.cast()
}

/// `new ClientNetworkGameSocketHandler(s, connection_string)`: create a new socket for the client
/// side of the game connection. `s` is the socket to connect with.
#[expect(unsafe_code, reason = "stores the process-wide socket")]
pub(crate) fn create(s: Socket, connection_string: &[u8]) {
    let client = Box::new(ClientNetworkGameSocketHandler {
        game: socket::GameSocket::new(s, socket::role::CLIENT),
        authentication_handler: None,
        connection_string: connection_string.to_vec(),
        savegame: None,
    });
    native_assert!(my_client().is_null());
    // SAFETY: As for the load; one store.
    unsafe { MY_CLIENT.get().write(Box::into_raw(client)) };
}

/// `delete game` of the client's socket.
#[expect(unsafe_code, reason = "frees the record that `create` made")]
pub(crate) fn delete(game: *mut socket::GameSocket) {
    // SAFETY: The module's contract: `create` made the record, and nothing reads it any more.
    drop(unsafe { Box::from_raw(game.cast::<ClientNetworkGameSocketHandler>()) });
}

impl Drop for ClientNetworkGameSocketHandler {
    /// Clear whatever we assigned.
    #[expect(unsafe_code, reason = "clears the process-wide socket")]
    fn drop(&mut self) {
        let game = &raw mut self.game;
        native_assert!(my_client() == game);
        // SAFETY: As in `create`.
        unsafe { MY_CLIENT.get().write(std::ptr::null_mut()) };

        if let Some(info) = socket::info(game) {
            info.delete();
        }

        self.savegame = None;
        self.connection_string = Vec::new();
        self.authentication_handler = None;
        self.game.incoming = Vec::new();
    }
}

/// `authentication_handler`, or null while the client has none.
#[expect(unsafe_code, reason = "borrows a field of the live record")]
pub(crate) fn authentication_handler(game: *mut socket::GameSocket) -> *mut crate::auth::Handler {
    // SAFETY: The module's contract; the borrow ends here, and the handler stays in its box.
    unsafe {
        (*game.cast::<ClientNetworkGameSocketHandler>())
            .authentication_handler
            .as_deref_mut()
    }
    .map_or(std::ptr::null_mut(), |handler| &raw mut *handler)
}

/// `authentication_handler = handler`.
#[expect(unsafe_code, reason = "stores a field of the live record")]
pub(crate) fn set_authentication_handler(
    game: *mut socket::GameSocket,
    handler: Option<Box<crate::auth::Handler>>,
) {
    // SAFETY: The module's contract; the old handler's drop only wipes its keys.
    unsafe { (*game.cast::<ClientNetworkGameSocketHandler>()).authentication_handler = handler };
}

/// `savegame != nullptr`: whether the server is sending a savegame.
#[expect(unsafe_code, reason = "reads a field of the live record")]
fn has_savegame(game: *mut socket::GameSocket) -> bool {
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe {
        (*game.cast::<ClientNetworkGameSocketHandler>())
            .savegame
            .is_some()
    }
}

/// `savegame = value`, which returns the bytes that were there.
#[expect(unsafe_code, reason = "stores a field of the live record")]
fn replace_savegame(game: *mut socket::GameSocket, value: Option<Vec<u8>>) -> Option<Vec<u8>> {
    let game = game.cast::<ClientNetworkGameSocketHandler>();
    // SAFETY: The module's contract; the borrow ends with the exchange.
    unsafe { std::mem::replace(&mut (*game).savegame, value) }
}

/// `savegame->AddPacket(p)`, which returns the size of what has arrived.
///
/// # Safety
/// `p` is the packet being handled.
#[expect(
    unsafe_code,
    reason = "appends the packet's unread bytes to the live record"
)]
unsafe fn add_to_savegame(game: *mut socket::GameSocket, p: *mut PacketState) -> usize {
    let game = game.cast::<ClientNetworkGameSocketHandler>();
    // SAFETY: The module's contract, and the packet's unread bytes, which the savegame does not
    // hold. Both borrows end with the copy.
    unsafe {
        let data = crate::game_state::ffi_slice(
            (*p).data.add(usize::from((*p).position)),
            (*p).remaining(),
        );
        (*game).savegame.as_mut().map_or(0, |savegame| {
            savegame.extend_from_slice(data);
            savegame.len()
        })
    }
}

/// `NetworkJoinInfo`: information required to join a server.
struct NetworkJoinInfo {
    /// The address of the server to join.
    connection_string: Vec<u8>,
    /// The company to join.
    company: CompanyID,
    /// The password of the server to join.
    server_password: Vec<u8>,
}

/// `_network_join`: information about the game to join to.
static NETWORK_JOIN: GameState<NetworkJoinInfo> = GameState::new(NetworkJoinInfo {
    connection_string: Vec::new(),
    company: CompanyID::COMPANY_SPECTATOR,
    server_password: Vec::new(),
});

/// Fill `_network_join`.
#[expect(unsafe_code, reason = "stores the process-wide join information")]
pub(crate) fn set_join_info(
    connection_string: Vec<u8>,
    company: CompanyID,
    server_password: Vec<u8>,
) {
    let join = NetworkJoinInfo {
        connection_string,
        company,
        server_password,
    };
    // SAFETY: The game-state mutex serializes the static, of which no borrow lasts.
    unsafe { *NETWORK_JOIN.get() = join };
}

/// A copy of `_network_join.connection_string`.
#[expect(unsafe_code, reason = "copies from the process-wide join information")]
pub(crate) fn join_connection_string() -> Vec<u8> {
    // SAFETY: As above; the borrow ends with the copy.
    unsafe { (&*NETWORK_JOIN.get()).connection_string.clone() }
}

/// A copy of `_network_join.server_password`.
#[expect(unsafe_code, reason = "copies from the process-wide join information")]
pub(crate) fn join_server_password() -> Vec<u8> {
    // SAFETY: As above.
    unsafe { (&*NETWORK_JOIN.get()).server_password.clone() }
}

/// `_network_reconnect`: reconnect timeout.
static NETWORK_RECONNECT: GameState<u8> = GameState::new(0);

/// `_network_reconnect`.
#[expect(unsafe_code, reason = "loads a process-wide counter")]
pub(crate) fn network_reconnect() -> u8 {
    // SAFETY: The game-state mutex serializes the static; one load.
    unsafe { NETWORK_RECONNECT.get().read() }
}

/// `_network_reconnect = value`.
#[expect(unsafe_code, reason = "stores a process-wide counter")]
pub(crate) fn set_network_reconnect(value: u8) {
    // SAFETY: As above; one store.
    unsafe { NETWORK_RECONNECT.get().write(value) };
}

/* What the join window shows, which C++ reads in place. */

/// `_network_join_status`: the status of joining.
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
#[unsafe(export_name = "_network_join_status")]
static NETWORK_JOIN_STATUS: GameState<NetworkJoinStatus> =
    GameState::new(NetworkJoinStatus::NETWORK_JOIN_STATUS_CONNECTING);
/// `_network_join_waiting`: the number of clients waiting in front of us.
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
#[unsafe(export_name = "_network_join_waiting")]
static NETWORK_JOIN_WAITING: GameState<u8> = GameState::new(0);
/// `_network_join_bytes`: the number of bytes we already downloaded.
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
#[unsafe(export_name = "_network_join_bytes")]
static NETWORK_JOIN_BYTES: GameState<u32> = GameState::new(0);
/// `_network_join_bytes_total`: the total number of bytes to download.
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
#[unsafe(export_name = "_network_join_bytes_total")]
static NETWORK_JOIN_BYTES_TOTAL: GameState<u32> = GameState::new(0);

/// `ClientNetworkEmergencySave`: create an emergency savegame when the network connection is lost.
#[expect(unsafe_code, reason = "the serialized counter")]
pub(crate) fn client_network_emergency_save() {
    /// `_netsave_ctr`.
    static NETSAVE_CTR: GameState<Option<FiosNumberedSaveName>> = GameState::new(None);

    // SAFETY: The game-state mutex serializes the network's calls, and no save reaches the
    // counter by another way.
    let counter = unsafe { &mut *NETSAVE_CTR.get() };
    do_auto_or_netsave(counter.get_or_insert_with(|| FiosNumberedSaveName::new(b"netsave")));
}

/// `ClientNetworkGameSocketHandler::ServerStatus`: status of the connection with the server,
/// retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerStatus(u8);
crate::enum_type::impl_underlying!(ServerStatus, u8; #[cfg(test)] to_underlying);

#[allow(
    dead_code,
    reason = "network_client.h's whole enumeration; no Rust code reads three of its values yet"
)]
impl ServerStatus {
    /// The client is not connected nor active.
    pub const STATUS_INACTIVE: Self = Self(0);
    /// We are trying to join a server.
    pub const STATUS_JOIN: Self = Self(1);
    /// Last action was requesting game (server) password.
    pub const STATUS_AUTH_GAME: Self = Self(2);
    /// The game authentication has completed and from here on the connection to the server is
    /// encrypted.
    pub const STATUS_ENCRYPTED: Self = Self(3);
    /// Last action was checking `NewGRFs`.
    pub const STATUS_NEWGRFS_CHECK: Self = Self(4);
    /// The client is authorized at the server.
    pub const STATUS_AUTHORIZED: Self = Self(5);
    /// The client is waiting as someone else is downloading the map.
    pub const STATUS_MAP_WAIT: Self = Self(6);
    /// The client is downloading the map.
    pub const STATUS_MAP: Self = Self(7);
    /// The client is active within in the game.
    pub const STATUS_ACTIVE: Self = Self(8);
    /// Must ALWAYS be on the end of this list!! (period)
    pub const STATUS_END: Self = Self(9);
}

/// `ClientNetworkGameSocketHandler::status` of the live client-side socket.
pub(crate) fn status(game: *mut socket::GameSocket) -> ServerStatus {
    ServerStatus(socket::status(game))
}

/// Stores `ClientNetworkGameSocketHandler::status` of the live client-side socket.
pub(crate) fn set_status(game: *mut socket::GameSocket, status: ServerStatus) {
    socket::set_status(game, status.0);
}

/// `_network_join.company`.
#[expect(unsafe_code, reason = "copies from the process-wide join information")]
fn join_company() -> CompanyID {
    // SAFETY: As for `set_join_info`; one load.
    unsafe { (*NETWORK_JOIN.get()).company }
}
/// `_network_join_status = value`.
#[expect(
    unsafe_code,
    reason = "stores a status that the join window reads in place"
)]
pub(crate) fn set_join_status(value: NetworkJoinStatus) {
    // SAFETY: The game-state mutex serializes the static; one store.
    unsafe { NETWORK_JOIN_STATUS.get().write(value) };
}
/// `_network_own_client_id`: our client identifier. C++ reads and writes it in place.
#[expect(unsafe_code, reason = "a static C++ uses by its symbol")]
#[unsafe(export_name = "_network_own_client_id")]
static NETWORK_OWN_CLIENT_ID: GameState<ClientID> = GameState::new(ClientID::INVALID_CLIENT_ID);
/// `_network_own_client_id`.
#[expect(unsafe_code, reason = "a load of the serialized static")]
pub(crate) fn own_client_id() -> ClientID {
    // SAFETY: The game-state mutex serializes the static; one load.
    unsafe { NETWORK_OWN_CLIENT_ID.get().read() }
}
/// `_network_own_client_id = client_id`.
#[expect(unsafe_code, reason = "a store to the serialized static")]
pub(crate) fn set_own_client_id(client_id: ClientID) {
    // SAFETY: As for the load; one store.
    unsafe { NETWORK_OWN_CLIENT_ID.get().write(client_id) };
}
/// `_network_server_max_companies`: maximum number of companies of the currently joined server.
static NETWORK_SERVER_MAX_COMPANIES: GameState<u8> = GameState::new(0);
/// `_network_server_name`: the current name of the server you are on. C++ reads it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_server_name")]
static NETWORK_SERVER_NAME: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// A packet of `kind` with no payload, sent to the server.
fn send_empty(kind: PacketGameType) -> NetworkRecvStatus {
    let my_client = self::my_client();
    let p = packet_new(my_client, kind);
    packet_send(my_client, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendJoin`: tell the server we would like to join.
pub(crate) fn send_join(f: &FrameServices) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendJoin()");

    debug!(net, 9, "Client::status = JOIN");
    let my_client = self::my_client();
    set_status(my_client, ServerStatus::STATUS_JOIN);
    debug!(net, 9, "Client::join_status = AUTHORIZING");
    set_join_status(NetworkJoinStatus::NETWORK_JOIN_STATUS_AUTHORIZING);
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_JOIN);
    p.send_string(network_game_info::get_network_revision_string(
        f.command.company.shared,
    ));
    p.send_uint32(crate::rev::revision(f.command.company.shared).newgrf_version);
    packet_send(my_client, p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendIdentify`.
pub(crate) fn send_identify() -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendIdentify()");

    let my_client = self::my_client();
    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_IDENTIFY);
    packet_send_string(
        &mut p,
        crate::owned_bytes::span(&settings_client().network.client_name),
    ); // Client name
    p.send_uint8(join_company().base()); // PlayAs
    packet_send(my_client, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendNewGRFsOk`: tell the server we got all the `NewGRFs`.
pub(crate) fn send_newgrfs_ok() -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendNewGRFsOk()");

    send_empty(PacketGameType::PACKET_CLIENT_NEWGRFS_CHECKED)
}

/// `ClientNetworkGameSocketHandler::SendGetMap`: request the map from the server.
pub(crate) fn send_get_map() -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendGetMap()");

    debug!(net, 9, "Client::status = MAP_WAIT");
    set_status(my_client(), ServerStatus::STATUS_MAP_WAIT);

    send_empty(PacketGameType::PACKET_CLIENT_GETMAP)
}

/// `ClientNetworkGameSocketHandler::SendMapOk`: tell the server we received the complete map.
pub(crate) fn send_map_ok() -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendMapOk()");

    debug!(net, 9, "Client::status = ACTIVE");
    set_status(my_client(), ServerStatus::STATUS_ACTIVE);

    send_empty(PacketGameType::PACKET_CLIENT_MAP_OK)
}

/// `ClientNetworkGameSocketHandler::SendError`: send an error-packet over the network.
pub(crate) fn send_error(errorno: NetworkErrorCode) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "Client::SendError(): errorno={}",
        errorno.to_underlying()
    );

    let my_client = self::my_client();
    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_ERROR);

    p.send_uint8(errorno.to_underlying());
    packet_send(my_client, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendQuit`: tell the server we would like to quit.
pub(crate) fn send_quit() -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendQuit()");

    send_empty(PacketGameType::PACKET_CLIENT_QUIT)
}

/// `ClientNetworkGameSocketHandler::SendChat`: send a chat-packet over the network.
fn send_chat(
    action: NetworkAction,
    r#type: DestType,
    dest: i32,
    msg: &[u8],
    data: i64,
) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "Client::SendChat(): action={}, type={}, dest={}",
        action.to_underlying(),
        r#type.to_underlying(),
        dest
    );

    let my_client = self::my_client();
    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_CHAT);

    p.send_uint8(action.to_underlying());
    p.send_uint8(r#type.to_underlying());
    p.send_uint32(dest.cast_unsigned());
    p.send_string(msg);
    p.send_uint64(data.cast_unsigned());

    packet_send(my_client, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendSetName`: tell the server that we like to change the
/// name of the client. `name` is the new name.
fn send_set_name(name: &[u8]) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendSetName()");

    let my_client = self::my_client();
    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_SET_NAME);

    p.send_string(name);
    packet_send(my_client, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendRCon`: send a console command. `pass` is the password
/// for the remote command and `command` the actual command.
fn send_rcon(pass: &[u8], command: &[u8]) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendRCon()");

    let my_client = self::my_client();
    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_RCON);
    p.send_string(pass);
    p.send_string(command);
    packet_send(my_client, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendMove`: ask the server to move us. `company` is the
/// company to move to.
fn send_move(company: CompanyID) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendMove(): company={}", company.base());

    let my_client = self::my_client();
    let mut p = packet_new(my_client, PacketGameType::PACKET_CLIENT_MOVE);
    p.send_uint8(company.base());
    packet_send(my_client, p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::IsConnected`: whether the client is actually connected
/// (and in the game).
pub(crate) fn is_connected() -> bool {
    let my_client = self::my_client();
    !my_client.is_null() && status(my_client) == ServerStatus::STATUS_ACTIVE
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_FULL`.
pub(crate) fn receive_server_full() -> NetworkRecvStatus {
    debug!(net, 9, "Client::Receive_SERVER_FULL()");

    /* We try to join a server which is full */
    show_error_message(
        &get_encoded_string(STR_NETWORK_ERROR_SERVER_FULL, &[]),
        &EncodedString::default(),
        WarningLevel::WL_CRITICAL,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_FULL
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_BANNED`.
pub(crate) fn receive_server_banned() -> NetworkRecvStatus {
    debug!(net, 9, "Client::Receive_SERVER_BANNED()");

    /* We try to join a server where we are banned */
    show_error_message(
        &get_encoded_string(STR_NETWORK_ERROR_SERVER_BANNED, &[]),
        &EncodedString::default(),
        WarningLevel::WL_CRITICAL,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_BANNED
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_ERROR`.
pub(crate) fn receive_server_error(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    const NETWORK_ERROR_STRINGS: [StringID;
        NetworkErrorCode::NETWORK_ERROR_END.to_underlying() as usize] = [
        STR_NETWORK_ERROR_LOSTCONNECTION,      // NETWORK_ERROR_GENERAL
        STR_NETWORK_ERROR_LOSTCONNECTION,      // NETWORK_ERROR_DESYNC
        STR_NETWORK_ERROR_LOSTCONNECTION,      // NETWORK_ERROR_SAVEGAME_FAILED
        STR_NETWORK_ERROR_LOSTCONNECTION,      // NETWORK_ERROR_CONNECTION_LOST
        STR_NETWORK_ERROR_LOSTCONNECTION,      // NETWORK_ERROR_ILLEGAL_PACKET
        STR_NETWORK_ERROR_LOSTCONNECTION,      // NETWORK_ERROR_NEWGRF_MISMATCH
        STR_NETWORK_ERROR_SERVER_ERROR,        // NETWORK_ERROR_NOT_AUTHORIZED
        STR_NETWORK_ERROR_SERVER_ERROR,        // NETWORK_ERROR_NOT_EXPECTED
        STR_NETWORK_ERROR_WRONG_REVISION,      // NETWORK_ERROR_WRONG_REVISION
        STR_NETWORK_ERROR_LOSTCONNECTION,      // NETWORK_ERROR_NAME_IN_USE
        STR_NETWORK_ERROR_WRONG_PASSWORD,      // NETWORK_ERROR_WRONG_PASSWORD
        STR_NETWORK_ERROR_SERVER_ERROR,        // NETWORK_ERROR_COMPANY_MISMATCH
        STR_NETWORK_ERROR_KICKED,              // NETWORK_ERROR_KICKED
        STR_NETWORK_ERROR_CHEATER,             // NETWORK_ERROR_CHEATER
        STR_NETWORK_ERROR_SERVER_FULL,         // NETWORK_ERROR_FULL
        STR_NETWORK_ERROR_TOO_MANY_COMMANDS,   // NETWORK_ERROR_TOO_MANY_COMMANDS
        STR_NETWORK_ERROR_TIMEOUT_PASSWORD,    // NETWORK_ERROR_TIMEOUT_PASSWORD
        STR_NETWORK_ERROR_TIMEOUT_COMPUTER,    // NETWORK_ERROR_TIMEOUT_COMPUTER
        STR_NETWORK_ERROR_TIMEOUT_MAP,         // NETWORK_ERROR_TIMEOUT_MAP
        STR_NETWORK_ERROR_TIMEOUT_JOIN,        // NETWORK_ERROR_TIMEOUT_JOIN
        STR_NETWORK_ERROR_INVALID_CLIENT_NAME, // NETWORK_ERROR_INVALID_CLIENT_NAME
        STR_NETWORK_ERROR_NOT_ON_ALLOW_LIST,   // NETWORK_ERROR_NOT_ON_ALLOW_LIST
        STR_NETWORK_ERROR_SERVER_ERROR,        // NETWORK_ERROR_NO_AUTHENTICATION_METHOD_AVAILABLE
    ];

    let error = NetworkErrorCode::from_underlying(unsafe { packet::recv_uint8(p) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_ERROR(): error={}",
        error.to_underlying()
    );

    let err = NETWORK_ERROR_STRINGS
        .get(usize::from(error.to_underlying()))
        .copied()
        .unwrap_or(STR_NETWORK_ERROR_LOSTCONNECTION);
    /* In case of kicking a client, we assume there is a kick message in the packet if we can read one byte */
    if error == NetworkErrorCode::NETWORK_ERROR_KICKED && unsafe { packet::can_read(p, 1, false) } {
        // `Recv_string`'s `std::string`, short reasons in place.
        let mut message = crate::strings_type::EncodedBytes::default();
        unsafe {
            packet::recv_string_into(
                p,
                crate::network_config::NETWORK_CHAT_LENGTH,
                StringValidationSettings::from_element(
                    StringValidationSetting::ReplaceWithQuestionMark,
                ),
                |bytes| message.extend_from_slice(bytes),
            );
        }
        show_error_message(
            &get_encoded_string(err, &[]),
            &get_encoded_string(
                STR_NETWORK_ERROR_KICK_MESSAGE,
                &[StringParameterData::String(message.as_slice())],
            ),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    } else {
        show_error_message(
            &get_encoded_string(err, &[]),
            &EncodedString::default(),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }

    /* Perform an emergency save if we had already entered the game */
    if status(game) == ServerStatus::STATUS_ACTIVE {
        client_network_emergency_save();
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_CHECK_NEWGRFS`.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) fn receive_server_check_newgrfs(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_ENCRYPTED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    // SAFETY: The live packet being handled.
    let grf_count = u32::from(unsafe { packet::recv_uint8(p) });

    debug!(
        net,
        9, "Client::Receive_SERVER_CHECK_NEWGRFS(): grf_count={}", grf_count
    );

    let ret = check_newgrfs(p, grf_count);

    if ret == NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
        /* Start receiving the map */
        return send_newgrfs_ok();
    }

    /* NewGRF mismatch, bail out */
    show_error_message(
        &get_encoded_string(STR_NETWORK_ERROR_NEWGRF_MISMATCH, &[]),
        &EncodedString::default(),
        WarningLevel::WL_CRITICAL,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
    ret
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_WELCOME`.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) fn receive_server_welcome(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_ENCRYPTED
        || status(game) >= ServerStatus::STATUS_AUTHORIZED
    {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    debug!(net, 9, "Client::status = AUTHORIZED");
    set_status(game, ServerStatus::STATUS_AUTHORIZED);

    // SAFETY: The live packet being handled.
    set_own_client_id(ClientID::from_underlying(unsafe { packet::recv_uint32(p) }));

    debug!(
        net,
        9,
        "Client::Receive_SERVER_WELCOME(): client_id={}",
        own_client_id().to_underlying()
    );

    /* Start receiving the map */
    send_get_map()
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_WAIT`.
#[expect(
    unsafe_code,
    reason = "reads the packet, and stores what the join window reads in place"
)]
pub(crate) fn receive_server_wait(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    /* We set the internal wait state when requesting the map. */
    if status(game) != ServerStatus::STATUS_MAP_WAIT {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    debug!(net, 9, "Client::Receive_SERVER_WAIT()");

    /* But... only now we set the join status to waiting, instead of requesting. */
    debug!(net, 9, "Client::join_status = WAITING");
    set_join_status(NetworkJoinStatus::NETWORK_JOIN_STATUS_WAITING);
    // SAFETY: The packet being handled, and one store to the join's static.
    unsafe { NETWORK_JOIN_WAITING.get().write(packet::recv_uint8(p)) };
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `PacketReader`: read some packets, and then use that data as initial load filter.
#[derive(Debug)]
pub(crate) struct MapReader {
    /// Buffer with the raw save game data.
    buffer: Vec<u8>,
    /// The total number of read bytes.
    read_bytes: usize,
}

impl MapReader {
    /// A reader of the whole of `buffer`.
    const fn new(buffer: Vec<u8>) -> Self {
        Self {
            buffer,
            read_bytes: 0,
        }
    }
}

impl LoadFilter for MapReader {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize, SaveLoadError> {
        /* Limit the amount to read to whatever we still have. */
        let left = &self.buffer[self.read_bytes..];
        let read_size = left.len().min(buf.len());

        buf[..read_size].copy_from_slice(&left[..read_size]);
        self.read_bytes += read_size;

        Ok(read_size)
    }

    fn reset(&mut self) {
        self.read_bytes = 0;
    }
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_BEGIN`.
#[expect(
    unsafe_code,
    reason = "reads the packet, and stores what the join window reads in place"
)]
pub(crate) fn receive_server_map_begin(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED || status(game) >= ServerStatus::STATUS_MAP {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    debug!(net, 9, "Client::status = MAP");
    set_status(game, ServerStatus::STATUS_MAP);

    if has_savegame(game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    replace_savegame(game, Some(Vec::new()));

    // SAFETY: The live packet being handled.
    crate::network_frame::map_begin(unsafe { packet::recv_uint32(p) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_MAP_BEGIN(): frame_counter={}",
        crate::network_frame::frame_counter()
    );

    // SAFETY: The game-state mutex serializes the two statics; one store each.
    unsafe {
        NETWORK_JOIN_BYTES.get().write(0);
        NETWORK_JOIN_BYTES_TOTAL.get().write(0);
    }

    debug!(net, 9, "Client::join_status = DOWNLOADING");
    set_join_status(NetworkJoinStatus::NETWORK_JOIN_STATUS_DOWNLOADING);
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_SIZE`.
#[expect(
    unsafe_code,
    reason = "reads the packet, and stores what the join window reads in place"
)]
pub(crate) fn receive_server_map_size(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_MAP {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    if !has_savegame(game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    // SAFETY: The packet being handled, and one store to the join's static.
    unsafe { NETWORK_JOIN_BYTES_TOTAL.get().write(packet::recv_uint32(p)) };
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    debug!(
        net,
        9,
        "Client::Receive_SERVER_MAP_SIZE(): bytes_total={}",
        // SAFETY: One load of the join's static.
        unsafe { NETWORK_JOIN_BYTES_TOTAL.get().read() }
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_DATA`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original stores the size_t in the uint32_t `_network_join_bytes`"
)]
#[expect(
    unsafe_code,
    reason = "commits the packet's cursor, and stores what the join window reads in place"
)]
pub(crate) fn receive_server_map_data(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_MAP {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    if !has_savegame(game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    /* We are still receiving data, put it to the file */
    // SAFETY: The packet being handled, and one store to the join's static.
    unsafe {
        let size = (*p).remaining();
        let total = add_to_savegame(game, p);
        (*p).transfer_commit(size as isize);
        NETWORK_JOIN_BYTES.get().write(total as u32);
    }
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_DONE`.
pub(crate) fn receive_server_map_done(
    f: &FrameServices,
    session: &crate::session::Services,
    game: *mut socket::GameSocket,
    frame: *mut crate::session::Frame,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_MAP {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    if !has_savegame(game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    debug!(net, 9, "Client::Receive_SERVER_MAP_DONE()");

    debug!(net, 9, "Client::join_status = PROCESSING");
    set_join_status(NetworkJoinStatus::NETWORK_JOIN_STATUS_PROCESSING);
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    /* The map is done downloading, load it */
    // The load owns the bytes, because it can close this client.
    let map = replace_savegame(game, Some(Vec::new())).unwrap_or_default();

    (f.client.clear_error_messages)();

    /* Set the abstract filetype. This is read during savegame load. */
    file_to_saveload(|file| {
        file.set_mode(FiosType::FIOS_TYPE_FILE, SaveLoadOperation::SLO_LOAD);
    });

    let Ok(load_success) = crate::session::Session::new(session, frame).safe_load(
        crate::session::LoadInput::Filter(MapReader::new(map)),
        crate::openttd::GameMode::GM_NORMAL,
    ) else {
        // The frame holds what the load threw, which the caller's caller rethrows.
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    };
    replace_savegame(game, None);

    /* Long savegame loads shouldn't affect the lag calculation! */
    socket::set_last_packet(game, crate::misc::steady_clock_nanoseconds());

    if !load_success {
        show_error_message(
            &get_encoded_string(STR_NETWORK_ERROR_SAVEGAMEERROR, &[]),
            &EncodedString::default(),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
        return NetworkRecvStatus::NETWORK_RECV_STATUS_SAVEGAME;
    }
    /* If the savegame has successfully loaded, ALL windows have been removed,
     * only toolbar/statusbar and gamefield are visible */

    /* Say we received the map and loaded it correctly! */
    send_map_ok();

    /* As we skipped switch-mode, update the time we "switched". */
    crate::session::reset_session_stats();

    crate::window_openers::show_client_list();

    /* New company/spectator (invalid company) or company we want to join is not active
     * Switch local company to spectator and await the server's judgement */
    if join_company() == CompanyID::COMPANY_NEW_COMPANY
        || !crate::company_base::is_valid_id(
            f.command.company.shared,
            crate::company_type::CompanyID::from_base(join_company().base()),
        )
    {
        crate::company::set_local_company(f.command.company, CompanyID::COMPANY_SPECTATOR);

        if join_company() != CompanyID::COMPANY_SPECTATOR {
            /* We have arrived and ready to start playing; send a command to make a new company;
             * the server will give us a client-id and let us in */
            debug!(net, 9, "Client::join_status = REGISTERING");
            set_join_status(NetworkJoinStatus::NETWORK_JOIN_STATUS_REGISTERING);
            (f.client.show_join_window)();
            crate::company::CmdCompanyCtrl {
                cca: crate::company_type::CompanyCtrlAction::CCA_NEW,
                company_id: CompanyID::Invalid,
                reason: crate::company_type::CompanyRemoveReason::CRR_NONE,
                client_id: own_client_id(),
            }
            .post(
                crate::strings_type::StringID::from_base(0),
                crate::network_command::CommandCallback::NONE,
            );
        }
    } else {
        /* take control over an existing company */
        crate::company::set_local_company(f.command.company, join_company());
    }

    crate::social_integration::event_enter_multiplayer(f.command.company.shared);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_ERROR_QUIT`.
pub(crate) fn receive_server_error_quit(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let client_id = ClientID::from_underlying(unsafe { packet::recv_uint32(p) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_ERROR_QUIT(): client_id={}",
        client_id.to_underlying()
    );

    if let Some(ci) = ClientInfoRef::get_by_client_id(client_id) {
        network_text_message(
            NetworkAction::NETWORK_ACTION_LEAVE,
            CC_DEFAULT,
            false,
            MessageName::Client(ci),
            b"",
            StringParameterData::Integer(u64::from(
                get_network_error_msg(NetworkErrorCode::from_underlying(unsafe {
                    packet::recv_uint8(p)
                }))
                .base(),
            )),
        );
        ci.delete();
    }

    invalidate_client_list();

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_QUIT`.
pub(crate) fn receive_server_quit(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let client_id = ClientID::from_underlying(unsafe { packet::recv_uint32(p) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_QUIT(): client_id={}",
        client_id.to_underlying()
    );

    if let Some(ci) = ClientInfoRef::get_by_client_id(client_id) {
        network_text_message(
            NetworkAction::NETWORK_ACTION_LEAVE,
            CC_DEFAULT,
            false,
            MessageName::Client(ci),
            b"",
            StringParameterData::Integer(u64::from(STR_NETWORK_MESSAGE_CLIENT_LEAVING.base())),
        );
        ci.delete();
    } else {
        debug!(
            net,
            1,
            "Unknown client ({}) is leaving the game",
            client_id.to_underlying()
        );
    }

    invalidate_client_list();

    /* If we come here it means we could not locate the client.. strange :s */
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_JOIN`.
pub(crate) fn receive_server_join(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let client_id = ClientID::from_underlying(unsafe { packet::recv_uint32(p) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_JOIN(): client_id={}",
        client_id.to_underlying()
    );

    if let Some(ci) = ClientInfoRef::get_by_client_id(client_id) {
        network_text_message(
            NetworkAction::NETWORK_ACTION_JOIN,
            CC_DEFAULT,
            false,
            MessageName::Client(ci),
            b"",
            StringParameterData::Empty,
        );
    }

    invalidate_client_list();

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/* This packet contains info about the client (playas and name)
 *  as client we save this in NetworkClientInfo, linked via 'client_id'
 *  which is always an unique number on a server. */
/// `ClientNetworkGameSocketHandler::Receive_SERVER_CLIENT_INFO`.
///
/// # Safety
/// `game` is the live client socket and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_server_client_info(
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    // SAFETY: This function's contract.
    let (client_id, playas) = unsafe {
        (
            ClientID::from_underlying(packet::recv_uint32(p)),
            CompanyID::from_base(packet::recv_uint8(p)),
        )
    };

    debug!(
        net,
        9,
        "Client::Receive_SERVER_CLIENT_INFO(): client_id={}, playas={}",
        client_id.to_underlying(),
        playas.base()
    );

    // SAFETY: As above.
    let (name, public_key) = unsafe {
        (
            packet_recv_text(p, crate::network_config::NETWORK_NAME_LENGTH),
            packet_recv_text(p, crate::network_type::NETWORK_PUBLIC_KEY_LENGTH),
        )
    };

    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    if crate::network_frame::socket_has_quit(game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_CLIENT_QUIT;
    }
    /* The server validates the name when receiving it from clients, so when it is wrong
     * here something went really wrong. In the best case the packet got malformed on its
     * way too us, in the worst case the server is broken or compromised. */
    if !network_is_valid_client_name(&name) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    if let Some(ci) = ClientInfoRef::get_by_client_id(client_id) {
        if playas == ci.client_playas() && !ci.has_name(&name) {
            /* Client name changed, display the change */
            show_name_change(ci, false, &name);
        } else if playas != ci.client_playas() {
            /* The client changed from client-player..
             * Do not display that for now */
        }

        /* Make sure we're in the company the server tells us to be in,
         * for the rare case that we get moved while joining. */
        if client_id == own_client_id() {
            crate::company::set_local_company(f.command.company, valid_or_spectator(f, playas));
        }

        ci.set_client_playas(playas);
        ci.set_client_name(name);
        ci.set_public_key(public_key);

        invalidate_client_list();

        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }

    /* There are at most as many ClientInfo as ClientSocket objects in a
     * server. Having more info than a server can have means something
     * has gone wrong somewhere, i.e. the server has more info than it
     * has actual clients. That means the server is feeding us an invalid
     * state. So, bail out! This server is broken. */
    if !ClientInfoRef::can_allocate_item() {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    /* We don't have this client_id yet, find an empty client_id, and put the data there */
    let ci = ClientInfoRef::allocate(client_id);
    ci.set_client_playas(playas);
    if client_id == own_client_id() {
        socket::set_info(game, ci);
    }

    ci.set_client_name(name);
    ci.set_public_key(public_key);

    invalidate_client_list();

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `!Company::IsValidID(company) ? COMPANY_SPECTATOR : company`.
fn valid_or_spectator(f: &FrameServices, company: CompanyID) -> CompanyID {
    if crate::company_base::is_valid_id(f.command.company.shared, company) {
        company
    } else {
        CompanyID::COMPANY_SPECTATOR
    }
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_CHAT`.
///
/// # Safety
/// `game` is the live client socket and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_server_chat(
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    // SAFETY: This function's contract.
    let (action, client_id, self_send, msg, data) = unsafe {
        (
            NetworkAction::from_underlying(packet::recv_uint8(p)),
            ClientID::from_underlying(packet::recv_uint32(p)),
            packet::recv_bool(p),
            packet_recv_text(p, crate::network_config::NETWORK_CHAT_LENGTH),
            packet::recv_uint64(p),
        )
    };

    debug!(
        net,
        9,
        "Client::Receive_SERVER_CHAT(): action={}, client_id={}, self_send={}",
        action.to_underlying(),
        client_id.to_underlying(),
        self_send
    );

    let Some(ci_to) = ClientInfoRef::get_by_client_id(client_id) else {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    };

    /* Did we initiate the action locally? */
    let (name, ci) = if self_send {
        match action {
            /* For speaking to client we need the client-name */
            NetworkAction::NETWORK_ACTION_CHAT_CLIENT => (
                ci_to.copy_name(),
                ClientInfoRef::get_by_client_id(own_client_id()),
            ),

            /* For speaking to company, we need the company-name */
            NetworkAction::NETWORK_ACTION_CHAT_COMPANY => (
                company_or_spectators(f, ci_to.client_playas()),
                ClientInfoRef::get_by_client_id(own_client_id()),
            ),

            _ => return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET,
        }
    } else {
        /* Display message from somebody else */
        (ci_to.copy_name(), Some(ci_to))
    };

    if let Some(ci) = ci {
        network_text_message(
            action,
            crate::company_func::get_draw_string_company_colour(
                f.command.company.shared,
                ci.client_playas(),
            ),
            self_send,
            MessageName::Text(&name),
            &msg,
            StringParameterData::Integer(data),
        );
    }
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_EXTERNAL_CHAT`.
///
/// # Safety
/// `game` is the live client socket and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_server_external_chat(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let length = crate::network_config::NETWORK_CHAT_LENGTH;
    // SAFETY: This function's contract.
    let (source, colour, user, msg) = unsafe {
        (
            packet_recv_text(p, length),
            TextColour::from_underlying(packet::recv_uint16(p)),
            packet_recv_text(p, length),
            packet_recv_text(p, length),
        )
    };

    debug!(
        net,
        9,
        "Client::Receive_SERVER_EXTERNAL_CHAT(): source={}",
        Bytes(&source)
    );

    if !crate::console_func::is_valid_console_colour(colour) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    network_text_message(
        NetworkAction::NETWORK_ACTION_EXTERNAL_CHAT,
        colour,
        false,
        MessageName::Text(&user),
        &msg,
        StringParameterData::String(&source),
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_RCON`.
///
/// # Safety
/// `game` is the live client socket and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_server_rcon(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    debug!(net, 9, "Client::Receive_SERVER_RCON()");

    // SAFETY: This function's contract.
    let colour_code = TextColour::from_underlying(unsafe { packet::recv_uint16(p) });
    if !crate::console_func::is_valid_console_colour(colour_code) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    // SAFETY: As above.
    let rcon_out =
        unsafe { packet_recv_text(p, crate::network_config::NETWORK_RCONCOMMAND_LENGTH) };

    crate::console_func::iconsole_print(colour_code, &rcon_out);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MOVE`.
///
/// # Safety
/// `game` is the live client socket and `p` the packet being handled.
#[expect(unsafe_code, reason = "reads the packet being handled")]
pub(crate) unsafe fn receive_server_move(
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    /* Nothing more in this packet... */
    // SAFETY: This function's contract.
    let (client_id, company_id) = unsafe {
        (
            ClientID::from_underlying(packet::recv_uint32(p)),
            CompanyID::from_base(packet::recv_uint8(p)),
        )
    };

    debug!(
        net,
        9,
        "Client::Receive_SERVER_MOVE(): client_id={}, company_id={}",
        client_id.to_underlying(),
        company_id.base()
    );

    if client_id == ClientID::INVALID_CLIENT_ID {
        /* definitely an invalid client id, debug message and do nothing. */
        debug!(net, 1, "Received invalid client index = 0");
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    /* Just make sure we do not try to use a client_index that does not exist */
    if ClientInfoRef::get_by_client_id(client_id).is_none() {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;
    }

    /* if not valid player, force spectator, else check player exists */
    let company_id = valid_or_spectator(f, company_id);

    if client_id == own_client_id() {
        crate::company::set_local_company(f.command.company, company_id);
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_CONFIG_UPDATE`.
///
/// # Safety
/// `game` is the live client socket and `p` the packet being handled.
#[expect(
    unsafe_code,
    reason = "reads the packet being handled and stores to the serialized statics"
)]
pub(crate) unsafe fn receive_server_config_update(
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_ACTIVE {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    // SAFETY: This function's contract.
    let max_companies = unsafe { packet::recv_uint8(p) };
    // SAFETY: As above.
    let name = unsafe { packet_recv_text(p, crate::network_config::NETWORK_NAME_LENGTH) };
    // SAFETY: The game-state mutex serializes both statics, and no view of the old name is read
    // after this.
    unsafe {
        NETWORK_SERVER_MAX_COMPANIES.get().write(max_companies);
        *NETWORK_SERVER_NAME.get() = NativeVec::from_vec(name);
    }

    invalidate_client_list();

    debug!(
        net,
        9, "Client::Receive_SERVER_CONFIG_UPDATE(): max_companies={}", max_companies
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `NetworkClientsToSpectators`: move the clients of a company to the spectators. `cid` is the
/// company to move the clients of.
pub(crate) fn network_clients_to_spectators(s: &crate::company::Services, cid: CompanyID) {
    let cur_company = crate::company_func::current_company();
    /* If our company is changing owner, go to spectators */
    if cid == CompanyID::from_base((s.shared.local_company)()) {
        crate::company::set_local_company(s, CompanyID::COMPANY_SPECTATOR);
    }

    for ci in ClientInfoRef::iterate() {
        if ci.client_playas() != cid {
            continue;
        }
        network_text_message(
            NetworkAction::NETWORK_ACTION_COMPANY_SPECTATOR,
            CC_DEFAULT,
            false,
            MessageName::Client(ci),
            b"",
            StringParameterData::Empty,
        );
        ci.set_client_playas(CompanyID::COMPANY_SPECTATOR);
    }

    crate::company_func::set_current_company(cur_company);
}

/// `NetworkIsValidClientName`: check whether the given client name is deemed valid for use in
/// network games. An empty name (null or '') is not valid as that is essentially no name at all.
/// A name starting with white space is not valid for tab completion purposes.
pub(crate) fn network_is_valid_client_name(client_name: &[u8]) -> bool {
    !matches!(client_name, [] | [b' ', ..])
}

/// `NetworkValidateClientName`: trim the given client name in place, i.e. remove leading and
/// trailing spaces. After the trim check whether the client name is valid. A client name is valid
/// whenever the name is not empty and does not start with spaces. This check is done via
/// [`network_is_valid_client_name`]. When the client name is valid, this function returns true.
/// When the client name is not valid a GUI error message is shown telling the user to set the
/// client name and this function returns false.
///
/// This function is not suitable for ensuring a valid client name at the server as the error
/// message will then be shown to the host instead of the client.
pub(crate) fn network_validate_client_name(client_name: &mut Vec<u8>) -> bool {
    str_trim_in_place(client_name);
    if network_is_valid_client_name(client_name) {
        return true;
    }

    show_name_error(STR_NETWORK_ERROR_BAD_PLAYER_NAME);
    false
}

/// `StrTrimInPlace`.
pub(crate) fn str_trim_in_place(str: &mut Vec<u8>) {
    let kept = trim_view_offsets(str, WHITESPACE_NO_NEWLINE);
    str.truncate(kept.offset + kept.length);
    str.drain(..kept.offset);
}

/// `ShowErrorMessage(GetEncodedString(message), {}, WL_ERROR)`.
pub(crate) fn show_name_error(message: StringID) {
    show_error_message(
        &get_encoded_string(message, &[]),
        &EncodedString::default(),
        WarningLevel::WL_ERROR,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `NetworkValidateOurClientName`: convenience method for [`network_validate_client_name`] on
/// `_settings_client.network.client_name`. It trims the client name and checks whether it is
/// empty. When it is empty an error message is shown to the GUI user. A refused name is trimmed
/// too.
pub(crate) fn network_validate_our_client_name() -> bool {
    let setting = &settings_client().network.client_name;
    let mut client_name = setting.take().into_vec();
    let valid = network_validate_client_name(&mut client_name);
    setting.set(NativeVec::from_vec(client_name));
    valid
}

/// `NetworkUpdateClientName`: send the server our name as callback from the setting.
pub(crate) fn network_update_client_name(client_name: &[u8]) {
    let Some(ci) = ClientInfoRef::get_by_client_id(own_client_id()) else {
        return;
    };

    /* Don't change the name if it is the same as the old name */
    if ci.has_name(client_name) {
        return;
    }

    if crate::command_post::network_server() {
        /* Copy to a temporary buffer so no #n gets added after our name in the settings when there are duplicate names. */
        let mut temporary_name = client_name.to_vec();
        if network_make_client_name_unique(&mut temporary_name) {
            show_name_change(ci, false, &temporary_name);
            ci.set_client_name(temporary_name);
            network_update_client_info(ClientID::CLIENT_ID_SERVER);
        }
    } else {
        send_set_name(client_name);
    }
}

/// `NetworkClientPreferTeamChat`: tell whether the client has team members who they can chat to.
/// `cio` is the client to check members of. Returns whether there is at least one team member.
fn network_client_prefer_team_chat(cio: ClientInfoRef) -> bool {
    /* Only companies actually playing can speak to team. Eg spectators cannot */
    if !settings_client().gui.prefer_teamchat.get()
        || !crate::company_base::is_valid_id(crate::command_post::shared(), cio.client_playas())
    {
        return false;
    }

    ClientInfoRef::iterate().any(|ci| ci.client_playas() == cio.client_playas() && ci != cio)
}

/// `NetworkMaxCompaniesAllowed`: get the maximum number of companies that are allowed by the
/// server.
#[expect(unsafe_code, reason = "a load of the serialized static")]
fn network_max_companies_allowed() -> u32 {
    if crate::command_post::network_server() {
        return u32::from(settings_client().network.max_companies.get());
    }
    // SAFETY: The game-state mutex serializes the static.
    u32::from(unsafe { NETWORK_SERVER_MAX_COMPANIES.get().read() })
}

/* Exports for the C++ faces of network_func.h. */

/// `NetworkClientSendChat` for C++: send a chat message.
///
/// # Safety
/// `msg` is readable for the call, and the client is connected.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_client_send_chat(
    action: u8,
    r#type: u8,
    dest: i32,
    msg: ByteSpan,
    data: i64,
) {
    send_chat(
        NetworkAction::from_underlying(action),
        DestType::from_underlying(r#type),
        dest,
        // SAFETY: The caller's contract.
        unsafe { msg.bytes() },
        data,
    );
}

/// `NetworkClientSendRcon` for C++: send a remote console command.
///
/// # Safety
/// The texts are readable for the call, and the client is connected.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_client_send_rcon(
    password: ByteSpan,
    command: ByteSpan,
) {
    // SAFETY: The caller's contract.
    let (password, command) = unsafe { (password.bytes(), command.bytes()) };
    send_rcon(password, command);
}

/// `NetworkClientRequestMove`: notify the server of this client wanting to be moved to another
/// company.
pub fn network_client_request_move(company_id: CompanyID) {
    send_move(company_id);
}

/// `NetworkClientRequestMove` for C++: notify the server of this client wanting to be moved to
/// another company.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_client_request_move(company_id: CompanyID) {
    network_client_request_move(company_id);
}

/// `NetworkIsValidClientName` for C++.
///
/// # Safety
/// `client_name` is readable for the call.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_network_is_valid_client_name(client_name: ByteSpan) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(network_is_valid_client_name(unsafe { client_name.bytes() }))
}

/// `NetworkValidateOurClientName` for C++.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_validate_our_client_name() -> u8 {
    u8::from(network_validate_our_client_name())
}

/// `NetworkCanJoinCompany`: returns whether the given company can be joined by this client.
#[must_use]
pub fn network_can_join_company(company_id: CompanyID) -> bool {
    ClientInfoRef::get_by_client_id(own_client_id())
        .is_some_and(|info| info.can_join_company(company_id))
}

/// `NetworkCanJoinCompany` for C++: returns whether the given company can be joined by this
/// client.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_can_join_company(company_id: CompanyID) -> u8 {
    network_can_join_company(company_id).into()
}

/// `NetworkClientPreferTeamChat` for C++, of a live client.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_client_prefer_team_chat(
    cio: *mut crate::network_base::NetworkClientInfo,
) -> u8 {
    u8::from(network_client_prefer_team_chat(
        ClientInfoRef::from_ptr(cio).expect("the caller's own client is live"),
    ))
}

/// `NetworkMaxCompaniesReached` for C++: check if `max_companies` has been reached on the server
/// (local check only). Returns whether the max value has been reached or exceeded.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_max_companies_reached() -> u8 {
    let companies = crate::company_base::get_num_items(crate::command_post::company());
    u8::from(companies >= network_max_companies_allowed() as usize)
}

/// `NetworkMaxCompaniesAllowed` for C++.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_max_companies_allowed() -> u32 {
    network_max_companies_allowed()
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_SHUTDOWN`.
pub(crate) fn receive_server_shutdown(game: *mut socket::GameSocket) -> NetworkRecvStatus {
    debug!(net, 9, "Client::Receive_SERVER_SHUTDOWN()");

    /* Only when we're trying to join we really
     * care about the server shutting down. */
    if status(game) >= ServerStatus::STATUS_JOIN {
        show_error_message(
            &get_encoded_string(STR_NETWORK_MESSAGE_SERVER_SHUTDOWN, &[]),
            &EncodedString::default(),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }

    if status(game) == ServerStatus::STATUS_ACTIVE {
        client_network_emergency_save();
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_NEWGAME`.
pub(crate) fn receive_server_newgame(game: *mut socket::GameSocket) -> NetworkRecvStatus {
    debug!(net, 9, "Client::Receive_SERVER_NEWGAME()");

    /* Only when we're trying to join we really
     * care about the server shutting down. */
    if status(game) >= ServerStatus::STATUS_JOIN {
        /* To throttle the reconnects a bit, every clients waits its
         * Client ID modulo 16 + 1 (value 0 means no reconnect).
         * This way reconnects should be spread out a bit. */
        #[allow(clippy::cast_possible_truncation)]
        set_network_reconnect((own_client_id().to_underlying() % 16 + 1) as u8);
        show_error_message(
            &get_encoded_string(STR_NETWORK_MESSAGE_SERVER_REBOOT, &[]),
            &EncodedString::default(),
            WarningLevel::WL_CRITICAL,
            0,
            0,
            &EncodedString::default(),
            CompanyID::Invalid,
        );
    }

    if status(game) == ServerStatus::STATUS_ACTIVE {
        client_network_emergency_save();
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
}

/// `ClientNetworkGameSocketHandler::CloseConnection(NetworkRecvStatus)`.
pub(crate) fn close_connection(
    game: *mut socket::GameSocket,
    status: NetworkRecvStatus,
) -> NetworkRecvStatus {
    native_check!(status != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY);
    if socket::pending(game) {
        return status;
    }

    native_assert!(crate::network_tcp::is_connected(socket::tcp(game)));

    if !crate::network_frame::socket_has_quit(game) {
        debug!(
            net,
            3,
            "Closed client connection {}",
            socket::client_id(game).to_underlying()
        );

        socket::send_closing(game);

        /* Wait a number of ticks so our leave message can reach the server.
         * This is especially needed for Windows servers as they seem to get
         * the "socket is closed" message before receiving our leave message,
         * which would trigger the server to close the connection as well. */
        std::thread::sleep(std::time::Duration::from_millis(u64::from(
            3 * crate::gfx_type::MILLISECONDS_PER_TICK,
        )));
    }

    socket::defer(game);

    status
}

/// `ClientNetworkGameSocketHandler::ClientError`: handle an error coming from the client side.
pub(crate) fn client_error(
    f: &FrameServices,
    game: *mut socket::GameSocket,
    res: NetworkRecvStatus,
) {
    if socket::pending(game) {
        return;
    }

    /* First, send a CLIENT_ERROR to the server, so it knows we are
     *  disconnected (and why!) */

    /* We just want to close the connection.. */
    if res == NetworkRecvStatus::NETWORK_RECV_STATUS_CLOSE_QUERY {
        crate::network_core::mark_closed(socket::base(game));
        close_connection(game, res);
        (f.lifecycle.set_networking)(false);

        crate::window_func::close_window_by_id(
            crate::window_type::WindowClass::WC_NETWORK_STATUS_WINDOW,
            crate::window_type::WindowNumber::from(
                crate::window_type::WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN,
            ),
            true,
            0,
        );
        return;
    }

    let errorno = match res {
        NetworkRecvStatus::NETWORK_RECV_STATUS_DESYNC => NetworkErrorCode::NETWORK_ERROR_DESYNC,
        NetworkRecvStatus::NETWORK_RECV_STATUS_SAVEGAME => {
            NetworkErrorCode::NETWORK_ERROR_SAVEGAME_FAILED
        }
        NetworkRecvStatus::NETWORK_RECV_STATUS_NEWGRF_MISMATCH => {
            NetworkErrorCode::NETWORK_ERROR_NEWGRF_MISMATCH
        }
        _ => NetworkErrorCode::NETWORK_ERROR_GENERAL,
    };

    if res == NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
        || res == NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_FULL
        || res == NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_BANNED
    {
        /* This means the server closed the connection. Emergency save is
         * already created if this was appropriate during handling of the
         * disconnect. */
        close_connection(game, res);
    } else {
        /* This means we as client made a boo-boo. */
        send_error(errorno);

        /* Close connection before we make an emergency save, as the save can
         * take a bit of time; better that the server doesn't stall while we
         * are doing the save, and already disconnects us. */
        close_connection(game, res);
        client_network_emergency_save();
    }

    crate::window_func::close_window_by_id(
        crate::window_type::WindowClass::WC_NETWORK_STATUS_WINDOW,
        crate::window_type::WindowNumber::from(
            crate::window_type::WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN,
        ),
        true,
        0,
    );

    if crate::session::game_mode() != GameMode::GM_MENU {
        crate::session::set_switch_mode(SwitchMode::SM_MENU);
    }
    (f.lifecycle.set_networking)(false);
}

/// `ClientNetworkGameSocketHandler::CheckConnection`: check the connection's state, i.e. is
/// the connection still up? Durations are `steady_clock` nanoseconds.
pub(crate) fn check_connection(f: &FrameServices, game: *mut socket::GameSocket) {
    /// `std::chrono::seconds(1)` in `steady_clock` nanoseconds.
    const SECONDS: i64 = 1_000_000_000;

    /* Only once we're authorized we can expect a steady stream of packets. */
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return;
    }

    /* 5 seconds are roughly twice the server's "you're slow" threshold (1 game day). */
    let lag = crate::misc::steady_clock_nanoseconds().wrapping_sub(socket::last_packet(game));
    if lag < 5 * SECONDS {
        return;
    }

    /* 20 seconds are (way) more than 4 game days after which
     * the server will forcefully disconnect you. */
    if lag > 20 * SECONDS {
        socket::close_connection(f, game);
        return;
    }

    /* Prevent showing the lag message every tick; just update it when needed. */
    if unsafe { LAST_LAG.get().read() } / SECONDS == lag / SECONDS {
        return;
    }

    unsafe { LAST_LAG.get().write(lag) };
    show_error_message(
        &get_encoded_string(STR_NETWORK_ERROR_CLIENT_GUI_LOST_CONNECTION_CAPTION, &[]),
        &get_encoded_string(
            STR_NETWORK_ERROR_CLIENT_GUI_LOST_CONNECTION,
            // `StringParameter` stores the `int64_t` count as `uint64_t`.
            &[StringParameterData::Integer(
                (lag / SECONDS).cast_unsigned(),
            )],
        ),
        WarningLevel::WL_INFO,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `CheckConnection`'s function-local `static last_lag`.
static LAST_LAG: crate::game_state::GameState<i64> = crate::game_state::GameState::new(0);

/// `ClientNetworkGameSocketHandler::IsConnected` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the shim under its C name")]
pub extern "C" fn openttd_rust_network_client_is_connected() -> u8 {
    u8::from(is_connected())
}

/// `ClientGamePasswordRequestHandler::Reply` for the window that asked for the password.
///
/// # Safety
/// `password` is readable for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "exports the shim under its C name")]
pub unsafe extern "C" fn openttd_rust_network_client_reply_password(password: ByteSpan) {
    // SAFETY: The caller's contract.
    crate::network_auth::send_auth_response(unsafe { password.bytes() });
}

/// `NetworkClient_Connected`: is called after a client is connected to the server.
pub(crate) fn network_client_connected(f: &FrameServices) {
    /* Set the frame-counter to 0 so nothing happens till we are ready */
    crate::network_frame::client_connected();

    debug!(net, 9, "Client::NetworkClient_Connected()");

    /* Request the game-info */
    send_join(f);
}

/// The `Receive_SERVER_CHECK_NEWGRFS` loop over `grf_count` identifiers.
fn check_newgrfs(p: *mut PacketState, mut grf_count: u32) -> NetworkRecvStatus {
    let mut ret = NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;

    /* Check all GRFs */
    while grf_count > 0 {
        let mut c = GRFIdentifier::new();
        unsafe { network_game_info::deserialize_grf_identifier(p, &mut c) };

        /* Check whether we know this GRF */
        let f = find_grf_config(c.grfid, FindGRFConfigMode::FGCM_EXACT, Some(&c.md5sum), 0);
        if f.is_null() {
            /* We do not know this GRF, bail out of initialization */
            debug!(
                grf,
                0,
                "NewGRF {:08X} not found; checksum {}",
                c.grfid.swap_bytes(),
                Bytes(&format_md5sum(&c.md5sum))
            );
            ret = NetworkRecvStatus::NETWORK_RECV_STATUS_NEWGRF_MISMATCH;
        }
        grf_count -= 1;
    }

    ret
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The load reads the received bytes in order, less than it asks for at their end, and from
    /// the first again after a reset.
    #[test]
    fn a_received_map_is_read_in_order() {
        let mut map = MapReader::new(vec![1, 2, 3, 4, 5]);
        for _ in 0..2 {
            let mut buf = [0; 3];
            assert_eq!(map.read(&mut buf), Ok(3));
            assert_eq!(buf, [1, 2, 3]);
            assert_eq!(map.read(&mut buf), Ok(2));
            assert_eq!(buf[..2], [4, 5]);
            assert_eq!(map.read(&mut buf), Ok(0));
            map.reset();
        }
    }

    /// `Receive_SERVER_ERROR_QUIT`, `Receive_SERVER_QUIT` and `Receive_SERVER_JOIN` announce a
    /// known client by its name before deleting its info, which closes its chat window, and
    /// invalidating the client list, read the error code only for a known client, and skip the
    /// message for an unknown one.
    #[test]
    fn quit_and_join_receivers_announce_known_clients() {
        use crate::network_base::testing::client;
        use crate::network_internal::testing::{installed, shown};
        use crate::news_func::testing::{Effect as News, take};
        use crate::table::strings as t;
        use crate::window_func::testing::Effect as Window;
        thread_local! {
            /// The calls so far: each window call follows the messages before it.
            static CALLS: std::cell::RefCell<Vec<(Vec<News>, Window)>> =
                const { std::cell::RefCell::new(Vec::new()) };
        }
        fn window(effect: &Window) {
            CALLS.with_borrow_mut(|calls| calls.push((take(), *effect)));
        }
        installed();
        let game = testing::client(ServerStatus::STATUS_AUTHORIZED);
        let packet = |client_id: u32, error: u8| {
            let mut p = PacketState::new(100, crate::network_core::test_socket());
            p.send_bytes(&client_id.to_le_bytes());
            p.send_bytes(&[error]);
            p
        };
        let named = || client(5, b"n\xC3\xA4me", CompanyID::COMPANY_SPECTATOR);
        let client_list = Window::InvalidateWindowData(
            WindowClass::WC_CLIENT_LIST,
            WindowNumber::from_base(0),
            0,
            false,
        );
        let chat_window = Window::InvalidateWindowData(
            WindowClass::WC_SEND_NETWORK_MSG,
            WindowNumber::from(DestType::DESTTYPE_CLIENT),
            5,
            false,
        );
        let left = |reason: StringID| {
            let params = [b"n\xC3\xA4me,", reason.base().to_string().as_bytes()].concat();
            shown(
                CC_DEFAULT.to_underlying(),
                t::STR_NETWORK_MESSAGE_CLIENT_LEFT,
                &params,
            )
        };
        take();
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(window));
        let calls = || CALLS.take();

        named();
        let mut p = packet(5, NetworkErrorCode::NETWORK_ERROR_KICKED.to_underlying());
        receive_server_error_quit(game, &raw mut p);
        assert_eq!(p.position, 5);
        assert_eq!(
            calls(),
            [
                (left(t::STR_NETWORK_ERROR_CLIENT_KICKED), chat_window),
                (Vec::new(), client_list)
            ]
        );
        let mut p = packet(5, NetworkErrorCode::NETWORK_ERROR_KICKED.to_underlying());
        receive_server_error_quit(game, &raw mut p);
        assert_eq!(p.position, 4);
        assert_eq!(calls(), [(Vec::new(), client_list)]);

        named();
        receive_server_quit(game, &mut packet(5, 0));
        assert_eq!(
            calls(),
            [
                (left(STR_NETWORK_MESSAGE_CLIENT_LEAVING), chat_window),
                (Vec::new(), client_list)
            ]
        );
        receive_server_quit(game, &mut packet(5, 0));
        assert_eq!(calls(), [(Vec::new(), client_list)]);
        crate::window_func::testing::observe(None);
    }

    /// `Receive_SERVER_JOIN` names a known client without its ID, which only a server shows.
    #[test]
    fn a_joining_client_is_announced_by_its_name() {
        use crate::network_internal::testing::{installed, shown};
        use crate::news_func::testing::take;
        extern "C" fn command() -> &'static crate::services::CommandServices {
            extern "C" fn company() -> *const crate::company::Services {
                crate::test_kit::leak(crate::company::Services {
                    network_server: crate::test_tables::const_false0,
                    ..crate::test_tables::COMPANY
                })
            }
            crate::test_kit::leak(crate::services::CommandServices {
                company,
                ..crate::test_tables::COMMANDS
            })
        }
        crate::command_post::bind(crate::test_kit::leak(crate::command_post::Services {
            command,
            ..crate::test_tables::COMMAND_POST
        }));
        installed();
        let game = testing::client(ServerStatus::STATUS_AUTHORIZED);
        crate::network_base::testing::client(5, b"n\xC3\xA4me", CompanyID::COMPANY_SPECTATOR);
        take();
        for (client_id, expected) in [
            (
                5_u32,
                shown(
                    CC_DEFAULT.to_underlying(),
                    crate::table::strings::STR_NETWORK_MESSAGE_CLIENT_JOINED,
                    b"n\xC3\xA4me",
                ),
            ),
            (6, Vec::new()),
        ] {
            let mut p = PacketState::new(100, crate::network_core::test_socket());
            p.send_bytes(&client_id.to_le_bytes());
            receive_server_join(game, &raw mut p);
            assert_eq!(take(), expected, "client {client_id}");
        }
    }

    /// `Receive_SERVER_ERROR` shows, for each error code and one past the end, the string of
    /// `network_client.cpp`'s `network_error_strings`, and tells three kick packets apart: no
    /// further byte (no detail, the cursor unmoved), one NUL (the kick detail with an empty
    /// argument) and a text (the detail with it, validated as `Recv_string` does: a control
    /// byte becomes a question mark, an invalid byte is skipped).
    #[test]
    fn server_error_shows_the_original_string_and_kick_detail() {
        use crate::news_func::testing::{Effect, Param, encoded, take};
        use crate::table::strings;
        let game = testing::client(ServerStatus::STATUS_JOIN);
        let receive = |bytes: &[u8]| {
            let mut p = PacketState::new(100, crate::network_core::test_socket());
            p.send_bytes(bytes);
            let status = receive_server_error(game, &raw mut p);
            assert_eq!(status, NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR);
            p.position
        };
        let shown = |summary: StringID, detailed: Vec<u8>| Effect::ShowErrorMessage {
            summary_msg: encoded(summary.base(), &[]),
            detailed_msg: detailed,
            wl: WarningLevel::WL_CRITICAL.to_underlying(),
            x: 0,
            y: 0,
            extra_msg: Vec::new(),
            company: CompanyID::Invalid.base(),
        };
        // The original's table, in error-code order, then the fallback past its end.
        let expected = [
            strings::STR_NETWORK_ERROR_LOSTCONNECTION,
            strings::STR_NETWORK_ERROR_LOSTCONNECTION,
            strings::STR_NETWORK_ERROR_LOSTCONNECTION,
            strings::STR_NETWORK_ERROR_LOSTCONNECTION,
            strings::STR_NETWORK_ERROR_LOSTCONNECTION,
            strings::STR_NETWORK_ERROR_LOSTCONNECTION,
            strings::STR_NETWORK_ERROR_SERVER_ERROR,
            strings::STR_NETWORK_ERROR_SERVER_ERROR,
            strings::STR_NETWORK_ERROR_WRONG_REVISION,
            strings::STR_NETWORK_ERROR_LOSTCONNECTION,
            strings::STR_NETWORK_ERROR_WRONG_PASSWORD,
            strings::STR_NETWORK_ERROR_SERVER_ERROR,
            strings::STR_NETWORK_ERROR_KICKED,
            strings::STR_NETWORK_ERROR_CHEATER,
            strings::STR_NETWORK_ERROR_SERVER_FULL,
            strings::STR_NETWORK_ERROR_TOO_MANY_COMMANDS,
            strings::STR_NETWORK_ERROR_TIMEOUT_PASSWORD,
            strings::STR_NETWORK_ERROR_TIMEOUT_COMPUTER,
            strings::STR_NETWORK_ERROR_TIMEOUT_MAP,
            strings::STR_NETWORK_ERROR_TIMEOUT_JOIN,
            strings::STR_NETWORK_ERROR_INVALID_CLIENT_NAME,
            strings::STR_NETWORK_ERROR_NOT_ON_ALLOW_LIST,
            strings::STR_NETWORK_ERROR_SERVER_ERROR,
            strings::STR_NETWORK_ERROR_LOSTCONNECTION,
        ];
        take();
        for (code, &string) in (0..).zip(&expected) {
            receive(&[code]);
            assert_eq!(take(), [shown(string, Vec::new())], "error code {code}");
        }

        let kicked = NetworkErrorCode::NETWORK_ERROR_KICKED.to_underlying();
        let kick = strings::STR_NETWORK_ERROR_KICKED;
        let kick_message = strings::STR_NETWORK_ERROR_KICK_MESSAGE.base();
        let detail = |text: &[u8]| encoded(kick_message, &[Param::S(text)]);
        assert_eq!(receive(&[kicked]), 1);
        assert_eq!(take(), [shown(kick, Vec::new())]);
        assert_eq!(receive(&[kicked, 0]), 2);
        assert_eq!(take(), [shown(kick, detail(b""))]);
        assert_eq!(receive(&[kicked, b'b', 0x01, b'y', 0xFF, b'e', 0]), 7);
        assert_eq!(take(), [shown(kick, detail(b"b?ye"))]);
    }

    /// Two scanned `NewGRFs` have the same checksum. A checksum that the packet does not hold is not
    /// the previous one's, so the second is not found.
    #[test]
    fn each_newgrf_checksum_starts_empty() {
        extern "C" fn no_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            panic!("a native assertion failed");
        }
        crate::services_assert::isolate_test!(isolate_test_check, no_failure);
        let all = crate::newgrf_config::openttd_rust_all_grfs();
        for grfid in [7, 8] {
            let mut c = crate::newgrf_config::GRFConfig::new(crate::industrytype::NativeVec::new());
            c.ident = GRFIdentifier {
                grfid,
                md5sum: [42; crate::md5::MD5_HASH_BYTES],
            };
            crate::newgrf_config::insert_grf_config(all, 0, crate::newgrf_config::new_config(c));
        }
        let check = |ids: &[u32], checksums: usize| {
            let mut p = PacketState::new(100, crate::network_core::test_socket());
            for (i, id) in ids.iter().enumerate() {
                p.send_bytes(&id.to_le_bytes());
                if i < checksums {
                    p.send_bytes(&[42; 16]);
                }
            }
            let status = check_newgrfs(&raw mut p, u32::try_from(ids.len()).unwrap());
            (status, p.position)
        };
        assert_eq!(
            check(&[7, 8], 2),
            (NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY, 40)
        );
        assert_eq!(
            check(&[7, 8], 1),
            (NetworkRecvStatus::NETWORK_RECV_STATUS_NEWGRF_MISMATCH, 24)
        );
        crate::newgrf_config::clear_grf_config_list(all);
    }
}

/// The client's socket for the tests, and for the fixtures in C++.
#[cfg(any(test, feature = "native-test-support"))]
pub(crate) mod testing {
    #[cfg(test)]
    use super::NETWORK_JOIN_WAITING;
    use super::{ServerStatus, Socket, my_client, socket::GameSocket};

    /// The client's socket in this state, without a connection. It replaces the one there is.
    pub(crate) fn client(status: ServerStatus) -> *mut GameSocket {
        if !my_client().is_null() {
            super::delete(my_client());
        }
        super::create(Socket::INVALID_SOCKET, b"");
        super::set_status(my_client(), status);
        my_client()
    }

    /// `_network_join_waiting = value`.
    #[cfg(test)]
    #[expect(unsafe_code, reason = "stores a process-wide counter")]
    pub(crate) fn set_join_waiting(value: u8) {
        // SAFETY: The test's own process.
        unsafe { NETWORK_JOIN_WAITING.get().write(value) };
    }
    /// `_network_join_waiting`.
    #[cfg(test)]
    #[expect(unsafe_code, reason = "loads a process-wide counter")]
    pub(crate) fn join_waiting() -> u8 {
        // SAFETY: As above.
        unsafe { NETWORK_JOIN_WAITING.get().read() }
    }
}
