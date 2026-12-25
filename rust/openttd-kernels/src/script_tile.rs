/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and manipulate tiles (`script_tile.cpp`): the tile queries, the
//! build costs and the `PlantTreeRectangle` preconditions.
//!
//! Each export builds its `World` once and passes it to the body, which reads canonical tile
//! fields at the original observation points; script API calls run under the game-state
//! mutex and cannot reset or load the map. The native command wrappers keep their
//! `ScriptObject::Command<...>::Do` call, which may throw `Script_Suspend`, so it never runs
//! on a Rust frame: the precondition entry returns what the command needs.
//!
//! The script enums cross as the bits of their C++ value (`uint32_t`) and truncate where the
//! original casts to the in-game `uint8_t` enum.

use crate::cargo_type::CargoType;
use crate::company_type::Owner;
use crate::direction_type::DiagDirection;
use crate::economy_type::Price;
use crate::landscape_cmd::{CmdLandscapeClear, CmdLevelLand, CmdTerraformLand};
use crate::map_func::World;
use crate::map_type::LevelMode;
use crate::road_map::RoadTileType;
use crate::road_type::{RoadTramType, RoadType};
use crate::script_cargo::is_valid_cargo;
use crate::script_company::{self, CompanyID};
use crate::script_error::{
    enforce_company_mode_valid, enforce_deity_or_company_mode_valid, enforce_precondition,
};
use crate::script_host::{self, Services};
use crate::script_map;
use crate::script_object::CommandPlan;
use crate::settings_type::settings_game;
use crate::slope_type::Slope as GameSlope;
use crate::station::{Ctx, acceptance_around_tiles, production_around_tiles};
use crate::station_type::CA_UNMODIFIED;
use crate::tile_type::{TileIndex, TileType};
use crate::town::Town;
use crate::town_type::TownID;
use crate::track_type::TrackdirBits;
use crate::tree_map::TreeGround;
use crate::tree_map::TreeType;
use crate::trees::PlantTreeArgs;

/// `ScriptTile::Slope`: enumeration for the slope-type.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slope(u32);
crate::enum_type::impl_underlying!(Slope, u32; to_underlying);
impl Slope {
    /// Indicates the slope is steep (The corner opposite of the not-raised corner is raised
    /// two times).
    pub const SLOPE_STEEP: Self =
        Self(crate::slope_type::Slope::SLOPE_STEEP.to_underlying() as u32);
    /// Bit mask containing all 'simple' slopes. Does not appear as a slope.
    pub const SLOPE_ELEVATED: Self =
        Self(crate::slope_type::Slope::SLOPE_ELEVATED.to_underlying() as u32);
    /// An invalid slope.
    pub const SLOPE_INVALID: Self = Self(0xFFFF);
}

/// `ScriptTile::Corner`: enumeration for corners of tiles.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Corner(u32);

/// `ScriptTile::TransportType`: the types of transport, over the enum's signed `int` (it
/// holds `TRANSPORT_INVALID = -1`); the C++ facade passes its bits as `uint32_t`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TransportType(i32);
impl TransportType {
    /// Tile with rail.
    pub const TRANSPORT_RAIL: Self =
        Self(crate::transport_type::TransportType::TRANSPORT_RAIL.to_underlying() as i32);
    /// Tile with road.
    pub const TRANSPORT_ROAD: Self =
        Self(crate::transport_type::TransportType::TRANSPORT_ROAD.to_underlying() as i32);
    /// Tile with navigable waterways.
    pub const TRANSPORT_WATER: Self =
        Self(crate::transport_type::TransportType::TRANSPORT_WATER.to_underlying() as i32);
    /// Tile with airport.
    pub const TRANSPORT_AIR: Self =
        Self(crate::transport_type::TransportType::TRANSPORT_AIR.to_underlying() as i32);
}

/// `ScriptTile::BuildType`: get the base cost for building/clearing several things.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildType(u32);
impl BuildType {
    /// Build a foundation under something.
    pub const BT_FOUNDATION: Self = Self(0);
    /// Terraform.
    pub const BT_TERRAFORM: Self = Self(1);
    /// Build trees.
    pub const BT_BUILD_TREES: Self = Self(2);
    /// Clear a tile with just grass.
    pub const BT_CLEAR_GRASS: Self = Self(3);
    /// Clear a rough tile.
    pub const BT_CLEAR_ROUGH: Self = Self(4);
    /// Clear a tile with rocks.
    pub const BT_CLEAR_ROCKY: Self = Self(5);
    /// Clear a tile with farm fields.
    pub const BT_CLEAR_FIELDS: Self = Self(6);
    /// Clear a tile with a house.
    pub const BT_CLEAR_HOUSE: Self = Self(7);
    /// Clear a tile with either river or sea.
    pub const BT_CLEAR_WATER: Self = Self(8);
}

