/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Map accessors for roads (`road_map.h`), as `World` methods over the shared map descriptor.
//!
//! Each reader reads its field in place at the original's observation point and keeps the
//! original's assertions: one on a value is `World::check`, one whose condition reads the
//! map is `World::assert_with`, so that the read runs only where the native build asserts.
//! A reader whose precondition the native test fixtures probe keeps its body as a function
//! over `TileTypeAccess`, where `None` is a failed precondition, and its method runs that body
//! through `World::asserted`. The tile builders and the setters write in place.
use crate::bitmath_func::{gb_u8, has_bit, sb_u8, toggle_bit8};
use crate::company_type::{CompanyID, Owner};
use crate::depot_type::DepotID;
use crate::direction_func::{diag_dir_to_axis, other_axis, reverse_diag_dir};
use crate::direction_type::{Axis, DiagDirection};
use crate::map_func::{TileTypeAccess, World};
use crate::rail_type::RailType;
use crate::road_func::{axis_to_road_bits, diag_dir_to_road_bits};
use crate::road_type::{DisallowedRoadDirections, RoadBits, RoadTramType, RoadType, RoadTypes};
use crate::services_assert::{native_assert, native_check};
use crate::tile_type::{TileIndex, TileType};
use crate::town_type::TownID;
use crate::track_func::{axis_to_track, axis_to_track_bits};
use crate::track_type::{Track, TrackBits};
use crate::transport_type::TransportType;

/// `GetRoadTileType`'s bits of `m5`, shared by the asserting readers and the proofs.
#[inline]
fn road_tile_type_of(m5: u8) -> RoadTileType {
    RoadTileType(gb_u8(m5, 6, 2))
}

/// `GetRoadBits`' bits of `m5` (`RTT_ROAD`) or `m3` (`RTT_TRAM`).
#[inline]
fn road_bits_of(field: u8) -> RoadBits {
    RoadBits::from_underlying(gb_u8(field, 0, 4))
}

/// `GetRoadTypeRoad`'s bits of `m4`.
#[inline]
fn road_type_road_of(m4: u8) -> RoadType {
    RoadType::from_underlying(gb_u8(m4, 0, 6))
}

/// `GetRoadOwner`'s `RTT_ROAD` bits of `m1` (a normal road) or `m7` (any other road tile).
#[inline]
fn road_owner_of(field: u8) -> Owner {
    CompanyID::from_base(gb_u8(field, 0, 5))
}

/// The different types of road tiles.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RoadTileType(u8);
crate::enum_type::impl_underlying!(RoadTileType, u8; to_underlying);

#[expect(
    non_upper_case_globals,
    reason = "mirrors the original OpenTTD RoadTileType enumerator names"
)]
impl RoadTileType {
    /// Normal road
    pub const Normal: Self = Self(0);
    /// Level crossing
    pub const Crossing: Self = Self(1);
    /// Depot (one entrance)
    pub const Depot: Self = Self(2);
}

/// The possible road side decorations.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Roadside(u8);
crate::enum_type::impl_underlying!(Roadside, u8);

#[expect(
    non_upper_case_globals,
    reason = "mirrors the original OpenTTD Roadside enumerator names"
)]
impl Roadside {
    /// Road on barren land
    pub const Barren: Self = Self(0);
    /// Road on grass
    pub const Grass: Self = Self(1);
    /// Road with paved sidewalks
    pub const Paved: Self = Self(2);
    /// Road with street lights on paved sidewalks
    pub const StreetLights: Self = Self(3);
    /* 4 is unused for historical reasons */
    /// Road with trees on paved sidewalks
    pub const Trees: Self = Self(5);
    /// Road on grass with road works
    pub const GrassRoadWorks: Self = Self(6);
    /// Road with sidewalks and road works
    pub const PavedRoadWorks: Self = Self(7);
}

/// `GetRoadTileType`: get the type of the road tile. Requires `IsTileType(t, MP_ROAD)`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn get_road_tile_type(m: &TileTypeAccess, t: TileIndex) -> Option<RoadTileType> {
    let fields = m.require_type(t, TileType::MP_ROAD)?;
    Some(road_tile_type_of(fields.m5()))
}

/// `IsNormalRoad`: return whether a tile is a normal road. Requires
/// `IsTileType(t, MP_ROAD)`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn is_normal_road(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    Some(get_road_tile_type(m, t)? == RoadTileType::Normal)
}

/// `IsNormalRoad`'s bits of `m5`, for a tile whose caller has shown it below the allocation's
/// count and of type `MP_ROAD`, where `GetRoadTileType`'s assertions cannot fail.
#[inline]
pub(crate) fn is_normal_road_from_fields(fields: &crate::map_func::TileFields<'_>) -> bool {
    road_tile_type_of(fields.m5()) == RoadTileType::Normal
}

/// `GetAllRoadBits`' loads (`GetRoadBits` of `RTT_ROAD` from `m5`, then of `RTT_TRAM` from
/// `m3`), for a tile whose caller has shown it below the allocation's count and a normal road,
/// where `GetRoadBits`' `assert(IsNormalRoad(t))` cannot fail.
#[inline]
pub(crate) fn get_all_road_bits_from_fields(fields: &crate::map_func::TileFields<'_>) -> RoadBits {
    road_bits_of(fields.m5()) | road_bits_of(fields.m3())
}

/// `assert(IsNormalRoad(t))`, the precondition of `GetRoadBits` and
/// `GetDisallowedRoadDirections`, evaluated only where the native build asserts.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn require_normal_road(m: &TileTypeAccess, t: TileIndex) -> Option<()> {
    m.available(t)?;
    if m.assertions() {
        native_check!(in m, is_normal_road(m, t)?)?;
    }
    Some(())
}

/// `GetRoadBits`: get the present road bits for a specific road type. Requires
/// `IsNormalRoad(t)`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_road_bits(
    m: &TileTypeAccess,
    t: TileIndex,
    rtt: RoadTramType,
) -> Option<RoadBits> {
    require_normal_road(m, t)?;
    if rtt == RoadTramType::RTT_TRAM {
        return Some(road_bits_of(m.m3(t)?));
    }
    Some(road_bits_of(m.m5(t)?))
}

