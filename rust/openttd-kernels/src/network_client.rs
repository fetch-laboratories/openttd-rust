/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Client admission, map transfer and disconnect decisions, and the filter that loads the received
//! map. Presentation and socket transport stay native. Raw field accesses end before callbacks, including map loads.
#![allow(unsafe_code, missing_docs)]
use crate::command::PostedCommand;
use crate::company_type::CompanyID;
use crate::console_type::CC_DEFAULT;
use crate::debug::debug;
use crate::error::{WarningLevel, show_error_message};
use crate::fileio_type::{FiosType, SaveLoadOperation};
use crate::industrytype::NativeVec;
use crate::network_connection::ClientInfo;
use crate::network_frame::Services as FrameServices;
use crate::network_frame::{packet_new, packet_send, packet_send_string};
use crate::network_internal::{NetworkJoinStatus, get_network_error_msg, network_text_message};
use crate::network_socket as socket;
use crate::network_type::{ClientID, NetworkAction, NetworkErrorCode, NetworkRecvStatus};
use crate::openttd::{GameMode, SwitchMode};
use crate::packet::{self, State as PacketState};
use crate::saveload::control::file_to_saveload;
use crate::saveload::saveload_filter::{LoadFilter, SaveLoadError};
use crate::services_assert::{native_assert, native_check};
use crate::settings_type::settings_client;
use crate::string_type::{StringValidationSetting, StringValidationSettings};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_NETWORK_ERROR_CHEATER, STR_NETWORK_ERROR_CLIENT_GUI_LOST_CONNECTION,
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
use crate::window_func::{invalidate_window_data, set_window_dirty};
use crate::window_type::{WindowClass, WindowNumber, WindowNumberEnum};
use std::ffi::c_void;
crate::abi::service_table! {
    fn abi_service_table;
    /// The native state and operations of the client game socket.
    "OpenTTDNetworkClientServices" ["network_client"] => pub struct Services {
        /// The socket's `authentication_handler`.
        pub auth: extern "C" fn(*mut c_void) -> *const crate::network_crypto::NetworkAuthenticationHandler,
        /// Create the `authentication_handler` for a game password.
        pub auth_create: extern "C" fn(*mut c_void),
        /// Whether `FindGRFConfig` has the `NewGRF` of this ID and checksum; logs one that is missing.
        pub check_grf: extern "C" fn(u32, *const u8) -> bool,
        /// `ClearErrorMessages()`.
        pub clear_error_messages: extern "C" fn(),
        /// Delete a `NetworkClientInfo`.
        pub delete_info: extern "C" fn(*mut c_void),
        /// `ClientNetworkEmergencySave()`.
        pub emergency_save: extern "C" fn(),
        /// Install the encryption handlers of both directions and drop the authentication.
        pub enable_encryption: extern "C" fn(*mut c_void, *mut c_void, *mut c_void),
        /// `_network_join_bytes`.
        pub join_bytes: *mut u32,
        /// `_network_join_bytes_total`.
        pub join_bytes_total: *mut u32,
        /// `_network_join.company`.
        pub join_company: *const u8,
        /// `_network_join_status`.
        pub join_status: *mut u8,
        /// `_network_join_waiting`.
        pub join_waiting: *mut u8,
        /// The bytes of the `savegame`, a `RustVector<uint8_t>`, or null while there is none.
        pub map_buffer: extern "C" fn(*mut c_void) -> *mut c_void,
        /// Make a new `savegame`.
        pub map_create: extern "C" fn(*mut c_void),
        /// Drop the `savegame`.
        pub map_release: extern "C" fn(*mut c_void),
        /// `_network_own_client_id`.
        pub own_client_id: *mut u32,
        /// `_network_reconnect`.
        pub reconnect: *mut u8,
        /// `GetNetworkRevisionString()`.
        pub revision: extern "C" fn() -> crate::services::ByteSpan,
        /// `ShowClientList()`.
        pub show_client_list: extern "C" fn(),
        /// `ShowJoinStatusWindow()`.
        pub show_join_window: extern "C" fn(),
        /// `CSleep(3 * MILLISECONDS_PER_TICK)`.
        pub wait_for_quit_packets: extern "C" fn(),
    }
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
fn join_company(s: &Services) -> CompanyID {
    CompanyID::from_base(unsafe { s.join_company.read() })
}
/// `_network_join_status`.
pub(crate) fn set_join_status(s: &Services, value: NetworkJoinStatus) {
    unsafe { s.join_status.write(value.to_underlying()) };
}
/// `_network_own_client_id`.
pub(crate) fn own_client_id(s: &Services) -> ClientID {
    ClientID::from_underlying(unsafe { s.own_client_id.read() })
}
/// Stores `_network_own_client_id`.
pub(crate) fn set_own_client_id(s: &Services, client_id: ClientID) {
    unsafe { s.own_client_id.write(client_id.to_underlying()) };
}
/// A packet of `kind` with no payload, sent to the server.
fn send_empty(f: &FrameServices, kind: PacketGameType) -> NetworkRecvStatus {
    let my_client = (f.client_game)();
    let mut p = packet_new(f, my_client, kind);
    packet_send(f, my_client, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendJoin`: tell the server we would like to join.
pub(crate) fn send_join(s: &Services, f: &FrameServices) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendJoin()");

    debug!(net, 9, "Client::status = JOIN");
    let my_client = (f.client_game)();
    set_status(my_client, ServerStatus::STATUS_JOIN);
    debug!(net, 9, "Client::join_status = AUTHORIZING");
    set_join_status(s, NetworkJoinStatus::NETWORK_JOIN_STATUS_AUTHORIZING);
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    let mut p = packet_new(f, my_client, PacketGameType::PACKET_CLIENT_JOIN);
    packet_send_string(&mut p, (s.revision)());
    p.send_uint32(crate::rev::revision(f.command.company.shared).newgrf_version);
    packet_send(f, my_client, &mut p);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendIdentify`.
pub(crate) fn send_identify(s: &Services, f: &FrameServices) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendIdentify()");

    let my_client = (f.client_game)();
    let mut p = packet_new(f, my_client, PacketGameType::PACKET_CLIENT_IDENTIFY);
    packet_send_string(
        &mut p,
        crate::owned_bytes::span(&settings_client().network.client_name),
    ); // Client name
    p.send_uint8(join_company(s).base()); // PlayAs
    packet_send(f, my_client, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendNewGRFsOk`: tell the server we got all the `NewGRFs`.
pub(crate) fn send_newgrfs_ok(f: &FrameServices) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendNewGRFsOk()");

    send_empty(f, PacketGameType::PACKET_CLIENT_NEWGRFS_CHECKED)
}

/// `ClientNetworkGameSocketHandler::SendGetMap`: request the map from the server.
pub(crate) fn send_get_map(f: &FrameServices) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendGetMap()");

    debug!(net, 9, "Client::status = MAP_WAIT");
    set_status((f.client_game)(), ServerStatus::STATUS_MAP_WAIT);

    send_empty(f, PacketGameType::PACKET_CLIENT_GETMAP)
}

/// `ClientNetworkGameSocketHandler::SendMapOk`: tell the server we received the complete map.
pub(crate) fn send_map_ok(f: &FrameServices) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendMapOk()");

    debug!(net, 9, "Client::status = ACTIVE");
    set_status((f.client_game)(), ServerStatus::STATUS_ACTIVE);

    send_empty(f, PacketGameType::PACKET_CLIENT_MAP_OK)
}

/// `ClientNetworkGameSocketHandler::SendError`: send an error-packet over the network.
pub(crate) fn send_error(f: &FrameServices, errorno: NetworkErrorCode) -> NetworkRecvStatus {
    debug!(
        net,
        9,
        "Client::SendError(): errorno={}",
        errorno.to_underlying()
    );

    let my_client = (f.client_game)();
    let mut p = packet_new(f, my_client, PacketGameType::PACKET_CLIENT_ERROR);

    p.send_uint8(errorno.to_underlying());
    packet_send(f, my_client, &mut p);
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::SendQuit`: tell the server we would like to quit.
pub(crate) fn send_quit(f: &FrameServices) -> NetworkRecvStatus {
    debug!(net, 9, "Client::SendQuit()");

    send_empty(f, PacketGameType::PACKET_CLIENT_QUIT)
}

/// `ClientNetworkGameSocketHandler::IsConnected`: whether the client is actually connected
/// (and in the game).
pub(crate) fn is_connected(f: &FrameServices) -> bool {
    let my_client = (f.client_game)();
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
    s: &Services,
    f: &FrameServices,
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

    let error = NetworkErrorCode::from_underlying(unsafe { packet::recv_uint8(p, f.packet) });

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
    if error == NetworkErrorCode::NETWORK_ERROR_KICKED
        && unsafe { packet::can_read(p, f.packet, 1, false) }
    {
        // `Recv_string`'s `std::string`, short reasons in place.
        let mut message = crate::strings_type::EncodedBytes::default();
        unsafe {
            packet::recv_string_into(
                packet::ReceiveContext {
                    state: p,
                    services: f.packet,
                },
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
        (s.emergency_save)();
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_CHECK_NEWGRFS`.
pub(crate) fn receive_server_check_newgrfs(
    s: &Services,
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_ENCRYPTED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let grf_count = u32::from(unsafe { packet::recv_uint8(p, f.packet) });

    debug!(
        net,
        9, "Client::Receive_SERVER_CHECK_NEWGRFS(): grf_count={}", grf_count
    );

    let ret = check_newgrfs(f.packet, p, grf_count, s.check_grf);

    if ret == NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY {
        /* Start receiving the map */
        return send_newgrfs_ok(f);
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
pub(crate) fn receive_server_welcome(
    s: &Services,
    f: &FrameServices,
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

    set_own_client_id(
        s,
        ClientID::from_underlying(unsafe { packet::recv_uint32(p, f.packet) }),
    );

    debug!(
        net,
        9,
        "Client::Receive_SERVER_WELCOME(): client_id={}",
        own_client_id(s).to_underlying()
    );

    /* Start receiving the map */
    send_get_map(f)
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_WAIT`.
pub(crate) fn receive_server_wait(
    s: &Services,
    f: &FrameServices,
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
    set_join_status(s, NetworkJoinStatus::NETWORK_JOIN_STATUS_WAITING);
    unsafe { s.join_waiting.write(packet::recv_uint8(p, f.packet)) };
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
    buffer: NativeVec<u8>,
    /// The total number of read bytes.
    read_bytes: usize,
}

impl MapReader {
    /// A reader of the whole of `buffer`.
    const fn new(buffer: NativeVec<u8>) -> Self {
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

/// Free the bytes of a `savegame`, whose C++ owner ends.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_map_free(buffer: &mut NativeVec<u8>) {
    *buffer = NativeVec::new();
}

/// The bytes of `this->savegame`, or null.
fn map_buffer(s: &Services, game: *mut socket::GameSocket) -> *mut NativeVec<u8> {
    (s.map_buffer)(socket::shell(game)).cast()
}

/// `this->savegame != nullptr`.
fn map_exists(s: &Services, game: *mut socket::GameSocket) -> bool {
    !map_buffer(s, game).is_null()
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_BEGIN`. The native shell owns the bytes
/// of the `savegame`.
pub(crate) fn receive_server_map_begin(
    s: &Services,
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED || status(game) >= ServerStatus::STATUS_MAP {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    debug!(net, 9, "Client::status = MAP");
    set_status(game, ServerStatus::STATUS_MAP);

    if map_exists(s, game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    (s.map_create)(socket::shell(game));

    crate::network_frame::map_begin(unsafe { packet::recv_uint32(p, f.packet) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_MAP_BEGIN(): frame_counter={}",
        crate::network_frame::frame_counter()
    );

    unsafe {
        s.join_bytes.write(0);
        s.join_bytes_total.write(0);
    }

    debug!(net, 9, "Client::join_status = DOWNLOADING");
    set_join_status(s, NetworkJoinStatus::NETWORK_JOIN_STATUS_DOWNLOADING);
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_SIZE`.
pub(crate) fn receive_server_map_size(
    s: &Services,
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_MAP {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    if !map_exists(s, game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    unsafe { s.join_bytes_total.write(packet::recv_uint32(p, f.packet)) };
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    debug!(
        net,
        9,
        "Client::Receive_SERVER_MAP_SIZE(): bytes_total={}",
        unsafe { s.join_bytes_total.read() }
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_DATA`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original stores the size_t in the uint32_t `_network_join_bytes`"
)]
pub(crate) fn receive_server_map_data(
    s: &Services,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_MAP {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    if !map_exists(s, game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    /* We are still receiving data, put it to the file */
    let size = unsafe { (*p).remaining() };
    let data = unsafe { (*p).data.add(usize::from((*p).position)) };
    // SAFETY: The unread bytes of the live packet, and the live `savegame`, which nothing else
    // borrows; both borrows end with the statement.
    let total = unsafe {
        let buffer = &mut *map_buffer(s, game);
        buffer.edit(|buffer| buffer.extend_from_slice(crate::game_state::ffi_slice(data, size)));
        buffer.len()
    };
    unsafe {
        (*p).transfer_commit(size as isize);
        s.join_bytes.write(total as u32);
    }
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_DONE` up to its `SafeLoad`; a native map
/// save requested during the load resumes in `map_loaded`.
pub(crate) fn receive_server_map_done(
    s: &Services,
    f: &FrameServices,
    session: &crate::session::Services,
    game: *mut socket::GameSocket,
    frame: *mut crate::session::Frame,
) -> NetworkRecvStatus {
    if status(game) != ServerStatus::STATUS_MAP {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }
    if !map_exists(s, game) {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    debug!(net, 9, "Client::Receive_SERVER_MAP_DONE()");

    debug!(net, 9, "Client::join_status = PROCESSING");
    set_join_status(s, NetworkJoinStatus::NETWORK_JOIN_STATUS_PROCESSING);
    set_window_dirty(
        WindowClass::WC_NETWORK_STATUS_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_STATUS_WINDOW_JOIN),
    );

    /* The map is done downloading, load it */
    // The load owns the bytes, because it can close this client.
    // SAFETY: The live `savegame`, which nothing else borrows; the borrow ends with the take.
    let map = unsafe { std::mem::take(&mut *map_buffer(s, game)) };

    (s.clear_error_messages)();

    /* Set the abstract filetype. This is read during savegame load. */
    file_to_saveload(|file| {
        file.set_mode(FiosType::FIOS_TYPE_FILE, SaveLoadOperation::SLO_LOAD);
    });

    let Ok(load_success) = crate::session::Session::new(session, frame).safe_load(
        crate::session::LoadInput::Filter(MapReader::new(map)),
        crate::openttd::GameMode::GM_NORMAL,
    ) else {
        let work = unsafe {
            crate::network_action::Actions::from_storage((session.network_actions)(frame))
        };
        work.push(crate::network_action::Resume::MapLoaded(game));
        return if work.pending() {
            NetworkRecvStatus::NETWORK_RECV_STATUS_SAVEGAME
        } else {
            NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
        };
    };
    map_loaded(s, f, session, game, load_success)
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_MAP_DONE` after its `SafeLoad`.
pub(crate) fn map_loaded(
    s: &Services,
    f: &FrameServices,
    session: &crate::session::Services,
    game: *mut socket::GameSocket,
    load_success: bool,
) -> NetworkRecvStatus {
    (s.map_release)(socket::shell(game));

    /* Long savegame loads shouldn't affect the lag calculation! */
    socket::set_last_packet(game, (f.tcp.now)());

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
    send_map_ok(f);

    /* As we skipped switch-mode, update the time we "switched". */
    crate::session::reset_session_stats(session);

    (s.show_client_list)();

    /* New company/spectator (invalid company) or company we want to join is not active
     * Switch local company to spectator and await the server's judgement */
    if join_company(s) == CompanyID::COMPANY_NEW_COMPANY
        || !crate::company_base::is_valid_id(
            f.command.company.shared,
            crate::company_type::CompanyID::from_base(join_company(s).base()),
        )
    {
        crate::company::set_local_company(f.command.company, CompanyID::COMPANY_SPECTATOR);

        if join_company(s) != CompanyID::COMPANY_SPECTATOR {
            /* We have arrived and ready to start playing; send a command to make a new company;
             * the server will give us a client-id and let us in */
            debug!(net, 9, "Client::join_status = REGISTERING");
            set_join_status(s, NetworkJoinStatus::NETWORK_JOIN_STATUS_REGISTERING);
            (s.show_join_window)();
            crate::company::CmdCompanyCtrl {
                cca: crate::company_type::CompanyCtrlAction::CCA_NEW,
                company_id: CompanyID::Invalid,
                reason: crate::company_type::CompanyRemoveReason::CRR_NONE,
                client_id: own_client_id(s),
            }
            .post(
                crate::strings_type::StringID::from_base(0),
                crate::network_command::CommandCallback::NONE,
            );
        }
    } else {
        /* take control over an existing company */
        crate::company::set_local_company(f.command.company, join_company(s));
    }

    crate::social_integration::event_enter_multiplayer(f.command.company.shared);

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_ERROR_QUIT`.
pub(crate) fn receive_server_error_quit(
    s: &Services,
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let client_id = ClientID::from_underlying(unsafe { packet::recv_uint32(p, f.packet) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_ERROR_QUIT(): client_id={}",
        client_id.to_underlying()
    );

    let ci = ClientInfo::get_by_client_id(f.command.company.shared, client_id);
    if !ci.is_null() {
        network_text_message(
            NetworkAction::NETWORK_ACTION_LEAVE,
            CC_DEFAULT,
            false,
            // SAFETY: A known client's info lives until the `delete_info` below.
            unsafe { ci.client_name(f.connection) },
            b"",
            StringParameterData::Integer(u64::from(
                get_network_error_msg(NetworkErrorCode::from_underlying(unsafe {
                    packet::recv_uint8(p, f.packet)
                }))
                .base(),
            )),
        );
        (s.delete_info)(ci.as_ptr());
    }

    invalidate_window_data(
        WindowClass::WC_CLIENT_LIST,
        WindowNumber::from_base(0),
        0,
        false,
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_QUIT`.
pub(crate) fn receive_server_quit(
    s: &Services,
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let client_id = ClientID::from_underlying(unsafe { packet::recv_uint32(p, f.packet) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_QUIT(): client_id={}",
        client_id.to_underlying()
    );

    let ci = ClientInfo::get_by_client_id(f.command.company.shared, client_id);
    if ci.is_null() {
        debug!(
            net,
            1,
            "Unknown client ({}) is leaving the game",
            client_id.to_underlying()
        );
    } else {
        network_text_message(
            NetworkAction::NETWORK_ACTION_LEAVE,
            CC_DEFAULT,
            false,
            // SAFETY: A known client's info lives until the `delete_info` below.
            unsafe { ci.client_name(f.connection) },
            b"",
            StringParameterData::Integer(u64::from(STR_NETWORK_MESSAGE_CLIENT_LEAVING.base())),
        );
        (s.delete_info)(ci.as_ptr());
    }

    invalidate_window_data(
        WindowClass::WC_CLIENT_LIST,
        WindowNumber::from_base(0),
        0,
        false,
    );

    /* If we come here it means we could not locate the client.. strange :s */
    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_JOIN`.
pub(crate) fn receive_server_join(
    f: &FrameServices,
    game: *mut socket::GameSocket,
    p: *mut PacketState,
) -> NetworkRecvStatus {
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return NetworkRecvStatus::NETWORK_RECV_STATUS_MALFORMED_PACKET;
    }

    let client_id = ClientID::from_underlying(unsafe { packet::recv_uint32(p, f.packet) });

    debug!(
        net,
        9,
        "Client::Receive_SERVER_JOIN(): client_id={}",
        client_id.to_underlying()
    );

    let ci = ClientInfo::get_by_client_id(f.command.company.shared, client_id);
    if !ci.is_null() {
        network_text_message(
            NetworkAction::NETWORK_ACTION_JOIN,
            CC_DEFAULT,
            false,
            // SAFETY: The known client's pool record stays live and unrenamed through this
            // synchronous call.
            unsafe { ci.client_name(f.connection) },
            b"",
            StringParameterData::Empty,
        );
    }

    invalidate_window_data(
        WindowClass::WC_CLIENT_LIST,
        WindowNumber::from_base(0),
        0,
        false,
    );

    NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_SHUTDOWN`.
pub(crate) fn receive_server_shutdown(
    s: &Services,
    game: *mut socket::GameSocket,
) -> NetworkRecvStatus {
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
        (s.emergency_save)();
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
}

/// `ClientNetworkGameSocketHandler::Receive_SERVER_NEWGAME`.
pub(crate) fn receive_server_newgame(
    s: &Services,
    game: *mut socket::GameSocket,
) -> NetworkRecvStatus {
    debug!(net, 9, "Client::Receive_SERVER_NEWGAME()");

    /* Only when we're trying to join we really
     * care about the server shutting down. */
    if status(game) >= ServerStatus::STATUS_JOIN {
        /* To throttle the reconnects a bit, every clients waits its
         * Client ID modulo 16 + 1 (value 0 means no reconnect).
         * This way reconnects should be spread out a bit. */
        #[allow(clippy::cast_possible_truncation)]
        unsafe {
            s.reconnect
                .write((own_client_id(s).to_underlying() % 16 + 1) as u8);
        };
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
        (s.emergency_save)();
    }

    NetworkRecvStatus::NETWORK_RECV_STATUS_SERVER_ERROR
}

/// `ClientNetworkGameSocketHandler::CloseConnection(NetworkRecvStatus)`.
pub(crate) fn close_connection(
    s: &Services,
    f: &FrameServices,
    game: *mut socket::GameSocket,
    status: NetworkRecvStatus,
) -> NetworkRecvStatus {
    native_check!(status != NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY);
    if socket::pending(game) {
        return status;
    }

    native_assert!((f.tcp.valid)(socket::tcp(game)));

    if !crate::network_frame::socket_has_quit(f, game) {
        debug!(
            net,
            3,
            "Closed client connection {}",
            (f.dispatch.client_id)(game)
        );

        socket::send_closing(f, game);

        /* Wait a number of ticks so our leave message can reach the server.
         * This is especially needed for Windows servers as they seem to get
         * the "socket is closed" message before receiving our leave message,
         * which would trigger the server to close the connection as well. */
        (s.wait_for_quit_packets)();
    }

    socket::defer(game);

    status
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_client_close(
    s: &Services,
    f: &FrameServices,
    game: *mut socket::GameSocket,
    status: u8,
) -> u8 {
    close_connection(s, f, game, NetworkRecvStatus::from_underlying(status)).to_underlying()
}

/// `ClientNetworkGameSocketHandler::ClientError`: handle an error coming from the client side.
pub(crate) fn client_error(
    s: &Services,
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
        unsafe { (f.packet.mark_closed)(socket::base(game)) };
        close_connection(s, f, game, res);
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
        close_connection(s, f, game, res);
    } else {
        /* This means we as client made a boo-boo. */
        send_error(f, errorno);

        /* Close connection before we make an emergency save, as the save can
         * take a bit of time; better that the server doesn't stall while we
         * are doing the save, and already disconnects us. */
        close_connection(s, f, game, res);
        (s.emergency_save)();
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
pub(crate) fn check_connection(
    f: &FrameServices,
    game: *mut socket::GameSocket,
    work: crate::network_action::Actions,
) {
    /// `std::chrono::seconds(1)` in `steady_clock` nanoseconds.
    const SECONDS: i64 = 1_000_000_000;

    /* Only once we're authorized we can expect a steady stream of packets. */
    if status(game) < ServerStatus::STATUS_AUTHORIZED {
        return;
    }

    /* 5 seconds are roughly twice the server's "you're slow" threshold (1 game day). */
    let lag = (f.tcp.now)().wrapping_sub(socket::last_packet(game));
    if lag < 5 * SECONDS {
        return;
    }

    /* 20 seconds are (way) more than 4 game days after which
     * the server will forcefully disconnect you. */
    if lag > 20 * SECONDS {
        socket::close_connection(f, game, work);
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

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_client_is_connected_abi(
    _s: &Services,
    f: &FrameServices,
) -> u8 {
    u8::from(is_connected(f))
}

/// `NetworkClient_Connected`: is called after a client is connected to the server.
pub(crate) fn network_client_connected(s: &Services, f: &FrameServices) {
    /* Set the frame-counter to 0 so nothing happens till we are ready */
    crate::network_frame::client_connected();

    debug!(net, 9, "Client::NetworkClient_Connected()");

    /* Request the game-info */
    send_join(s, f);
}

#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_client_connected(s: &Services, f: &FrameServices) {
    network_client_connected(s, f);
}

/// The `Receive_SERVER_CHECK_NEWGRFS` loop over `grf_count` identifiers; `find` is the native
/// `FindGRFConfig(FGCM_EXACT)` lookup with its not-found debug line.
fn check_newgrfs(
    services: &packet::Services,
    p: *mut PacketState,
    mut grf_count: u32,
    find: extern "C" fn(u32, *const u8) -> bool,
) -> NetworkRecvStatus {
    let mut ret = NetworkRecvStatus::NETWORK_RECV_STATUS_OKAY;

    /* Check all GRFs */
    while grf_count > 0 {
        let c = unsafe { crate::network_game_info::deserialize_grf_identifier(p, services) };

        /* Check whether we know this GRF */
        if !find(c.grfid, c.md5sum.as_ptr()) {
            /* We do not know this GRF, bail out of initialization */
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
        let mut map = MapReader::new(NativeVec::from_vec(vec![1, 2, 3, 4, 5]));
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

    /// One call the client-quit and join receivers make, across the news, client and window
    /// recorders, in the order made.
    #[derive(Debug, PartialEq, Eq)]
    enum Call {
        News(Vec<crate::news_func::testing::Effect>),
        DeleteInfo(usize),
        Window(crate::window_func::testing::Effect),
    }
    thread_local! {
        static CALLS: std::cell::RefCell<Vec<Call>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    /// Close the news effects made so far, then record `call`.
    fn record(call: Call) {
        let news = crate::news_func::testing::take();
        CALLS.with(|c| {
            let mut c = c.borrow_mut();
            if !news.is_empty() {
                c.push(Call::News(news));
            }
            c.push(call);
        });
    }

    /// Frame and client services that know client 5 by the tag 0x50 and the name `n\xE4me`,
    /// and record each deleted client info.
    fn recording_client_services() -> (FrameServices, &'static Services) {
        // Client 5 is known by the tag 0x50 and named; every other client is unknown.
        extern "C" fn network_client_info(client_id: u32) -> *mut c_void {
            if client_id == 5 {
                std::ptr::without_provenance_mut(0x50)
            } else {
                std::ptr::null_mut()
            }
        }
        extern "C" fn client_name(ci: *const c_void) -> crate::services::ByteSpan {
            assert_eq!(ci.addr(), 0x50);
            crate::services::ByteSpan {
                data: b"n\xE4me".as_ptr(),
                size: 4,
            }
        }
        extern "C" fn delete_info(ci: *mut c_void) {
            record(Call::DeleteInfo(ci.addr()));
        }
        const SHARED: crate::services::Services = crate::services::Services {
            network_client_info,
            ..crate::test_tables::SHARED
        };
        const COMPANY: crate::company::Services = crate::company::Services {
            shared: &SHARED,
            ..crate::test_tables::COMPANY
        };
        const COMMAND: crate::network_command::Services = crate::network_command::Services {
            company: &COMPANY,
            ..crate::test_tables::NETWORK_COMMAND
        };
        const CONNECTION: crate::network_connection::Services =
            crate::network_connection::Services {
                client_name,
                ..crate::test_tables::NETWORK_CONNECTION
            };
        pub(super) const CLIENT: Services = Services {
            delete_info,
            ..Services::TEST_TABLE
        };
        (
            FrameServices {
                command: &COMMAND,
                connection: &CONNECTION,
                packet: packet::test_services(),
                ..crate::test_tables::NETWORK_FRAME
            },
            &CLIENT,
        )
    }

    /// `Receive_SERVER_ERROR_QUIT`, `Receive_SERVER_QUIT` and `Receive_SERVER_JOIN` announce a
    /// known client by its name before deleting its info and invalidating the client list, read
    /// the error code only for a known client, and skip the message for an unknown one.
    #[test]
    fn quit_and_join_receivers_announce_known_clients() {
        use crate::news_func::testing::{Effect as News, Parameter};
        use crate::table::strings::STR_NETWORK_ERROR_CLIENT_KICKED;
        use crate::window_func::testing::Effect as Window;
        fn window(effect: &Window) {
            record(Call::Window(*effect));
        }
        let (f, client) = recording_client_services();
        let mut game = socket::GameSocket {
            base: std::ptr::null_mut(),
            game: std::ptr::null_mut(),
            incoming: std::ptr::null_mut(),
            last_packet_ns: 0,
            outgoing: std::ptr::null_mut(),
            pending: false,
            role: 0,
            server: std::ptr::null_mut(),
            status: ServerStatus::STATUS_AUTHORIZED.0,
            sync: std::ptr::null_mut(),
            tcp: std::ptr::null_mut(),
        };
        let game = &raw mut game;
        let packet = |client_id: u32, error: u8| {
            let mut p = PacketState::new(100, std::ptr::null_mut());
            p.send_bytes(&client_id.to_le_bytes());
            p.send_bytes(&[error]);
            p
        };
        let leave = |data| News::NetworkTextMessage {
            action: 1,
            colour: 0x01,
            self_send: false,
            name: b"n\xE4me".to_vec(),
            str: Vec::new(),
            data,
        };
        let client_list = Window::InvalidateWindowData(
            WindowClass::WC_CLIENT_LIST,
            WindowNumber::from_base(0),
            0,
            false,
        );
        crate::news_func::testing::take();
        crate::window_func::testing::take();
        crate::window_func::testing::observe(Some(window));

        let mut p = packet(5, NetworkErrorCode::NETWORK_ERROR_KICKED.to_underlying());
        receive_server_error_quit(client, &f, game, &raw mut p);
        assert_eq!(p.position, 5);
        let mut p = packet(6, NetworkErrorCode::NETWORK_ERROR_KICKED.to_underlying());
        receive_server_error_quit(client, &f, game, &raw mut p);
        assert_eq!(p.position, 4);
        receive_server_quit(client, &f, game, &mut packet(5, 0));
        receive_server_quit(client, &f, game, &mut packet(6, 0));
        receive_server_join(&f, game, &mut packet(5, 0));
        receive_server_join(&f, game, &mut packet(6, 0));
        record(Call::DeleteInfo(0));

        crate::window_func::testing::observe(None);
        crate::window_func::testing::take();
        let calls = CALLS.with(|c| std::mem::take(&mut *c.borrow_mut()));
        assert_eq!(
            calls,
            [
                Call::News(vec![leave(Parameter::Integer(u64::from(
                    STR_NETWORK_ERROR_CLIENT_KICKED.base()
                )))]),
                Call::DeleteInfo(0x50),
                Call::Window(client_list),
                Call::Window(client_list),
                Call::News(vec![leave(Parameter::Integer(u64::from(
                    STR_NETWORK_MESSAGE_CLIENT_LEAVING.base()
                )))]),
                Call::DeleteInfo(0x50),
                Call::Window(client_list),
                Call::Window(client_list),
                Call::News(vec![News::NetworkTextMessage {
                    action: 0,
                    colour: 0x01,
                    self_send: false,
                    name: b"n\xE4me".to_vec(),
                    str: Vec::new(),
                    data: Parameter::Empty,
                }]),
                Call::Window(client_list),
                Call::Window(client_list),
                Call::DeleteInfo(0),
            ]
        );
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
        let movement = Box::leak(Box::new(crate::movement::MovementServices {
            ..crate::test_tables::MOVEMENT
        }));
        let shared = Box::leak(Box::new(crate::services::Services {
            movement,
            ..crate::test_tables::SHARED
        }));
        let company = Box::leak(Box::new(crate::company::Services {
            shared,
            ..crate::test_tables::COMPANY
        }));
        let command = Box::leak(Box::new(crate::network_command::Services {
            company,
            ..crate::test_tables::NETWORK_COMMAND
        }));
        let f = FrameServices {
            command,
            packet: packet::test_services(),
            ..crate::test_tables::NETWORK_FRAME
        };
        let mut game = socket::GameSocket {
            base: std::ptr::null_mut(),
            game: std::ptr::null_mut(),
            incoming: std::ptr::null_mut(),
            last_packet_ns: 0,
            outgoing: std::ptr::null_mut(),
            pending: false,
            role: 0,
            server: std::ptr::null_mut(),
            status: ServerStatus::STATUS_JOIN.0,
            sync: std::ptr::null_mut(),
            tcp: std::ptr::null_mut(),
        };
        let game = &raw mut game;
        let receive = |bytes: &[u8]| {
            let mut p = PacketState::new(100, std::ptr::null_mut());
            p.send_bytes(bytes);
            let status = receive_server_error(&Services::TEST_TABLE, &f, game, &raw mut p);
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

    #[test]
    fn each_newgrf_checksum_starts_empty() {
        extern "C" fn no_failure(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
            panic!("a native assertion failed");
        }
        extern "C" fn check(id: u32, hash: *const u8) -> bool {
            let hash = unsafe { std::slice::from_raw_parts(hash, crate::md5::MD5_HASH_BYTES) };
            match id {
                7 => {
                    assert_eq!(hash, [42; 16]);
                    true
                }
                8 => {
                    assert_eq!(hash, [0; 16]);
                    false
                }
                _ => panic!("unexpected NewGRF"),
            }
        }
        crate::services_assert::isolate_test!(isolate_test_check, no_failure);
        let mut p = PacketState::new(100, std::ptr::null_mut());
        p.send_bytes(&7_u32.to_le_bytes());
        p.send_bytes(&[42; 16]);
        p.send_bytes(&8_u32.to_le_bytes());
        assert_eq!(
            check_newgrfs(packet::test_services(), &raw mut p, 2, check),
            NetworkRecvStatus::NETWORK_RECV_STATUS_NEWGRF_MISMATCH
        );
        assert_eq!(p.position, 24);
    }
}
