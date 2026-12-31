/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NetworkJoinStatus`, `ShowNetworkError`, `GetNetworkErrorMsg`, `NetworkTextMessage`,
//! `NetworkHandlePauseChange`, the querying and adding of servers and the parsers of connection
//! strings from `network_internal.h`.
//!
//! `NetworkTextMessage` hands its text to the chat box, which is C++ until the chat GUI is ported,
//! through the news table of `news_func.rs`, which is bound once for the process.

use crate::address::NetworkAddress;
use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::console_func::iconsole_print;
use crate::console_type::CC_DEFAULT;
use crate::debug::{Bytes, SignedHex, debug, format};
use crate::error::{WarningLevel, show_error_message};
use crate::game_state::GameState;
use crate::gfx_type::TextColour;
use crate::industrytype::NativeVec;
use crate::language::current_text_dir;
use crate::network::{network_available, network_dedicated, network_server, networking};
use crate::network_base::ClientInfoRef;
use crate::network_gamelist::{self, NetworkGame, network_game_list_add_item};
use crate::network_type::{NetworkAction, NetworkErrorCode};
use crate::openttd::{PauseMode, PauseModes, SwitchMode};
use crate::os_abstraction::system::AF_UNSPEC;
use crate::services::ByteSpan;
use crate::settings_type::settings_client;
use crate::strings::get_string_with_params;
use crate::strings_func::{get_encoded_string, get_string};
use crate::strings_internal::StringParameter;
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
    STR_NETWORK_CHAT_ALL, STR_NETWORK_CHAT_CLIENT, STR_NETWORK_CHAT_COMPANY,
    STR_NETWORK_CHAT_EXTERNAL, STR_NETWORK_CHAT_TO_CLIENT, STR_NETWORK_CHAT_TO_COMPANY,
    STR_NETWORK_ERROR_CLIENT_CHEATER, STR_NETWORK_ERROR_CLIENT_COMPANY_MISMATCH,
    STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST, STR_NETWORK_ERROR_CLIENT_DESYNC,
    STR_NETWORK_ERROR_CLIENT_GENERAL, STR_NETWORK_ERROR_CLIENT_INVALID_CLIENT_NAME,
    STR_NETWORK_ERROR_CLIENT_KICKED, STR_NETWORK_ERROR_CLIENT_NAME_IN_USE,
    STR_NETWORK_ERROR_CLIENT_NEWGRF_MISMATCH,
    STR_NETWORK_ERROR_CLIENT_NO_AUTHENTICATION_METHOD_AVAILABLE,
    STR_NETWORK_ERROR_CLIENT_NOT_AUTHORIZED, STR_NETWORK_ERROR_CLIENT_NOT_EXPECTED,
    STR_NETWORK_ERROR_CLIENT_NOT_ON_ALLOW_LIST, STR_NETWORK_ERROR_CLIENT_PROTOCOL_ERROR,
    STR_NETWORK_ERROR_CLIENT_SAVEGAME, STR_NETWORK_ERROR_CLIENT_SERVER_FULL,
    STR_NETWORK_ERROR_CLIENT_TIMEOUT_COMPUTER, STR_NETWORK_ERROR_CLIENT_TIMEOUT_JOIN,
    STR_NETWORK_ERROR_CLIENT_TIMEOUT_MAP, STR_NETWORK_ERROR_CLIENT_TIMEOUT_PASSWORD,
    STR_NETWORK_ERROR_CLIENT_TOO_MANY_COMMANDS, STR_NETWORK_ERROR_CLIENT_WRONG_PASSWORD,
    STR_NETWORK_ERROR_CLIENT_WRONG_REVISION, STR_NETWORK_MESSAGE_CLIENT_COMPANY_JOIN,
    STR_NETWORK_MESSAGE_CLIENT_COMPANY_NEW, STR_NETWORK_MESSAGE_CLIENT_COMPANY_SPECTATE,
    STR_NETWORK_MESSAGE_CLIENT_JOINED, STR_NETWORK_MESSAGE_CLIENT_JOINED_ID,
    STR_NETWORK_MESSAGE_CLIENT_LEFT, STR_NETWORK_MESSAGE_GIVE_MONEY, STR_NETWORK_MESSAGE_KICKED,
    STR_NETWORK_MESSAGE_NAME_CHANGE, STR_NETWORK_SERVER_MESSAGE,
    STR_NETWORK_SERVER_MESSAGE_GAME_PAUSED,
    STR_NETWORK_SERVER_MESSAGE_GAME_REASON_CONNECTING_CLIENTS,
    STR_NETWORK_SERVER_MESSAGE_GAME_REASON_GAME_SCRIPT,
    STR_NETWORK_SERVER_MESSAGE_GAME_REASON_LINK_GRAPH,
    STR_NETWORK_SERVER_MESSAGE_GAME_REASON_MANUAL,
    STR_NETWORK_SERVER_MESSAGE_GAME_REASON_NOT_ENOUGH_PLAYERS,
    STR_NETWORK_SERVER_MESSAGE_GAME_STILL_PAUSED_1, STR_NETWORK_SERVER_MESSAGE_GAME_UNPAUSED,
};
use crate::timer_game_common::{economy_date, economy_date_fract};
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber, WindowNumberEnum};
use openttd_core::string_builder::put_utf8;
use openttd_core::string_consumer::StringConsumer;
use openttd_core::string_type::{CHAR_TD_LRM, CHAR_TD_RLM};
use openttd_core::strings_type::TextDirection;

/// `StringList`: a list of strings, as [`crate::network_type::NetworkAuthorizedKeys`] is.
pub(crate) type StringList = NativeVec<NativeVec<u8>>;

/// `_network_bind_list`: the addresses to bind on. C++ reads it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_bind_list")]
pub(crate) static NETWORK_BIND_LIST: GameState<StringList> = GameState::new(NativeVec::new());
/// `_network_host_list`: the servers we know. C++ reads it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_host_list")]
pub(crate) static NETWORK_HOST_LIST: GameState<StringList> = GameState::new(NativeVec::new());
/// `_network_ban_list`: the banned clients. C++ reads it in place.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_network_ban_list")]
pub(crate) static NETWORK_BAN_LIST: GameState<StringList> = GameState::new(NativeVec::new());

/// Status of the clients during joining, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetworkJoinStatus(u8);
crate::enum_type::impl_underlying!(NetworkJoinStatus, u8; to_underlying);

impl NetworkJoinStatus {
    /// Native `NETWORK_JOIN_STATUS_CONNECTING`.
    pub const NETWORK_JOIN_STATUS_CONNECTING: Self = Self(0);
    /// Native `NETWORK_JOIN_STATUS_AUTHORIZING`.
    pub const NETWORK_JOIN_STATUS_AUTHORIZING: Self = Self(1);
    /// Native `NETWORK_JOIN_STATUS_WAITING`.
    pub const NETWORK_JOIN_STATUS_WAITING: Self = Self(2);
    /// Native `NETWORK_JOIN_STATUS_DOWNLOADING`.
    pub const NETWORK_JOIN_STATUS_DOWNLOADING: Self = Self(3);
    /// Native `NETWORK_JOIN_STATUS_PROCESSING`.
    pub const NETWORK_JOIN_STATUS_PROCESSING: Self = Self(4);
    /// Native `NETWORK_JOIN_STATUS_REGISTERING`.
    pub const NETWORK_JOIN_STATUS_REGISTERING: Self = Self(5);

    /// Native `NETWORK_JOIN_STATUS_GETTING_COMPANY_INFO`.
    pub const NETWORK_JOIN_STATUS_GETTING_COMPANY_INFO: Self = Self(6);
    /// Native `NETWORK_JOIN_STATUS_END`.
    pub const NETWORK_JOIN_STATUS_END: Self = Self(7);
}

/// `GetBindAddresses`: get the addresses to bind to. `port` is the port to bind to.
#[expect(unsafe_code, reason = "reads the process-wide list")]
pub(crate) fn get_bind_addresses(port: u16) -> Vec<NetworkAddress> {
    // SAFETY: The game-state mutex serializes the static; the borrow ends with the copies.
    let bind_list = unsafe { &*NETWORK_BIND_LIST.get() };
    let mut addresses: Vec<_> = bind_list
        .iter()
        .map(|iter| NetworkAddress::new(iter, port, AF_UNSPEC))
        .collect();

    /* No address, so bind to everything. */
    if addresses.is_empty() {
        addresses.push(NetworkAddress::new(b"", port, AF_UNSPEC));
    }
    addresses
}

/// `ShowNetworkError` (`network.cpp`): there was a non-recoverable error, drop back to the main
/// menu with a nice error.
pub(crate) fn show_network_error(error_string: StringID) {
    crate::session::set_switch_mode(SwitchMode::SM_MENU);
    show_error_message(
        &get_encoded_string(error_string, &[]),
        &EncodedString::default(),
        WarningLevel::WL_CRITICAL,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// `UpdateNetworkGameWindow` (`network_gui.cpp`): update the network new window because a new
/// server is found on the network.
pub(crate) fn update_network_game_window() {
    invalidate_window_data(
        WindowClass::WC_NETWORK_WINDOW,
        WindowNumber::from(WindowNumberEnum::WN_NETWORK_WINDOW_GAME),
        0,
        false,
    );
}

/// `_network_server_invite_code`: our invite code as indicated by the Game Coordinator, whose C++
/// client stores it.
#[unsafe(export_name = "_network_server_invite_code")]
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
static NETWORK_SERVER_INVITE_CODE: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// A copy of `_network_server_invite_code`.
#[expect(unsafe_code, reason = "a copy of the serialized static")]
pub(crate) fn network_server_invite_code() -> Vec<u8> {
    // SAFETY: The game-state mutex serializes the static; the borrow ends with the copy.
    unsafe { (&*NETWORK_SERVER_INVITE_CODE.get()).to_vec() }
}

/// `NetworkSpectatorCount` (`network.cpp`).
pub(crate) fn network_spectator_count() -> u8 {
    let mut count = 0_u8;

    for ci in ClientInfoRef::iterate() {
        if ci.client_playas() == CompanyID::COMPANY_SPECTATOR {
            count = count.wrapping_add(1);
        }
    }

    /* Don't count a dedicated server as spectator */
    if network_dedicated() {
        count = count.wrapping_sub(1);
    }

    count
}

/// `NetworkQueryServer` (`network.cpp`): query a server to fetch the game-info.
/// `connection_string` is the address to query.
pub(crate) fn network_query_server(connection_string: &[u8]) {
    if !network_available() {
        return;
    }

    debug!(
        net,
        9,
        "NetworkQueryServer(): connection_string={}",
        Bytes(connection_string)
    );

    /* Mark the entry as refreshing, so the GUI can show the refresh is pending. */
    let item = network_game_list_add_item(connection_string);
    network_gamelist::set_refreshing(item, true);

    crate::tcp_connect::create_query(connection_string);
}

/// `NetworkAddServer` (`network.cpp`): validates an address entered as a string and adds the
/// server to the list. If you use this function, the games will be marked as manually added.
/// Returns the entry on the game list.
/// - `connection_string`: the IP:port of the server to add.
/// - `manually`: whether the enter should be marked as manual added.
/// - `never_expire`: whether the entry can expire (removed when no longer found in the public
///   listing).
#[expect(unsafe_code, reason = "accesses to a live item of the game list")]
pub(crate) fn network_add_server(
    connection_string: &[u8],
    manually: bool,
    never_expire: bool,
) -> *mut NetworkGame {
    if connection_string.is_empty() {
        return std::ptr::null_mut();
    }

    /* Ensure the item already exists in the list */
    let item = network_game_list_add_item(connection_string);
    // SAFETY: The list's contract: the item is live, and each borrow ends with its statement.
    if unsafe { (*item).info.server_name.is_empty() } {
        // SAFETY: As above.
        crate::newgrf_config::clear_grf_config_list(unsafe { &raw mut (*item).info.grfconfig });
        // SAFETY: As above.
        unsafe { (*item).info.server_name = NativeVec::from_vec(connection_string.to_vec()) };

        update_network_game_window();

        network_query_server(connection_string);
    }

    if manually {
        network_gamelist::set_manually(item, true);
    }
    if never_expire {
        network_gamelist::set_version(item, i32::MAX);
    }

    item
}

/* Generates the list of manually added hosts from NetworkGame and
 * dumps them into the array _network_host_list. This array is needed
 * by the function that generates the config file. */
/// `NetworkRebuildHostList` (`network.cpp`).
#[expect(unsafe_code, reason = "reads the game list and replaces the host list")]
pub(crate) fn network_rebuild_host_list() {
    let hosts = network_gamelist::items()
        // SAFETY: The list's contract: the item is live, and each borrow ends with its statement.
        .filter(|&item| unsafe { (*item).manually })
        // SAFETY: As above.
        .map(|item| unsafe { (*item).connection_string.clone() })
        .collect();
    // SAFETY: The game-state mutex serializes the list, which nothing borrows here.
    unsafe { *NETWORK_HOST_LIST.get() = NativeVec::from_vec(hosts) };
}

/// `UpdateNetworkGameWindow` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_update_game_window() {
    update_network_game_window();
}

/// `NetworkQueryServer` for C++.
///
/// # Safety
/// `connection_string` is readable for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_network_query_server(connection_string: ByteSpan) {
    // SAFETY: The caller's contract.
    network_query_server(unsafe { connection_string.bytes() });
}

/// `NetworkAddServer` for C++.
///
/// # Safety
/// `connection_string` is readable for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_network_add_server(
    connection_string: ByteSpan,
    manually: bool,
    never_expire: bool,
) -> *mut NetworkGame {
    // SAFETY: The caller's contract.
    network_add_server(unsafe { connection_string.bytes() }, manually, never_expire)
}

/// `NetworkRebuildHostList` for C++.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_network_rebuild_host_list() {
    network_rebuild_host_list();
}

/// List of possible network errors, used by `PACKET_SERVER_ERROR` and `PACKET_CLIENT_ERROR`.
const NETWORK_ERROR_STRINGS: &[StringID] = &[
    STR_NETWORK_ERROR_CLIENT_GENERAL,
    STR_NETWORK_ERROR_CLIENT_DESYNC,
    STR_NETWORK_ERROR_CLIENT_SAVEGAME,
    STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST,
    STR_NETWORK_ERROR_CLIENT_PROTOCOL_ERROR,
    STR_NETWORK_ERROR_CLIENT_NEWGRF_MISMATCH,
    STR_NETWORK_ERROR_CLIENT_NOT_AUTHORIZED,
    STR_NETWORK_ERROR_CLIENT_NOT_EXPECTED,
    STR_NETWORK_ERROR_CLIENT_WRONG_REVISION,
    STR_NETWORK_ERROR_CLIENT_NAME_IN_USE,
    STR_NETWORK_ERROR_CLIENT_WRONG_PASSWORD,
    STR_NETWORK_ERROR_CLIENT_COMPANY_MISMATCH,
    STR_NETWORK_ERROR_CLIENT_KICKED,
    STR_NETWORK_ERROR_CLIENT_CHEATER,
    STR_NETWORK_ERROR_CLIENT_SERVER_FULL,
    STR_NETWORK_ERROR_CLIENT_TOO_MANY_COMMANDS,
    STR_NETWORK_ERROR_CLIENT_TIMEOUT_PASSWORD,
    STR_NETWORK_ERROR_CLIENT_TIMEOUT_COMPUTER,
    STR_NETWORK_ERROR_CLIENT_TIMEOUT_MAP,
    STR_NETWORK_ERROR_CLIENT_TIMEOUT_JOIN,
    STR_NETWORK_ERROR_CLIENT_INVALID_CLIENT_NAME,
    STR_NETWORK_ERROR_CLIENT_NOT_ON_ALLOW_LIST,
    STR_NETWORK_ERROR_CLIENT_NO_AUTHENTICATION_METHOD_AVAILABLE,
];
const _: () = assert!(
    NETWORK_ERROR_STRINGS.len() == NetworkErrorCode::NETWORK_ERROR_END.to_underlying() as usize
);

/// `GetNetworkErrorMsg`: retrieve the string id of an internal error number.
pub(crate) fn get_network_error_msg(mut err: NetworkErrorCode) -> StringID {
    if usize::from(err.to_underlying()) >= NETWORK_ERROR_STRINGS.len() {
        err = NetworkErrorCode::NETWORK_ERROR_GENERAL;
    }

    NETWORK_ERROR_STRINGS[usize::from(err.to_underlying())]
}

/// The name in a text message: some text, or the name a client has when the text is made.
#[derive(Clone, Copy)]
pub(crate) enum MessageName<'a> {
    Text(&'a [u8]),
    Client(ClientInfoRef),
}

/* This puts a text-message to the console, or in the future, the chat-box,
 *  (to keep it all a bit more general)
 * If 'self_send' is true, this is the client who is sending the message */
/// `NetworkTextMessage(action, colour, self_send, name, str, data)`; pass `b""` and
/// `StringParameterData::Empty` for the original's defaults of `str` and `data`.
#[expect(unsafe_code, reason = "borrows a live name while the text is made")]
pub(crate) fn network_text_message(
    action: NetworkAction,
    colour: TextColour,
    self_send: bool,
    name: MessageName<'_>,
    str: &[u8],
    data: StringParameterData<'_>,
) {
    let (colour, message) = match name {
        MessageName::Text(name) => message_text(action, colour, self_send, name, str, data),
        MessageName::Client(ci) => {
            // SAFETY: The contract of `network_base`: making a text changes no client, and the
            // borrow ends before anything is told of the message.
            let name = unsafe { ci.client_name().bytes() };
            message_text(action, colour, self_send, name, str, data)
        }
    };

    debug!(
        desync,
        1,
        "msg: {:08x}; {:02x}; {}",
        SignedHex(economy_date().base()),
        economy_date_fract(),
        Bytes(&message)
    );
    iconsole_print(colour, &message);
    (crate::news_func::services().network_add_chat_message)(
        colour.to_underlying(),
        u32::from(settings_client().gui.network_chat_timeout.get()),
        ByteSpan::of(&message),
    );
}

/// The colour and the text of a message of [`network_text_message`].
fn message_text(
    action: NetworkAction,
    mut colour: TextColour,
    self_send: bool,
    name: &[u8],
    str: &[u8],
    data: StringParameterData<'_>,
) -> (TextColour, Vec<u8>) {
    let name = StringParameterData::String(name);
    let str = StringParameterData::String(str);
    /* All of these strings start with "***". These characters are interpreted as both left-to-right and
     * right-to-left characters depending on the context. As the next text might be an user's name, the
     * user name's characters will influence the direction of the "***" instead of the language setting
     * of the game. Manually set the direction of the "***" by inserting a text-direction marker. */
    let mut message = Vec::new();
    put_utf8(
        &mut message,
        if current_text_dir() == TextDirection::TD_LTR {
            CHAR_TD_LRM
        } else {
            CHAR_TD_RLM
        },
    );

    let text = match action {
        NetworkAction::NETWORK_ACTION_SERVER_MESSAGE => {
            /* Ignore invalid messages */
            colour = CC_DEFAULT;
            get_string(STR_NETWORK_SERVER_MESSAGE, [str])
        }
        NetworkAction::NETWORK_ACTION_COMPANY_SPECTATOR => {
            colour = CC_DEFAULT;
            get_string(STR_NETWORK_MESSAGE_CLIENT_COMPANY_SPECTATE, [name])
        }
        NetworkAction::NETWORK_ACTION_COMPANY_JOIN => {
            colour = CC_DEFAULT;
            get_string(STR_NETWORK_MESSAGE_CLIENT_COMPANY_JOIN, [name, str])
        }
        NetworkAction::NETWORK_ACTION_COMPANY_NEW => {
            colour = CC_DEFAULT;
            get_string(STR_NETWORK_MESSAGE_CLIENT_COMPANY_NEW, [name, data])
        }
        NetworkAction::NETWORK_ACTION_JOIN => {
            /* Show the Client ID for the server but not for the client. */
            if network_server() {
                get_string(STR_NETWORK_MESSAGE_CLIENT_JOINED_ID, [name, data])
            } else {
                get_string(STR_NETWORK_MESSAGE_CLIENT_JOINED, [name])
            }
        }
        NetworkAction::NETWORK_ACTION_LEAVE => {
            get_string(STR_NETWORK_MESSAGE_CLIENT_LEFT, [name, data])
        }
        NetworkAction::NETWORK_ACTION_NAME_CHANGE => {
            get_string(STR_NETWORK_MESSAGE_NAME_CHANGE, [name, str])
        }
        NetworkAction::NETWORK_ACTION_GIVE_MONEY => {
            get_string(STR_NETWORK_MESSAGE_GIVE_MONEY, [name, data, str])
        }
        NetworkAction::NETWORK_ACTION_KICKED => get_string(STR_NETWORK_MESSAGE_KICKED, [name, str]),
        NetworkAction::NETWORK_ACTION_CHAT_COMPANY => get_string(
            if self_send {
                STR_NETWORK_CHAT_TO_COMPANY
            } else {
                STR_NETWORK_CHAT_COMPANY
            },
            [name, str],
        ),
        NetworkAction::NETWORK_ACTION_CHAT_CLIENT => get_string(
            if self_send {
                STR_NETWORK_CHAT_TO_CLIENT
            } else {
                STR_NETWORK_CHAT_CLIENT
            },
            [name, str],
        ),
        NetworkAction::NETWORK_ACTION_EXTERNAL_CHAT => {
            get_string(STR_NETWORK_CHAT_EXTERNAL, [data, name, str])
        }
        _ => get_string(STR_NETWORK_CHAT_ALL, [name, str]),
    };
    message.extend_from_slice(&text);
    (colour, message)
}

/// `NetworkHandlePauseChange`: handle the pause mode change so we send the right messages to the
/// chat. `prev_mode` is the previous pause mode and `changed_mode` the pause mode that got
/// changed.
pub(crate) fn network_handle_pause_change(prev_mode: PauseModes, changed_mode: PauseMode) {
    if !networking() {
        return;
    }

    let changed_reason = match changed_mode {
        PauseMode::Normal => STR_NETWORK_SERVER_MESSAGE_GAME_REASON_MANUAL,
        PauseMode::Join => STR_NETWORK_SERVER_MESSAGE_GAME_REASON_CONNECTING_CLIENTS,
        PauseMode::GameScript => STR_NETWORK_SERVER_MESSAGE_GAME_REASON_GAME_SCRIPT,
        PauseMode::ActiveClients => STR_NETWORK_SERVER_MESSAGE_GAME_REASON_NOT_ENOUGH_PLAYERS,
        PauseMode::LinkGraph => STR_NETWORK_SERVER_MESSAGE_GAME_REASON_LINK_GRAPH,
        _ => return,
    };

    let pause_mode = crate::session::pause_mode();
    let changed = pause_mode.none() != prev_mode.none();
    let paused = pause_mode.any();
    if !paused && !changed {
        return;
    }

    let reason = |reason: StringID| StringParameterData::Integer(u64::from(reason.base()));
    let str = if changed {
        get_string(
            if paused {
                STR_NETWORK_SERVER_MESSAGE_GAME_PAUSED
            } else {
                STR_NETWORK_SERVER_MESSAGE_GAME_UNPAUSED
            },
            [reason(changed_reason)],
        )
    } else {
        let mut params = [(); 5].map(|()| StringParameter::from(StringParameterData::Empty));
        let mut count = 0_u32;
        for (mode, text) in [
            (
                PauseMode::Normal,
                STR_NETWORK_SERVER_MESSAGE_GAME_REASON_MANUAL,
            ),
            (
                PauseMode::Join,
                STR_NETWORK_SERVER_MESSAGE_GAME_REASON_CONNECTING_CLIENTS,
            ),
            (
                PauseMode::GameScript,
                STR_NETWORK_SERVER_MESSAGE_GAME_REASON_GAME_SCRIPT,
            ),
            (
                PauseMode::ActiveClients,
                STR_NETWORK_SERVER_MESSAGE_GAME_REASON_NOT_ENOUGH_PLAYERS,
            ),
            (
                PauseMode::LinkGraph,
                STR_NETWORK_SERVER_MESSAGE_GAME_REASON_LINK_GRAPH,
            ),
        ] {
            if pause_mode.test(mode) {
                params[count as usize] = StringParameter::from(reason(text));
                count += 1;
            }
        }
        // One text for each number of reasons.
        let string = StringID::from_base(
            STR_NETWORK_SERVER_MESSAGE_GAME_STILL_PAUSED_1
                .base()
                .wrapping_add(count)
                .wrapping_sub(1),
        );
        get_string_with_params(string, &mut params[..count as usize])
    };

    network_text_message(
        NetworkAction::NETWORK_ACTION_SERVER_MESSAGE,
        CC_DEFAULT,
        false,
        MessageName::Text(b""),
        &str,
        StringParameterData::Empty,
    );
}

/// `std::from_chars` with base 10 for an unsigned value: the number `text` starts with, unless it
/// starts with none or its number does not fit. What follows the number is ignored.
fn from_chars<T: openttd_core::string_consumer::Integer>(text: &[u8]) -> Option<T> {
    StringConsumer::new(text).try_read_integer_base(10)
}

/// `ParseCompanyFromConnectionString`: parse the company part ("#company" postfix) of a
/// connecting string.
/// - `connection_string`: the string with the connection data.
/// - `company_id`: the company ID to set, if available.
///
/// Returns the connection string without the company part.
pub(crate) fn parse_company_from_connection_string<'a>(
    connection_string: &'a [u8],
    company_id: Option<&mut CompanyID>,
) -> &'a [u8] {
    let Some(company_id) = company_id else {
        return connection_string;
    };

    let Some(offset) = connection_string.iter().rposition(|&c| c == b'#') else {
        return connection_string;
    };
    if let Some(company_value) = from_chars::<u8>(&connection_string[offset + 1..]) {
        let company = CompanyID::from_base(company_value);
        *company_id = if company != CompanyID::COMPANY_NEW_COMPANY
            && company != CompanyID::COMPANY_SPECTATOR
        {
            if company_value > MAX_COMPANIES || company_value == 0 {
                CompanyID::COMPANY_SPECTATOR
            } else {
                /* "#1" means the first company, which has index 0. */
                CompanyID::from_base(company_value - 1)
            }
        } else {
            company
        };
    }

    &connection_string[..offset]
}

/// `ParseFullConnectionString`: converts a string to ip/port/company. Format: `IP:port#company`
///
/// Returns the IP part of the passed string. If there is no port present in the connection
/// string, the port reference will not be touched. When there is no company ID present in the
/// connection string or `company_id` is `None`, then company ID will not be touched.
/// - `connection_string`: the string with the connection data.
/// - `port`: the port reference to set.
/// - `company_id`: the company ID to set, if available.
pub(crate) fn parse_full_connection_string<'a>(
    connection_string: &'a [u8],
    port: &mut u16,
    company_id: Option<&mut CompanyID>,
) -> &'a [u8] {
    let ip = parse_company_from_connection_string(connection_string, company_id);

    let Some(port_offset) = ip.iter().rposition(|&c| c == b':') else {
        return ip;
    };
    if let Some(ipv6_close) = ip.iter().rposition(|&c| c == b']')
        && ipv6_close > port_offset
    {
        return ip;
    }
    if let Some(value) = from_chars(&ip[port_offset + 1..]) {
        *port = value;
    }
    &ip[..port_offset]
}