/// `GetDisallowedRoadDirections`: gets the disallowed directions. Requires `IsNormalRoad(t)`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn get_disallowed_road_directions(
    m: &TileTypeAccess,
    t: TileIndex,
) -> Option<DisallowedRoadDirections> {
    require_normal_road(m, t)?;
    Some(DisallowedRoadDirections::from_underlying(gb_u8(
        m.m5(t)?,
        4,
        2,
    )))
}

/// `MayHaveRoad` (`road.cpp`): return whether a tile type may have road on it, by its tile
/// type and, for stations and tunnels or bridges, its kind.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn may_have_road(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    Some(match crate::tile_map::get_tile_type(m, t)? {
        TileType::MP_ROAD => true,
        TileType::MP_STATION => crate::station_map::is_any_road_stop(m, t)?,
        TileType::MP_TUNNELBRIDGE => {
            crate::tunnelbridge_map::get_tunnel_bridge_transport_type(m, t)?
                == crate::transport_type::TransportType::TRANSPORT_ROAD
        }
        _ => false,
    })
}

/// `MayHaveRoad`, as the precondition of the road type and owner readers.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn require_may_have_road(m: &TileTypeAccess, t: TileIndex) -> Option<()> {
    m.available(t)?;
    if m.assertions() {
        native_check!(in m, may_have_road(m, t)?)?;
    }
    Some(())
}

/// `GetRoadTypeRoad`. Requires `MayHaveRoad(t)`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn get_road_type_road(m: &TileTypeAccess, t: TileIndex) -> Option<RoadType> {
    require_may_have_road(m, t)?;
    Some(road_type_road_of(m.m4(t)?))
}

/// `GetRoadTypeTram`. Requires `MayHaveRoad(t)`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
#[expect(
    clippy::cast_possible_truncation,
    reason = "GetRoadTypeTram's (RoadType) cast of the six-bit field of m8"
)]
fn get_road_type_tram(m: &TileTypeAccess, t: TileIndex) -> Option<RoadType> {
    require_may_have_road(m, t)?;
    Some(RoadType::from_underlying(
        crate::bitmath_func::gb(u32::from(m.m8(t)?), 6, 6) as u8,
    ))
}

/// `GetRoadType`.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn get_road_type(m: &TileTypeAccess, t: TileIndex, rtt: RoadTramType) -> Option<RoadType> {
    if rtt == RoadTramType::RTT_TRAM {
        get_road_type_tram(m, t)
    } else {
        get_road_type_road(m, t)
    }
}

/// `HasTileRoadType`: check if a tile has a road or a tram road type.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
pub(crate) fn has_tile_road_type(
    m: &TileTypeAccess,
    t: TileIndex,
    rtt: RoadTramType,
) -> Option<bool> {
    Some(get_road_type(m, t, rtt)? != RoadType::INVALID_ROADTYPE)
}

/// `HasTownOwnedRoad` for a tile no proof covers, kept out of line so the proof's caller
/// stays a compare and its loads.
#[cold]
#[inline(never)]
fn has_town_owned_road_asserted(world: &World<'_>, t: TileIndex) -> bool {
    world.has_tile_road_type(t, RoadTramType::RTT_ROAD)
        && world.is_road_owner(t, RoadTramType::RTT_ROAD, Owner::OWNER_TOWN)
}

