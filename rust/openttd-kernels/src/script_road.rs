/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build roads (`script_road.cpp`): the road tile queries, road type
//! availability, the connected road part lookups, build costs and the preconditions of the
//! command wrappers. The module contract is `script_tile.rs`'s.
//!
//! The native command wrappers keep their company-mode check and their
//! `ScriptObject::Command<...>::Do` call, which may throw `Script_Suspend`, so it never runs on
//! a Rust frame: each precondition entry returns what the command needs, or the type's invalid
//! value when a precondition fails, which the original's command arguments never hold.

use crate::direction_type::{Axis, DiagDirection};
use crate::economy_type::Price;
use crate::landscape_cmd::CmdLandscapeClear;
use crate::map_func::World;
use crate::newgrf_roadstop::RoadStopClassID;
use crate::road_cmd::{CmdBuildLongRoad, CmdBuildRoadDepot, CmdConvertRoad, CmdRemoveLongRoad};
use crate::road_map::RoadTileType;
use crate::road_type::{
    DisallowedRoadDirections, RoadBits, RoadTramType, RoadType as GameRoadType,
};
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_or_company_mode_valid, enforce_precondition,
};
use crate::script_host::{self, Services};
use crate::script_map;
use crate::script_object::CommandPlan;
use crate::script_station::{STATION_JOIN_ADJACENT, STATION_NEW, is_valid_station};
use crate::script_tile;
use crate::slope_type::Slope;
use crate::station_cmd::{CmdBuildRoadStop, CmdRemoveRoadStop};
use crate::station_type::RoadStopType;
use crate::station_type::StationID;
use crate::tile_type::{TileIndex, TileType};

/// `ScriptRoad::RoadType`: types of road known to the game, over the enum's signed `int` (it
/// holds `ROADTYPE_INVALID = -1`); the C++ facade passes its bits as `uint32_t`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadType(i32);
impl RoadType {
    /// Invalid `RoadType`.
    pub const ROADTYPE_INVALID: Self = Self(-1);
}

/// `ScriptRoad::RoadTramTypes`: road/tram types, over the enum's fixed `uint8_t`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadTramTypes(u8);
crate::enum_type::impl_underlying!(RoadTramTypes, u8; to_underlying);

/// `ScriptRoad::RoadVehicleType`: type of road station.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RoadVehicleType(u32);
impl RoadVehicleType {
    /// Build objects usable for busses and passenger trams.
    pub const ROADVEHTYPE_BUS: Self = Self(0);
    /// Build objects usable for trucks and cargo trams.
    pub const ROADVEHTYPE_TRUCK: Self = Self(1);
}

/// `ScriptRoad::BuildType`: types of road-related objects in the game.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildType(u32);
impl BuildType {
    /// Build a piece of road.
    pub const BT_ROAD: Self = Self(0);
    /// Build a road depot.
    pub const BT_DEPOT: Self = Self(1);
    /// Build a bus stop.
    pub const BT_BUS_STOP: Self = Self(2);
    /// Build a truck stop.
    pub const BT_TRUCK_STOP: Self = Self(3);
}

/// `(::RoadType)road_type`: the script value truncated to the game's `uint8_t` enum.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "script_road.cpp's (::RoadType) and ::RoadType() casts of the script RoadType"
)]
pub(crate) fn game_road_type(road_type: RoadType) -> GameRoadType {
    GameRoadType::from_underlying(road_type.0 as u8)
}

/// The script `RoadType`'s integer, where the original uses it as an index.
pub(crate) fn road_type_index(road_type: RoadType) -> i32 {
    road_type.0
}

/// `ScriptRoad::IsRoadTile`: checks whether the given tile is actually a tile with road that
/// can be used to traverse a tile. This excludes road depots and 'normal' road stations, but
/// includes drive through stations.
pub(crate) fn is_road_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    (w.is_tile_type(tile, TileType::MP_ROAD) && w.get_road_tile_type(tile) != RoadTileType::Depot)
        || is_drive_through_road_station_tile(w, tile)
}

/// `ScriptRoad::IsRoadDepotTile`: checks whether the given tile is actually a tile with a road
/// depot.
pub(crate) fn is_road_depot_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }
    if !is_road_type_available(w.shared, get_current_road_type()) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_ROAD)
        && w.get_road_tile_type(tile) == RoadTileType::Depot
        && w.get_present_road_types(tile)
            .test(game_road_type(get_current_road_type()))
}

/// `ScriptRoad::IsRoadStationTile`: checks whether the given tile is actually a tile with a
/// road station.
pub(crate) fn is_road_station_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }
    if !is_road_type_available(w.shared, get_current_road_type()) {
        return false;
    }

    w.is_station_road_stop_tile(tile)
        && w.get_present_road_types(tile)
            .test(game_road_type(get_current_road_type()))
}

/// `ScriptRoad::IsDriveThroughRoadStationTile`: checks whether the given tile is actually a
/// tile with a drive through road station.
pub(crate) fn is_drive_through_road_station_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }
    if !is_road_type_available(w.shared, get_current_road_type()) {
        return false;
    }

    w.is_drive_through_stop_tile(tile)
        && w.get_present_road_types(tile)
            .test(game_road_type(get_current_road_type()))
}

/// `ScriptRoad::IsRoadTypeAvailable`: check if a given `RoadType` is available.
pub(crate) fn is_road_type_available(
    shared: &crate::services::Services,
    road_type: RoadType,
) -> bool {
    if !enforce_deity_or_company_mode_valid(shared) {
        return false;
    }
    game_road_type(road_type) < GameRoadType::ROADTYPE_END
        && crate::road::availability::has_road_type_avail(
            crate::type_availability::services(shared),
            script_host::get_company(),
            game_road_type(road_type),
        )
}

/// `ScriptRoad::GetCurrentRoadType`: get the current `RoadType`.
pub(crate) fn get_current_road_type() -> RoadType {
    script_road_type(script_host::get_road_type())
}

/// `(ScriptRoad::RoadType)road_type`: the game's `RoadType` as the script's.
pub(crate) fn script_road_type(road_type: GameRoadType) -> RoadType {
    RoadType(i32::from(road_type.to_underlying()))
}

