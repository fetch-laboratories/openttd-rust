/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build waypoints (`script_waypoint.cpp`): the waypoint validity
//! predicate the script API bodies call.

use crate::base_station_base::Waypoint;
use crate::script_basestation::is_usable;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host;
use crate::services::Services;
use crate::station_type::StationID;

/// `ScriptWaypoint::IsValidWaypoint`: checks whether the given waypoint is valid and owned by
/// you.
pub(crate) fn is_valid_waypoint(shared: &Services, waypoint_id: StationID) -> bool {
    enforce_deity_or_company_mode_valid(shared)
        && is_usable(Waypoint::get_if_valid(shared, waypoint_id))
}

/// [`is_valid_waypoint`] for the native `ScriptWaypoint::IsValidWaypoint` facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_waypoint_is_valid(
    s: &script_host::Services,
    waypoint_id: u16,
) -> u8 {
    u8::from(is_valid_waypoint(
        s.command.shared,
        StationID::from_base(waypoint_id),
    ))
}