/// `NormalizeConnectionString`: normalize a connection string. That is, ensure there is a port in
/// the string.
/// - `connection_string`: the connection string to normalize.
/// - `default_port`: the port to use if none is given.
pub(crate) fn normalize_connection_string(connection_string: &[u8], default_port: u16) -> Vec<u8> {
    let mut port = default_port;
    let ip = parse_full_connection_string(connection_string, &mut port, None);
    format(format_args!("{}:{}", Bytes(ip), port))
}

/// `ParseConnectionString`: convert a string containing either "hostname" or "hostname:ip" to a
/// `NetworkAddress`.
/// - `connection_string`: the string to parse.
/// - `default_port`: the default port to set port to if not in `connection_string`.
pub(crate) fn parse_connection_string(
    connection_string: &[u8],
    default_port: u16,
) -> NetworkAddress {
    let mut port = default_port;
    let ip = parse_full_connection_string(connection_string, &mut port, None);
    NetworkAddress::new(ip, port, AF_UNSPEC)
}

#[cfg(test)]
mod tests {
    use crate::console_type::CC_DEFAULT;
    use crate::network_type::{NetworkAction, NetworkErrorCode};
    use crate::news_func::testing::Effect;
    use crate::news_func::testing::{encoded, error_message, on_error_message, take};
    use crate::openttd::SwitchMode;
    use crate::strings_type::{StringID, StringParameterData};
    use crate::table::strings::STR_NETWORK_ERROR_DESYNC;
    use std::cell::Cell;

