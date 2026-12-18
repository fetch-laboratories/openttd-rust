/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query stations (`script_station.cpp`, `script_basestation.hpp`): the station
//! validity predicate the script API bodies call.
//!
//! A station stays a C++ pool record: it is resolved through the catchment table's
//! `Station::GetIfValid` slot and its owner read through the station table's owner reader,
//! both live for the process. The caller holds the game-state mutex, and no callback runs
//! between the lookup and the read.

use crate::company_type::{CompanyID, Owner};
use crate::script_companymode;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host;
use crate::services::Services;
use crate::station_type::StationID;

/// `ScriptBaseStation::STATION_NEW`: build a new station.
pub(crate) const STATION_NEW: StationID = StationID::NEW_STATION;
/// `ScriptBaseStation::STATION_JOIN_ADJACENT`: join an neighbouring station if one exists.
pub(crate) const STATION_JOIN_ADJACENT: StationID = StationID::ADJACENT_STATION;

/// `ScriptStation::IsValidStation`: checks whether the given station is valid and owned by
/// you.
#[expect(unsafe_code, reason = "reads the process-lifetime station tables")]
pub(crate) fn is_valid_station(shared: &Services, station_id: StationID) -> bool {
    if !enforce_deity_or_company_mode_valid(shared) {
        return false;
    }
    // SAFETY: The module's contract: the catchment table and the station table it names live
    // for the process.
    let c = unsafe { &*(shared.station_catchment)() };
    let st = (c.station_if_valid)(station_id);
    if st.is_null() {
        return false;
    }
    // SAFETY: As above.
    let station = unsafe { &*c.station };
    let owner = CompanyID::from_base((station.station_owner)(st));
    owner == script_host::get_company()
        || script_companymode::is_deity()
        || owner == Owner::OWNER_NONE
}

/// [`is_valid_station`] for the native `ScriptStation::IsValidStation` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_station_is_valid_station(
    s: &script_host::Services,
    station_id: u16,
) -> u8 {
    u8::from(is_valid_station(
        s.command.shared,
        StationID::from_base(station_id),
    ))
}