/// `ScriptRoad::SetCurrentRoadType`: set the `RoadType` for all further `Build*Road` calls.
pub(crate) fn set_current_road_type(shared: &crate::services::Services, road_type: RoadType) {
    if !is_road_type_available(shared, road_type) {
        return;
    }

    script_host::set_road_type(game_road_type(road_type));
}

/// `ScriptRoad::RoadVehHasPowerOnRoad`: check if a road vehicle built for a road type can run
/// at reasonable speed on another road type. `RoadVehCanRunOnRoad`'s body calls this, and its
/// native forwarder calls this export.
pub(crate) fn road_veh_has_power_on_road(
    shared: &crate::services::Services,
    engine_road_type: RoadType,
    road_road_type: RoadType,
) -> bool {
    if !is_road_type_available(shared, engine_road_type) {
        return false;
    }
    if !is_road_type_available(shared, road_road_type) {
        return false;
    }

    crate::road::has_power_on_road(
        shared,
        game_road_type(engine_road_type),
        game_road_type(road_road_type),
    )
}

/// `ScriptRoad::HasRoadType`: check if a tile has the given road type.
pub(crate) fn has_road_type(w: &World<'_>, tile: TileIndex, road_type: RoadType) -> bool {
    if !script_map::is_valid_tile(w, tile) {
        return false;
    }
    if !is_road_type_available(w.shared, road_type) {
        return false;
    }
    w.may_have_road(tile)
        && w.get_present_road_types(tile)
            .test(game_road_type(road_type))
}

/// `ScriptRoad::AreRoadTilesConnected`: checks whether the given tiles are directly connected,
/// i.e. whether a road vehicle can travel from the center of the first tile to the center of
/// the second tile.
#[allow(
    clippy::cast_possible_truncation,
    reason = "AreRoadTilesConnected's uint dir_1 and dir_2 passed to HasBit's uint8_t bit"
)]
pub(crate) fn are_road_tiles_connected(w: &World<'_>, t1: TileIndex, t2: TileIndex) -> bool {
    if !w.is_valid_tile(t1) {
        return false;
    }
    if !w.is_valid_tile(t2) {
        return false;
    }
    if !is_road_type_available(w.shared, get_current_road_type()) {
        return false;
    }

    /* Tiles not neighbouring */
    let m = w.dimensions;
    if m.distance_manhattan(t1, t2) != 1 {
        return false;
    }

    let rtt = crate::road::availability::get_road_tram_type(script_host::get_road_type());
    let r1 = crate::road_map::get_any_road_bits(w.shared, t1, rtt, false); // TODO
    let r2 = crate::road_map::get_any_road_bits(w.shared, t2, rtt, false); // TODO

    let dir_1: u32 = match m.tile_x(t1).cmp(&m.tile_x(t2)) {
        std::cmp::Ordering::Equal => {
            if m.tile_y(t1) < m.tile_y(t2) {
                2
            } else {
                0
            }
        }
        std::cmp::Ordering::Less => 1,
        std::cmp::Ordering::Greater => 3,
    };
    let dir_2 = 2 ^ dir_1;

    let drd2 = if w.is_normal_road_tile(t2) {
        w.get_disallowed_road_directions(t2)
    } else {
        DisallowedRoadDirections::DRD_NONE
    };

    crate::bitmath_func::has_bit(r1.to_underlying(), dir_1 as u8)
        && crate::bitmath_func::has_bit(r2.to_underlying(), dir_2 as u8)
        && drd2 != DisallowedRoadDirections::DRD_BOTH
        && drd2
            != (if dir_1 > dir_2 {
                DisallowedRoadDirections::DRD_SOUTHBOUND
            } else {
                DisallowedRoadDirections::DRD_NORTHBOUND
            })
}

/// `ScriptRoad::ConvertRoadType`: convert the road on all tiles within a rectangle to another
/// `RoadType`.
pub(crate) fn convert_road_type(
    w: &World<'_>,
    start_tile: TileIndex,
    end_tile: TileIndex,
    road_type: RoadType,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(start_tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(end_tile)) {
        return false;
    }
    if !enforce_precondition(is_road_type_available(w.shared, road_type)) {
        return false;
    }

    plan.write(&CmdConvertRoad {
        tile: start_tile,
        area_start: end_tile,
        to_type: game_road_type(road_type),
        diagonal: false,
    });
    true
}

/* Helper functions for ScriptRoad::CanBuildConnectedRoadParts(). */

/// `RoadPartOrientation`: enumeration or the orientations of road parts, over the scoped
/// enum's `int`.
///
/// Technically `DiagDirection` could be used, but that allows simple conversions to/from
/// integer. In this case that is not wanted.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RoadPartOrientation(i32);
impl RoadPartOrientation {
    /// `NW`.
    const NW: Self = Self(0);
    /// `NE`.
    const NE: Self = Self(1);
    /// `SW`.
    const SW: Self = Self(2);
    /// `SE`.
    const SE: Self = Self(3);
}

/// `IsStraight`: check whether the two given orientations combined are a straight road.
/// `start` is the part that should be build first, `end` the part that will be build second.
/// True iff start and end combined describe a straight road (`ROAD_X` or `ROAD_Y`).
fn is_straight(start: RoadPartOrientation, end: RoadPartOrientation) -> bool {
    match start {
        RoadPartOrientation::NW => end == RoadPartOrientation::SE,
        RoadPartOrientation::NE => end == RoadPartOrientation::SW,
        RoadPartOrientation::SW => end == RoadPartOrientation::NE,
        RoadPartOrientation::SE => end == RoadPartOrientation::NW,
        _ => crate::services_assert::not_reached(),
    }
}

/// `CheckAutoExpandedRoadBits`: check whether the given existing bits the start and end part
/// can be build. As the function assumes the bits being build on a slope that does not allow
/// level foundations all of the existing parts will always be in a straight line. This also
/// needs to hold for the start and end parts, otherwise it is for sure not valid. Finally a
/// check will be done to determine whether the existing road parts match the to-be-build
/// parts. As they can only be placed in one direction, just checking the start part with the
/// first existing part is enough. True if and only if the road bits can be build.
fn check_auto_expanded_road_bits(
    existing: &[RoadPartOrientation],
    start: RoadPartOrientation,
    end: RoadPartOrientation,
) -> bool {
    is_straight(start, end) && (existing.is_empty() || existing[0] == start || existing[0] == end)
}

