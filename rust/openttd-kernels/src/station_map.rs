/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared `station_map.h` helpers for live map fields and remaining typed services.
use crate::bitmath_func::{gb, has_bit, sb, toggle_bit};
use crate::direction_type::{Axis, DiagDirection};
use crate::map_func::{TileFields, TileTypeAccess, World};
use crate::services::Services;
use crate::services_assert::{native_assert, native_check};
use crate::station_type::{RoadStopType, StationID, StationType};
use crate::tile_type::TileIndex;
use crate::tile_type::TileType;
use crate::track_type::{Track, TrackBits};

/// Native `StationGfx`: index of station graphics (`_station_display_datas`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct StationGfx(u8);
crate::strong_typedef_type::impl_base!(StationGfx, u8);

/// Offset for the dock water parts (`GFX_DOCK_BASE_WATER_PART`).
pub const GFX_DOCK_BASE_WATER_PART: u8 = 4;

/// `GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET`: offset for drive through parts.
pub const GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET: u8 = 4;

/// `GetStationType`: get the station type of this tile, including its native
/// tile-type assertion policy.
#[expect(
    clippy::inline_always,
    reason = "hot tile-type check and m6 bitfield accessor mirroring inline station_map.h helper"
)]
#[inline(always)]
pub(crate) fn get_station_type(m: &TileTypeAccess, tile: TileIndex) -> Option<StationType> {
    let fields = m.require_type(tile, TileType::MP_STATION)?;
    Some(get_station_type_from_fields(&fields))
}
/// `GetStationType`'s bit extraction after the caller's tile-type check.
#[inline]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetStationType's (StationType)GB(t.m6(), 3, 4) keeps the original four-bit value"
)]
fn get_station_type_from_fields(fields: &TileFields<'_>) -> StationType {
    StationType::from_underlying(gb(u32::from(fields.m6()), 3, 4) as u8)
}

/// `IsDock`: is tile `t` a dock tile?
pub(crate) fn is_dock(m: &TileTypeAccess, tile: TileIndex) -> Option<bool> {
    Some(get_station_type(m, tile)? == StationType::Dock)
}

/// `IsBuoy`: is tile `t` a buoy tile?
pub(crate) fn is_buoy(m: &TileTypeAccess, tile: TileIndex) -> Option<bool> {
    Some(get_station_type(m, tile)? == StationType::Buoy)
}

/// `IsTruckStop`: is the station at `t` a truck stop?
#[expect(
    clippy::inline_always,
    reason = "hot station-type predicate mirroring inline station_map.h helper"
)]
#[inline(always)]
pub(crate) fn is_truck_stop(m: &TileTypeAccess, tile: TileIndex) -> Option<bool> {
    Some(get_station_type(m, tile)? == StationType::Truck)
}

/// `IsBusStop`: is the station at `t` a bus stop?
#[expect(
    clippy::inline_always,
    reason = "hot station-type predicate mirroring inline station_map.h helper"
)]
#[inline(always)]
pub(crate) fn is_bus_stop(m: &TileTypeAccess, tile: TileIndex) -> Option<bool> {
    Some(get_station_type(m, tile)? == StationType::Bus)
}

/// `IsRoadWaypoint`: is the station at `t` a road waypoint?
#[expect(
    clippy::inline_always,
    reason = "hot station-type predicate mirroring inline station_map.h helper"
)]
#[inline(always)]
pub(crate) fn is_road_waypoint(m: &TileTypeAccess, tile: TileIndex) -> Option<bool> {
    Some(get_station_type(m, tile)? == StationType::RoadWaypoint)
}

/// `IsAnyRoadStop`: is the station at `t` a road station? Preserves the
/// source predicate order.
#[expect(
    clippy::inline_always,
    reason = "hot road-stop predicate mirroring inline station_map.h helper"
)]
#[inline(always)]
pub(crate) fn is_any_road_stop(m: &TileTypeAccess, tile: TileIndex) -> Option<bool> {
    m.require_type(tile, TileType::MP_STATION)?;
    Some(is_truck_stop(m, tile)? || is_bus_stop(m, tile)? || is_road_waypoint(m, tile)?)
}