/// `ScriptTile::TerrainType`: the types of terrain a tile can have.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TerrainType(u32);
impl TerrainType {
    /// A normal tile (default); not desert, rainforest or snow.
    pub const TERRAIN_NORMAL: Self = Self(0);
    /// A tile in the desert.
    pub const TERRAIN_DESERT: Self = Self(1);
    /// A tile in the rainforest.
    pub const TERRAIN_RAINFOREST: Self = Self(2);
    /// A tile on or above the snowline level.
    pub const TERRAIN_SNOW: Self = Self(3);
}

/// `ScriptTile::IsBuildable`: check if this tile is buildable, i.e. no things on it that
/// needs demolishing.
pub(crate) fn is_buildable(w: &World<'_>, tile: TileIndex) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }
    if !w.is_valid_tile(tile) {
        return false;
    }

    match w.kind(tile) {
        TileType::MP_CLEAR | TileType::MP_TREES => true,
        TileType::MP_WATER => w.is_coast(tile),
        TileType::MP_ROAD => {
            /* Tram bits aren't considered buildable */
            if w.get_road_type_tram(tile) != RoadType::INVALID_ROADTYPE {
                return false;
            }
            /* Depots and crossings aren't considered buildable */
            if w.get_road_tile_type(tile) != RoadTileType::Normal {
                return false;
            }
            if !crate::bitmath_func::has_exactly_one_bit(
                w.get_road_bits(tile, RoadTramType::RTT_ROAD)
                    .to_underlying(),
            ) {
                return false;
            }
            if w.is_road_owner(tile, RoadTramType::RTT_ROAD, Owner::OWNER_TOWN) {
                return true;
            }
            if w.is_road_owner(tile, RoadTramType::RTT_ROAD, script_host::get_company()) {
                return true;
            }
            false
        }
        _ => false,
    }
}

/// `ScriptTile::IsBuildableRectangle`: check if this tile is buildable in a rectangle around a
/// tile, with the entry tile as top-left. The bounds compare `SQInteger` sums with `uint`
/// coordinates, which wrap as the original loop's do.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTile::IsBuildableRectangle's uint tx and ty from ScriptMap::GetTileX and GetTileY"
)]
pub(crate) fn is_buildable_rectangle(
    w: &World<'_>,
    tile: TileIndex,
    width: i64,
    height: i64,
) -> bool {
    /* Check whether we can extract valid X and Y */
    if !w.is_valid_tile(tile) || width < 1 || height < 1 {
        return false;
    }

    let tx = script_map::get_tile_x(w, tile) as u32;
    let ty = script_map::get_tile_y(w, tile) as u32;

    let mut x = tx;
    while i64::from(x) < width.wrapping_add(i64::from(tx)) {
        let mut y = ty;
        while i64::from(y) < height.wrapping_add(i64::from(ty)) {
            if !is_buildable(w, script_map::get_tile_index(w, i64::from(x), i64::from(y))) {
                return false;
            }
            y = y.wrapping_add(1);
        }
        x = x.wrapping_add(1);
    }

    true
}

/// `ScriptTile::IsSeaTile`: checks whether the given tile is actually a sea tile.
pub(crate) fn is_sea_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_WATER) && w.is_sea(tile)
}

/// `ScriptTile::IsRiverTile`: checks whether the given tile is actually a river tile.
pub(crate) fn is_river_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_WATER) && w.is_river(tile)
}

/// `ScriptTile::IsWaterTile`: checks whether the given tile is actually a water tile.
pub(crate) fn is_water_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_WATER) && !w.is_coast(tile)
}

/// `ScriptTile::IsCoastTile`: checks whether the given tile is actually a coast tile.
pub(crate) fn is_coast_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    (w.is_tile_type(tile, TileType::MP_WATER) && w.is_coast(tile))
        || (w.is_tile_type(tile, TileType::MP_TREES)
            && w.asserted(move |m| crate::tree_map::get_tree_ground(m, tile))
                == TreeGround::TREE_GROUND_SHORE)
}