/// `LookupWithoutBuildOnSlopes`: lookup function for building road parts when building on
/// slopes is disabled. Returns 0 when the build parts do not connect, 1 when they do connect
/// once they are build or 2 when building the first part automatically builds the second part.
fn lookup_without_build_on_slopes(
    slope: Slope,
    existing: &[RoadPartOrientation],
    start: RoadPartOrientation,
    end: RoadPartOrientation,
) -> i32 {
    match slope {
        /* Flat slopes can always be build. */
        Slope::SLOPE_FLAT => 1,

        /* Only 4 of the slopes can be build upon. Testing the existing bits is
         * necessary because these bits can be something else when the settings
         * in the game have been changed.
         */
        Slope::SLOPE_NE | Slope::SLOPE_SW
            if check_auto_expanded_road_bits(existing, start, end)
                && (start == RoadPartOrientation::SW || end == RoadPartOrientation::SW) =>
        {
            if existing.is_empty() {
                2
            } else {
                1
            }
        }
        Slope::SLOPE_SE | Slope::SLOPE_NW
            if check_auto_expanded_road_bits(existing, start, end)
                && (start != RoadPartOrientation::SW && end != RoadPartOrientation::SW) =>
        {
            if existing.is_empty() {
                2
            } else {
                1
            }
        }

        /* Those 4 slopes with the parts not matching, and any other tile, cannot be built
         * on. */
        _ => 0,
    }
}

/// `RotateNeighbour`: rotate a neighbour bit a single time clockwise.
fn rotate_neighbour(neighbour: RoadPartOrientation) -> RoadPartOrientation {
    match neighbour {
        RoadPartOrientation::NW => RoadPartOrientation::NE,
        RoadPartOrientation::NE => RoadPartOrientation::SE,
        RoadPartOrientation::SE => RoadPartOrientation::SW,
        RoadPartOrientation::SW => RoadPartOrientation::NW,
        _ => crate::services_assert::not_reached(),
    }
}

/// `NeighbourToRoadBits`: convert a neighbour to a road bit representation for easy internal
/// use.
fn neighbour_to_road_bits(neighbour: RoadPartOrientation) -> RoadBits {
    match neighbour {
        RoadPartOrientation::NW => RoadBits::ROAD_NW,
        RoadPartOrientation::NE => RoadBits::ROAD_NE,
        RoadPartOrientation::SE => RoadBits::ROAD_SE,
        RoadPartOrientation::SW => RoadBits::ROAD_SW,
        _ => crate::services_assert::not_reached(),
    }
}

/// `base_slopes` of `LookupWithBuildOnSlopes`.
const BASE_SLOPES: [Slope; 15] = [
    Slope::SLOPE_FLAT,
    Slope::SLOPE_W,
    Slope::SLOPE_W,
    Slope::SLOPE_SW,
    Slope::SLOPE_W,
    Slope::SLOPE_EW,
    Slope::SLOPE_SW,
    Slope::SLOPE_WSE,
    Slope::SLOPE_W,
    Slope::SLOPE_SW,
    Slope::SLOPE_EW,
    Slope::SLOPE_WSE,
    Slope::SLOPE_SW,
    Slope::SLOPE_WSE,
    Slope::SLOPE_WSE,
];
/// `base_rotates` of `LookupWithBuildOnSlopes`.
const BASE_ROTATES: [u8; 15] = [0, 0, 1, 0, 2, 0, 1, 0, 3, 3, 2, 3, 2, 2, 1];