/// `IsStationRoadStop`: is the station at `t` a road station?
#[inline]
pub(crate) fn is_station_road_stop(m: &TileTypeAccess, tile: TileIndex) -> Option<bool> {
    m.require_type(tile, TileType::MP_STATION)?;
    Some(is_truck_stop(m, tile)? || is_bus_stop(m, tile)?)
}

/// `IsRailWaypointTile`: is this tile a station tile and a rail waypoint?
#[expect(
    clippy::inline_always,
    reason = "thin wrapper forwarding to World::is_rail_waypoint_tile mirroring inline station_map.h helper"
)]
#[inline(always)]
pub(crate) fn is_rail_waypoint_tile(tile: TileIndex, s: &Services) -> bool {
    crate::map_func::World::new(s).is_rail_waypoint_tile(tile)
}
/// `IsRoadWaypointTile`: is this tile a station tile and a road waypoint?
#[expect(
    clippy::inline_always,
    reason = "thin wrapper forwarding to World::is_road_waypoint_tile mirroring inline station_map.h helper"
)]
#[inline(always)]
pub(crate) fn is_road_waypoint_tile(tile: TileIndex, s: &Services) -> bool {
    crate::map_func::World::new(s).is_road_waypoint_tile(tile)
}

/// `GetCustomStationSpecIndex`: the index of the custom station spec of a rail station or
/// rail waypoint tile, through the station command table `s` (#565).
#[expect(
    clippy::cast_possible_truncation,
    reason = "the binding returns the uint8_t m4 field widened to uint32_t"
)]
pub(crate) fn get_custom_station_spec_index(
    s: &crate::station_cmd::CommandServicesTable,
    t: TileIndex,
) -> u8 {
    (s.custom_rail_index)(t.base()) as u8
}
/// `GetCustomRoadStopSpecIndex`: the index of the custom road stop spec of a road stop tile,
/// through the station command table `s` (#565).
pub(crate) fn get_custom_road_stop_spec_index(
    s: &crate::station_cmd::CommandServicesTable,
    t: TileIndex,
) -> u32 {
    (s.custom_road_index)(t.base())
}

/// `GetAirportGfx`: get the station graphics of this airport tile.
/// `GetStationGfx` retains its native station assertion; translation calls
/// the Rust owner directly.
#[expect(
    clippy::inline_always,
    reason = "thin wrapper reading and translating airport m5 mirroring inline station_map.h helper"
)]
#[inline(always)]
pub(crate) fn get_airport_gfx(tile: TileIndex, s: &Services) -> StationGfx {
    let world = crate::map_func::World::new(s);
    crate::newgrf_airport::get_translated_airport_tile_id(world.get_airport_station_gfx(tile))
}

/// One tile that `IsAirportTile` (`station_map.h`) found to be an airport tile, for the
/// `GetStationIndex` and `GetAirportGfx` reads that follow it in the same body.
///
/// The proof: for a tile below the allocation's count, [`World::airport_tile`] loads the type
/// byte and `m6` once, without the native assertion, as `IsAirportTile`'s own first reads, and
/// returns `Some` fields only when the type is `MP_STATION` and `GetStationType`'s bits of `m6`
/// are `StationType::Airport`. Then the range assertion of `GetTileType` and the type
/// assertions of `GetStationType` (under `IsAirport`), `GetStationIndex` and `GetStationGfx`
/// cannot fail on this tile while the proof holds, so each read is one field-sized load
/// (`m2`, `m5`) at its observation point. `None` fields (an out-of-range tile, or a fixture's
/// empty backend) prove nothing: each read then calls the asserting accessor, so the native
/// handler sees every assertion the original makes, in its order.
///
/// The proof ends at any write to the tile's type or `m6` and at any call not shown to leave
/// them. Its users are `station_base::airport_tile_of`, whose window holds only the
/// `GetStationIndex` comparison, and `TriggerAirportAnimation` and `GetAirportTileIDAtOffset`
/// (`newgrf_airport.rs`), whose windows add only the gfx load: no call lies in any of them.
#[derive(Clone, Copy)]
pub(crate) struct AirportTile<'w> {
    world: &'w World<'w>,
    tile: TileIndex,
    fields: Option<TileFields<'w>>,
}
impl AirportTile<'_> {
    /// `GetStationIndex`: get `StationID` from the tile.
    #[inline]
    pub(crate) fn station_index(self) -> StationID {
        match self.fields {
            Some(fields) => StationID::from_base(fields.m2()),
            None => self.world.get_station_index(self.tile),
        }
    }
    /// The map half of `GetAirportGfx`: `assert(IsAirport(t))`, then `GetStationGfx`. The
    /// caller translates it.
    #[inline]
    pub(crate) fn station_gfx(self) -> StationGfx {
        match self.fields {
            Some(fields) => StationGfx(fields.m5()),
            None => self.world.get_airport_station_gfx(self.tile),
        }
    }
}