impl World<'_> {
    /// `GetRoadTileType`: get the type of the road tile. Requires `IsTileType(t, MP_ROAD)`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn get_road_tile_type(&self, t: TileIndex) -> RoadTileType {
        self.asserted(move |m| get_road_tile_type(m, t))
    }

    /// `IsNormalRoad`: return whether a tile is a normal road. Requires
    /// `IsTileType(t, MP_ROAD)`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn is_normal_road(&self, t: TileIndex) -> bool {
        self.asserted(move |m| is_normal_road(m, t))
    }

    /// `IsNormalRoadTile`: return whether a tile is a normal road tile.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn is_normal_road_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_ROAD) && self.is_normal_road(t)
    }

    /// `IsLevelCrossing`: return whether a tile is a level crossing. Requires
    /// `IsTileType(t, MP_ROAD)`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn is_level_crossing(&self, t: TileIndex) -> bool {
        self.get_road_tile_type(t) == RoadTileType::Crossing
    }

    /// `IsLevelCrossingTile`: return whether a tile is a level crossing tile.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn is_level_crossing_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_ROAD) && self.is_level_crossing(t)
    }

    /// `IsRoadDepot`: return whether a tile is a road depot. Requires
    /// `IsTileType(t, MP_ROAD)`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn is_road_depot(&self, t: TileIndex) -> bool {
        self.get_road_tile_type(t) == RoadTileType::Depot
    }

    /// `IsRoadDepotTile`: return whether a tile is a road depot tile.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn is_road_depot_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_ROAD) && self.is_road_depot(t)
    }

    /// `GetRoadBits`: get the present road bits for a specific road type. Requires
    /// `IsNormalRoad(t)`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn get_road_bits(&self, t: TileIndex, rtt: RoadTramType) -> RoadBits {
        self.asserted(move |m| get_road_bits(m, t, rtt))
    }

    /// `GetAllRoadBits`: get all set `RoadBits` on the given tile.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn get_all_road_bits(&self, tile: TileIndex) -> RoadBits {
        self.get_road_bits(tile, RoadTramType::RTT_ROAD)
            | self.get_road_bits(tile, RoadTramType::RTT_TRAM)
    }

    /// `GetRoadTypeRoad`. Requires `MayHaveRoad(t)`.
    #[inline]
    pub(crate) fn get_road_type_road(&self, t: TileIndex) -> RoadType {
        self.asserted(move |m| get_road_type_road(m, t))
    }

    /// `GetRoadTypeTram`. Requires `MayHaveRoad(t)`.
    #[inline]
    pub(crate) fn get_road_type_tram(&self, t: TileIndex) -> RoadType {
        self.asserted(move |m| get_road_type_tram(m, t))
    }

    /// `HasRoadTypeTram`.
    #[inline]
    pub(crate) fn has_road_type_tram(&self, t: TileIndex) -> bool {
        self.get_road_type_tram(t) != RoadType::INVALID_ROADTYPE
    }

    /// `GetRoadType`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn get_road_type(&self, t: TileIndex, rtt: RoadTramType) -> RoadType {
        self.asserted(move |m| get_road_type(m, t, rtt))
    }

    /// `MayHaveRoad` (`road.cpp`): return whether a tile type may have road on it.
    #[inline]
    pub(crate) fn may_have_road(&self, t: TileIndex) -> bool {
        self.asserted(move |m| may_have_road(m, t))
    }

    /// `GetPresentRoadTypes`: get the present road types of a tile.
    #[inline]
    pub(crate) fn get_present_road_types(&self, t: TileIndex) -> RoadTypes {
        let mut result = RoadTypes::EMPTY;
        if self.may_have_road(t) {
            if self.get_road_type_road(t) != RoadType::INVALID_ROADTYPE {
                result = result.set(self.get_road_type_road(t), true);
            }
            if self.get_road_type_tram(t) != RoadType::INVALID_ROADTYPE {
                result = result.set(self.get_road_type_tram(t), true);
            }
        }
        result
    }

    /// `HasTileRoadType`: check if a tile has a road or a tram road type.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn has_tile_road_type(&self, t: TileIndex, rtt: RoadTramType) -> bool {
        self.asserted(move |m| has_tile_road_type(m, t, rtt))
    }

    /// `HasTileAnyRoadType`: check if a tile has one of the specified road types.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn has_tile_any_road_type(&self, t: TileIndex, rts: RoadTypes) -> bool {
        if !self.may_have_road(t) {
            return false;
        }
        self.get_present_road_types(t).any(rts)
    }

    /// `GetRoadOwner`: get the owner of a specific road type.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn get_road_owner(&self, t: TileIndex, rtt: RoadTramType) -> Owner {
        native_assert!(self.assertions() => self.may_have_road(t));
        if rtt == RoadTramType::RTT_ROAD {
            let field = if self.is_normal_road_tile(t) {
                Self::byte(self.types.m1(t))
            } else {
                Self::byte(self.types.m7(t))
            };
            return road_owner_of(field);
        }

        /* Trams don't need OWNER_TOWN, and remapping OWNER_NONE
         * to OWNER_TOWN makes it use one bit less */
        let o = CompanyID::from_base(gb_u8(Self::byte(self.types.m3(t)), 4, 4));
        if o == Owner::OWNER_TOWN {
            Owner::OWNER_NONE
        } else {
            o
        }
    }

    /// `IsRoadOwner`: check if a specific road type is owned by an owner. Requires
    /// `HasTileRoadType(t, rtt)`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn is_road_owner(&self, t: TileIndex, rtt: RoadTramType, o: Owner) -> bool {
        native_assert!(self.assertions() => self.has_tile_road_type(t, rtt));
        self.get_road_owner(t, rtt) == o
    }

    /// `HasTownOwnedRoad`: checks if given tile has town owned road. Requires
    /// `IsTileType(t, MP_ROAD)`.
    ///
    /// The proof: for a tile below the allocation's count whose type byte is `MP_ROAD`,
    /// `MayHaveRoad` is true, so neither `GetRoadTypeRoad`'s `assert(MayHaveRoad(t))` under
    /// `HasTileRoadType`, nor `IsRoadOwner`'s `assert(HasTileRoadType(t, rtt))` after that
    /// call returned true, nor `GetRoadOwner`'s `assert(MayHaveRoad(t))` can fail, and the
    /// reads (`m4`, `m5`'s road tile type, then `m1` or `m7`) are field-sized loads from the
    /// tile's fields. The window holds no call and no write. Any other tile takes
    /// `HasTileRoadType` and the asserting `IsRoadOwner` out of line: off the map, or on a
    /// tile that may have no road, a returning handler sees each failed assertion the
    /// original makes, the nested `HasTileRoadType`'s included.
    #[inline]
    pub(crate) fn has_town_owned_road(&self, t: TileIndex) -> bool {
        if t < self.types.count()
            && let Some(fields) = self.types.require_range(t)
            && crate::tile_map::get_tile_type_from_fields(&fields) == TileType::MP_ROAD
        {
            if road_type_road_of(fields.m4()) == RoadType::INVALID_ROADTYPE {
                return false;
            }
            let owner = if is_normal_road_from_fields(&fields) {
                fields.m1()
            } else {
                fields.m7()
            };
            return road_owner_of(owner) == Owner::OWNER_TOWN;
        }
        has_town_owned_road_asserted(self, t)
    }

    /// `GetDisallowedRoadDirections`: gets the disallowed directions.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn get_disallowed_road_directions(&self, t: TileIndex) -> DisallowedRoadDirections {
        self.asserted(move |m| get_disallowed_road_directions(m, t))
    }

    /// `IsOnSnowOrDesert`: check if a road tile has snow/desert. The original reads the bit
    /// with no tile-type assertion.
    #[inline]
    pub(crate) fn is_on_snow_or_desert(&self, t: TileIndex) -> bool {
        has_bit(Self::byte(self.types.m7(t)), 5)
    }

    /// `GetCrossingRoadAxis`: get the road axis of a level crossing. Requires
    /// `IsLevelCrossing(t)`.
    #[inline]
    pub(crate) fn get_crossing_road_axis(&self, t: TileIndex) -> Axis {
        native_assert!(self.assertions() => self.is_level_crossing(t));
        Axis::from_underlying(gb_u8(Self::byte(self.types.m5(t)), 0, 1))
    }

    /// `GetCrossingRailAxis`: get the rail axis of a level crossing. Requires
    /// `IsLevelCrossing(t)`.
    #[inline]
    pub(crate) fn get_crossing_rail_axis(&self, t: TileIndex) -> Axis {
        native_assert!(self.assertions() => self.is_level_crossing(t));
        other_axis(self.get_crossing_road_axis(t))
    }

    /// `GetCrossingRoadBits`: get the road bits of a level crossing.
    #[inline]
    pub(crate) fn get_crossing_road_bits(&self, tile: TileIndex) -> RoadBits {
        if self.get_crossing_road_axis(tile) == Axis::AXIS_X {
            RoadBits::ROAD_X
        } else {
            RoadBits::ROAD_Y
        }
    }

    /// `GetCrossingRailTrack`: get the rail track of a level crossing.
    #[inline]
    pub(crate) fn get_crossing_rail_track(&self, tile: TileIndex) -> Track {
        axis_to_track(self.get_crossing_rail_axis(tile))
    }

    /// `GetCrossingRailBits`: get the rail track bits of a level crossing.
    #[inline]
    pub(crate) fn get_crossing_rail_bits(&self, tile: TileIndex) -> TrackBits {
        axis_to_track_bits(self.get_crossing_rail_axis(tile))
    }

    /// `HasCrossingReservation`: get the reservation state of the rail crossing. Requires
    /// `IsLevelCrossingTile(t)`.
    #[inline]
    pub(crate) fn has_crossing_reservation(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_level_crossing_tile(t));
        has_bit(Self::byte(self.types.m5(t)), 4)
    }

    /// `GetCrossingReservationTrackBits`: get the reserved track bits for a rail crossing.
    /// Requires `IsLevelCrossingTile(t)`.
    #[inline]
    pub(crate) fn get_crossing_reservation_track_bits(&self, t: TileIndex) -> TrackBits {
        if self.has_crossing_reservation(t) {
            self.get_crossing_rail_bits(t)
        } else {
            TrackBits::TRACK_BIT_NONE
        }
    }

    /// `IsCrossingBarred`: check if the level crossing is barred. Requires
    /// `IsLevelCrossing(t)`.
    #[inline]
    pub(crate) fn is_crossing_barred(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_level_crossing(t));
        has_bit(Self::byte(self.types.m5(t)), 5)
    }

    /// `SetCrossingBarred`: set the bar state of a level crossing. Requires
    /// `IsLevelCrossing(t)`.
    #[inline]
    pub(crate) fn set_crossing_barred(&self, t: TileIndex, barred: bool) {
        native_assert!(self.assertions() => self.is_level_crossing(t));
        let mut m5 = Self::byte(self.types.m5(t));
        crate::bitmath_func::assign_bit8(&mut m5, 5, barred);
        let _ = self.types.set_m5(t, m5);
    }

    /// `SetCrossingReservation`: set the reservation state of the rail crossing. Requires
    /// `IsLevelCrossingTile(t)`.
    #[inline]
    pub(crate) fn set_crossing_reservation(&self, t: TileIndex, b: bool) {
        native_assert!(self.assertions() => self.is_level_crossing_tile(t));
        let mut m5 = Self::byte(self.types.m5(t));
        crate::bitmath_func::assign_bit8(&mut m5, 4, b);
        let _ = self.types.set_m5(t, m5);
    }

    /// `SetRoadOwner`: set the owner of a specific road type.
    #[inline]
    pub(crate) fn set_road_owner(&self, t: TileIndex, rtt: RoadTramType, o: Owner) {
        if rtt == RoadTramType::RTT_ROAD {
            if self.is_normal_road_tile(t) {
                let mut m1 = Self::byte(self.types.m1(t));
                crate::bitmath_func::sb_u8(&mut m1, 0, 5, o.base());
                let _ = self.types.set_m1(t, m1);
            } else {
                let mut m7 = Self::byte(self.types.m7(t));
                crate::bitmath_func::sb_u8(&mut m7, 0, 5, o.base());
                let _ = self.types.set_m7(t, m7);
            }
        } else {
            let owner = if o == Owner::OWNER_NONE {
                Owner::OWNER_TOWN
            } else {
                o
            };
            let mut m3 = Self::byte(self.types.m3(t));
            crate::bitmath_func::sb_u8(&mut m3, 4, 4, owner.base());
            let _ = self.types.set_m3(t, m3);
        }
    }

    /// `SetRoadTypeRoad`: set the road road type of a tile. Requires `MayHaveRoad(t)`.
    #[inline]
    pub(crate) fn set_road_type_road(&self, t: TileIndex, rt: RoadType) {
        native_assert!(self.assertions() => self.may_have_road(t));
        native_assert!(self.assertions() => rt == RoadType::INVALID_ROADTYPE
            || crate::road::availability::road_type_is_road(rt));
        let mut m4 = Self::byte(self.types.m4(t));
        crate::bitmath_func::sb_u8(&mut m4, 0, 6, rt.to_underlying());
        let _ = self.types.set_m4(t, m4);
    }

    /// `SetRoadTypeTram`: set the tram road type of a tile. Requires `MayHaveRoad(t)`.
    #[inline]
    pub(crate) fn set_road_type_tram(&self, t: TileIndex, rt: RoadType) {
        native_assert!(self.assertions() => self.may_have_road(t));
        native_assert!(self.assertions() => rt == RoadType::INVALID_ROADTYPE
            || crate::road::availability::road_type_is_tram(rt));
        let mut m8 = Self::word(self.types.m8(t));
        crate::bitmath_func::sb_u16(&mut m8, 6, 6, u16::from(rt.to_underlying()));
        let _ = self.types.set_m8(t, m8);
    }

    /// `SetRoadType`: set the road type of a tile.
    #[inline]
    pub(crate) fn set_road_type(&self, t: TileIndex, rtt: RoadTramType, rt: RoadType) {
        if rtt == RoadTramType::RTT_TRAM {
            self.set_road_type_tram(t, rt);
        } else {
            self.set_road_type_road(t, rt);
        }
    }

    /// `SetRoadTypes`: set the present road types of a tile.
    #[inline]
    pub(crate) fn set_road_types(&self, t: TileIndex, road_rt: RoadType, tram_rt: RoadType) {
        self.set_road_type_road(t, road_rt);
        self.set_road_type_tram(t, tram_rt);
    }

    /// `GetRoadside`: get the decorations of a road.
    #[inline]
    pub(crate) fn get_roadside(&self, tile: TileIndex) -> Roadside {
        self.asserted(move |m| get_roadside(m, tile))
    }

    /// `HasRoadWorks`: check if a tile has road works.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn has_road_works(&self, t: TileIndex) -> bool {
        self.asserted(move |m| has_road_works(m, t))
    }

    /// `GetRoadDepotDirection`: get the direction of the exit of a road depot. Requires
    /// `IsRoadDepot(t)`.
    #[expect(
        clippy::inline_always,
        reason = "hot per-tile road-map helper inlined at map-traversal call sites"
    )]
    #[inline(always)]
    pub(crate) fn get_road_depot_direction(&self, t: TileIndex) -> DiagDirection {
        native_assert!(self.assertions() => self.is_road_depot(t));
        DiagDirection::from_underlying(gb_u8(self.asserted(move |m| m.m5(t)), 0, 2))
    }
}