/// `LookupWithBuildOnSlopes`: lookup function for building road parts when building on slopes
/// is enabled. Returns 0 when the build parts do not connect, 1 when they do connect once they
/// are build or 2 when building the first part automatically builds the second part.
fn lookup_with_build_on_slopes(
    mut slope: Slope,
    existing: &[RoadPartOrientation],
    mut start: RoadPartOrientation,
    mut end: RoadPartOrientation,
) -> i32 {
    /* Steep slopes behave the same as slopes with one corner raised. */
    if crate::slope_func::is_steep_slope(slope) {
        slope = crate::slope_func::slope_with_one_corner_raised(
            crate::slope_func::get_highest_slope_corner(slope, || {
                crate::services_assert::not_reached()
            }),
        );
    }

    /* The slope is not steep. Furthermore lots of slopes are generally the
     * same but are only rotated. So to reduce the amount of lookup work that
     * needs to be done the data is made uniform. This means rotating the
     * existing parts and updating the slope. */
    if usize::from(slope.to_underlying()) >= BASE_SLOPES.len() {
        /* This slope is an invalid slope, so ignore it. */
        return -1;
    }
    let base_rotate = BASE_ROTATES[usize::from(slope.to_underlying())];
    slope = BASE_SLOPES[usize::from(slope.to_underlying())];

    /* Some slopes don't need rotating, so return early when we know we do
     * not need to rotate. */
    match slope {
        Slope::SLOPE_FLAT | Slope::SLOPE_EW | Slope::SLOPE_WSE => {
            /* Flat slopes can always be build. A slope similar to a SLOPE_EW or
             * SLOPE_WSE will always cause foundations which makes them accessible
             * from all sides. */
            return 1;
        }
        Slope::SLOPE_W | Slope::SLOPE_SW => {
            /* A slope for which we need perform some calculations. */
        }
        _ => {
            /* An invalid slope. */
            return -1;
        }
    }

    /* Now perform the actual rotation. */
    for _ in 0..base_rotate {
        start = rotate_neighbour(start);
        end = rotate_neighbour(end);
    }

    /* Create roadbits out of the data for easier handling. */
    let start_roadbits = neighbour_to_road_bits(start);
    let new_roadbits = start_roadbits | neighbour_to_road_bits(end);
    let mut existing_roadbits = RoadBits::ROAD_NONE;
    for &existing_neighbour in existing {
        let mut neighbour = existing_neighbour;
        for _ in 0..base_rotate {
            neighbour = rotate_neighbour(neighbour);
        }
        existing_roadbits |= neighbour_to_road_bits(neighbour);
    }

    match slope {
        Slope::SLOPE_W => {
            /* A slope similar to a SLOPE_W. */
            match new_roadbits {
                RoadBits::ROAD_N | RoadBits::ROAD_E | RoadBits::ROAD_S => {
                    /* Cannot build anything with a turn from the low side. */
                    0
                }
                RoadBits::ROAD_X | RoadBits::ROAD_Y => {
                    /* A 'sloped' tile is going to be build. */
                    if (existing_roadbits | new_roadbits) != new_roadbits {
                        /* There is already a foundation on the tile, or at least
                         * another slope that is not compatible with the new one. */
                        return 0;
                    }
                    /* If the start is in the low part, it is automatically
                     * building the second part too. */
                    if (start_roadbits & RoadBits::ROAD_E) != RoadBits::ROAD_NONE
                        && (existing_roadbits & RoadBits::ROAD_W) == RoadBits::ROAD_NONE
                    {
                        2
                    } else {
                        1
                    }
                }
                _ => {
                    /* Roadbits causing a foundation are going to be build.
                     * When the existing roadbits are slopes (the lower bits
                     * are used), this cannot be done. */
                    if (existing_roadbits | new_roadbits) == new_roadbits {
                        return 1;
                    }
                    i32::from((existing_roadbits & RoadBits::ROAD_E) == RoadBits::ROAD_NONE)
                }
            }
        }
        Slope::SLOPE_SW => {
            /* A slope similar to a SLOPE_SW. */
            match new_roadbits {
                RoadBits::ROAD_N | RoadBits::ROAD_E => {
                    /* Cannot build anything with a turn from the low side. */
                    0
                }
                RoadBits::ROAD_X => {
                    /* A 'sloped' tile is going to be build. */
                    if (existing_roadbits | new_roadbits) != new_roadbits {
                        /* There is already a foundation on the tile, or at least
                         * another slope that is not compatible with the new one. */
                        return 0;
                    }
                    /* If the start is in the low part, it is automatically
                     * building the second part too. */
                    if (start_roadbits & RoadBits::ROAD_NE) != RoadBits::ROAD_NONE
                        && (existing_roadbits & RoadBits::ROAD_SW) == RoadBits::ROAD_NONE
                    {
                        2
                    } else {
                        1
                    }
                }
                _ => {
                    /* Roadbits causing a foundation are going to be build.
                     * When the existing roadbits are slopes (the lower bits
                     * are used), this cannot be done. */
                    i32::from((existing_roadbits & RoadBits::ROAD_NE) == RoadBits::ROAD_NONE)
                }
            }
        }
        _ => crate::services_assert::not_reached(),
    }
}

/// `ToRoadPartOrientation`: normalise all input data (tile indices) so we can easily handle it
/// without needing to call the API lots of times or create large if-elseif-elseif-else
/// constructs. The orientation, or `None` when the input is invalid.
fn to_road_part_orientation(w: &World<'_>, tile: TileIndex) -> Option<RoadPartOrientation> {
    if tile == script_map::get_tile_index(w, 0, -1) {
        return Some(RoadPartOrientation::NW);
    }
    if tile == script_map::get_tile_index(w, 1, 0) {
        return Some(RoadPartOrientation::SW);
    }
    if tile == script_map::get_tile_index(w, 0, 1) {
        return Some(RoadPartOrientation::SE);
    }
    if tile == script_map::get_tile_index(w, -1, 0) {
        return Some(RoadPartOrientation::NE);
    }
    None
}

/// `ScriptRoad::CanBuildConnectedRoadParts`: lookup function for building road parts
/// independent of whether the "building on slopes" setting is enabled or not.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptRoad::CanBuildConnectedRoadParts's (::Slope)slope_"
)]
pub(crate) fn can_build_connected_road_parts(
    w: &World<'_>,
    slope_: script_tile::Slope,
    existing: &[TileIndex],
    start: TileIndex,
    end: TileIndex,
) -> i64 {
    let slope = Slope::from_underlying(slope_.to_underlying() as u8);

    /* The start tile and end tile cannot be the same tile either. */
    if start == end {
        return -1;
    }

    let mut existing_orientations = Vec::with_capacity(existing.len());
    for &t in existing {
        let Some(orientation) = to_road_part_orientation(w, t) else {
            return -1;
        };
        existing_orientations.push(orientation);
    }

    let start_orientation = to_road_part_orientation(w, start);
    let end_orientation = to_road_part_orientation(w, end);
    let (Some(start_orientation), Some(end_orientation)) = (start_orientation, end_orientation)
    else {
        return -1;
    };

    /* Without build on slopes the characteristics are vastly different, so use
     * a different helper function (one that is much simpler). */
    i64::from(if w.shared.settings().build_on_slopes() {
        lookup_with_build_on_slopes(
            slope,
            &existing_orientations,
            start_orientation,
            end_orientation,
        )
    } else {
        lookup_without_build_on_slopes(
            slope,
            &existing_orientations,
            start_orientation,
            end_orientation,
        )
    })
}

/// `ScriptRoad::CanBuildConnectedRoadPartsHere`: lookup function for building road parts
/// independent of whether the "building on slopes" setting is enabled or not.
pub(crate) fn can_build_connected_road_parts_here(
    w: &World<'_>,
    tile: TileIndex,
    start: TileIndex,
    end: TileIndex,
) -> i64 {
    if !w.is_valid_tile(tile) || !w.is_valid_tile(start) || !w.is_valid_tile(end) {
        return -1;
    }
    if w.dimensions.distance_manhattan(tile, start) != 1
        || w.dimensions.distance_manhattan(tile, end) != 1
    {
        return -1;
    }

    let neighbours = [
        script_map::get_tile_index(w, 0, -1), // ROAD_NW
        script_map::get_tile_index(w, 1, 0),  // ROAD_SW
        script_map::get_tile_index(w, 0, 1),  // ROAD_SE
        script_map::get_tile_index(w, -1, 0), // ROAD_NE
    ];

    let rb = if w.is_normal_road_tile(tile) {
        w.get_all_road_bits(tile)
    } else {
        crate::road_map::get_any_road_bits(w.shared, tile, RoadTramType::RTT_ROAD, false)
            | crate::road_map::get_any_road_bits(w.shared, tile, RoadTramType::RTT_TRAM, false)
    };

    let mut existing = Vec::new();
    for (i, &neighbour) in (0_u8..).zip(neighbours.iter()) {
        if crate::bitmath_func::has_bit(rb.to_underlying(), i) {
            existing.push(neighbour);
        }
    }

    can_build_connected_road_parts(
        w,
        script_tile::get_slope(w, tile),
        &existing,
        start - tile,
        end - tile,
    )
}

