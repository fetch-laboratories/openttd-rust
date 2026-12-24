/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List all the waypoints (you own) (`script_waypointlist.cpp`), as `script_stationlist.rs`.

use crate::base_station_base::{self, Waypoint};
use crate::company_type::Owner;
use crate::order_type::OrderType;
use crate::script_companymode;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::script_stationlist::add_ordered_stations;
use crate::script_waypoint::WaypointType;
use crate::vehicle_type::VehicleID;

/// `ScriptWaypointList::ScriptWaypointList`: create a list of waypoints of which you are the
/// owner, with those nobody owns.
pub(crate) fn script_waypoint_list(s: &Services, waypoint_type: WaypointType, list: &mut List) {
    let shared = s.command.shared;
    if !enforce_deity_or_company_mode_valid(shared) {
        return;
    }

    let is_deity = script_companymode::is_deity();
    let owner = script_host::get_company();
    for wp in Waypoint::iterate(shared) {
        let wp_owner = base_station_base::owner(wp);
        if (is_deity || wp_owner == owner || wp_owner == Owner::OWNER_NONE)
            && base_station_base::facilities(wp).any(waypoint_type.facilities())
        {
            list.add_item(i64::from(base_station_base::index(wp).base()), 0);
        }
    }
}

/// `ScriptWaypointList_Vehicle::ScriptWaypointList_Vehicle`: create a list of waypoints which
/// the vehicle has in its orders.
pub(crate) fn script_waypoint_list_vehicle(s: &Services, vehicle_id: VehicleID, list: &mut List) {
    add_ordered_stations(s, vehicle_id, OrderType::OT_GOTO_WAYPOINT, list);
}

/// [`script_waypoint_list`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_waypoint_list(
    s: &Services,
    list: *mut List,
    waypoint_type: WaypointType,
) {
    // SAFETY: The caller's contract.
    script_waypoint_list(s, waypoint_type, unsafe { &mut *list });
}

/// [`script_waypoint_list_vehicle`] for the native constructor.
///
/// # Safety
/// `list` is the live list of the constructing object.
#[expect(unsafe_code, reason = "the native facade's export and its list owner")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_waypoint_list_vehicle(
    s: &Services,
    list: *mut List,
    vehicle_id: u32,
) {
    // SAFETY: The caller's contract.
    script_waypoint_list_vehicle(s, VehicleID::from_base(vehicle_id), unsafe { &mut *list });
}