/// `Station::GetByTile`: get the station belonging to a specific tile,
/// retaining its valid-station-or-null lookup. Callers that need the
/// `BaseStation` convert the returned `Station *` themselves.
#[expect(
    clippy::inline_always,
    reason = "thin single-call table dispatch mirroring Station::GetByTile"
)]
#[inline(always)]
pub(crate) fn station_get_by_tile(
    tile: TileIndex,
    s: &crate::newgrf_airport::Services,
) -> *mut crate::station::Station {
    (s.by_tile)(tile.base())
}
/// Original `IsHangar` (`station_cmd.cpp`): check whether the given tile is a
/// hangar, retaining its assertion and airport gate before lookup.
#[expect(
    clippy::inline_always,
    reason = "thin wrapper forwarding to is_hangar_in mirroring IsHangar"
)]
#[inline(always)]
pub(crate) fn is_hangar(tile: TileIndex, s: &crate::newgrf_airport::Services) -> bool {
    is_hangar_in(&crate::map_func::World::new(s.shared()), tile, s)
}
/// [`is_hangar`] over an entry's `World`: the assertion and `IsAirport` read the tile in
/// place, in the original's order.
#[expect(unsafe_code, reason = "reads the airport's spec in place")]
#[inline]
pub(crate) fn is_hangar_in(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    s: &crate::newgrf_airport::Services,
) -> bool {
    native_assert!(world.assertions() => world.kind(tile) == TileType::MP_STATION);
    // If the tile isn't an airport there's no chance it's a hangar.
    if !world.is_airport(tile) {
        return false;
    }
    let st = station_get_by_tile(tile, s).cast();
    let (airport, spec) = crate::station_base::AirportHangars::of_station(st, s);
    // SAFETY: A slot of the static array or the dummy constant, which no call below changes.
    let r#as = unsafe { &*spec };
    // SAFETY: `depots` views a constant table.
    for depot in unsafe { r#as.depots.as_slice() } {
        if airport.get_rotated_tile_from_offset(depot.ti, r#as) == tile {
            return true;
        }
    }
    false
}
/// Original `IsHangarTile`: is tile `t` a hangar tile? Includes its
/// non-station early return.
#[expect(
    clippy::inline_always,
    reason = "thin wrapper forwarding to is_hangar_tile_in mirroring IsHangarTile"
)]
#[inline(always)]
pub(crate) fn is_hangar_tile(t: TileIndex, s: &crate::newgrf_airport::Services) -> bool {
    is_hangar_tile_in(&crate::map_func::World::new(s.shared()), t, s)
}
/// [`is_hangar_tile`] over an entry's `World`.
#[inline]
pub(crate) fn is_hangar_tile_in(
    world: &crate::map_func::World<'_>,
    t: TileIndex,
    s: &crate::newgrf_airport::Services,
) -> bool {
    world.kind(t) == TileType::MP_STATION && is_hangar_in(world, t, s)
}