/// `NeighbourHasReachableRoad`: check whether one can reach (possibly by building) a road piece
/// the center of the neighbouring tile. This includes roads and (drive through) stations. `rt`
/// is the road type we want to know reachability for, `start_tile` the tile to "enter" the
/// neighbouring tile and `neighbour` the direction to the neighbouring tile to "enter".
fn neighbour_has_reachable_road(
    w: &World<'_>,
    rt: GameRoadType,
    start_tile: TileIndex,
    neighbour: DiagDirection,
) -> bool {
    let neighbour_tile = w.dimensions.tile_add_by_diag_dir(start_tile, neighbour);
    if !w.get_present_road_types(neighbour_tile).test(rt) {
        return false;
    }

    match w.kind(neighbour_tile) {
        TileType::MP_ROAD => w.get_road_tile_type(neighbour_tile) != RoadTileType::Depot,

        TileType::MP_STATION => {
            if w.is_drive_through_stop_tile(neighbour_tile) {
                return crate::direction_func::diag_dir_to_axis(neighbour)
                    == w.get_drive_through_stop_axis(neighbour_tile);
            }
            false
        }

        _ => false,
    }
}

/// `ScriptRoad::GetNeighbourRoadCount`: count how many neighbours are road.
pub(crate) fn get_neighbour_road_count(w: &World<'_>, tile: TileIndex) -> i64 {
    if !w.is_valid_tile(tile) {
        return -1;
    }
    if !is_road_type_available(w.shared, get_current_road_type()) {
        return -1;
    }

    let rt = game_road_type(get_current_road_type());
    let mut neighbour: i32 = 0;

    if w.dimensions.tile_x(tile) > 0
        && neighbour_has_reachable_road(w, rt, tile, DiagDirection::DIAGDIR_NE)
    {
        neighbour += 1;
    }
    if neighbour_has_reachable_road(w, rt, tile, DiagDirection::DIAGDIR_SE) {
        neighbour += 1;
    }
    if neighbour_has_reachable_road(w, rt, tile, DiagDirection::DIAGDIR_SW) {
        neighbour += 1;
    }
    if w.dimensions.tile_y(tile) > 0
        && neighbour_has_reachable_road(w, rt, tile, DiagDirection::DIAGDIR_NW)
    {
        neighbour += 1;
    }

    i64::from(neighbour)
}

/// `ScriptRoad::GetRoadDepotFrontTile`: gets the tile in front of a road depot.
pub(crate) fn get_road_depot_front_tile(w: &World<'_>, depot: TileIndex) -> TileIndex {
    if !is_road_depot_tile(w, depot) {
        return TileIndex::INVALID_TILE;
    }

    depot
        + w.dimensions
            .tile_offs_by_diag_dir(w.get_road_depot_direction(depot))
}

/// `ScriptRoad::GetRoadStationFrontTile`: gets the tile in front of a road station.
pub(crate) fn get_road_station_front_tile(w: &World<'_>, station: TileIndex) -> TileIndex {
    if !is_road_station_tile(w, station) {
        return TileIndex::INVALID_TILE;
    }

    if w.is_bay_road_stop_tile(station) {
        return station
            + w.dimensions
                .tile_offs_by_diag_dir(w.get_bay_road_stop_dir(station));
    }

    station
        - w.dimensions
            .offs_by_axis(w.get_drive_through_stop_axis(station))
}

/// `ScriptRoad::GetDriveThroughBackTile`: gets the tile at the other end of a drive through
/// road station.
pub(crate) fn get_drive_through_back_tile(w: &World<'_>, station: TileIndex) -> TileIndex {
    if !is_drive_through_road_station_tile(w, station) {
        return TileIndex::INVALID_TILE;
    }

    station
        + w.dimensions
            .offs_by_axis(w.get_drive_through_stop_axis(station))
}

/// `ScriptRoad::_BuildRoadInternal`: internal function used by `Build(OneWay)Road(Full)`.
pub(crate) fn _build_road_internal(
    w: &World<'_>,
    start: TileIndex,
    end: TileIndex,
    one_way: bool,
    full: bool,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }
    let m = w.dimensions;
    if !enforce_precondition(start != end) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(start)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(end)) {
        return false;
    }
    if !enforce_precondition(m.tile_x(start) == m.tile_x(end) || m.tile_y(start) == m.tile_y(end)) {
        return false;
    }
    if !enforce_precondition(
        !one_way || crate::road::availability::road_type_is_road(script_host::get_road_type()),
    ) {
        return false;
    }
    if !enforce_precondition(is_road_type_available(w.shared, get_current_road_type())) {
        return false;
    }

    let axis = if m.tile_y(start) == m.tile_y(end) {
        Axis::AXIS_X
    } else {
        Axis::AXIS_Y
    };
    plan.write(&CmdBuildLongRoad {
        end_tile: end,
        start_tile: start,
        rt: script_host::get_road_type(),
        axis,
        drd: if one_way {
            DisallowedRoadDirections::DRD_NORTHBOUND
        } else {
            DisallowedRoadDirections::DRD_NONE
        },
        // The original's `(start < end) == !full` and `(start < end) != !full`.
        start_half: (start < end) != full,
        end_half: (start < end) == full,
        is_ai: true,
    });
    true
}

/// `ScriptRoad::BuildRoad`: builds a road from the center of tile start to the center of tile
/// end.
#[expect(
    clippy::used_underscore_items,
    reason = "the original's `_BuildRoadInternal`"
)]
pub(crate) fn build_road(
    w: &World<'_>,
    start: TileIndex,
    end: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    _build_road_internal(w, start, end, false, false, plan)
}

