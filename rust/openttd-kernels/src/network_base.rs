/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `network_base.h` and its bodies of `network.cpp`: the clients of a network game.
//!
//! The pool's items are the [`NetworkClientInfo`] records themselves; no C++ shell exists, and the generated
//! declaration is C++'s `NetworkClientInfo`, which C++ reads in place through a view of the pool.
//!
//! Contract: every access runs with the game-state mutex held. A [`ClientInfoRef`] is live from
//! the lookup or allocation that returns it until its deletion: a game socket deletes its own,
//! the client deletes one whose client left, and cleaning the pool deletes the rest. Each access
//! is one field-sized load or store, or a text's assignment, that leaves no reference. A span of
//! a text is valid until the text changes or the record is deleted.
#![deny(unsafe_code)]

use crate::company_type::CompanyID;
use crate::industrytype::NativeVec;
use crate::network_type::{ClientID, ClientPoolID, DestType};
use crate::pool::{PoolCore, RecordPool, pool_record};
use crate::raw_field::record_accessors;
use crate::services::ByteSpan;
use crate::strings_func::{get_encoded_string, get_string};
use crate::strings_type::{EncodedString, StringID, StringParameterData};
use crate::timer_game_economy::EconomyDate;
use crate::window_func::invalidate_window_data;
use crate::window_type::{WindowClass, WindowNumber};

crate::abi::shared_records! {
    fn abi_record;
    /// Container for all information known about a client.
    "NetworkClientInfo" ["network_base"] => pub struct NetworkClientInfo {
        /// `PoolItem::index`: the client info's slot.
        pub index: ClientPoolID => "ClientPoolID",
        /// Client identifier (same as `ClientState->client_id`)
        pub client_id: ClientID => "ClientID",
        /// Name of the client
        pub client_name: NativeVec<u8> => "RustText",
        /// The public key of the client.
        pub public_key: NativeVec<u8> => "RustText",
        /// As which company is this client playing (`CompanyID`)
        pub client_playas: CompanyID => "CompanyID",
        /// Gamedate the client has joined
        pub join_date: EconomyDate => "TimerGameEconomy::Date",
    }
}

impl NetworkClientInfo {
    /// `NetworkClientInfo(client_id)`: create a new client in slot `index`; `client_id` is its
    /// unique identifier.
    pub(crate) const fn new(index: ClientPoolID, client_id: ClientID) -> Self {
        Self {
            index,
            client_id,
            client_name: NativeVec::new(),
            public_key: NativeVec::new(),
            client_playas: CompanyID::Invalid,
            join_date: EconomyDate::from_base(0),
        }
    }
}

impl Drop for NetworkClientInfo {
    /// Basically a client is leaving us right now.
    fn drop(&mut self) {
        let client_id = self.client_id;
        /* Delete the chat window, if you were chatting with this client. */
        invalidate_window_data(
            WindowClass::WC_SEND_NETWORK_MSG,
            WindowNumber::from(DestType::DESTTYPE_CLIENT),
            client_id.to_underlying().cast_signed(),
            false,
        );
    }
}

pool_record!(NetworkClientInfo, ClientPoolID(u16), "NetworkClientInfo", 8);

/// `_networkclientinfo_pool`: the pool with client information.
pub(crate) static NETWORK_CLIENT_INFO_POOL: RecordPool<NetworkClientInfo> = RecordPool::new();

/// `_networkclientinfo_pool`, for C++'s view of it and its place in `PoolBase::Clean`.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_client_info_pool() -> *mut PoolCore {
    NETWORK_CLIENT_INFO_POOL.core()
}

/// A live [`NetworkClientInfo`], read and written in place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientInfoRef(*mut NetworkClientInfo);

impl ClientInfoRef {
    record_accessors! {
        self => self.0;
        /// `PoolItem::index`: the client info's slot.
        @public get index: ClientPoolID;
        /// Client identifier (same as `ClientState->client_id`).
        @public get client_id: ClientID;
        /// As which company is this client playing (`CompanyID`).
        @public both client_playas, set_client_playas: CompanyID;
        both join_date, set_join_date: EconomyDate;
    }

    /// `info` unless it is null, which stands for no client.
    pub(crate) fn from_ptr(info: *mut NetworkClientInfo) -> Option<Self> {
        (!info.is_null()).then_some(Self(info))
    }

    /// The record.
    pub(crate) const fn as_ptr(self) -> *mut NetworkClientInfo {
        self.0
    }

    /// `NetworkClientInfo::CanAllocateItem()`.
    pub(crate) fn can_allocate_item() -> bool {
        NETWORK_CLIENT_INFO_POOL.can_allocate(1)
    }

    /// `new NetworkClientInfo(client_id)`.
    pub(crate) fn allocate(client_id: ClientID) -> Self {
        Self(NETWORK_CLIENT_INFO_POOL.allocate(|index| NetworkClientInfo::new(index, client_id)))
    }

    /// `NetworkClientInfo::Iterate()`: every client in ascending index order. A body may delete
    /// the client it visits.
    pub fn iterate() -> impl Iterator<Item = Self> {
        NETWORK_CLIENT_INFO_POOL.iter().map(Self)
    }

    /// `NetworkClientInfo::GetIfValid(index)`.
    #[must_use]
    pub fn get_if_valid(index: ClientPoolID) -> Option<Self> {
        NETWORK_CLIENT_INFO_POOL.get_if_valid(index).map(Self)
    }

