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

use crate::base_station_base::{self, BaseStation, StationPoolSource, Waypoint};
use crate::map_func::World;
use crate::services::Services;
use crate::station_cmd::CommandServicesTable;
use crate::station_type::{StationFacility, StationID, StationType};
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::town::DefaultName;
use crate::town_type::TownHandle;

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

/// A live waypoint's record, as `MakeDefaultName` takes a `Waypoint *`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct WaypointRef(pub(crate) *mut BaseStation);

impl WaypointRef {
    /// `Waypoint::Iterate()`.
    pub(crate) fn iterate(s: &Services) -> impl Iterator<Item = Self> {
        Waypoint::iterate(s).map(Self)
    }
}

impl DefaultName for WaypointRef {
    #[expect(unsafe_code, reason = "reads the live pool descriptor")]
    fn pool_size(world: &World<'_>) -> usize {
        // SAFETY: The process-lifetime descriptor, under the module's contract.
        unsafe { world.shared.station_pool().pool_size() }
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "`MakeDefaultName` passes its loop index, below the pool's size, to `Waypoint::GetIfValid`, which takes a `StationID`"
    )]
    fn get_if_valid(world: &World<'_>, index: usize) -> Option<Self> {
        let wp = Waypoint::get_if_valid(world.shared, StationID::from_base(index as u16));
        (!wp.is_null()).then_some(Self(wp))
    }
    fn xy(self) -> TileIndex {
        base_station_base::xy(self.0)
    }
    fn town(self) -> *mut TownHandle {
        base_station_base::town(self.0).cast_mut()
    }
    fn set_town(self, town: *mut TownHandle) {
        base_station_base::set_town(self.0, town);
    }
    fn town_cn(self) -> u16 {
        base_station_base::town_cn(self.0)
    }
    fn set_town_cn(self, town_cn: u16) {
        base_station_base::set_town_cn(self.0, town_cn);
    }
    #[expect(unsafe_code, reason = "borrows the process-lifetime command table")]
    fn is_name_empty(self, world: &World<'_>) -> bool {
        // SAFETY: The shared table returns the static station command table.
        let commands = unsafe { &*(world.shared.station_commands)() };
        (commands.is_name_empty)(self.0)
    }
    /// `Waypoint::IsOfType`: is the "type" of waypoint the same as the given waypoint, i.e. are
    /// both a rail waypoint or are both a buoy?
    fn is_of_type(self, _: &World<'_>, obj: Self) -> bool {
        base_station_base::string_id(self.0) == base_station_base::string_id(obj.0)
    }
}