/// `GetAnyRoadBits` (`road_map.cpp`): returns the `RoadBits` on an arbitrary tile, through
/// the native body. The road vehicle controller, the station and tunnel-bridge headers it
/// reads stay with that body until its port (#565).
#[inline]
pub(crate) fn get_any_road_bits(
    shared: &crate::services::Services,
    tile: TileIndex,
    rtt: RoadTramType,
    straight_tunnel_bridge_entrance: bool,
) -> RoadBits {
    // The native body's road stop and road transport assertions hold by `MayHaveRoad`, which
    // it checks first.
    RoadBits::from_underlying((shared.road_bits)(
        tile.base(),
        u8::from(rtt.to_underlying()),
        straight_tunnel_bridge_entrance,
    ))
}

/// `IsValidDisallowedRoadDirections`: checks if a `DisallowedRoadDirections` is valid.
#[inline]
pub(crate) fn is_valid_disallowed_road_directions(drt: DisallowedRoadDirections) -> bool {
    drt < DisallowedRoadDirections::DRD_END
}

/// `SetRoadside`: set the decorations of a road.
pub(crate) fn set_roadside(m: &TileTypeAccess, tile: TileIndex, s: Roadside) -> Option<()> {
    let mut m6 = m.m6(tile)?;
    crate::bitmath_func::sb_u8(&mut m6, 3, 3, s.0);
    m.set_m6(tile, m6)
}

