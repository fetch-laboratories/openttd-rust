/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The bodies of `struct Waypoint` (`waypoint_base.h`, `waypoint.cpp`) over a waypoint's record.
//!
//! A waypoint is a live `base_station_base.rs` record, under that module's contract. Its road
//! waypoint area stays a member of the C++ shell, read in place through the command table.

use crate::base_station_base::{self, BaseStation, Waypoint};
use crate::station_cmd::CommandServicesTable;
use crate::station_type::{StationFacility, StationType};
use crate::tilearea::TileArea;

impl Waypoint {
    /// `Waypoint::GetTileArea`: get the tile area for a given station type.
    #[expect(unsafe_code, reason = "a load of the shell's live road waypoint area")]
    pub(crate) fn get_tile_area(
        wp: *mut BaseStation,
        r#type: StationType,
        commands: &CommandServicesTable,
    ) -> TileArea {
        match r#type {
            StationType::RailWaypoint => base_station_base::train_station(wp),
            // SAFETY: The accessor returns the live waypoint's member.
            StationType::RoadWaypoint => unsafe { (commands.road_waypoint_tile_area)(wp).read() },
            StationType::Buoy => TileArea::new(base_station_base::xy(wp), 1, 1),
            _ => crate::services_assert::not_reached(),
        }
    }

    /// `IsSingleTile`: is this a single tile waypoint?
    pub(crate) fn is_single_tile(wp: *const BaseStation) -> bool {
        let train_station = base_station_base::train_station(wp);
        base_station_base::facilities(wp).test(StationFacility::Train)
            && train_station.w == 1
            && train_station.h == 1
    }
}