/// The `assert(IsRoadWaypointTile(t))` precondition of the road waypoint
/// accessors.
fn require_road_waypoint(m: &crate::map_func::TileTypeAccess, tile: TileIndex) -> Option<()> {
    m.available(tile)?;
    if m.assertions() {
        native_check!(in m, m.read(tile) == TileType::MP_STATION && is_road_waypoint(m, tile)?)?;
    }
    Some(())
}
/// `IsRoadWaypointOnSnowOrDesert`: check if a road waypoint tile has
/// snow/desert.
pub(crate) fn is_road_waypoint_on_snow_or_desert(
    m: &crate::map_func::TileTypeAccess,
    tile: TileIndex,
) -> Option<bool> {
    require_road_waypoint(m, tile)?;
    Some(has_bit(m.m8(tile)?, 15))
}
/// `ToggleRoadWaypointOnSnowOrDesert`: toggle the snow/desert state of a road
/// waypoint tile.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ToggleBit stores back into the original uint16_t m8"
)]
pub(crate) fn toggle_road_waypoint_on_snow_or_desert(
    m: &crate::map_func::TileTypeAccess,
    tile: TileIndex,
) -> Option<()> {
    require_road_waypoint(m, tile)?;
    let mut value = u32::from(m.m8(tile)?);
    toggle_bit(&mut value, 15);
    m.set_m8(tile, value as u16)
}
/// `GetRoadWaypointRoadside`: get the decorations of a road waypoint.
#[expect(
    clippy::cast_possible_truncation,
    reason = "GB returns the original two-bit Roadside value"
)]
pub(crate) fn get_road_waypoint_roadside(
    m: &crate::map_func::TileTypeAccess,
    tile: TileIndex,
) -> Option<crate::road_map::Roadside> {
    require_road_waypoint(m, tile)?;
    Some(crate::road_map::Roadside::from_underlying(
        gb(u32::from(m.m3(tile)?), 2, 2) as u8,
    ))
}
/// `SetRoadWaypointRoadside`: set the decorations of a road waypoint.
#[expect(
    clippy::cast_possible_truncation,
    reason = "SB stores back into the original uint8_t m3"
)]
pub(crate) fn set_road_waypoint_roadside(
    m: &crate::map_func::TileTypeAccess,
    tile: TileIndex,
    rs: crate::road_map::Roadside,
) -> Option<()> {
    require_road_waypoint(m, tile)?;
    let mut bits = u32::from(m.m3(tile)?);
    sb(&mut bits, 2, 2, u32::from(rs.to_underlying()));
    m.set_m3(tile, bits as u8)
}