/// `IncreaseRoadWorksCounter`: increase the progress counter of road works. Returns true if
/// the road works are in the last stage.
#[expect(
    clippy::cast_possible_truncation,
    reason = "AB stores back into the original uint8_t m7"
)]
pub(crate) fn increase_road_works_counter(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    let mut bits = u32::from(m.m7(t)?);
    crate::bitmath_func::ab(&mut bits, 0, 4, 1);
    m.set_m7(t, bits as u8)?;

    Some(gb_u8(m.m7(t)?, 0, 4) == 15)
}

/// `GetRoadside` over `TileTypeAccess`, for the setters' reads.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn get_roadside(m: &TileTypeAccess, tile: TileIndex) -> Option<Roadside> {
    Some(Roadside(gb_u8(m.m6(tile)?, 3, 3)))
}

/// `HasRoadWorks`: check if a tile has road works.
#[expect(
    clippy::inline_always,
    reason = "hot per-tile road-map helper inlined at map-traversal call sites"
)]
#[inline(always)]
fn has_road_works(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    Some(get_roadside(m, t)? >= Roadside::GrassRoadWorks)
}

/// `StartRoadWorks`: start road works on a tile. Requires `!HasRoadWorks(t)`.
pub(crate) fn start_road_works(m: &TileTypeAccess, t: TileIndex) -> Option<()> {
    if m.assertions() {
        native_check!(in m, !has_road_works(m, t)?)?;
    }
    /* Remove any trees or lamps in case or roadwork */
    match get_roadside(m, t)? {
        Roadside::Barren | Roadside::Grass => set_roadside(m, t, Roadside::GrassRoadWorks),
        _ => set_roadside(m, t, Roadside::PavedRoadWorks),
    }
}

/// `TerminateRoadWorks`: terminate road works on a tile. Requires `HasRoadWorks(t)`.
pub(crate) fn terminate_road_works(m: &TileTypeAccess, t: TileIndex) -> Option<()> {
    if m.assertions() {
        native_check!(in m, has_road_works(m, t)?)?;
    }
    set_roadside(
        m,
        t,
        if get_roadside(m, t)? == Roadside::GrassRoadWorks {
            Roadside::Grass
        } else {
            Roadside::Paved
        },
    )?;
    /* Stop the counter */
    let mut m7 = m.m7(t)?;
    crate::bitmath_func::sb_u8(&mut m7, 0, 4, 0);
    m.set_m7(t, m7)
}

/// `MakeRoadNormal`'s arguments after the tile.
#[derive(Clone, Copy)]
pub(crate) struct MakeRoadNormal {
    /// Road bits to set for all present road types.
    pub(crate) bits: RoadBits,
    /// The road roadtype to set for the tile.
    pub(crate) road_rt: RoadType,
    /// The tram roadtype to set for the tile.
    pub(crate) tram_rt: RoadType,
    /// Town ID if the road is a town-owned road.
    pub(crate) town: TownID,
    /// New owner of road.
    pub(crate) road: Owner,
    /// New owner of tram tracks.
    pub(crate) tram: Owner,
}

/// `MakeRoadCrossing`'s arguments after the tile.
#[derive(Clone, Copy)]
pub(crate) struct MakeRoadCrossing {
    /// New owner of road.
    pub(crate) road: Owner,
    /// New owner of tram tracks.
    pub(crate) tram: Owner,
    /// New owner of the rail track.
    pub(crate) rail: Owner,
    /// Axis of the road.
    pub(crate) roaddir: Axis,
    /// New rail type.
    pub(crate) rat: RailType,
    /// The road roadtype to set for the tile.
    pub(crate) road_rt: RoadType,
    /// The tram roadtype to set for the tile.
    pub(crate) tram_rt: RoadType,
    /// Town ID if the road is a town-owned road.
    pub(crate) town: TownID,
}

