/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that handles all client related functions (`script/api/script_client.cpp`): the
//! client resolution the viewport wrappers use.

use crate::network_connection::ClientInfo;
use crate::script_host::{self, Services};

/// `ScriptClient::ClientID`: different constants related to `ClientID`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClientID(u32);
crate::enum_type::impl_underlying!(ClientID, u32; to_underlying);
impl ClientID {
    /// Client is not part of anything.
    pub const CLIENT_INVALID: Self = Self(0);
}

/// `FindClientInfo`: finds `NetworkClientInfo` given client-identifier, is used by other
/// methods to resolve client-identifier.
fn find_client_info(s: &Services, client: ClientID) -> ClientInfo {
    if client == ClientID::CLIENT_INVALID {
        return ClientInfo::NONE;
    }
    if !(script_host::company_services(s).finance.networking)() {
        return ClientInfo::NONE;
    }
    ClientInfo::get_by_client_id(
        s.command.shared,
        crate::network_type::ClientID::from_underlying(client.0),
    )
}

/// `ScriptClient::ResolveClientID`: resolves the given client id to the correct index for the
/// client. If the client with the given id does not exist it will return `CLIENT_INVALID`.
pub(crate) fn resolve_client_id(s: &Services, client: ClientID) -> ClientID {
    if find_client_info(s, client).is_null() {
        ClientID::CLIENT_INVALID
    } else {
        client
    }
}