/// `ScriptRoad::BuildOneWayRoad`: builds a one-way road from the center of tile start to the
/// center of tile end.
#[expect(
    clippy::used_underscore_items,
    reason = "the original's `_BuildRoadInternal`"
)]
pub(crate) fn build_one_way_road(
    w: &World<'_>,
    start: TileIndex,
    end: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    _build_road_internal(w, start, end, true, false, plan)
}

/// `ScriptRoad::BuildRoadFull`: builds a road from the edge of tile start to the edge of tile
/// end (both included).
#[expect(
    clippy::used_underscore_items,
    reason = "the original's `_BuildRoadInternal`"
)]
pub(crate) fn build_road_full(
    w: &World<'_>,
    start: TileIndex,
    end: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    _build_road_internal(w, start, end, false, true, plan)
}

/// `ScriptRoad::BuildOneWayRoadFull`: builds a one-way road from the edge of tile start to the
/// edge of tile end (both included).
#[expect(
    clippy::used_underscore_items,
    reason = "the original's `_BuildRoadInternal`"
)]
pub(crate) fn build_one_way_road_full(
    w: &World<'_>,
    start: TileIndex,
    end: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    _build_road_internal(w, start, end, true, true, plan)
}

/// `ScriptRoad::BuildRoadDepot`: builds a road depot.
pub(crate) fn build_road_depot(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    let m = w.dimensions;
    if !enforce_precondition(tile != front) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(front)) {
        return false;
    }
    if !enforce_precondition(m.tile_x(tile) == m.tile_x(front) || m.tile_y(tile) == m.tile_y(front))
    {
        return false;
    }
    if !enforce_precondition(is_road_type_available(w.shared, get_current_road_type())) {
        return false;
    }

    let entrance_dir = match m.tile_x(tile).cmp(&m.tile_x(front)) {
        std::cmp::Ordering::Equal => {
            if m.tile_y(tile) < m.tile_y(front) {
                DiagDirection::DIAGDIR_SE
            } else {
                DiagDirection::DIAGDIR_NW
            }
        }
        std::cmp::Ordering::Less => DiagDirection::DIAGDIR_SW,
        std::cmp::Ordering::Greater => DiagDirection::DIAGDIR_NE,
    };

    plan.write(&CmdBuildRoadDepot {
        tile,
        rt: script_host::get_road_type(),
        dir: entrance_dir,
    });
    true
}

/// `ScriptRoad::_BuildRoadStationInternal`: internal function used by
/// `Build(DriveThrough)RoadStation`.
pub(crate) fn _build_road_station_internal(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    road_veh_type: RoadVehicleType,
    drive_through: bool,
    station_id: StationID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    let m = w.dimensions;
    if !enforce_precondition(tile != front) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(front)) {
        return false;
    }
    if !enforce_precondition(m.tile_x(tile) == m.tile_x(front) || m.tile_y(tile) == m.tile_y(front))
    {
        return false;
    }
    if !enforce_precondition(
        station_id == STATION_NEW
            || station_id == STATION_JOIN_ADJACENT
            || is_valid_station(w.shared, station_id),
    ) {
        return false;
    }
    if !enforce_precondition(
        road_veh_type == RoadVehicleType::ROADVEHTYPE_BUS
            || road_veh_type == RoadVehicleType::ROADVEHTYPE_TRUCK,
    ) {
        return false;
    }
    if !enforce_precondition(is_road_type_available(w.shared, get_current_road_type())) {
        return false;
    }

    let entrance_dir = m.diagdir_between_tiles(tile, front);
    let stop_type = if road_veh_type == RoadVehicleType::ROADVEHTYPE_TRUCK {
        RoadStopType::Truck
    } else {
        RoadStopType::Bus
    };
    let to_join = if is_valid_station(w.shared, station_id) {
        station_id
    } else {
        StationID::Invalid
    };
    plan.write(&CmdBuildRoadStop {
        tile,
        width: 1,
        length: 1,
        stop_type,
        is_drive_through: drive_through,
        ddir: entrance_dir,
        rt: script_host::get_road_type(),
        spec_class: RoadStopClassID::ROADSTOP_CLASS_DFLT,
        spec_index: 0,
        station_to_join: to_join,
        adjacent: station_id != STATION_JOIN_ADJACENT,
    });
    true
}

/// `ScriptRoad::BuildRoadStation`: builds a road bus or truck station.
#[expect(
    clippy::used_underscore_items,
    reason = "the original's `_BuildRoadStationInternal`"
)]
pub(crate) fn build_road_station(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    road_veh_type: RoadVehicleType,
    station_id: StationID,
    plan: &mut CommandPlan,
) -> bool {
    _build_road_station_internal(w, tile, front, road_veh_type, false, station_id, plan)
}

/// `ScriptRoad::BuildDriveThroughRoadStation`: builds a drive-through road bus or truck
/// station.
#[expect(
    clippy::used_underscore_items,
    reason = "the original's `_BuildRoadStationInternal`"
)]
pub(crate) fn build_drive_through_road_station(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    road_veh_type: RoadVehicleType,
    station_id: StationID,
    plan: &mut CommandPlan,
) -> bool {
    _build_road_station_internal(w, tile, front, road_veh_type, true, station_id, plan)
}

/// `ScriptRoad::RemoveRoad`: removes a road from one tile to another.
pub(crate) fn remove_road(
    w: &World<'_>,
    start: TileIndex,
    end: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    let m = w.dimensions;
    if !enforce_precondition(start != end) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(start)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(end)) {
        return false;
    }
    if !enforce_precondition(m.tile_x(start) == m.tile_x(end) || m.tile_y(start) == m.tile_y(end)) {
        return false;
    }
    if !enforce_precondition(is_road_type_available(w.shared, get_current_road_type())) {
        return false;
    }

    plan.write(&CmdRemoveLongRoad {
        end_tile: end,
        start_tile: start,
        rt: script_host::get_road_type(),
        axis: if m.tile_y(start) == m.tile_y(end) {
            Axis::AXIS_X
        } else {
            Axis::AXIS_Y
        },
        start_half: start < end,
        end_half: start >= end,
    });
    true
}