    thread_local! {
        static PENDING_AT_MESSAGE: Cell<Option<SwitchMode>> = const { Cell::new(None) };
    }
    fn observe_pending() {
        PENDING_AT_MESSAGE.set(Some(crate::session::switch_mode()));
    }

    /// `ShowNetworkError` sets the pending mode to the menu before it shows the message as
    /// critical.
    #[test]
    fn show_network_error_switches_to_the_menu_and_shows_a_critical_message() {
        take();
        let saved = crate::session::switch_mode();
        crate::session::set_switch_mode(SwitchMode::SM_NONE);
        on_error_message(Some(observe_pending));
        super::show_network_error(STR_NETWORK_ERROR_DESYNC);
        on_error_message(None);
        crate::session::set_switch_mode(saved);
        assert_eq!(PENDING_AT_MESSAGE.get(), Some(SwitchMode::SM_MENU));
        assert_eq!(
            take(),
            [error_message(
                encoded(STR_NETWORK_ERROR_DESYNC.base(), &[]),
                Vec::new(),
                3
            )]
        );
    }

    /// Every byte code maps to the original's table entry below `NETWORK_ERROR_END` and to
    /// the general error from there up.
    #[test]
    fn get_network_error_msg_maps_every_code() {
        use crate::table::strings as t;
        // `network.cpp`'s `network_error_strings`, in the original's order.
        let table = [
            t::STR_NETWORK_ERROR_CLIENT_GENERAL,
            t::STR_NETWORK_ERROR_CLIENT_DESYNC,
            t::STR_NETWORK_ERROR_CLIENT_SAVEGAME,
            t::STR_NETWORK_ERROR_CLIENT_CONNECTION_LOST,
            t::STR_NETWORK_ERROR_CLIENT_PROTOCOL_ERROR,
            t::STR_NETWORK_ERROR_CLIENT_NEWGRF_MISMATCH,
            t::STR_NETWORK_ERROR_CLIENT_NOT_AUTHORIZED,
            t::STR_NETWORK_ERROR_CLIENT_NOT_EXPECTED,
            t::STR_NETWORK_ERROR_CLIENT_WRONG_REVISION,
            t::STR_NETWORK_ERROR_CLIENT_NAME_IN_USE,
            t::STR_NETWORK_ERROR_CLIENT_WRONG_PASSWORD,
            t::STR_NETWORK_ERROR_CLIENT_COMPANY_MISMATCH,
            t::STR_NETWORK_ERROR_CLIENT_KICKED,
            t::STR_NETWORK_ERROR_CLIENT_CHEATER,
            t::STR_NETWORK_ERROR_CLIENT_SERVER_FULL,
            t::STR_NETWORK_ERROR_CLIENT_TOO_MANY_COMMANDS,
            t::STR_NETWORK_ERROR_CLIENT_TIMEOUT_PASSWORD,
            t::STR_NETWORK_ERROR_CLIENT_TIMEOUT_COMPUTER,
            t::STR_NETWORK_ERROR_CLIENT_TIMEOUT_MAP,
            t::STR_NETWORK_ERROR_CLIENT_TIMEOUT_JOIN,
            t::STR_NETWORK_ERROR_CLIENT_INVALID_CLIENT_NAME,
            t::STR_NETWORK_ERROR_CLIENT_NOT_ON_ALLOW_LIST,
            t::STR_NETWORK_ERROR_CLIENT_NO_AUTHENTICATION_METHOD_AVAILABLE,
        ];
        for code in 0..=u8::MAX {
            let expected: StringID = table
                .get(usize::from(code))
                .copied()
                .unwrap_or(t::STR_NETWORK_ERROR_CLIENT_GENERAL);
            assert_eq!(
                super::get_network_error_msg(NetworkErrorCode::from_underlying(code)),
                expected,
                "code {code}"
            );
        }
    }

