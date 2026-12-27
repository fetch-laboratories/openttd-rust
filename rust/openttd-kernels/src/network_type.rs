/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `network_type.h`: the network's types, and the authorized keys of `network.cpp`.
use crate::byte_strings::native_str_equals_ignore_case;
use crate::industrytype::NativeVec;
use crate::network_internal::StringList;
use crate::services::ByteSpan;

/// Encoded network public-key capacity, including the terminating NUL.
pub const NETWORK_PUBLIC_KEY_LENGTH: usize = 65;

/// `MAX_CLIENTS`: how many clients can we have.
pub const MAX_CLIENTS: u32 = 255;

/// Simple helper to (more easily) manage authorized keys.
///
/// The authorized keys are hexadecimal representations of their binary form.
/// The authorized keys are case insensitive.
pub type NetworkAuthorizedKeys = StringList;

/// `FindKey`: find the location of `authorized_key` in `authorized_keys`.
fn find_key(authorized_keys: &NetworkAuthorizedKeys, authorized_key: &[u8]) -> Option<usize> {
    authorized_keys
        .iter()
        .position(|value| native_str_equals_ignore_case(value, authorized_key))
}

/// `NetworkAuthorizedKeys::Contains`: check whether the given key is contained in these
/// authorized keys.
pub(crate) fn authorized_keys_contain(keys: &NetworkAuthorizedKeys, key: &[u8]) -> bool {
    find_key(keys, key).is_some()
}

/// `NetworkAuthorizedKeys::Add`: add the given key to the authorized keys, when it is not
/// already contained. Returns `true` when the key was added, `false` when the key already
/// existed or the key was empty.
pub(crate) fn add_authorized_key(keys: &mut NetworkAuthorizedKeys, key: &[u8]) -> bool {
    if key.is_empty() {
        return false;
    }

    if find_key(keys, key).is_some() {
        return false;
    }

    keys.push(NativeVec::from_vec(key.to_vec()));
    true
}

/// `NetworkAuthorizedKeys::Remove`: remove the given key from the authorized keys, when it
/// exists. Returns `true` when the key was removed, `false` when the key did not exist.
pub(crate) fn remove_authorized_key(keys: &mut NetworkAuthorizedKeys, key: &[u8]) -> bool {
    let Some(index) = find_key(keys, key) else {
        return false;
    };

    keys.edit(|keys| keys.remove(index));
    true
}

/// [`add_authorized_key`] for `NetworkAuthorizedKeys::Add`.
///
/// # Safety
/// `keys` is a live list that the game-state mutex serializes, and `key`, readable for its
/// length, is not one of its keys' bytes.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_authorized_keys_add(
    keys: &mut NetworkAuthorizedKeys,
    key: ByteSpan,
) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(add_authorized_key(keys, unsafe { key.bytes() }))
}

/// [`remove_authorized_key`] for `NetworkAuthorizedKeys::Remove`.
///
/// # Safety
/// As [`openttd_rust_authorized_keys_add`].
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_authorized_keys_remove(
    keys: &mut NetworkAuthorizedKeys,
    key: ByteSpan,
) -> u8 {
    // SAFETY: The caller's contract.
    u8::from(remove_authorized_key(keys, unsafe { key.bytes() }))
}

/// `list = items`: replace a list of strings with copies of `items`, duplicates included.
///
/// # Safety
/// `list` is as in [`openttd_rust_authorized_keys_add`]; `items` is readable for `count` spans,
/// each readable for its length and none a string of the list.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_string_list_assign(
    list: &mut StringList,
    items: *const ByteSpan,
    count: usize,
) {
    // SAFETY: The caller's contract.
    let items = unsafe { crate::services::ffi_slice(items, count) };
    // SAFETY: As above.
    let items = items
        .iter()
        .map(|&item| unsafe { crate::owned_bytes::copy(item) });
    *list = NativeVec::from_vec(items.collect());
}

/// `list.emplace_back(item)`.
///
/// # Safety
/// As [`openttd_rust_authorized_keys_add`].
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_string_list_append(list: &mut StringList, item: ByteSpan) {
    // SAFETY: The caller's contract.
    list.push(unsafe { crate::owned_bytes::copy(item) });
}

/// `list.erase(list.begin() + index)`, where `index` is below the length of the list.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_string_list_erase(list: &mut StringList, index: usize) {
    list.edit(|list| list.remove(index));
}

/// `NetworkRecvStatus` from `network/core/core.h`: status of a network client; reasons why a
/// client has quit. Every underlying byte is retained.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetworkRecvStatus(u8);
crate::enum_type::impl_underlying!(NetworkRecvStatus, u8);