/// `ScriptRoad::RemoveRoadFull`: removes a road from one tile to another, including the edges of the end tiles.
pub(crate) fn remove_road_full(
    w: &World<'_>,
    start: TileIndex,
    end: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    let m = w.dimensions;
    if !enforce_precondition(start != end) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(start)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(end)) {
        return false;
    }
    if !enforce_precondition(m.tile_x(start) == m.tile_x(end) || m.tile_y(start) == m.tile_y(end)) {
        return false;
    }
    if !enforce_precondition(is_road_type_available(w.shared, get_current_road_type())) {
        return false;
    }

    plan.write(&CmdRemoveLongRoad {
        end_tile: end,
        start_tile: start,
        rt: script_host::get_road_type(),
        axis: if m.tile_y(start) == m.tile_y(end) {
            Axis::AXIS_X
        } else {
            Axis::AXIS_Y
        },
        start_half: start >= end,
        end_half: start < end,
    });
    true
}

/// `ScriptRoad::RemoveRoadDepot`: removes a road depot.
pub(crate) fn remove_road_depot(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_tile_type(tile, TileType::MP_ROAD)) {
        return false;
    }
    if !enforce_precondition(w.get_road_tile_type(tile) == RoadTileType::Depot) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

/// `ScriptRoad::RemoveRoadStation`: removes a road bus or truck station.
pub(crate) fn remove_road_station(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_tile_type(tile, TileType::MP_STATION)) {
        return false;
    }
    if !enforce_precondition(w.asserted(move |m| crate::station_map::is_station_road_stop(m, tile)))
    {
        return false;
    }

    plan.write(&CmdRemoveRoadStop {
        tile,
        width: 1,
        height: 1,
        stop_type: w.get_road_stop_type(tile),
        remove_road: false,
    });
    true
}

/// `ScriptRoad::GetBuildCost`: get the baseprice of building a road-related object.
pub(crate) fn get_build_cost(
    shared: &crate::services::Services,
    roadtype: RoadType,
    build_type: BuildType,
) -> i64 {
    if !is_road_type_available(shared, roadtype) {
        return -1;
    }

    let price = |index| crate::economy_func::get_price(shared, index, 1, None, 0);
    match build_type {
        BuildType::BT_ROAD => crate::road::road_build_cost(shared, game_road_type(roadtype)),
        BuildType::BT_DEPOT => price(Price::PR_BUILD_DEPOT_ROAD),
        BuildType::BT_BUS_STOP => price(Price::PR_BUILD_STATION_BUS),
        BuildType::BT_TRUCK_STOP => price(Price::PR_BUILD_STATION_TRUCK),
        _ => -1,
    }
}

/// `ScriptRoad::GetMaxSpeed`: get the maximum speed of road vehicles running on this road
/// type, through the native `GetRoadTypeInfo(rt)->max_speed`.
pub(crate) fn get_max_speed(shared: &crate::services::Services, road_type: RoadType) -> i64 {
    if !is_road_type_available(shared, road_type) {
        return -1;
    }

    i64::from((crate::movement::table(shared).road_type_speed)(
        game_road_type(road_type),
    ))
}

/// `ScriptRoad::GetRoadTramType`: get the `RoadTramType` of the given `RoadType`.
pub(crate) fn get_road_tram_type(roadtype: RoadType) -> RoadTramTypes {
    RoadTramTypes(
        1 << u8::from(
            crate::road::availability::get_road_tram_type(game_road_type(roadtype)).to_underlying(),
        ),
    )
}

/// `ScriptRoad::GetMaintenanceCostFactor`: get the maintenance cost factor of a road type.
pub(crate) fn get_maintenance_cost_factor(
    shared: &crate::services::Services,
    roadtype: RoadType,
) -> i64 {
    if !is_road_type_available(shared, roadtype) {
        return 0;
    }

    i64::from(
        crate::road::get_road_type_info(
            crate::type_availability::services(shared),
            game_road_type(roadtype),
        )
        .maintenance_multiplier(),
    )
}

// The exports below are the native `ScriptRoad` facade's shims: each builds the entry's
// `World` and calls the body. `script_road.hpp` and `script_road.cpp` pass tiles and script
// enums as their base integers and read the results back the same way; the script `RoadType`
// crosses as its `int32_t`.

/// `ScriptRoad::IsRoadTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_is_road_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_road_tile(&script_host::world(s), tile))
}

/// `ScriptRoad::IsRoadDepotTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_is_depot_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_road_depot_tile(&script_host::world(s), tile))
}

/// `ScriptRoad::IsRoadStationTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_is_station_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_road_station_tile(&script_host::world(s), tile))
}

/// `ScriptRoad::IsDriveThroughRoadStationTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_is_drive_through_tile(
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(is_drive_through_road_station_tile(
        &script_host::world(s),
        tile,
    ))
}

/// `ScriptRoad::IsRoadTypeAvailable`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_is_type_available(
    s: &Services,
    road_type: RoadType,
) -> u8 {
    u8::from(is_road_type_available(s.command.shared, road_type))
}

/// `ScriptRoad::GetCurrentRoadType`, as the bits of its `int`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_current_type() -> u32 {
    get_current_road_type().0.cast_unsigned()
}

/// `ScriptRoad::SetCurrentRoadType`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_set_current_type(s: &Services, road_type: RoadType) {
    set_current_road_type(s.command.shared, road_type);
}

/// `ScriptRoad::RoadVehHasPowerOnRoad`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_powered(
    s: &Services,
    engine_road_type: RoadType,
    road_road_type: RoadType,
) -> u8 {
    u8::from(road_veh_has_power_on_road(
        s.command.shared,
        engine_road_type,
        road_road_type,
    ))
}

/// `ScriptRoad::HasRoadType`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_has_type(
    s: &Services,
    tile: TileIndex,
    road_type: RoadType,
) -> u8 {
    u8::from(has_road_type(&script_host::world(s), tile, road_type))
}

/// `ScriptRoad::AreRoadTilesConnected`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_tiles_connected(
    s: &Services,
    t1: TileIndex,
    t2: TileIndex,
) -> u8 {
    u8::from(are_road_tiles_connected(&script_host::world(s), t1, t2))
}