/// `ScriptTile::IsStationTile`: checks whether the given tile is a station tile of any
/// station.
pub(crate) fn is_station_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_STATION)
}

/// The bits `ScriptTile::IsSteepSlope` and `IsHalftileSlope` accept:
/// `SLOPE_ELEVATED | SLOPE_STEEP | SLOPE_HALFTILE_MASK`, the last the in-game mask.
const KNOWN_SLOPE_BITS: u32 = Slope::SLOPE_ELEVATED.0
    | Slope::SLOPE_STEEP.0
    | crate::slope_type::Slope::SLOPE_HALFTILE_MASK.to_underlying() as u32;

/// `ScriptTile::IsSteepSlope`: check if a tile has a steep slope.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptTile::IsSteepSlope's (::Slope)slope"
)]
pub(crate) fn is_steep_slope(slope: Slope) -> bool {
    if (slope.0 & !KNOWN_SLOPE_BITS) != 0 {
        return false;
    }

    crate::slope_func::is_steep_slope(crate::slope_type::Slope::from_underlying(slope.0 as u8))
}

/// `ScriptTile::IsHalftileSlope`: check if a tile has a halftile slope.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptTile::IsHalftileSlope's (::Slope)slope"
)]
pub(crate) fn is_halftile_slope(slope: Slope) -> bool {
    if (slope.0 & !KNOWN_SLOPE_BITS) != 0 {
        return false;
    }

    crate::slope_func::is_halftile_slope(crate::slope_type::Slope::from_underlying(slope.0 as u8))
}

/// `ScriptTile::HasTreeOnTile`: check if the tile has any tree on it.
pub(crate) fn has_tree_on_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_TREES)
}

/// `ScriptTile::IsFarmTile`: check if the tile is a farmland tile.
pub(crate) fn is_farm_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_CLEAR)
        && crate::clear_map::ClearTile::new(w, tile)
            .is_clear_ground(crate::clear_map::ClearGround::CLEAR_FIELDS)
}

/// `ScriptTile::IsRockTile`: check if the tile is a rock tile.
pub(crate) fn is_rock_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_CLEAR)
        && crate::clear_map::ClearTile::new(w, tile).get_clear_ground()
            == crate::clear_map::ClearGround::CLEAR_ROCKS
}

/// `ScriptTile::IsRoughTile`: check if the tile is a rough tile.
pub(crate) fn is_rough_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_CLEAR)
        && crate::clear_map::ClearTile::new(w, tile).get_clear_ground()
            == crate::clear_map::ClearGround::CLEAR_ROUGH
}

/// `ScriptTile::IsSnowTile`: check if the tile without buildings or infrastructure is a snow
/// tile.
pub(crate) fn is_snow_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_CLEAR)
        && crate::clear_map::ClearTile::new(w, tile).is_snow_tile()
}

/// `ScriptTile::IsDesertTile`: check if the tile without buildings or infrastructure is a
/// desert tile.
pub(crate) fn is_desert_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_CLEAR)
        && crate::clear_map::ClearTile::new(w, tile)
            .is_clear_ground(crate::clear_map::ClearGround::CLEAR_DESERT)
}

/// `ScriptTile::IsHouseTile`: check if the tile is a house tile.
pub(crate) fn is_house_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_HOUSE)
}

/// `ScriptTile::GetTerrainType`: get the type of terrain regardless of buildings or
/// infrastructure, through the `NewGRF` `GetTerrainType`.
pub(crate) fn get_terrain_type(w: &World<'_>, tile: TileIndex) -> TerrainType {
    if !w.is_valid_tile(tile) {
        return TerrainType::TERRAIN_NORMAL;
    }

    match crate::newgrf_commons::get_terrain_type(
        w,
        tile,
        crate::newgrf_commons::TileContext::TCX_NORMAL,
    ) {
        1 => TerrainType::TERRAIN_DESERT,
        2 => TerrainType::TERRAIN_RAINFOREST,
        4 => TerrainType::TERRAIN_SNOW,
        _ => TerrainType::TERRAIN_NORMAL,
    }
}