impl crate::map_func::World<'_> {
    /// `GetStationType`: get the station type of this tile. Keeps its tile-type assertion.
    #[inline]
    pub(crate) fn get_station_type(&self, t: TileIndex) -> StationType {
        self.asserted(move |m| get_station_type(m, t))
    }
    /// `IsRailStationTile`: is this tile a station tile and a rail station?
    #[expect(
        clippy::inline_always,
        reason = "hot station-tile predicate mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn is_rail_station_tile(&self, t: TileIndex) -> bool {
        self.kind(t) == TileType::MP_STATION
            && get_station_type(&self.types, t).expect("station tile") == StationType::Rail
    }
    /// `IsRailStation`: is this station tile a rail station? Keeps
    /// `GetStationType`'s tile-type assertion.
    pub(crate) fn is_rail_station(&self, t: TileIndex) -> bool {
        self.asserted(move |m| get_station_type(m, t)) == StationType::Rail
    }
    /// `IsRailWaypoint`: is this station tile a rail waypoint? Keeps
    /// `GetStationType`'s tile-type assertion.
    pub(crate) fn is_rail_waypoint(&self, t: TileIndex) -> bool {
        self.asserted(move |m| get_station_type(m, t)) == StationType::RailWaypoint
    }
    /// `IsRoadWaypoint`: is the station at `t` a road waypoint? Keeps `GetStationType`'s
    /// tile-type assertion.
    pub(crate) fn is_road_waypoint(&self, t: TileIndex) -> bool {
        self.asserted(move |m| is_road_waypoint(m, t))
    }
    /// `HasStationRail`: has this station tile a rail? In other words, is this
    /// station tile a rail station or rail waypoint? Each test keeps
    /// `GetStationType`'s tile-type assertion.
    pub(crate) fn has_station_rail(&self, t: TileIndex) -> bool {
        self.is_rail_station(t) || self.is_rail_waypoint(t)
    }
    /// `IsBuoy`, with `GetStationType`'s tile-type assertion.
    pub(crate) fn is_buoy(&self, t: TileIndex) -> bool {
        self.asserted(move |m| is_buoy(m, t))
    }
    /// `IsBuoyTile`: is tile `t` a buoy tile?
    pub(crate) fn is_buoy_tile(&self, t: TileIndex) -> bool {
        self.kind(t) == TileType::MP_STATION && self.is_buoy(t)
    }
    /// `IsAirport`: is this station tile an airport? Keeps `GetStationType`'s
    /// tile-type assertion.
    pub(crate) fn is_airport(&self, t: TileIndex) -> bool {
        self.asserted(move |m| get_station_type(m, t)) == StationType::Airport
    }
    /// `IsAirportTile`: is this tile a station tile and an airport tile?
    pub(crate) fn is_airport_tile(&self, t: TileIndex) -> bool {
        self.airport_tile(t).is_some()
    }
    /// `IsAirportTile`, with the tile's proof for the reads that follow it ([`AirportTile`]).
    /// A tile inside the allocation is read once without the native assertion; any other
    /// tile takes `IsTileType` and the asserting `IsAirport`.
    #[inline]
    pub(crate) fn airport_tile(&self, t: TileIndex) -> Option<AirportTile<'_>> {
        if t < self.types.count() {
            let fields = self.types.fields(t)?;
            return (crate::tile_map::get_tile_type_from_fields(&fields) == TileType::MP_STATION
                && get_station_type_from_fields(&fields) == StationType::Airport)
                .then_some(AirportTile {
                    world: self,
                    tile: t,
                    fields: Some(fields),
                });
        }
        (self.kind(t) == TileType::MP_STATION && self.is_airport(t)).then_some(AirportTile {
            world: self,
            tile: t,
            fields: None,
        })
    }
    /// The map half of `GetAirportGfx` (`station_map.h`): `assert(IsAirport(t))`, then
    /// `GetStationGfx`, before the translation.
    #[inline]
    pub(crate) fn get_airport_station_gfx(&self, t: TileIndex) -> StationGfx {
        native_assert!(self.assertions() => self.is_airport(t));
        self.get_station_gfx(t)
    }
    /// `IsOilRig`: is tile `t` part of an oilrig? Keeps `GetStationType`'s
    /// tile-type assertion.
    pub(crate) fn is_oil_rig(&self, t: TileIndex) -> bool {
        self.asserted(move |m| get_station_type(m, t)) == StationType::Oilrig
    }
    /// `IsDock`, with `GetStationType`'s tile-type assertion.
    pub(crate) fn is_dock(&self, t: TileIndex) -> bool {
        self.asserted(move |m| is_dock(m, t))
    }
    /// `IsDockTile`: is tile `t` a dock tile?
    pub(crate) fn is_dock_tile(&self, t: TileIndex) -> bool {
        self.kind(t) == TileType::MP_STATION && self.is_dock(t)
    }
    /// `GetDockDirection`: get the direction of a dock.
    pub(crate) fn get_dock_direction(&self, t: TileIndex) -> DiagDirection {
        let gfx = self.get_station_gfx(t);
        native_assert!(self.assertions() => self.is_dock(t) && gfx.0 < GFX_DOCK_BASE_WATER_PART);
        DiagDirection::from_underlying(gfx.0)
    }
    /// `IsDockWaterPart`: check whether a dock tile is the tile on water.
    pub(crate) fn is_dock_water_part(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_dock_tile(t));
        let gfx = self.get_station_gfx(t);
        gfx.0 >= GFX_DOCK_BASE_WATER_PART
    }
    /// `IsAnyRoadStopTile`: is tile `t` a road stop station?
    pub(crate) fn is_any_road_stop_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_STATION) && self.asserted(move |m| is_any_road_stop(m, t))
    }
    /// `GetRailStationTrack`: get the rail track of a rail station tile.
    pub(crate) fn get_rail_station_track(&self, t: TileIndex) -> Track {
        let axis = self.get_rail_station_axis(t);
        crate::track_func::axis_to_track(axis)
    }
    /// `IsDriveThroughStopTile`: is tile `t` a drive through road stop
    /// station or waypoint?
    pub(crate) fn is_drive_through_stop_tile(&self, t: TileIndex) -> bool {
        self.kind(t) == TileType::MP_STATION
            && is_any_road_stop(&self.types, t).expect("station tile")
            && self.get_station_gfx(t).0 >= GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET
    }
    /// `GetDriveThroughStopAxis`: gets the axis of the drive through stop.
    pub(crate) fn get_drive_through_stop_axis(&self, t: TileIndex) -> Axis {
        native_assert!(self.assertions() => self.is_drive_through_stop_tile(t));
        Axis::from_underlying(
            self.get_station_gfx(t)
                .0
                .wrapping_sub(GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET),
        )
    }
    /// `GetRoadStopType`: get the road stop type of this tile.
    pub(crate) fn get_road_stop_type(&self, t: TileIndex) -> RoadStopType {
        let station_type = || self.asserted(move |m| get_station_type(m, t));
        native_assert!(self.assertions() => station_type() == StationType::Truck || station_type() == StationType::Bus);
        if station_type() == StationType::Truck {
            RoadStopType::Truck
        } else {
            RoadStopType::Bus
        }
    }
    /// `IsRailWaypointTile`: is this tile a station tile and a rail waypoint?
    pub(crate) fn is_rail_waypoint_tile(&self, t: TileIndex) -> bool {
        self.kind(t) == TileType::MP_STATION
            && get_station_type(&self.types, t).expect("station tile") == StationType::RailWaypoint
    }
    /// `IsRoadWaypointTile`: is this tile a station tile and a road waypoint?
    pub(crate) fn is_road_waypoint_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_STATION) && self.asserted(move |m| is_road_waypoint(m, t))
    }
    /// `HasStationTileRail`: is this a station tile with rail, a rail station
    /// or rail waypoint?
    #[expect(
        clippy::inline_always,
        reason = "hot station-tile predicate mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn has_station_tile_rail(&self, t: TileIndex) -> bool {
        self.kind(t) == TileType::MP_STATION
            && matches!(
                get_station_type(&self.types, t).expect("station tile"),
                StationType::Rail | StationType::RailWaypoint
            )
    }
    /// `IsStationRoadStopTile`: is tile `t` a road stop station?
    #[expect(
        clippy::inline_always,
        reason = "hot station-tile predicate mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn is_station_road_stop_tile(&self, t: TileIndex) -> bool {
        self.kind(t) == TileType::MP_STATION
            && matches!(
                get_station_type(&self.types, t).expect("station tile"),
                StationType::Truck | StationType::Bus
            )
    }
    /// `IsBayRoadStopTile`: is tile `t` a bay (non-drive through) road stop
    /// station?
    #[expect(
        clippy::inline_always,
        reason = "hot road-stop tile predicate mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn is_bay_road_stop_tile(&self, t: TileIndex) -> bool {
        self.is_station_road_stop_tile(t)
            && self.get_station_gfx(t).0 < GFX_TRUCK_BUS_DRIVETHROUGH_OFFSET
    }
    /// `GetBayRoadStopDir`: gets the direction the bay road stop entrance
    /// points towards.
    #[expect(
        clippy::inline_always,
        reason = "hot m5 direction accessor mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn get_bay_road_stop_dir(&self, t: TileIndex) -> DiagDirection {
        native_assert!(self.assertions() => self.is_bay_road_stop_tile(t));
        DiagDirection::from_underlying(self.get_station_gfx(t).0)
    }
    /// `GetStationGfx`: get the station graphics of this tile.
    #[expect(
        clippy::inline_always,
        reason = "hot m5 graphics accessor mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn get_station_gfx(&self, t: TileIndex) -> StationGfx {
        native_assert!(self.assertions() => self.kind(t) == TileType::MP_STATION);
        StationGfx(Self::byte(self.types.m5(t)))
    }
    /// `SetStationGfx`: set the station graphics of this tile.
    #[inline]
    pub(crate) fn set_station_gfx(&self, t: TileIndex, gfx: StationGfx) {
        native_assert!(self.assertions() => self.kind(t) == TileType::MP_STATION);
        let _ = self.types.set_m5(t, gfx.0);
    }
    /// `GetStationIndex`: get `StationID` from a tile.
    #[expect(
        clippy::inline_always,
        reason = "hot m2 station-ID accessor mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn get_station_index(&self, t: TileIndex) -> StationID {
        native_assert!(self.assertions() => self.kind(t) == TileType::MP_STATION);
        StationID::from_base(Self::word(self.types.m2(t)))
    }
    /// `IsStationTileBlocked`: is tile `t` a blocked tile?
    #[expect(
        clippy::inline_always,
        reason = "hot m3 bit accessor mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn is_station_tile_blocked(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.has_station_rail(t));
        has_bit(Self::byte(self.types.m3(t)), 0)
    }
    /// `GetRailStationAxis`: get the rail direction of a rail station.
    #[expect(
        clippy::inline_always,
        reason = "hot m5 bit accessor mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn get_rail_station_axis(&self, t: TileIndex) -> Axis {
        native_assert!(self.assertions() => self.has_station_rail(t));
        if has_bit(self.get_station_gfx(t).0, 0) {
            Axis::AXIS_Y
        } else {
            Axis::AXIS_X
        }
    }
    /// `GetRailStationTrackBits`: get the trackbits of a rail station tile.
    pub(crate) fn get_rail_station_track_bits(&self, t: TileIndex) -> TrackBits {
        crate::track_func::axis_to_track_bits(self.get_rail_station_axis(t))
    }
    /// `HasStationReservation`: get the reservation state of the rail station.
    #[expect(
        clippy::inline_always,
        reason = "hot m6 bit accessor mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn has_station_reservation(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.has_station_rail(t));
        has_bit(Self::byte(self.types.m6(t)), 2)
    }
    /// `SetRailStationReservation`: set the reservation state of the rail station. Requires
    /// `HasStationRail(t)`.
    pub(crate) fn set_rail_station_reservation(&self, t: TileIndex, b: bool) {
        native_assert!(self.assertions() => self.has_station_rail(t));
        let mut m6 = Self::byte(self.types.m6(t));
        crate::bitmath_func::assign_bit8(&mut m6, 2, b);
        let _ = self.types.set_m6(t, m6);
    }
    /// `GetStationReservationTrackBits`: get the reserved track bits for a waypoint. Requires
    /// `HasStationRail(t)`.
    pub(crate) fn get_station_reservation_track_bits(&self, t: TileIndex) -> TrackBits {
        if self.has_station_reservation(t) {
            self.get_rail_station_track_bits(t)
        } else {
            TrackBits::TRACK_BIT_NONE
        }
    }
    /// `IsCompatibleTrainStationTile`: check if `test_tile` is a valid
    /// continuation to the rail station tile `station_tile`: it is a rail
    /// station tile with a compatible railtype, tracks in the same direction,
    /// the same station, and not blocked.
    #[expect(
        clippy::inline_always,
        reason = "hot rail-station continuation check mirroring inline station_map.h helper"
    )]
    #[inline(always)]
    pub(crate) fn is_compatible_train_station_tile(
        &self,
        test_tile: TileIndex,
        station_tile: TileIndex,
    ) -> bool {
        native_assert!(self.assertions() => self.is_rail_station_tile(station_tile));
        self.is_rail_station_tile(test_tile)
            && !self.is_station_tile_blocked(test_tile)
            && crate::rail::is_compatible_rail(
                self.shared,
                self.get_rail_type(test_tile),
                self.get_rail_type(station_tile),
            )
            && self.get_rail_station_axis(test_tile) == self.get_rail_station_axis(station_tile)
            && self.get_station_index(test_tile) == self.get_station_index(station_tile)
    }
}