    /// `NetworkClientInfo::GetNumItems()`.
    #[must_use]
    pub fn get_num_items() -> usize {
        NETWORK_CLIENT_INFO_POOL.num_items()
    }

    /// `NetworkClientInfo::GetByClientID`: return the client info given its client-identifier, or
    /// `None` when not found.
    #[must_use]
    pub fn get_by_client_id(client_id: ClientID) -> Option<Self> {
        Self::iterate().find(|ci| ci.client_id() == client_id)
    }

    /// `NetworkClientInfo::CanJoinCompany`: returns whether the given company can be joined by
    /// this client.
    #[must_use]
    pub fn can_join_company(self, company_id: CompanyID) -> bool {
        crate::company::CompanyRef::get_if_valid(crate::command_post::shared(), company_id)
            .is_some_and(|c| self.allowed_in(c))
    }
}

#[expect(unsafe_code, reason = "field-sized access to a live client info")]
impl ClientInfoRef {
    /// `client_name`.
    pub(crate) fn client_name(self) -> ByteSpan {
        // SAFETY: The module's contract; the borrow ends with the span's making.
        ByteSpan::of(unsafe { &(*self.0).client_name })
    }

    /// A copy of `client_name`.
    #[must_use]
    pub fn copy_name(self) -> Vec<u8> {
        // SAFETY: The module's contract; the borrow ends with the copy.
        unsafe { self.client_name().bytes() }.to_vec()
    }

    /// `GetString(string, ci->client_name)`: format `string` with this client's name as its
    /// sole string parameter, without copying the name first.
    #[must_use]
    pub fn format_name(self, string: StringID) -> Vec<u8> {
        // SAFETY: The module's contract; `get_string` changes no client, and the borrow ends
        // before returning.
        let name = unsafe { self.client_name().bytes() };
        get_string(string, [StringParameterData::String(name)])
    }

    /// `GetEncodedString(string, ci->client_name)`: encode `string` with this client's name as
    /// its sole string parameter, without copying the name first.
    #[must_use]
    pub fn encode_name(self, string: StringID) -> EncodedString {
        // SAFETY: The module's contract; `get_encoded_string` changes no client, and the borrow
        // ends before returning.
        let name = unsafe { self.client_name().bytes() };
        get_encoded_string(string, &[StringParameterData::String(name)])
    }

    /// A copy of `client_name` when it starts with `prefix`.
    #[must_use]
    pub fn name_starting_with(self, prefix: &[u8]) -> Option<Vec<u8>> {
        // SAFETY: The module's contract; the borrow ends with the check and copy.
        let name = unsafe { self.client_name().bytes() };
        name.starts_with(prefix).then(|| name.to_vec())
    }

    /// `client_name == name`.
    pub(crate) fn has_name(self, name: &[u8]) -> bool {
        // SAFETY: The module's contract; the borrow ends with the comparison.
        unsafe { self.client_name().bytes() == name }
    }

    /// `public_key == key`.
    pub(crate) fn has_public_key(self, key: &[u8]) -> bool {
        // SAFETY: As for the name.
        unsafe { self.public_key().bytes() == key }
    }

    /// `company->AllowsPublicKey(this->public_key)`.
    #[must_use]
    pub fn allowed_in(self, company: crate::company::CompanyRef) -> bool {
        // SAFETY: The module's contract; the search of the list changes nothing.
        company.allow_list_contains(unsafe { self.public_key().bytes() })
    }

    /// `client_name = name`.
    pub(crate) fn set_client_name(self, name: Vec<u8>) {
        // SAFETY: The module's contract: no span of the old name is read after this.
        unsafe { (*self.0).client_name = NativeVec::from_vec(name) };
    }

    /// `public_key`.
    pub(crate) fn public_key(self) -> ByteSpan {
        // SAFETY: As for the name.
        ByteSpan::of(unsafe { &(*self.0).public_key })
    }

    /// A copy of `public_key`.
    #[must_use]
    pub fn copy_public_key(self) -> Vec<u8> {
        // SAFETY: As for the name.
        unsafe { self.public_key().bytes() }.to_vec()
    }

    /// `public_key = key`.
    pub(crate) fn set_public_key(self, key: Vec<u8>) {
        // SAFETY: As for the name.
        unsafe { (*self.0).public_key = NativeVec::from_vec(key) };
    }

    /// `delete this`: the record is dead afterwards.
    pub(crate) fn delete(self) {
        // SAFETY: The module's contract: a live item of the pool, not read after.
        unsafe { NETWORK_CLIENT_INFO_POOL.delete(self.0) };
    }
}

/// `NetworkClientInfo::GetByClientID` for C++, null when not found.
#[expect(unsafe_code, reason = "the exported symbol")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_network_client_info_by_id(client_id: u32) -> *mut NetworkClientInfo {
    ClientInfoRef::get_by_client_id(ClientID::from_underlying(client_id))
        .map_or(std::ptr::null_mut(), ClientInfoRef::as_ptr)
}

/// Client infos of a test's own process.
#[cfg(test)]
pub(crate) mod testing {
    use super::{ClientID, ClientInfoRef, CompanyID};

    /// A client of this name that plays as this company.
    pub(crate) fn client(client_id: u32, name: &[u8], playas: CompanyID) -> ClientInfoRef {
        assert!(ClientInfoRef::can_allocate_item());
        let ci = ClientInfoRef::allocate(ClientID::from_underlying(client_id));
        ci.set_client_name(name.to_vec());
        ci.set_client_playas(playas);
        ci
    }
}