/// `ScriptTile::GetSlope`: get the slope of a tile.
pub(crate) fn get_slope(w: &World<'_>, tile: TileIndex) -> Slope {
    if !w.is_valid_tile(tile) {
        return Slope::SLOPE_INVALID;
    }

    Slope(u32::from(w.tile_slope(tile).to_underlying()))
}

/// `ScriptTile::GetComplementSlope`: get the complement of the slope.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptTile::GetComplementSlope's (::Slope)slope"
)]
pub(crate) fn get_complement_slope(slope: Slope) -> Slope {
    if (slope.0 & !Slope::SLOPE_ELEVATED.0) != 0 {
        return Slope::SLOPE_INVALID;
    }

    Slope(u32::from(
        crate::slope_func::complement_slope(crate::slope_type::Slope::from_underlying(
            slope.0 as u8,
        ))
        .to_underlying(),
    ))
}

/// `ScriptTile::GetMinHeight`: get the minimal height on a tile.
pub(crate) fn get_min_height(w: &World<'_>, tile: TileIndex) -> i64 {
    if !w.is_valid_tile(tile) {
        return -1;
    }

    i64::from(w.tile_z(tile))
}

/// `ScriptTile::GetMaxHeight`: get the maximal height on a tile.
pub(crate) fn get_max_height(w: &World<'_>, tile: TileIndex) -> i64 {
    if !w.is_valid_tile(tile) {
        return -1;
    }

    i64::from(w.tile_max_z(tile))
}

/// `ScriptTile::GetCornerHeight`: get the height of a certain corner of a tile.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptTile::GetCornerHeight's (::Corner)corner"
)]
pub(crate) fn get_corner_height(w: &World<'_>, tile: TileIndex, corner: Corner) -> i64 {
    let game_corner = crate::slope_type::Corner::from_underlying(corner.0 as u8);
    if !w.is_valid_tile(tile) || !crate::slope_func::is_valid_corner(game_corner) {
        return -1;
    }

    let (slope, z) = w.tile_slope_z(tile);
    i64::from(z.wrapping_add(crate::landscape::get_slope_z_in_corner(slope, game_corner)))
}

/// `ScriptTile::GetOwner`: get the owner of the tile.
pub(crate) fn get_owner(w: &World<'_>, tile: TileIndex) -> CompanyID {
    if !w.is_valid_tile(tile) {
        return CompanyID::COMPANY_INVALID;
    }
    if w.is_tile_type(tile, TileType::MP_HOUSE) {
        return CompanyID::COMPANY_INVALID;
    }
    if w.is_tile_type(tile, TileType::MP_INDUSTRY) {
        return CompanyID::COMPANY_INVALID;
    }

    script_company::resolve_company_id(
        w.shared,
        script_company::to_script_company_id(w.owner(tile)),
    )
}

/// `ScriptTile::HasTransportType`: checks whether the given tile contains parts suitable for
/// the given `TransportType`.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptTile::HasTransportType's (::TransportType)transport_type"
)]
pub(crate) fn has_transport_type(
    w: &World<'_>,
    tile: TileIndex,
    transport_type: TransportType,
) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    let mode = crate::transport_type::TransportType::from_underlying(transport_type.0 as u8);
    let movement = crate::movement::table(w.shared);
    let status = |sub_mode| {
        movement.get_tile_track_status_in_world(
            w,
            tile,
            mode,
            sub_mode,
            DiagDirection::INVALID_DIAGDIR,
        )
    };
    if transport_type == TransportType::TRANSPORT_ROAD {
        crate::track_func::track_status_to_trackdir_bits(status(0))
            != TrackdirBits::TRACKDIR_BIT_NONE
            || crate::track_func::track_status_to_trackdir_bits(status(1))
                != TrackdirBits::TRACKDIR_BIT_NONE
    } else {
        crate::track_func::track_status_to_trackdir_bits(status(0))
            != TrackdirBits::TRACKDIR_BIT_NONE
    }
}

/// `ScriptTile::RaiseTile`: raise the given corners of the tile.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ScriptTile::RaiseTile's (::Slope)slope"
)]
pub(crate) fn raise_tile(
    w: &World<'_>,
    tile: TileIndex,
    slope: Slope,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(i64::from(tile.base()) < script_map::get_map_size(w)) {
        return false;
    }

    plan.write(&CmdTerraformLand {
        tile,
        slope: GameSlope::from_underlying(slope.0 as u8),
        dir_up: true,
    });
    true
}