/// `ScriptRoad::ConvertRoadType`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_convert_road_type(
    plan: &mut CommandPlan,
    s: &Services,
    start_tile: TileIndex,
    end_tile: TileIndex,
    road_type: RoadType,
) -> u8 {
    u8::from(convert_road_type(
        &script_host::world(s),
        start_tile,
        end_tile,
        road_type,
        plan,
    ))
}

/// `ScriptRoad::CanBuildConnectedRoadParts` over the script array the native wrapper converted.
/// # Safety
/// `existing` addresses `count` initialized tiles that stay live for the call.
#[allow(
    unsafe_code,
    reason = "the native facade's export and its borrowed tile array"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_road_can_build_parts(
    s: &Services,
    slope: script_tile::Slope,
    existing: *const TileIndex,
    count: usize,
    start: TileIndex,
    end: TileIndex,
) -> i64 {
    let existing = if count == 0 {
        &[][..]
    } else {
        // SAFETY: caller contract.
        unsafe { std::slice::from_raw_parts(existing, count) }
    };
    can_build_connected_road_parts(&script_host::world(s), slope, existing, start, end)
}

/// `ScriptRoad::CanBuildConnectedRoadPartsHere`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_can_build_parts_here(
    s: &Services,
    tile: TileIndex,
    start: TileIndex,
    end: TileIndex,
) -> i64 {
    can_build_connected_road_parts_here(&script_host::world(s), tile, start, end)
}

/// `ScriptRoad::GetNeighbourRoadCount`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_neighbour_count(s: &Services, tile: TileIndex) -> i64 {
    get_neighbour_road_count(&script_host::world(s), tile)
}

/// `ScriptRoad::GetRoadDepotFrontTile`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_depot_front_tile(s: &Services, depot: TileIndex) -> u32 {
    get_road_depot_front_tile(&script_host::world(s), depot).base()
}

/// `ScriptRoad::GetRoadStationFrontTile`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_station_front_tile(
    s: &Services,
    station: TileIndex,
) -> u32 {
    get_road_station_front_tile(&script_host::world(s), station).base()
}

/// `ScriptRoad::GetDriveThroughBackTile`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_drive_through_back_tile(
    s: &Services,
    station: TileIndex,
) -> u32 {
    get_drive_through_back_tile(&script_host::world(s), station).base()
}

/// `ScriptRoad::BuildRoad`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_build_road(
    plan: &mut CommandPlan,
    s: &Services,
    start: TileIndex,
    end: TileIndex,
) -> u8 {
    u8::from(build_road(&script_host::world(s), start, end, plan))
}

/// `ScriptRoad::BuildOneWayRoad`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_build_one_way_road(
    plan: &mut CommandPlan,
    s: &Services,
    start: TileIndex,
    end: TileIndex,
) -> u8 {
    u8::from(build_one_way_road(&script_host::world(s), start, end, plan))
}

/// `ScriptRoad::BuildRoadFull`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_build_road_full(
    plan: &mut CommandPlan,
    s: &Services,
    start: TileIndex,
    end: TileIndex,
) -> u8 {
    u8::from(build_road_full(&script_host::world(s), start, end, plan))
}

/// `ScriptRoad::BuildOneWayRoadFull`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_build_one_way_road_full(
    plan: &mut CommandPlan,
    s: &Services,
    start: TileIndex,
    end: TileIndex,
) -> u8 {
    u8::from(build_one_way_road_full(
        &script_host::world(s),
        start,
        end,
        plan,
    ))
}

/// `ScriptRoad::BuildRoadDepot`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_build_road_depot(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
) -> u8 {
    u8::from(build_road_depot(&script_host::world(s), tile, front, plan))
}

/// `ScriptRoad::BuildRoadStation`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_build_road_station(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
    road_veh_type: RoadVehicleType,
    station_id: u16,
) -> u8 {
    u8::from(build_road_station(
        &script_host::world(s),
        tile,
        front,
        road_veh_type,
        StationID::from_base(station_id),
        plan,
    ))
}

/// `ScriptRoad::BuildDriveThroughRoadStation`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_build_drive_through_road_station(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
    road_veh_type: RoadVehicleType,
    station_id: u16,
) -> u8 {
    u8::from(build_drive_through_road_station(
        &script_host::world(s),
        tile,
        front,
        road_veh_type,
        StationID::from_base(station_id),
        plan,
    ))
}

/// `ScriptRoad::RemoveRoad`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_remove_road(
    plan: &mut CommandPlan,
    s: &Services,
    start: TileIndex,
    end: TileIndex,
) -> u8 {
    u8::from(remove_road(&script_host::world(s), start, end, plan))
}

/// `ScriptRoad::RemoveRoadFull`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_remove_road_full(
    plan: &mut CommandPlan,
    s: &Services,
    start: TileIndex,
    end: TileIndex,
) -> u8 {
    u8::from(remove_road_full(&script_host::world(s), start, end, plan))
}

/// `ScriptRoad::RemoveRoadDepot`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_remove_road_depot(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_road_depot(&script_host::world(s), tile, plan))
}

/// `ScriptRoad::RemoveRoadStation`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_remove_road_station(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_road_station(&script_host::world(s), tile, plan))
}

/// `ScriptRoad::GetBuildCost`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_build_cost(
    s: &Services,
    roadtype: RoadType,
    build_type: BuildType,
) -> i64 {
    get_build_cost(s.command.shared, roadtype, build_type)
}

/// `ScriptRoad::GetMaxSpeed`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_max_speed(s: &Services, road_type: RoadType) -> i64 {
    get_max_speed(s.command.shared, road_type)
}

/// `ScriptRoad::GetRoadTramType`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_road_tram_type(roadtype: RoadType) -> u32 {
    u32::from(get_road_tram_type(roadtype).to_underlying())
}

/// `ScriptRoad::GetMaintenanceCostFactor`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_road_maintenance_cost_factor(
    s: &Services,
    roadtype: RoadType,
) -> i64 {
    get_maintenance_cost_factor(s.command.shared, roadtype)
}