    /// An action, whether its sender sees it, and the colour, string and parameters of its text,
    /// for the caller's colour 0x0D.
    type MessageCase = (NetworkAction, bool, u16, StringID, &'static [u8]);
    /// `network.cpp`'s switch in `NetworkTextMessage`.
    const MESSAGE_CASES: [MessageCase; 14] = [
        (
            NetworkAction::NETWORK_ACTION_SERVER_MESSAGE,
            false,
            CC_DEFAULT.to_underlying(),
            crate::table::strings::STR_NETWORK_SERVER_MESSAGE,
            b"str" as &[u8],
        ),
        (
            NetworkAction::NETWORK_ACTION_COMPANY_SPECTATOR,
            false,
            CC_DEFAULT.to_underlying(),
            crate::table::strings::STR_NETWORK_MESSAGE_CLIENT_COMPANY_SPECTATE,
            b"n\xC3\xA4me",
        ),
        (
            NetworkAction::NETWORK_ACTION_COMPANY_JOIN,
            false,
            CC_DEFAULT.to_underlying(),
            crate::table::strings::STR_NETWORK_MESSAGE_CLIENT_COMPANY_JOIN,
            b"n\xC3\xA4me,str",
        ),
        (
            NetworkAction::NETWORK_ACTION_COMPANY_NEW,
            false,
            CC_DEFAULT.to_underlying(),
            crate::table::strings::STR_NETWORK_MESSAGE_CLIENT_COMPANY_NEW,
            b"n\xC3\xA4me,7",
        ),
        (
            NetworkAction::NETWORK_ACTION_LEAVE,
            false,
            0x0D,
            crate::table::strings::STR_NETWORK_MESSAGE_CLIENT_LEFT,
            b"n\xC3\xA4me,7",
        ),
        (
            NetworkAction::NETWORK_ACTION_NAME_CHANGE,
            false,
            0x0D,
            crate::table::strings::STR_NETWORK_MESSAGE_NAME_CHANGE,
            b"n\xC3\xA4me,str",
        ),
        (
            NetworkAction::NETWORK_ACTION_GIVE_MONEY,
            false,
            0x0D,
            crate::table::strings::STR_NETWORK_MESSAGE_GIVE_MONEY,
            b"n\xC3\xA4me,7,str",
        ),
        (
            NetworkAction::NETWORK_ACTION_KICKED,
            false,
            0x0D,
            crate::table::strings::STR_NETWORK_MESSAGE_KICKED,
            b"n\xC3\xA4me,str",
        ),
        (
            NetworkAction::NETWORK_ACTION_CHAT_COMPANY,
            false,
            0x0D,
            crate::table::strings::STR_NETWORK_CHAT_COMPANY,
            b"n\xC3\xA4me,str",
        ),
        (
            NetworkAction::NETWORK_ACTION_CHAT_COMPANY,
            true,
            0x0D,
            crate::table::strings::STR_NETWORK_CHAT_TO_COMPANY,
            b"n\xC3\xA4me,str",
        ),
        (
            NetworkAction::NETWORK_ACTION_CHAT_CLIENT,
            false,
            0x0D,
            crate::table::strings::STR_NETWORK_CHAT_CLIENT,
            b"n\xC3\xA4me,str",
        ),
        (
            NetworkAction::NETWORK_ACTION_CHAT_CLIENT,
            true,
            0x0D,
            crate::table::strings::STR_NETWORK_CHAT_TO_CLIENT,
            b"n\xC3\xA4me,str",
        ),
        (
            NetworkAction::NETWORK_ACTION_CHAT,
            true,
            0x0D,
            crate::table::strings::STR_NETWORK_CHAT_ALL,
            b"n\xC3\xA4me,str",
        ),
        // An action that the original's switch does not name.
        (
            NetworkAction::from_underlying(200),
            false,
            0x0D,
            crate::table::strings::STR_NETWORK_CHAT_ALL,
            b"n\xC3\xA4me,str",
        ),
    ];

    /// Each action's string takes the original's arguments in its order, behind the marker of the
    /// language's direction. The console and the chat box get the same text; the four actions about
    /// the server and its companies take the default colour in place of the caller's.
    #[test]
    fn network_text_message_formats_each_action() {
        use super::testing::{installed, shown};
        use crate::table::strings as t;
        installed();
        let colour = crate::gfx_type::TextColour::from_underlying(0x0D);
        let text = |action, self_send, data| {
            take();
            super::network_text_message(
                action,
                colour,
                self_send,
                super::MessageName::Text(b"n\xC3\xA4me"),
                b"str",
                data,
            );
        };
        let number = || StringParameterData::Integer(7);
        for (action, self_send, colour, string, params) in MESSAGE_CASES {
            text(action, self_send, number());
            assert_eq!(take(), shown(colour, string, params), "{action:?}");
        }
        text(
            NetworkAction::NETWORK_ACTION_EXTERNAL_CHAT,
            false,
            StringParameterData::String(b"source"),
        );
        assert_eq!(
            take(),
            shown(
                0x0D,
                t::STR_NETWORK_CHAT_EXTERNAL,
                b"source,n\xC3\xA4me,str"
            )
        );

        crate::language::testing::set_right_to_left();
        text(NetworkAction::NETWORK_ACTION_CHAT, false, number());
        let Some(Effect::NetworkAddChatMessage(_, _, message)) = take().pop() else {
            panic!("no chat message");
        };
        assert!(message.starts_with("\u{200F}S".as_bytes()));
    }

    extern "C" fn command() -> &'static crate::services::CommandServices {
        extern "C" fn company() -> *const crate::company::Services {
            crate::test_kit::leak(crate::company::Services {
                finance: &crate::test_tables::FINANCE,
                ..crate::test_tables::COMPANY
            })
        }
        crate::test_kit::leak(crate::services::CommandServices {
            company,
            ..crate::test_tables::COMMANDS
        })
    }