/// `ScriptTile::LowerTile`: lower the given corners of the tile.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ScriptTile::LowerTile's (::Slope)slope"
)]
pub(crate) fn lower_tile(
    w: &World<'_>,
    tile: TileIndex,
    slope: Slope,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(i64::from(tile.base()) < script_map::get_map_size(w)) {
        return false;
    }

    plan.write(&CmdTerraformLand {
        tile,
        slope: GameSlope::from_underlying(slope.0 as u8),
        dir_up: false,
    });
    true
}

/// `ScriptTile::LevelTiles`: level all tiles in the rectangle between `start_tile` and
/// `end_tile` so they are at the same height.
pub(crate) fn level_tiles(
    w: &World<'_>,
    start_tile: TileIndex,
    end_tile: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(i64::from(start_tile.base()) < script_map::get_map_size(w)) {
        return false;
    }
    if !enforce_precondition(i64::from(end_tile.base()) < script_map::get_map_size(w)) {
        return false;
    }

    plan.write(&CmdLevelLand {
        tile: end_tile,
        start_tile,
        diagonal: false,
        lm: LevelMode::LM_LEVEL,
    });
    true
}

/// `ScriptTile::DemolishTile`: destroy everything on the given tile.
pub(crate) fn demolish_tile(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_or_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

/// `ScriptTile::PlantTree`: create a random tree on a tile.
pub(crate) fn plant_tree(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }

    plan.write(&PlantTreeArgs {
        tile: tile.base(),
        start_tile: tile.base(),
        tree_to_plant: TreeType::TREE_INVALID.to_underlying(),
        diagonal: false,
    });
    true
}

/// `ScriptTile::PlantTreeRectangle`: create a random tree on a rectangle of tiles.
pub(crate) fn plant_tree_rectangle(
    w: &World<'_>,
    tile: TileIndex,
    width: i64,
    height: i64,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition((1..=20).contains(&width)) {
        return false;
    }
    if !enforce_precondition((1..=20).contains(&height)) {
        return false;
    }
    let end_tile = tile_add_wrap(w, tile, width - 1, height - 1);
    if !enforce_precondition(w.is_valid_tile(end_tile)) {
        return false;
    }

    plan.write(&PlantTreeArgs {
        tile: tile.base(),
        start_tile: end_tile.base(),
        tree_to_plant: TreeType::TREE_INVALID.to_underlying(),
        diagonal: false,
    });
    true
}

/// `TileAddWrap(tile, addx, addy)`, with `construction.freeform_edges` read at the call; the
/// `SQInteger` offsets convert to its `int` parameters.
#[allow(
    clippy::cast_possible_truncation,
    reason = "ScriptTile::PlantTreeRectangle passes SQInteger offsets to TileAddWrap's int parameters"
)]
fn tile_add_wrap(w: &World<'_>, tile: TileIndex, x: i64, y: i64) -> TileIndex {
    w.dimensions.tile_add_wrap(
        tile,
        x as i32,
        y as i32,
        w.size_y(),
        settings_game().construction.freeform_edges.get(),
    )
}

/// `ScriptTile::GetBuildCost`: get the base cost for building/clearing several things.
pub(crate) fn get_build_cost(shared: &crate::services::Services, build_type: BuildType) -> i64 {
    let price = |index| crate::economy_func::get_price(shared, index, 1, None, 0);
    match build_type {
        BuildType::BT_FOUNDATION => price(Price::PR_BUILD_FOUNDATION),
        BuildType::BT_TERRAFORM => price(Price::PR_TERRAFORM),
        BuildType::BT_BUILD_TREES => price(Price::PR_BUILD_TREES),
        BuildType::BT_CLEAR_GRASS => price(Price::PR_CLEAR_GRASS),
        BuildType::BT_CLEAR_ROUGH => price(Price::PR_CLEAR_ROUGH),
        BuildType::BT_CLEAR_ROCKY => price(Price::PR_CLEAR_ROCKS),
        BuildType::BT_CLEAR_FIELDS => price(Price::PR_CLEAR_FIELDS),
        BuildType::BT_CLEAR_HOUSE => price(Price::PR_CLEAR_HOUSE),
        BuildType::BT_CLEAR_WATER => price(Price::PR_CLEAR_WATER),
        _ => -1,
    }
}

