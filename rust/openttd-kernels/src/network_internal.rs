/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `NetworkJoinStatus`, `ShowNetworkError`, `GetNetworkErrorMsg`, `NetworkTextMessage` and the
//! parsers of connection strings from `network_internal.h`.
//!
//! `NetworkTextMessage` runs natively (`network.cpp`) until the chat GUI is ported, through the
//! news table of `news_func.rs`, which is bound once for the process.

use crate::address::NetworkAddress;
use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::debug::{Bytes, format};
use crate::error::{WarningLevel, show_error_message};
use crate::game_state::GameState;
use crate::gfx_type::TextColour;
use crate::industrytype::NativeVec;
use crate::network_type::{NetworkAction, NetworkErrorCode};
use crate::openttd::SwitchMode;
use crate::os_abstraction::system::AF_UNSPEC;
use crate::services::ByteSpan;
use crate::strings_func::{descriptor, get_encoded_string};
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::table::strings::{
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
    STR_NETWORK_ERROR_CLIENT_WRONG_REVISION,
};
use openttd_core::string_consumer::StringConsumer;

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

fn span(bytes: &[u8]) -> ByteSpan {
    ByteSpan {
        data: bytes.as_ptr(),
        size: bytes.len(),
    }
}

/// `NetworkTextMessage(action, colour, self_send, name, str, data)`; pass `b""` and
/// `StringParameterData::Empty` for the original's defaults of `str` and `data`.
pub(crate) fn network_text_message(
    action: NetworkAction,
    colour: TextColour,
    self_send: bool,
    name: &[u8],
    str: &[u8],
    data: StringParameterData<'_>,
) {
    let data = descriptor(data);
    (crate::news_func::services().network_text_message)(
        action.to_underlying(),
        colour.to_underlying(),
        self_send,
        span(name),
        span(str),
        &raw const data,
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

/// `ParseFullConnectionString` for C++ without a company: returns the length of the IP part, which
/// starts the string.
///
/// # Safety
/// `connection_string` is readable for the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub unsafe extern "C" fn openttd_rust_parse_full_connection_string(
    connection_string: ByteSpan,
    port: &mut u16,
) -> usize {
    // SAFETY: The caller's contract.
    parse_full_connection_string(unsafe { connection_string.bytes() }, port, None).len()
}

#[cfg(test)]
mod tests {
    use crate::console_type::CC_DEFAULT;
    use crate::network_type::{NetworkAction, NetworkErrorCode};
    use crate::news_func::testing::{Effect, Parameter};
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

    /// Each of the six arguments reaches the native call unchanged and in its position, for
    /// each alternative of the string parameter.
    #[test]
    fn network_text_message_passes_every_argument() {
        take();
        super::network_text_message(
            NetworkAction::NETWORK_ACTION_JOIN,
            CC_DEFAULT,
            false,
            b"n\xE4me",
            b"",
            StringParameterData::Empty,
        );
        super::network_text_message(
            NetworkAction::NETWORK_ACTION_KICKED,
            crate::gfx_type::TextColour::from_underlying(0x0D),
            true,
            b"",
            b"reason\x00x",
            StringParameterData::Integer(u64::MAX),
        );
        super::network_text_message(
            NetworkAction::NETWORK_ACTION_LEAVE,
            CC_DEFAULT,
            false,
            b"a",
            b"b",
            StringParameterData::String(b"s\xFF"),
        );
        let text = |action: NetworkAction, colour, self_send, name: &[u8], str: &[u8], data| {
            Effect::NetworkTextMessage {
                action: action.to_underlying(),
                colour,
                self_send,
                name: name.to_vec(),
                str: str.to_vec(),
                data,
            }
        };
        assert_eq!(
            take(),
            [
                text(
                    NetworkAction::NETWORK_ACTION_JOIN,
                    0x01,
                    false,
                    b"n\xE4me",
                    b"",
                    Parameter::Empty
                ),
                text(
                    NetworkAction::NETWORK_ACTION_KICKED,
                    0x0D,
                    true,
                    b"",
                    b"reason\x00x",
                    Parameter::Integer(u64::MAX)
                ),
                text(
                    NetworkAction::NETWORK_ACTION_LEAVE,
                    0x01,
                    false,
                    b"a",
                    b"b",
                    Parameter::String(b"s\xFF".to_vec())
                ),
            ]
        );
    }
}