impl NetworkRecvStatus {
    /// Everything is okay.
    pub const NETWORK_RECV_STATUS_OKAY: Self = Self(0);
    /// A desync did occur.
    pub const NETWORK_RECV_STATUS_DESYNC: Self = Self(1);
    /// We did not have the required `NewGRFs`.
    pub const NETWORK_RECV_STATUS_NEWGRF_MISMATCH: Self = Self(2);
    /// Something went wrong (down)loading the savegame.
    pub const NETWORK_RECV_STATUS_SAVEGAME: Self = Self(3);
    /// The connection is lost gracefully. Other clients are already informed of this leaving client.
    pub const NETWORK_RECV_STATUS_CLIENT_QUIT: Self = Self(4);
    /// We apparently send a malformed packet.
    pub const NETWORK_RECV_STATUS_MALFORMED_PACKET: Self = Self(5);
    /// The server told us we made an error.
    pub const NETWORK_RECV_STATUS_SERVER_ERROR: Self = Self(6);
    /// The server is full.
    pub const NETWORK_RECV_STATUS_SERVER_FULL: Self = Self(7);
    /// The server has banned us.
    pub const NETWORK_RECV_STATUS_SERVER_BANNED: Self = Self(8);
    /// Done querying the server.
    pub const NETWORK_RECV_STATUS_CLOSE_QUERY: Self = Self(9);
    /// The connection is lost unexpectedly.
    pub const NETWORK_RECV_STATUS_CONNECTION_LOST: Self = Self(10);
}

/// Native `ClientPoolID`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientPoolID(u16);
crate::strong_typedef_type::impl_base!(ClientPoolID, u16);

impl ClientPoolID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(256);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(65535);
}

/// Native `AdminID`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AdminID(u8);
crate::strong_typedef_type::impl_base!(AdminID, u8; base);

impl AdminID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(16);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(255);
}

/// Native `NetworkVehicleType`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetworkVehicleType(u8);
crate::enum_type::impl_underlying!(NetworkVehicleType, u8; to_underlying);

impl NetworkVehicleType {
    /// Native `NETWORK_VEH_TRAIN`.
    pub const NETWORK_VEH_TRAIN: Self = Self(0);
    /// Native `NETWORK_VEH_LORRY`.
    pub const NETWORK_VEH_LORRY: Self = Self(1);
    /// Native `NETWORK_VEH_BUS`.
    pub const NETWORK_VEH_BUS: Self = Self(2);
    /// Native `NETWORK_VEH_PLANE`.
    pub const NETWORK_VEH_PLANE: Self = Self(3);
    /// Native `NETWORK_VEH_SHIP`.
    pub const NETWORK_VEH_SHIP: Self = Self(4);
    /// Native `NETWORK_VEH_END`.
    pub const NETWORK_VEH_END: Self = Self(5);
}

/// Native `ServerGameType`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ServerGameType(u8);
crate::enum_type::impl_underlying!(ServerGameType, u8);

impl ServerGameType {
    /// Native `SERVER_GAME_TYPE_LOCAL`.
    pub const SERVER_GAME_TYPE_LOCAL: Self = Self(0);
    /// Native `SERVER_GAME_TYPE_PUBLIC`.
    pub const SERVER_GAME_TYPE_PUBLIC: Self = Self(1);
    /// Native `SERVER_GAME_TYPE_INVITE_ONLY`.
    pub const SERVER_GAME_TYPE_INVITE_ONLY: Self = Self(2);
}

/// Native `ClientID`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ClientID(u32);
crate::enum_type::impl_underlying!(ClientID, u32);
crate::enum_type::impl_increment!(ClientID, u32; increment);

impl ClientID {
    /// Client is not part of anything
    pub const INVALID_CLIENT_ID: Self = Self(0);
    /// Servers always have this ID
    pub const CLIENT_ID_SERVER: Self = Self(1);
    /// The first client ID
    pub const CLIENT_ID_FIRST: Self = Self(2);
}

/// Native `DestType`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DestType(u8);
crate::enum_type::impl_underlying!(DestType, u8);

impl DestType {
    /// Send message/notice to all clients (All)
    pub const DESTTYPE_BROADCAST: Self = Self(0);
    /// Send message/notice to everyone playing the same company (Team)
    pub const DESTTYPE_TEAM: Self = Self(1);
    /// Send message/notice to only a certain client (Private)
    pub const DESTTYPE_CLIENT: Self = Self(2);
}

/// Native `NetworkAction`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetworkAction(u8);
crate::enum_type::impl_underlying!(NetworkAction, u8);

impl NetworkAction {
    /// Native `NETWORK_ACTION_JOIN`.
    pub const NETWORK_ACTION_JOIN: Self = Self(0);
    /// Native `NETWORK_ACTION_LEAVE`.
    pub const NETWORK_ACTION_LEAVE: Self = Self(1);
    /// Native `NETWORK_ACTION_SERVER_MESSAGE`.
    pub const NETWORK_ACTION_SERVER_MESSAGE: Self = Self(2);
    /// Native `NETWORK_ACTION_CHAT`.
    pub const NETWORK_ACTION_CHAT: Self = Self(3);
    /// Native `NETWORK_ACTION_CHAT_COMPANY`.
    pub const NETWORK_ACTION_CHAT_COMPANY: Self = Self(4);
    /// Native `NETWORK_ACTION_CHAT_CLIENT`.
    pub const NETWORK_ACTION_CHAT_CLIENT: Self = Self(5);
    /// Native `NETWORK_ACTION_GIVE_MONEY`.
    pub const NETWORK_ACTION_GIVE_MONEY: Self = Self(6);
    /// Native `NETWORK_ACTION_NAME_CHANGE`.
    pub const NETWORK_ACTION_NAME_CHANGE: Self = Self(7);
    /// Native `NETWORK_ACTION_COMPANY_SPECTATOR`.
    pub const NETWORK_ACTION_COMPANY_SPECTATOR: Self = Self(8);
    /// Native `NETWORK_ACTION_COMPANY_JOIN`.
    pub const NETWORK_ACTION_COMPANY_JOIN: Self = Self(9);
    /// Native `NETWORK_ACTION_COMPANY_NEW`.
    pub const NETWORK_ACTION_COMPANY_NEW: Self = Self(10);
    /// Native `NETWORK_ACTION_KICKED`.
    pub const NETWORK_ACTION_KICKED: Self = Self(11);
    /// Native `NETWORK_ACTION_EXTERNAL_CHAT`.
    pub const NETWORK_ACTION_EXTERNAL_CHAT: Self = Self(12);
}