/// `ScriptTile::GetCargoAcceptance`: check how much cargo this tile accepts.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "GetCargoAcceptance passes SQInteger extents and (int)CA_UNMODIFIED to GetAcceptanceAroundTiles' int parameters"
)]
pub(crate) fn get_cargo_acceptance(
    w: &World<'_>,
    tile: TileIndex,
    cargo_type: CargoType,
    width: i64,
    height: i64,
    radius: i64,
) -> i64 {
    if !w.is_valid_tile(tile)
        || width <= 0
        || height <= 0
        || radius < 0
        || !is_valid_cargo(cargo_type)
    {
        return -1;
    }

    let c = Ctx::from_world(w);
    let acceptance = acceptance_around_tiles(
        tile,
        width as i32,
        height as i32,
        if settings_game().station.modified_catchment.get() {
            radius as i32
        } else {
            CA_UNMODIFIED as i32
        },
        std::ptr::null_mut(),
        &c,
        w,
    );
    i64::from(acceptance[usize::from(cargo_type.base())])
}

/// `ScriptTile::GetCargoProduction`: checks how many producers in the radius produces this
/// cargo.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "GetCargoProduction passes SQInteger extents and (int)CA_UNMODIFIED to GetProductionAroundTiles' int parameters"
)]
pub(crate) fn get_cargo_production(
    w: &World<'_>,
    tile: TileIndex,
    cargo_type: CargoType,
    width: i64,
    height: i64,
    radius: i64,
) -> i64 {
    if !w.is_valid_tile(tile)
        || width <= 0
        || height <= 0
        || radius < 0
        || !is_valid_cargo(cargo_type)
    {
        return -1;
    }

    let c = Ctx::from_world(w);
    let produced = production_around_tiles(
        tile,
        width as i32,
        height as i32,
        if settings_game().station.modified_catchment.get() {
            radius as i32
        } else {
            CA_UNMODIFIED as i32
        },
        &c,
        w,
    );
    i64::from(produced[usize::from(cargo_type.base())])
}

/// `t->index` of a town `ClosestTownFromTile` returned, or `TownID::Invalid()`.
fn town_index(town: *const Town) -> TownID {
    if town.is_null() {
        TownID::Invalid
    } else {
        crate::town::index(town)
    }
}

/// `ScriptTile::GetTownAuthority`: find out which town has the local authority of a tile.
pub(crate) fn get_town_authority(w: &World<'_>, tile: TileIndex) -> TownID {
    if !w.is_valid_tile(tile) {
        return TownID::Invalid;
    }

    let town = crate::town::spatial::closest_town_from_tile_in(
        w,
        tile,
        u32::from(crate::town::authority_distance()),
    );
    town_index(town)
}

/// `ScriptTile::GetClosestTown`: find the town that is closest to a tile.
pub(crate) fn get_closest_town(w: &World<'_>, tile: TileIndex) -> TownID {
    if !w.is_valid_tile(tile) {
        return TownID::Invalid;
    }

    let town = crate::town::spatial::closest_town_from_tile_in(w, tile, u32::MAX);
    town_index(town)
}

// The exports below are the native `ScriptTile` facade's shims: each builds the entry's
// `World` and calls the body. `script_tile.hpp` passes tiles and script enums as their base
// integers, which their wrappers keep, and reads the enums back the same way.

/// `ScriptTile::IsBuildable`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_buildable(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_buildable(&script_host::world(s), tile))
}

/// `ScriptTile::IsBuildableRectangle`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_buildable_rectangle(
    s: &Services,
    tile: TileIndex,
    width: i64,
    height: i64,
) -> u8 {
    u8::from(is_buildable_rectangle(
        &script_host::world(s),
        tile,
        width,
        height,
    ))
}

/// `ScriptTile::IsSeaTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_sea(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_sea_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsRiverTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_river(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_river_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsWaterTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_water(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_water_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsCoastTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_coast(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_coast_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsStationTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_station(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_station_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsSteepSlope`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_steep_slope(slope: Slope) -> u8 {
    u8::from(is_steep_slope(slope))
}

/// `ScriptTile::IsHalftileSlope`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_halftile_slope(slope: Slope) -> u8 {
    u8::from(is_halftile_slope(slope))
}

