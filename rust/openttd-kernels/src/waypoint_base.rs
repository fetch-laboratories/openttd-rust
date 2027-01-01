/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The bodies of `struct Waypoint` (`waypoint_base.h`, `waypoint.cpp`) over a waypoint's record.
//!
//! A waypoint is a live `base_station_base.rs` record, under that module's contract.

use crate::base_station_base::{self, BaseStation, StationPoolSource, Waypoint};
use crate::bitmath_func::{has_bit, set_bit16};
use crate::company_type::CompanyID;
use crate::map_func::World;
use crate::services::Services;
use crate::services_assert::shared;
use crate::station_type::{StationFacility, StationID, StationType};
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;
use crate::town::DefaultName;
use crate::town::Town;

impl Waypoint {
    /// `Waypoint::GetTileArea`: get the tile area for a given station type.
    #[expect(unsafe_code, reason = "a load of the live record's road waypoint area")]
    pub(crate) fn get_tile_area(wp: *mut BaseStation, r#type: StationType) -> TileArea {
        match r#type {
            StationType::RailWaypoint => base_station_base::train_station(wp),
            // SAFETY: The accessor addresses the live record's member.
            StationType::RoadWaypoint => unsafe {
                base_station_base::road_waypoint_area(wp).read()
            },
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

/// Native `WaypointFlags`: flags for `Waypoint::waypoint_flags`, each a bit position.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WaypointFlags(u8);
crate::enum_type::impl_underlying!(WaypointFlags, u8; to_underlying);
impl WaypointFlags {
    /// This is a road waypoint
    pub(crate) const WPF_ROAD: Self = Self(0);
}

/// `HasBit(wp->waypoint_flags, WPF_ROAD)`.
pub(crate) fn is_road(wp: *const BaseStation) -> bool {
    has_bit(
        base_station_base::waypoint_flags(wp),
        WaypointFlags::WPF_ROAD.to_underlying(),
    )
}

/// `SetBit(wp->waypoint_flags, WPF_ROAD)`.
pub(crate) fn set_road(wp: *mut BaseStation) {
    let mut flags = base_station_base::waypoint_flags(wp);
    set_bit16(&mut flags, WaypointFlags::WPF_ROAD.to_underlying());
    base_station_base::set_waypoint_flags(wp, flags);
}

/// A live waypoint's record, as `MakeDefaultName` takes a `Waypoint *`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WaypointRef(pub(crate) *mut BaseStation);

impl WaypointRef {
    /// `Waypoint::Get(index)`, of a waypoint that lives. A window looks it up in each callback.
    #[must_use]
    pub fn get(index: StationID) -> Self {
        Self(Waypoint::get(shared(), index))
    }

    /// `Waypoint::GetIfValid(index)`.
    #[must_use]
    pub fn get_if_valid(index: StationID) -> Option<Self> {
        let wp = Waypoint::get_if_valid(shared(), index);
        (!wp.is_null()).then_some(Self(wp))
    }

    /// `Waypoint::GetByTile(tile)`.
    #[must_use]
    pub fn get_by_tile(world: &World<'_>, tile: TileIndex) -> Option<Self> {
        let wp = Waypoint::get_by_tile(world, tile);
        (!wp.is_null()).then_some(Self(wp))
    }

    /// `wp->index`.
    #[must_use]
    pub fn index(self) -> StationID {
        base_station_base::index(self.0)
    }

    /// `wp->IsInUse()`: whether it still has some facilities left.
    #[must_use]
    pub fn is_in_use(self) -> bool {
        base_station_base::is_in_use(self.0)
    }

    /// `wp->rect.BeforeAddRect(tile, w, h, StationRect::ADD_TEST).Succeeded()`.
    #[must_use]
    pub fn can_add_rect(self, world: &World<'_>, tile: TileIndex, w: i32, h: i32) -> bool {
        base_station_base::before_add_rect_test(self.0, world, tile, w, h)
    }

    /// `wp->owner`: the owner of this waypoint.
    #[must_use]
    pub fn owner(self) -> CompanyID {
        base_station_base::owner(self.0)
    }

    /// `wp->string_id`: default name (town area) of waypoint.
    #[must_use]
    pub fn string_id(self) -> StringID {
        base_station_base::string_id(self.0)
    }

    /// `HasBit(wp->waypoint_flags, WPF_ROAD)`.
    #[must_use]
    pub fn is_road(self) -> bool {
        is_road(self.0)
    }

    /// `wp->xy`: base tile of the waypoint, where its name stands.
    #[must_use]
    pub fn sign_tile(self) -> TileIndex {
        base_station_base::xy(self.0)
    }

    /// `wp->GetTileArea(type)`: get the tile area for a given station type.
    #[must_use]
    pub fn get_tile_area(self, r#type: StationType) -> TileArea {
        Waypoint::get_tile_area(self.0, r#type)
    }

    /// `wp->UpdateVirtCoord()`: update the virtual coords needed to draw the waypoint sign.
    pub fn update_virt_coord(self) {
        crate::station_cmd::update_virt_coord(shared(), self.0);
    }

    /// `Waypoint::Iterate()`.
    pub fn iterate() -> impl Iterator<Item = Self> {
        Waypoint::iterate(shared()).map(Self)
    }

    /// `Waypoint::Iterate()`, over `s`.
    pub(crate) fn iterate_in(s: &Services) -> impl Iterator<Item = Self> {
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
    fn town(self) -> *mut Town {
        base_station_base::town(self.0).cast_mut()
    }
    fn set_town(self, town: *mut Town) {
        base_station_base::set_town(self.0, town);
    }
    fn town_cn(self) -> u16 {
        base_station_base::town_cn(self.0)
    }
    fn set_town_cn(self, town_cn: u16) {
        base_station_base::set_town_cn(self.0, town_cn);
    }
    fn is_name_empty(self, _: &World<'_>) -> bool {
        base_station_base::is_name_empty(self.0)
    }
    /// `Waypoint::IsOfType`: is the "type" of waypoint the same as the given waypoint, i.e. are
    /// both a rail waypoint or are both a buoy?
    fn is_of_type(self, _: &World<'_>, obj: Self) -> bool {
        base_station_base::string_id(self.0) == base_station_base::string_id(obj.0)
    }
}