/// Native `NetworkErrorCode`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NetworkErrorCode(u8);
crate::enum_type::impl_underlying!(NetworkErrorCode, u8);

impl NetworkErrorCode {
    /// Try to use this one like never
    pub const NETWORK_ERROR_GENERAL: Self = Self(0);
    /// Native `NETWORK_ERROR_DESYNC`.
    pub const NETWORK_ERROR_DESYNC: Self = Self(1);
    /// Native `NETWORK_ERROR_SAVEGAME_FAILED`.
    pub const NETWORK_ERROR_SAVEGAME_FAILED: Self = Self(2);
    /// Native `NETWORK_ERROR_CONNECTION_LOST`.
    pub const NETWORK_ERROR_CONNECTION_LOST: Self = Self(3);
    /// Native `NETWORK_ERROR_ILLEGAL_PACKET`.
    pub const NETWORK_ERROR_ILLEGAL_PACKET: Self = Self(4);
    /// Native `NETWORK_ERROR_NEWGRF_MISMATCH`.
    pub const NETWORK_ERROR_NEWGRF_MISMATCH: Self = Self(5);
    /// Native `NETWORK_ERROR_NOT_AUTHORIZED`.
    pub const NETWORK_ERROR_NOT_AUTHORIZED: Self = Self(6);
    /// Native `NETWORK_ERROR_NOT_EXPECTED`.
    pub const NETWORK_ERROR_NOT_EXPECTED: Self = Self(7);
    /// Native `NETWORK_ERROR_WRONG_REVISION`.
    pub const NETWORK_ERROR_WRONG_REVISION: Self = Self(8);
    /// Native `NETWORK_ERROR_NAME_IN_USE`.
    pub const NETWORK_ERROR_NAME_IN_USE: Self = Self(9);
    /// Native `NETWORK_ERROR_WRONG_PASSWORD`.
    pub const NETWORK_ERROR_WRONG_PASSWORD: Self = Self(10);
    /// Happens in `CLIENT_COMMAND`
    pub const NETWORK_ERROR_COMPANY_MISMATCH: Self = Self(11);
    /// Native `NETWORK_ERROR_KICKED`.
    pub const NETWORK_ERROR_KICKED: Self = Self(12);
    /// Native `NETWORK_ERROR_CHEATER`.
    pub const NETWORK_ERROR_CHEATER: Self = Self(13);
    /// Native `NETWORK_ERROR_FULL`.
    pub const NETWORK_ERROR_FULL: Self = Self(14);
    /// Native `NETWORK_ERROR_TOO_MANY_COMMANDS`.
    pub const NETWORK_ERROR_TOO_MANY_COMMANDS: Self = Self(15);
    /// Native `NETWORK_ERROR_TIMEOUT_PASSWORD`.
    pub const NETWORK_ERROR_TIMEOUT_PASSWORD: Self = Self(16);
    /// Native `NETWORK_ERROR_TIMEOUT_COMPUTER`.
    pub const NETWORK_ERROR_TIMEOUT_COMPUTER: Self = Self(17);
    /// Native `NETWORK_ERROR_TIMEOUT_MAP`.
    pub const NETWORK_ERROR_TIMEOUT_MAP: Self = Self(18);
    /// Native `NETWORK_ERROR_TIMEOUT_JOIN`.
    pub const NETWORK_ERROR_TIMEOUT_JOIN: Self = Self(19);
    /// Native `NETWORK_ERROR_INVALID_CLIENT_NAME`.
    pub const NETWORK_ERROR_INVALID_CLIENT_NAME: Self = Self(20);
    /// Native `NETWORK_ERROR_NOT_ON_ALLOW_LIST`.
    pub const NETWORK_ERROR_NOT_ON_ALLOW_LIST: Self = Self(21);
    /// Native `NETWORK_ERROR_NO_AUTHENTICATION_METHOD_AVAILABLE`.
    pub const NETWORK_ERROR_NO_AUTHENTICATION_METHOD_AVAILABLE: Self = Self(22);
    /// Native `NETWORK_ERROR_END`.
    pub const NETWORK_ERROR_END: Self = Self(23);
}