impl World<'_> {
    /// `SetRoadBits`: set the present road bits for a specific road type. Requires
    /// `IsNormalRoad(t)`.
    #[inline]
    pub(crate) fn set_road_bits(&self, t: TileIndex, r: RoadBits, rtt: RoadTramType) {
        native_assert!(self.assertions() => self.is_normal_road(t)); // XXX incomplete
        if rtt == RoadTramType::RTT_TRAM {
            let mut m3 = Self::byte(self.types.m3(t));
            sb_u8(&mut m3, 0, 4, r.to_underlying());
            let _ = self.types.set_m3(t, m3);
        } else {
            let mut m5 = Self::byte(self.types.m5(t));
            sb_u8(&mut m5, 0, 4, r.to_underlying());
            let _ = self.types.set_m5(t, m5);
        }
    }

    /// `SetDisallowedRoadDirections`: sets the disallowed directions.
    #[inline]
    pub(crate) fn set_disallowed_road_directions(
        &self,
        t: TileIndex,
        drd: DisallowedRoadDirections,
    ) {
        native_assert!(self.assertions() => self.is_normal_road(t));
        native_assert!(drd < DisallowedRoadDirections::DRD_END);
        let mut m5 = Self::byte(self.types.m5(t));
        sb_u8(&mut m5, 4, 2, drd.to_underlying());
        let _ = self.types.set_m5(t, m5);
    }

    /// `ToggleSnowOrDesert`: toggle the snow/desert state of a road tile.
    #[inline]
    pub(crate) fn toggle_snow_or_desert(&self, t: TileIndex) {
        let mut m7 = Self::byte(self.types.m7(t));
        toggle_bit8(&mut m7, 5);
        let _ = self.types.set_m7(t, m7);
    }

    /// `MakeRoadNormal`: make a normal road tile.
    pub(crate) fn make_road_normal(&self, t: TileIndex, args: MakeRoadNormal) {
        let MakeRoadNormal {
            bits,
            road_rt,
            tram_rt,
            town,
            road,
            tram,
        } = args;
        self.set_tile_type(t, TileType::MP_ROAD);
        self.set_tile_owner(t, road);
        let bits_of = |rt: RoadType| {
            if rt == RoadType::INVALID_ROADTYPE {
                0
            } else {
                bits.to_underlying()
            }
        };
        let m = &self.types;
        let _ = (
            m.set_m2(t, town.base()),
            m.set_m3(t, bits_of(tram_rt)),
            m.set_m5(t, bits_of(road_rt) | RoadTileType::Normal.0 << 6),
        );
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
        self.set_road_types(t, road_rt, tram_rt);
        self.set_road_owner(t, RoadTramType::RTT_TRAM, tram);
    }

    /// `MakeRoadCrossing`: make a level crossing.
    pub(crate) fn make_road_crossing(&self, t: TileIndex, args: MakeRoadCrossing) {
        let MakeRoadCrossing {
            road,
            tram,
            rail,
            roaddir,
            rat,
            road_rt,
            tram_rt,
            town,
        } = args;
        self.set_tile_type(t, TileType::MP_ROAD);
        self.set_tile_owner(t, rail);
        let m = &self.types;
        let _ = (
            m.set_m2(t, town.base()),
            m.set_m3(t, 0),
            m.set_m4(t, RoadType::INVALID_ROADTYPE.to_underlying()),
            m.set_m5(t, RoadTileType::Crossing.0 << 6 | roaddir.to_underlying()),
        );
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (
            m.set_m6(t, m6),
            m.set_m7(t, road.base()),
            m.set_m8(
                t,
                u16::from(RoadType::INVALID_ROADTYPE.to_underlying()) << 6
                    | u16::from(rat.to_underlying()),
            ),
        );
        self.set_road_types(t, road_rt, tram_rt);
        self.set_road_owner(t, RoadTramType::RTT_TRAM, tram);
    }

    /// `SetRoadDepotExitDirection`: sets the exit direction of a road depot.
    #[inline]
    pub(crate) fn set_road_depot_exit_direction(&self, tile: TileIndex, dir: DiagDirection) {
        native_assert!(self.assertions() => self.is_road_depot_tile(tile));
        let mut m5 = Self::byte(self.types.m5(tile));
        sb_u8(&mut m5, 0, 2, dir.to_underlying());
        let _ = self.types.set_m5(tile, m5);
    }

    /// `MakeRoadDepot`: make a road depot of the given owner, depot ID, exit direction and
    /// road type.
    pub(crate) fn make_road_depot(
        &self,
        tile: TileIndex,
        owner: Owner,
        depot_id: DepotID,
        dir: DiagDirection,
        rt: RoadType,
    ) {
        self.set_tile_type(tile, TileType::MP_ROAD);
        self.set_tile_owner(tile, owner);
        let m = &self.types;
        let _ = (
            m.set_m2(tile, depot_id.base()),
            m.set_m3(tile, 0),
            m.set_m4(tile, RoadType::INVALID_ROADTYPE.to_underlying()),
            m.set_m5(tile, RoadTileType::Depot.0 << 6 | dir.to_underlying()),
        );
        let mut m6 = Self::byte(m.m6(tile));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (
            m.set_m6(tile, m6),
            m.set_m7(tile, owner.base()),
            m.set_m8(
                tile,
                u16::from(RoadType::INVALID_ROADTYPE.to_underlying()) << 6,
            ),
        );
        self.set_road_type(tile, crate::road::availability::get_road_tram_type(rt), rt);
        self.set_road_owner(tile, RoadTramType::RTT_TRAM, owner);
    }

    /// `GetAnyRoadBits` (`road_map.cpp`): returns the `RoadBits` on an arbitrary tile.
    /// Special behaviour:
    /// - road depots: entrance is treated as road piece
    /// - road tunnels: entrance is treated as road piece
    /// - bridge ramps: start of the ramp is treated as road piece
    /// - bridge middle parts: bridge itself is ignored
    ///
    /// If `straight_tunnel_bridge_entrance` is set a `ROAD_X` or `ROAD_Y` for bridge ramps and
    /// tunnel entrances is returned depending on the orientation of the tunnel or bridge.
    pub(crate) fn get_any_road_bits(
        &self,
        tile: TileIndex,
        rtt: RoadTramType,
        straight_tunnel_bridge_entrance: bool,
    ) -> RoadBits {
        if !self.may_have_road(tile) || !self.has_tile_road_type(tile, rtt) {
            return RoadBits::ROAD_NONE;
        }

        match self.kind(tile) {
            TileType::MP_ROAD => match self.get_road_tile_type(tile) {
                RoadTileType::Crossing => self.get_crossing_road_bits(tile),
                RoadTileType::Depot => diag_dir_to_road_bits(self.get_road_depot_direction(tile)),
                // `RoadTileType::Normal` and the original's `default`.
                _ => self.get_road_bits(tile, rtt),
            },

            TileType::MP_STATION => {
                native_assert!(self.assertions() => self.is_any_road_stop_tile(tile)); // ensured by MayHaveRoad
                if self.is_drive_through_stop_tile(tile) {
                    return axis_to_road_bits(self.get_drive_through_stop_axis(tile));
                }
                diag_dir_to_road_bits(self.get_bay_road_stop_dir(tile))
            }

            TileType::MP_TUNNELBRIDGE => {
                native_assert!(self.assertions() => self.get_tunnel_bridge_transport_type(tile) == TransportType::TRANSPORT_ROAD); // ensured by MayHaveRoad
                if straight_tunnel_bridge_entrance {
                    axis_to_road_bits(diag_dir_to_axis(self.get_tunnel_bridge_direction(tile)))
                } else {
                    diag_dir_to_road_bits(reverse_diag_dir(self.get_tunnel_bridge_direction(tile)))
                }
            }

            _ => RoadBits::ROAD_NONE,
        }
    }
}