    /// A pause that starts or ends the pause names the reason that changed; one that finds the game
    /// paused names every reason that holds, by a string for their number, in the original's order.
    /// A mode without a reason, a game that goes on, and a game without network say nothing.
    #[test]
    fn a_pause_change_names_its_reasons() {
        use super::testing::{installed, server_message};
        use crate::openttd::{PauseMode, PauseModes};
        use crate::table::strings as t;
        crate::network::set_networking(true);
        installed();
        crate::command_post::bind(crate::test_kit::leak(crate::command_post::Services {
            command,
            ..crate::test_tables::COMMAND_POST
        }));
        let modes = |all: &[PauseMode]| {
            let mut modes = PauseModes::default();
            for &mode in all {
                modes.set(mode);
            }
            modes
        };
        let change = |previous: &[PauseMode], now: &[PauseMode], changed| {
            crate::session::set_pause_mode(modes(now));
            take();
            super::network_handle_pause_change(modes(previous), changed);
            take()
        };
        let (normal, join) = (PauseMode::Normal, PauseMode::Join);
        let manual = t::STR_NETWORK_SERVER_MESSAGE_GAME_REASON_MANUAL;
        let connecting = t::STR_NETWORK_SERVER_MESSAGE_GAME_REASON_CONNECTING_CLIENTS;
        let script = t::STR_NETWORK_SERVER_MESSAGE_GAME_REASON_GAME_SCRIPT;
        let players = t::STR_NETWORK_SERVER_MESSAGE_GAME_REASON_NOT_ENOUGH_PLAYERS;
        let graph = t::STR_NETWORK_SERVER_MESSAGE_GAME_REASON_LINK_GRAPH;

        assert_eq!(
            change(&[], &[join], join),
            server_message(t::STR_NETWORK_SERVER_MESSAGE_GAME_PAUSED, &[connecting])
        );
        assert_eq!(
            change(&[PauseMode::LinkGraph], &[], PauseMode::LinkGraph),
            server_message(t::STR_NETWORK_SERVER_MESSAGE_GAME_UNPAUSED, &[graph])
        );
        assert_eq!(
            change(&[normal], &[normal, join], join),
            server_message(
                t::STR_NETWORK_SERVER_MESSAGE_GAME_STILL_PAUSED_2,
                &[manual, connecting]
            )
        );
        let all = [
            normal,
            join,
            PauseMode::GameScript,
            PauseMode::ActiveClients,
            PauseMode::LinkGraph,
        ];
        assert_eq!(
            change(&all[1..], &all, normal),
            server_message(
                t::STR_NETWORK_SERVER_MESSAGE_GAME_STILL_PAUSED_5,
                &[manual, connecting, script, players, graph]
            )
        );
        for changed in [PauseMode::Error, PauseMode::SaveLoad] {
            assert_eq!(change(&[], &[changed], changed), []);
        }
        assert_eq!(change(&[], &[], normal), []);
        crate::network::set_networking(false);
        assert_eq!(change(&[], &[normal], normal), []);
    }
}

