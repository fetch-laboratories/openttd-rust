/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Base class for stations and waypoints (`script_basestation.cpp`): validity, the owner test it
//! shares with `ScriptStation` and `ScriptWaypoint`, and the queries and rename of both kinds.
//!
//! A station is resolved once per entry through the station pool of the shared table, and its
//! members are read in place from its record. The caller holds the game-state mutex, and no
//! callback runs between the lookup and the reads.

use crate::base_station_base::{self, BaseStation, Station};
use crate::company_type::Owner;
use crate::script_company::{CompanyID, to_script_company_id};
use crate::script_companymode;
use crate::script_date::Date;
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_or_company_mode_valid, enforce_precondition,
    enforce_precondition_custom_error, enforce_precondition_encoded_text,
};
use crate::script_host;
use crate::script_object::{CommandPlan, FatalError};
use crate::script_text::{self, TextInput};
use crate::script_types::ScriptErrorType;
use crate::services::{ByteSpan, Services};
use crate::signs_cmd::utf8_string_length;
use crate::station_cmd::CmdRenameStation;
use crate::station_cmd::waypoint::CmdRenameWaypoint;
use crate::station_type::{MAX_LENGTH_STATION_NAME_CHARS, StationID};
use crate::tile_type::TileIndex;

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

/// `ScriptBaseStation::IsValidBaseStation`: the station or waypoint when it is valid, for the
/// queries that read it.
fn get_valid_base_station(shared: &Services, station_id: StationID) -> Option<*mut BaseStation> {
    if !enforce_deity_or_company_mode_valid(shared) {
        return None;
    }
    let st = BaseStation::get_if_valid(shared, station_id);
    is_usable(st).then_some(st)
}

/// `ScriptBaseStation::IsValidBaseStation`: checks whether the given basestation is valid and
/// owned by you.
pub(crate) fn is_valid_base_station(shared: &Services, station_id: StationID) -> bool {
    get_valid_base_station(shared, station_id).is_some()
}

/// `ScriptBaseStation::GetOwner`: get the owner of a basestation.
pub(crate) fn get_owner(shared: &Services, station_id: StationID) -> CompanyID {
    get_valid_base_station(shared, station_id).map_or(CompanyID::COMPANY_INVALID, |st| {
        to_script_company_id(base_station_base::owner(st))
    })
}

/// `ScriptBaseStation::SetName`: set the name this basestation. The plan is of
/// `CMD_RENAME_STATION` for a station and of `CMD_RENAME_WAYPOINT` for a waypoint, which the
/// native wrapper picks by the same test.
pub(crate) fn set_name(
    shared: &Services,
    station_id: StationID,
    name: &TextInput,
    plan: &mut CommandPlan,
) -> Result<bool, FatalError> {
    if !enforce_company_mode_valid(shared) {
        return Ok(false);
    }
    if !enforce_precondition(is_valid_base_station(shared, station_id)) {
        return Ok(false);
    }
    if !enforce_precondition(!name.is_null()) {
        return Ok(false);
    }
    let text = script_text::encode(name)?.get_decoded_string();
    if !enforce_precondition_encoded_text(&text) {
        return Ok(false);
    }
    if !enforce_precondition_custom_error(
        utf8_string_length(shared, ByteSpan::of(&text)) < MAX_LENGTH_STATION_NAME_CHARS,
        ScriptErrorType::ERR_PRECONDITION_STRING_TOO_LONG,
    ) {
        return Ok(false);
    }

    let text = text.as_slice();
    if Station::is_valid_id(shared, station_id) {
        plan.write(&CmdRenameStation { station_id, text });
    } else {
        plan.write(&CmdRenameWaypoint {
            waypoint_id: station_id,
            text,
        });
    }
    Ok(true)
}

/// `ScriptBaseStation::GetLocation`: get the current location of a basestation.
pub(crate) fn get_location(shared: &Services, station_id: StationID) -> TileIndex {
    get_valid_base_station(shared, station_id)
        .map_or(TileIndex::INVALID_TILE, |st| base_station_base::xy(st))
}

/// `ScriptBaseStation::GetConstructionDate`: get the last calendar-date a station part was added
/// to this station.
pub(crate) fn get_construction_date(shared: &Services, station_id: StationID) -> Date {
    get_valid_base_station(shared, station_id).map_or(Date::DATE_INVALID, |st| {
        Date::from_underlying(base_station_base::build_date(st).base())
    })
}

/// `ScriptBaseStation::IsValidBaseStation`.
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

/// `ScriptBaseStation::GetOwner`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_base_station_owner(
    s: &script_host::Services,
    station_id: u16,
) -> CompanyID {
    get_owner(s.command.shared, StationID::from_base(station_id))
}

/// `ScriptBaseStation::SetName`'s plan.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_base_station_set_name(
    plan: &mut CommandPlan,
    s: &script_host::Services,
    station_id: u16,
    name: &TextInput,
) -> u8 {
    let result = set_name(
        s.command.shared,
        StationID::from_base(station_id),
        name,
        plan,
    );
    plan.status(result).base()
}

/// `ScriptBaseStation::GetLocation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_base_station_location(
    s: &script_host::Services,
    station_id: u16,
) -> u32 {
    get_location(s.command.shared, StationID::from_base(station_id)).base()
}

/// `ScriptBaseStation::GetConstructionDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_base_station_construction_date(
    s: &script_host::Services,
    station_id: u16,
) -> Date {
    get_construction_date(s.command.shared, StationID::from_base(station_id))
}
