/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base class for stations and waypoints (`script_basestation.cpp`): the validity predicate
//! the script API bodies call, and the owner test it shares with `ScriptStation` and
//! `ScriptWaypoint`.
//!
//! A station is resolved through the station pool of the shared table and its owner read in
//! place from its record. The caller holds the game-state mutex, and no callback runs
//! between the lookup and the read.

use crate::base_station_base::{self, BaseStation};
use crate::company_type::Owner;
use crate::script_companymode;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host;
use crate::services::Services;
use crate::station_type::StationID;

/// `st != nullptr && (st->owner == ScriptObject::GetCompany() || ScriptCompanyMode::IsDeity() ||
/// st->owner == OWNER_NONE)`: whether the script may use the station a pool lookup returned.
pub(crate) fn is_usable(st: *const BaseStation) -> bool {
    if st.is_null() {
        return false;
    }
    let owner = base_station_base::owner(st);
    owner == script_host::get_company()
        || script_companymode::is_deity()
        || owner == Owner::OWNER_NONE
}

/// `ScriptBaseStation::IsValidBaseStation`: checks whether the given basestation is valid and
/// owned by you.
pub(crate) fn is_valid_base_station(shared: &Services, station_id: StationID) -> bool {
    enforce_deity_or_company_mode_valid(shared)
        && is_usable(BaseStation::get_if_valid(shared, station_id))
}

/// [`is_valid_base_station`] for the native `ScriptBaseStation::IsValidBaseStation` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_base_station_is_valid(
    s: &script_host::Services,
    station_id: u16,
) -> u8 {
    u8::from(is_valid_base_station(
        s.command.shared,
        StationID::from_base(station_id),
    ))
}