#[cfg(test)]
mod crossing_tests {
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAllocation, World};
    use crate::tile_type::TileIndex;

    /// The failed native assertions since the last call, each as the `false` it failed on.
    fn take_checks() -> Vec<bool> {
        vec![false; crate::services_assert::take_failure_count()]
    }

    /// A shared table over a four-tile map whose native assertion records, with the given
    /// m5 bytes and tile types, and native assertions on or off.
    fn map(m5: [u8; 4], kinds: [u8; 4], assertions: bool) -> &'static crate::services::Services {
        let base: Box<[BaseTileLayout]> = (0..4)
            .map(|i| BaseTileLayout {
                r#type: kinds[i] << 4,
                height: 0,
                m2: 0,
                m1: 0,
                m3: 0,
                m4: 0,
                m5: m5[i],
            })
            .collect();
        let extended: Box<[ExtendedTileLayout]> = (0..4)
            .map(|_| ExtendedTileLayout {
                m6: 0,
                m7: 0,
                m8: 0,
            })
            .collect();
        crate::map_func::fixture::set(
            TileTypeAllocation {
                base: Box::into_raw(base).cast::<BaseTileLayout>(),
                extended: Box::into_raw(extended).cast::<ExtendedTileLayout>(),
                count: 4,
                assertions,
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

    /// `SetCrossingBarred` stores the bar bit (m5 bit 5) in place, leaves the tile's other
    /// bits, agrees with `IsCrossingBarred`, and asserts `IsLevelCrossing(t)`. Tile 0 is a
    /// level crossing (`MP_ROAD`, `RoadTileType::Crossing` in m5 bits 6..7) with every other
    /// m5 bit set; tile 1 is a normal road.
    #[test]
    fn set_crossing_barred_stores_bit_5_and_asserts_a_level_crossing() {
        if crate::services_assert::isolate_test_record(
            "road_map::crossing_tests::set_crossing_barred_stores_bit_5_and_asserts_a_level_crossing",
        ) {
            return;
        }
        let road = crate::tile_type::TileType::MP_ROAD.to_underlying();
        let shared = map([0x40 | 0x1F, 0, 0, 0], [road, road, 0, 0], true);
        let world = World::new(shared);
        world.set_crossing_barred(TileIndex::from_base(0), true);
        assert!(world.is_crossing_barred(TileIndex::from_base(0)));
        assert_eq!(
            world.types.m5(TileIndex::from_base(0)),
            Some(0x40 | 0x20 | 0x1F)
        );
        world.set_crossing_barred(TileIndex::from_base(0), false);
        assert!(!world.is_crossing_barred(TileIndex::from_base(0)));
        assert_eq!(world.types.m5(TileIndex::from_base(0)), Some(0x40 | 0x1F));
        assert!(take_checks().iter().all(|&ok| ok));
        // Tile 1 is a normal road: the precondition fails once.
        world.set_crossing_barred(TileIndex::from_base(1), true);
        assert_eq!(take_checks().iter().filter(|&&ok| !ok).count(), 1);
    }

    /// `SetCrossingBarred`'s `assert(IsLevelCrossing(t))` reads the map only where the native
    /// build asserts: with assertions off it records no check on a normal road tile and
    /// still stores the bar bit, as the release build's `AssignBit` does.
    #[test]
    fn set_crossing_barred_reads_its_precondition_only_where_the_build_asserts() {
        let road = crate::tile_type::TileType::MP_ROAD.to_underlying();
        let shared = map([0, 0, 0, 0], [road, road, 0, 0], false);
        let world = World::new(shared);
        take_checks();
        world.set_crossing_barred(TileIndex::from_base(1), true);
        assert_eq!(take_checks(), Vec::<bool>::new());
        assert_eq!(world.types.m5(TileIndex::from_base(1)), Some(0x20));
    }

    /// `GetRailDepotTrack` is `DiagDirToDiagTrack(GetRailDepotDirection(t))`: `TRACK_X` for
    /// the north-east and south-west depots, `TRACK_Y` for the others.
    #[test]
    fn get_rail_depot_track_follows_the_depot_direction() {
        let rail = crate::tile_type::TileType::MP_RAILWAY.to_underlying();
        for (dir, track) in [(0, 0), (1, 1), (2, 0), (3, 1)] {
            let shared = map([0, 0xC0 | dir, 0, 0], [0, rail, 0, 0], true);
            let world = World::new(shared);
            assert_eq!(
                world.get_rail_depot_track(TileIndex::from_base(1)),
                crate::track_type::Track::from_underlying(track),
                "direction {dir}"
            );
        }
        assert!(take_checks().iter().all(|&ok| ok));
    }

    /// `GetCrossingReservationTrackBits` is the crossing's rail bits where m5 bit 4 holds a
    /// reservation and `TRACK_BIT_NONE` where it does not; the rail axis is the other of the
    /// road axis in m5 bit 0. Its `HasCrossingReservation` asserts `IsLevelCrossingTile(t)`.
    #[test]
    fn crossing_reservation_track_bits_follow_bit_4_and_the_rail_axis() {
        use crate::track_type::TrackBits;
        if crate::services_assert::isolate_test_record(
            "road_map::crossing_tests::crossing_reservation_track_bits_follow_bit_4_and_the_rail_axis",
        ) {
            return;
        }
        let road = crate::tile_type::TileType::MP_ROAD.to_underlying();
        let crossing = 0x40;
        let shared = map(
            [crossing | 0x10, crossing | 0x10 | 0x01, crossing, 0],
            [road, road, road, road],
            true,
        );
        let world = World::new(shared);
        take_checks();
        assert_eq!(
            world.get_crossing_reservation_track_bits(TileIndex::from_base(0)),
            TrackBits::TRACK_BIT_Y
        );
        assert_eq!(
            world.get_crossing_reservation_track_bits(TileIndex::from_base(1)),
            TrackBits::TRACK_BIT_X
        );
        assert_eq!(
            world.get_crossing_reservation_track_bits(TileIndex::from_base(2)),
            TrackBits::TRACK_BIT_NONE
        );
        assert!(take_checks().iter().all(|&ok| ok));
        // Tile 3 is a normal road: the precondition fails once.
        assert_eq!(
            world.get_crossing_reservation_track_bits(TileIndex::from_base(3)),
            TrackBits::TRACK_BIT_NONE
        );
        assert_eq!(take_checks().iter().filter(|&&ok| !ok).count(), 1);
    }

    /// `HasTownOwnedRoad` over a four-tile map of road tiles with one tile of real padding
    /// past the count: normal roads of road type 0 owned by `OWNER_TOWN` in `m1` (tile 0) and
    /// by company 1 (tile 1), a normal road with no road type (tile 2, `INVALID_ROADTYPE`),
    /// a level crossing whose road owner in `m7` is the town and whose `m1` is company 1
    /// (tile 3), and on the padded tile 4 the town road of tile 0. Inside the map the proof reads the fields with no assertion
    /// call; on the padded tile it returns true after as many failed assertions as the
    /// original's `HasTileRoadType(t, RTT_ROAD) && IsRoadOwner(t, RTT_ROAD, OWNER_TOWN)`,
    /// written out here, makes there.
    #[test]
    fn town_owned_road_reads_under_its_proof_inside_the_map_and_asserts_past_it() {
        use crate::company_type::Owner;
        use crate::road_type::RoadTramType;
        if crate::services_assert::isolate_test_record(
            "road_map::crossing_tests::town_owned_road_reads_under_its_proof_inside_the_map_and_asserts_past_it",
        ) {
            return;
        }
        let road = crate::tile_type::TileType::MP_ROAD.to_underlying() << 4;
        let invalid = crate::road_type::RoadType::INVALID_ROADTYPE.to_underlying();
        // `GetRoadTileType`'s bits 6 and 7 of `m5`.
        let crossing = super::RoadTileType::Crossing.to_underlying() << 6;
        let tile = |m1: u8, m4: u8, m5: u8| BaseTileLayout {
            r#type: road,
            height: 0,
            m2: 0,
            m1,
            m3: 0,
            m4,
            m5,
        };
        let base: Box<[BaseTileLayout]> = Box::new([
            tile(Owner::OWNER_TOWN.base(), 0, 0),
            tile(1, 0, 0),
            tile(Owner::OWNER_TOWN.base(), invalid, 0),
            tile(1, 0, crossing),
            tile(Owner::OWNER_TOWN.base(), 0, 0),
        ]);
        // A crossing keeps its road owner in `m7`: tile 3's is the town's, under a company
        // owner in `m1`.
        let extended: Box<[ExtendedTileLayout]> = (0..5)
            .map(|t| ExtendedTileLayout {
                m6: 0,
                m7: if t == 3 { Owner::OWNER_TOWN.base() } else { 1 },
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
        let world = World::new(Box::leak(Box::new(crate::services::Services {
            map: crate::map_func::fixture::statics(),
            movement: Box::leak(Box::new(crate::movement::MovementServices {
                ..crate::test_tables::MOVEMENT
            })),
            ..crate::test_tables::SHARED
        })));
        take_checks();
        assert!(world.has_town_owned_road(TileIndex::from_base(0)));
        assert!(!world.has_town_owned_road(TileIndex::from_base(1)));
        assert!(!world.has_town_owned_road(TileIndex::from_base(2)));
        assert!(world.has_town_owned_road(TileIndex::from_base(3)));
        assert_eq!(take_checks(), Vec::<bool>::new());
        let padded = TileIndex::from_base(4);
        assert!(
            world.has_tile_road_type(padded, RoadTramType::RTT_ROAD)
                && world.is_road_owner(padded, RoadTramType::RTT_ROAD, Owner::OWNER_TOWN)
        );
        let original = take_checks();
        assert!(world.has_town_owned_road(padded));
        assert_eq!(take_checks(), original);
        assert_eq!(original.iter().filter(|&&ok| !ok).count(), 5);
    }
}