/// `ScriptTile::HasTreeOnTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_has_tree(s: &Services, tile: TileIndex) -> u8 {
    u8::from(has_tree_on_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsFarmTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_farm(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_farm_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsRockTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_rock(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_rock_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsRoughTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_rough(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_rough_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsSnowTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_snow(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_snow_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsDesertTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_desert(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_desert_tile(&script_host::world(s), tile))
}

/// `ScriptTile::IsHouseTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_is_house(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_house_tile(&script_host::world(s), tile))
}

/// `ScriptTile::GetTerrainType`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_terrain_type(s: &Services, tile: TileIndex) -> u32 {
    get_terrain_type(&script_host::world(s), tile).0
}

/// `ScriptTile::GetSlope`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_slope(s: &Services, tile: TileIndex) -> u32 {
    get_slope(&script_host::world(s), tile).0
}

/// `ScriptTile::GetComplementSlope`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_complement_slope(slope: Slope) -> u32 {
    get_complement_slope(slope).0
}

/// `ScriptTile::GetMinHeight`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_min_height(s: &Services, tile: TileIndex) -> i64 {
    get_min_height(&script_host::world(s), tile)
}

/// `ScriptTile::GetMaxHeight`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_max_height(s: &Services, tile: TileIndex) -> i64 {
    get_max_height(&script_host::world(s), tile)
}

/// `ScriptTile::GetCornerHeight`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_corner_height(
    s: &Services,
    tile: TileIndex,
    corner: Corner,
) -> i64 {
    get_corner_height(&script_host::world(s), tile, corner)
}

/// `ScriptTile::GetOwner`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_owner(s: &Services, tile: TileIndex) -> i32 {
    get_owner(&script_host::world(s), tile).to_underlying()
}

/// `ScriptTile::HasTransportType`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_has_transport_type(
    s: &Services,
    tile: TileIndex,
    transport_type: TransportType,
) -> u8 {
    u8::from(has_transport_type(
        &script_host::world(s),
        tile,
        transport_type,
    ))
}

/// `ScriptTile::GetBuildCost`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_build_cost(s: &Services, build_type: BuildType) -> i64 {
    get_build_cost(s.command.shared, build_type)
}

/// `ScriptTile::RaiseTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_raise_tile(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    slope: Slope,
) -> u8 {
    u8::from(raise_tile(&script_host::world(s), tile, slope, plan))
}

/// `ScriptTile::LowerTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_lower_tile(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    slope: Slope,
) -> u8 {
    u8::from(lower_tile(&script_host::world(s), tile, slope, plan))
}

/// `ScriptTile::LevelTiles`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_level_tiles(
    plan: &mut CommandPlan,
    s: &Services,
    start_tile: TileIndex,
    end_tile: TileIndex,
) -> u8 {
    u8::from(level_tiles(
        &script_host::world(s),
        start_tile,
        end_tile,
        plan,
    ))
}

/// `ScriptTile::DemolishTile`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_demolish_tile(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(demolish_tile(&script_host::world(s), tile, plan))
}

/// `ScriptTile::PlantTree`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_plant_tree(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(plant_tree(&script_host::world(s), tile, plan))
}

/// `ScriptTile::PlantTreeRectangle`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_plant_tree_rectangle(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    width: i64,
    height: i64,
) -> u8 {
    u8::from(plant_tree_rectangle(
        &script_host::world(s),
        tile,
        width,
        height,
        plan,
    ))
}

/// `ScriptTile::GetCargoAcceptance`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_cargo_acceptance(
    s: &Services,
    tile: TileIndex,
    cargo_type: u8,
    width: i64,
    height: i64,
    radius: i64,
) -> i64 {
    get_cargo_acceptance(
        &script_host::world(s),
        tile,
        CargoType::from_base(cargo_type),
        width,
        height,
        radius,
    )
}

/// `ScriptTile::GetCargoProduction`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_cargo_production(
    s: &Services,
    tile: TileIndex,
    cargo_type: u8,
    width: i64,
    height: i64,
    radius: i64,
) -> i64 {
    get_cargo_production(
        &script_host::world(s),
        tile,
        CargoType::from_base(cargo_type),
        width,
        height,
        radius,
    )
}

/// `ScriptTile::GetTownAuthority`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_town_authority(s: &Services, tile: TileIndex) -> u16 {
    get_town_authority(&script_host::world(s), tile).base()
}

/// `ScriptTile::GetClosestTown`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_tile_closest_town(s: &Services, tile: TileIndex) -> u16 {
    get_closest_town(&script_host::world(s), tile).base()
}
