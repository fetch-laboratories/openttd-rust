/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build waypoints (`script_waypoint.cpp`), under the contract of
//! `script_station.rs`.

use crate::base_station_base::{self, BaseStation, Waypoint};
use crate::bitmath_func::has_exactly_one_bit;
use crate::script_basestation::is_usable;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_host;
use crate::services::Services;
use crate::station_type::{StationFacilities, StationID};
use crate::tile_type::{TileIndex, TileType};

/// `ScriptWaypoint::WaypointType`: type of waypoints known in the game, over the enum's
/// `unsigned int`. Its values represent part of the in-game `StationFacilities` enum.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaypointType(u32);
impl WaypointType {
    /// `static_cast<StationFacilities>(waypoint_type)`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the bit set's conversion from the script WaypointType to its uint8_t"
    )]
    pub(crate) const fn facilities(self) -> StationFacilities {
        StationFacilities::from_base(self.0 as u8)
    }
}

/// `ScriptWaypoint::IsValidWaypoint`: the waypoint when it is valid, for the queries that read
/// it.
fn get_valid_waypoint(shared: &Services, waypoint_id: StationID) -> Option<*mut BaseStation> {
    if !enforce_deity_or_company_mode_valid(shared) {
        return None;
    }
    let wp = Waypoint::get_if_valid(shared, waypoint_id);
    is_usable(wp).then_some(wp)
}

/// `ScriptWaypoint::IsValidWaypoint`: checks whether the given waypoint is valid and owned by
/// you.
pub(crate) fn is_valid_waypoint(shared: &Services, waypoint_id: StationID) -> bool {
    get_valid_waypoint(shared, waypoint_id).is_some()
}

/// `ScriptWaypoint::GetWaypointID`: get the `StationID` of a tile, if there is a waypoint.
pub(crate) fn get_waypoint_id(s: &script_host::Services, tile: TileIndex) -> StationID {
    let w = script_host::world(s);
    if !w.is_valid_tile(tile)
        || !w.is_tile_type(tile, TileType::MP_STATION)
        || Waypoint::get_by_tile(&w, tile).is_null()
    {
        return StationID::Invalid;
    }
    w.get_station_index(tile)
}

/// `ScriptWaypoint::HasWaypointType`: check if any part of the waypoint contains a waypoint of
/// the type `waypoint_type`.
pub(crate) fn has_waypoint_type(
    shared: &Services,
    waypoint_id: StationID,
    waypoint_type: WaypointType,
) -> bool {
    let Some(wp) = get_valid_waypoint(shared, waypoint_id) else {
        return false;
    };
    if !has_exactly_one_bit(waypoint_type.0) {
        return false;
    }

    base_station_base::facilities(wp).any(waypoint_type.facilities())
}

/// `ScriptWaypoint::IsValidWaypoint`.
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

/// `ScriptWaypoint::GetWaypointID`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_waypoint_id(s: &script_host::Services, tile: u32) -> u16 {
    get_waypoint_id(s, TileIndex::from_base(tile)).base()
}

/// `ScriptWaypoint::HasWaypointType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_waypoint_has_type(
    s: &script_host::Services,
    waypoint_id: u16,
    waypoint_type: WaypointType,
) -> u8 {
    u8::from(has_waypoint_type(
        s.command.shared,
        StationID::from_base(waypoint_id),
        waypoint_type,
    ))
}