#[cfg(test)]
mod tests {
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::station_type::StationType;
    use crate::tile_type::{TileIndex, TileType};
    use crate::track_type::TrackBits;

    /// The failed native assertions since the last call, each as the `false` it failed on.
    fn take_checks() -> Vec<bool> {
        vec![false; crate::services_assert::take_failure_count()]
    }

    /// A shared table over a four-tile map whose native assertion records: tiles 0 and 1 are
    /// rail station tiles of axis X and Y, tile 2 a rail waypoint of axis X with every other
    /// m6 bit set, tile 3 a bus stop.
    fn map() -> &'static crate::services::Services {
        let gfx = [0, 1, 0, 0];
        let types = [
            StationType::Rail,
            StationType::Rail,
            StationType::RailWaypoint,
            StationType::Bus,
        ];
        let base: Box<[BaseTileLayout]> = (0..4)
            .map(|i| BaseTileLayout {
                r#type: TileType::MP_STATION.to_underlying() << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: gfx[i],
            })
            .collect();
        let extended: Box<[ExtendedTileLayout]> = (0..4)
            .map(|i| ExtendedTileLayout {
                m6: (types[i].to_underlying() << 3) | if i == 2 { 0x83 } else { 0 },
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: Box::into_raw(base).cast::<BaseTileLayout>(),
                extended: Box::into_raw(extended).cast::<ExtendedTileLayout>(),
                count: 4,
                assertions: true,
            },
            1,
        );
        Box::leak(Box::new(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            movement: Box::leak(Box::new(crate::movement::MovementServices {
                ..crate::test_tables::MOVEMENT
            })),
            ..crate::test_tables::SHARED
        }))
    }

    /// `SetRailStationReservation` stores m6 bit 2 in place and leaves the other bits;
    /// `GetStationReservationTrackBits` then reads the station's axis as track bits, or
    /// `TRACK_BIT_NONE` without the reservation. Both assert `HasStationRail(t)`.
    #[test]
    fn rail_station_reservation_is_m6_bit_2_and_reads_back_as_the_axis_track() {
        if crate::services_assert::isolate_test_record(
            "station_map::tests::rail_station_reservation_is_m6_bit_2_and_reads_back_as_the_axis_track",
        ) {
            return;
        }
        let world = World::new(map());
        take_checks();
        for (tile, track) in [
            (0, TrackBits::TRACK_BIT_X),
            (1, TrackBits::TRACK_BIT_Y),
            (2, TrackBits::TRACK_BIT_X),
        ] {
            let t = TileIndex::from_base(tile);
            let m6 = world.types.m6(t).unwrap();
            assert_eq!(
                world.get_station_reservation_track_bits(t),
                TrackBits::TRACK_BIT_NONE
            );
            world.set_rail_station_reservation(t, true);
            assert_eq!(world.types.m6(t), Some(m6 | 0x04), "tile {tile}");
            assert_eq!(
                world.get_station_reservation_track_bits(t),
                track,
                "tile {tile}"
            );
            world.set_rail_station_reservation(t, false);
            assert_eq!(world.types.m6(t), Some(m6), "tile {tile}");
        }
        assert!(take_checks().iter().all(|&ok| ok));
        // Tile 3 is a bus stop: the setter's precondition fails once and it still stores the
        // bit, as the release build's `AssignBit` does. The reader then fails
        // `HasStationReservation`'s precondition, reads the stored bit and fails
        // `GetRailStationAxis`'s.
        world.set_rail_station_reservation(TileIndex::from_base(3), true);
        assert_eq!(take_checks().iter().filter(|&&ok| !ok).count(), 1);
        let _ = world.get_station_reservation_track_bits(TileIndex::from_base(3));
        assert_eq!(take_checks().iter().filter(|&&ok| !ok).count(), 2);
    }
}
