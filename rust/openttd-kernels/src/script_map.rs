/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and manipulate map metadata (`script_map.cpp`).
//!
//! Each export builds its `World` once and passes it to the body, which reads the map
//! descriptor and tile fields at the original observation points; script API calls run under
//! the game-state mutex and cannot reset or load the map.

use crate::map_func::World;
use crate::script_host::{self, Services};
use crate::tile_type::TileIndex;

/// `ScriptMap::IsValidTile`: checks whether the given tile is valid.
pub(crate) fn is_valid_tile(w: &World<'_>, t: TileIndex) -> bool {
    w.is_valid_tile(t)
}

/// `ScriptMap::GetMapSize`: gets the number of tiles in the map.
pub(crate) fn get_map_size(w: &World<'_>) -> i64 {
    i64::from(w.shared.map_size())
}

/// `ScriptMap::GetMapSizeX`: gets the amount of tiles along the SW and NE border.
pub(crate) fn get_map_size_x(w: &World<'_>) -> i64 {
    i64::from(w.dimensions.size_x())
}

/// `ScriptMap::GetMapSizeY`: gets the amount of tiles along the SE and NW border.
pub(crate) fn get_map_size_y(w: &World<'_>) -> i64 {
    i64::from(w.size_y())
}

/// `ScriptMap::GetTileX`: gets the place along the SW/NE border (X-value).
pub(crate) fn get_tile_x(w: &World<'_>, t: TileIndex) -> i64 {
    if !w.is_valid_tile(t) {
        return -1;
    }
    i64::from(w.dimensions.tile_x(t))
}

/// `ScriptMap::GetTileY`: gets the place along the SE/NW border (Y-value).
pub(crate) fn get_tile_y(w: &World<'_>, t: TileIndex) -> i64 {
    if !w.is_valid_tile(t) {
        return -1;
    }
    i64::from(w.dimensions.tile_y(t))
}

/// `ScriptMap::GetTileIndex`: gets the `TileIndex` given a x,y-coordinate. `::TileXY` takes
/// `uint`, so each `SQInteger` truncates.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScriptMap::GetTileIndex passes SQInteger to TileXY's uint parameters"
)]
pub(crate) fn get_tile_index(w: &World<'_>, x: i64, y: i64) -> TileIndex {
    w.dimensions.tile_xy(x as u32, y as u32)
}

/// `ScriptMap::DistanceManhattan`: calculates the manhattan distance; the difference of the X
/// and Y added together.
pub(crate) fn distance_manhattan(w: &World<'_>, t1: TileIndex, t2: TileIndex) -> i64 {
    if !w.is_valid_tile(t1) || !w.is_valid_tile(t2) {
        return -1;
    }
    i64::from(w.dimensions.distance_manhattan(t1, t2))
}

/// `ScriptMap::DistanceMax`: calculates the distance between two tiles via 1D calculation.
/// This means the distance between X or the distance between Y, depending on which one is
/// bigger.
pub(crate) fn distance_max(w: &World<'_>, t1: TileIndex, t2: TileIndex) -> i64 {
    if !w.is_valid_tile(t1) || !w.is_valid_tile(t2) {
        return -1;
    }
    i64::from(w.dimensions.distance_max(t1, t2))
}

/// `ScriptMap::DistanceSquare`: the distance between two tiles squared, the X and Y
/// differences squared and added together.
pub(crate) fn distance_square(w: &World<'_>, t1: TileIndex, t2: TileIndex) -> i64 {
    if !w.is_valid_tile(t1) || !w.is_valid_tile(t2) {
        return -1;
    }
    i64::from(w.dimensions.distance_square(t1, t2))
}

/// `ScriptMap::DistanceFromEdge`: calculates the shortest distance to the edge.
pub(crate) fn distance_from_edge(w: &World<'_>, t: TileIndex) -> i64 {
    if !w.is_valid_tile(t) {
        return -1;
    }
    i64::from(w.dimensions.distance_from_edge(t, w.size_y()))
}

// The exports below are the native `ScriptMap` facade's shims: each builds the entry's `World`
// and calls the body. `script_map.hpp` passes tiles as their base integers, which
// `TileIndex` keeps.

/// `ScriptMap::IsValidTile`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_is_valid_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_valid_tile(&script_host::world(s), tile))
}

/// `ScriptMap::GetMapSize`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_size(s: &Services) -> i64 {
    get_map_size(&script_host::world(s))
}

/// `ScriptMap::GetMapSizeX`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_size_x(s: &Services) -> i64 {
    get_map_size_x(&script_host::world(s))
}

/// `ScriptMap::GetMapSizeY`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_size_y(s: &Services) -> i64 {
    get_map_size_y(&script_host::world(s))
}

/// `ScriptMap::GetTileX`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_tile_x(s: &Services, tile: TileIndex) -> i64 {
    get_tile_x(&script_host::world(s), tile)
}

/// `ScriptMap::GetTileY`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_tile_y(s: &Services, tile: TileIndex) -> i64 {
    get_tile_y(&script_host::world(s), tile)
}

/// `ScriptMap::GetTileIndex`; the tile crosses as its base integer.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_tile_index(s: &Services, x: i64, y: i64) -> u32 {
    get_tile_index(&script_host::world(s), x, y).0
}

/// `ScriptMap::DistanceManhattan`, also `ScriptTile::GetDistanceManhattanToTile`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_distance_manhattan(
    s: &Services,
    t1: TileIndex,
    t2: TileIndex,
) -> i64 {
    distance_manhattan(&script_host::world(s), t1, t2)
}

/// `ScriptMap::DistanceMax`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_distance_max(
    s: &Services,
    t1: TileIndex,
    t2: TileIndex,
) -> i64 {
    distance_max(&script_host::world(s), t1, t2)
}

/// `ScriptMap::DistanceSquare`, also `ScriptTile::GetDistanceSquareToTile`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_distance_square(
    s: &Services,
    t1: TileIndex,
    t2: TileIndex,
) -> i64 {
    distance_square(&script_host::world(s), t1, t2)
}

/// `ScriptMap::DistanceFromEdge`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_map_distance_from_edge(s: &Services, tile: TileIndex) -> i64 {
    distance_from_edge(&script_host::world(s), tile)
}

/// Raw adapter of [`distance_manhattan`] for the files no pass has finished yet.
pub(crate) fn distance_manhattan_raw(s: &Services, t1: u32, t2: u32) -> i64 {
    distance_manhattan(&script_host::world(s), TileIndex(t1), TileIndex(t2))
}

/// Raw adapter of [`get_map_size_x`] for the files no pass has finished yet.
pub(crate) fn get_map_size_x_raw(s: &Services) -> i64 {
    get_map_size_x(&script_host::world(s))
}

/// Raw adapter of [`get_tile_index`] for the files no pass has finished yet.
pub(crate) fn get_tile_index_raw(s: &Services, x: i64, y: i64) -> u32 {
    get_tile_index(&script_host::world(s), x, y).0
}

/// Raw adapter of `::IsValidTile` (`World::is_valid_tile`) for the files no pass has finished
/// yet.
pub(crate) fn is_valid_tile_raw(w: &World<'_>, t: u32) -> bool {
    w.is_valid_tile(TileIndex(t))
}