/// The strings of the text messages, and what the messages show, for the tests of every caller.
#[cfg(test)]
pub(crate) mod testing {
    use super::StringID;
    use crate::console_type::CC_DEFAULT;
    use crate::control_codes::{SCC_NUM, SCC_RAW_STRING_POINTER};
    use crate::language::testing::{code, formatted, install_strings, numbers};
    use crate::news_func::testing::Effect;
    use crate::table::strings as t;

    /// Load a language whose texts print their number and what they take, separated by commas: a
    /// text for `r`, and the number for `n`, also where the original's text is a string's or an
    /// amount's. A chat message stays for 20 seconds.
    pub(crate) fn installed() {
        let mut texts = vec![
            numbers(t::STR_COMPANY_NAME, 1),
            numbers(t::STR_NETWORK_SPECTATORS, 1),
            numbers(t::STR_NETWORK_SERVER_MESSAGE_GAME_PAUSED, 1),
            numbers(t::STR_NETWORK_SERVER_MESSAGE_GAME_UNPAUSED, 1),
            numbers(t::STR_NETWORK_SERVER_MESSAGE_GAME_STILL_PAUSED_1, 1),
            numbers(t::STR_NETWORK_SERVER_MESSAGE_GAME_STILL_PAUSED_2, 2),
            numbers(t::STR_NETWORK_SERVER_MESSAGE_GAME_STILL_PAUSED_5, 5),
        ];
        for (string, takes) in [
            (t::STR_NETWORK_CHAT_ALL, "rr"),
            (t::STR_NETWORK_CHAT_CLIENT, "rr"),
            (t::STR_NETWORK_CHAT_COMPANY, "rr"),
            (t::STR_NETWORK_CHAT_EXTERNAL, "rrr"),
            (t::STR_NETWORK_CHAT_TO_CLIENT, "rr"),
            (t::STR_NETWORK_CHAT_TO_COMPANY, "rr"),
            (t::STR_NETWORK_MESSAGE_CLIENT_COMPANY_JOIN, "rr"),
            (t::STR_NETWORK_MESSAGE_CLIENT_COMPANY_NEW, "rn"),
            (t::STR_NETWORK_MESSAGE_CLIENT_COMPANY_SPECTATE, "r"),
            (t::STR_NETWORK_MESSAGE_CLIENT_JOINED, "r"),
            (t::STR_NETWORK_MESSAGE_CLIENT_JOINED_ID, "rn"),
            (t::STR_NETWORK_MESSAGE_CLIENT_LEFT, "rn"),
            (t::STR_NETWORK_MESSAGE_GIVE_MONEY, "rnr"),
            (t::STR_NETWORK_MESSAGE_KICKED, "rr"),
            (t::STR_NETWORK_MESSAGE_NAME_CHANGE, "rr"),
            (t::STR_NETWORK_SERVER_MESSAGE, "r"),
        ] {
            let mut text = formatted(string.base(), &[]);
            for (i, take) in takes.chars().enumerate() {
                if i != 0 {
                    text.push(b',');
                }
                text.extend(code(if take == 'r' {
                    SCC_RAW_STRING_POINTER
                } else {
                    SCC_NUM
                }));
            }
            texts.push((string, text));
        }
        install_strings(&texts);
        crate::settings_type::settings_client()
            .gui
            .network_chat_timeout
            .set(20);
    }

    /// The effects of the text message that `string` prints with these parameters: a line on the
    /// console, whose own validation drops the direction marker, and a chat message.
    pub(crate) fn shown(colour: u16, string: StringID, params: &[u8]) -> Vec<Effect> {
        let mut text = formatted(string.base(), &[]);
        text.extend_from_slice(params);
        let marked = ["\u{200E}".as_bytes(), &text].concat();
        let console = crate::string_validation::make_valid(
            &marked,
            crate::string_type::StringValidationSettings::EMPTY,
        );
        vec![
            Effect::IConsolePrint(colour, console),
            Effect::NetworkAddChatMessage(colour, 20, marked),
        ]
    }

    /// [`shown`] of a server message with the text of `string`, which takes these strings.
    pub(crate) fn server_message(string: StringID, reasons: &[StringID]) -> Vec<Effect> {
        let reasons: Vec<_> = reasons.iter().map(|r| u64::from(r.base())).collect();
        shown(
            CC_DEFAULT.to_underlying(),
            t::STR_NETWORK_SERVER_MESSAGE,
            &formatted(string.base(), &reasons),
        )
    }
}
