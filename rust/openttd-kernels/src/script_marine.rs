/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and build marine (`script_marine.cpp`): the water depot, dock, buoy,
//! lock and canal tile queries, water connectivity, build costs and the bodies of the
//! build and remove wrappers, which plan their command for `ScriptObject::DoPlanned`. The
//! module contract is `script_tile.rs`'s.

use crate::direction_type::Axis;
use crate::economy_type::Price;
use crate::landscape_cmd::CmdLandscapeClear;
use crate::map_func::World;
use crate::script_error::{enforce_company_mode_valid, enforce_precondition};
use crate::script_host::{self, Services};
use crate::script_object::CommandPlan;
use crate::script_station::{STATION_JOIN_ADJACENT, STATION_NEW, is_valid_station};
use crate::station_cmd::CmdBuildDock;
use crate::station_cmd::waypoint::CmdBuildBuoy;
use crate::station_type::StationID;
use crate::tile_type::{TileIndex, TileType};
use crate::track_type::TrackBits;
use crate::transport_type::TransportType;
use crate::water_cmd::{CmdBuildCanal, CmdBuildLock, CmdBuildShipDepot};
use crate::water_map::{WaterClass, WaterTileType};

/// `ScriptMarine::BuildType`: types of water-related objects in the game.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuildType(u32);
impl BuildType {
    /// Build a dock.
    pub const BT_DOCK: Self = Self(0);
    /// Build a ship depot.
    pub const BT_DEPOT: Self = Self(1);
    /// Build a buoy.
    pub const BT_BUOY: Self = Self(2);
    /// Build a lock.
    pub const BT_LOCK: Self = Self(3);
    /// Build a canal.
    pub const BT_CANAL: Self = Self(4);
}

/// `ScriptMarine::IsWaterDepotTile`: checks whether the given tile is actually a tile with a
/// water depot.
pub(crate) fn is_water_depot_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_WATER) && w.get_water_tile_type(tile) == WaterTileType::Depot
}

/// `ScriptMarine::IsDockTile`: checks whether the given tile is actually a tile with a dock.
pub(crate) fn is_dock_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_STATION) && w.is_dock(tile)
}

/// `ScriptMarine::IsBuoyTile`: checks whether the given tile is actually a tile with a buoy.
pub(crate) fn is_buoy_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_STATION) && w.is_buoy(tile)
}

/// `ScriptMarine::IsLockTile`: checks whether the given tile is actually a tile with a lock.
pub(crate) fn is_lock_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_WATER) && w.get_water_tile_type(tile) == WaterTileType::Lock
}

/// `ScriptMarine::IsCanalTile`: checks whether the given tile is actually a tile with a canal.
pub(crate) fn is_canal_tile(w: &World<'_>, tile: TileIndex) -> bool {
    if !w.is_valid_tile(tile) {
        return false;
    }

    w.is_tile_type(tile, TileType::MP_WATER) && w.is_canal(tile)
}

/// `ScriptMarine::AreWaterTilesConnected`: checks whether the given tiles are directly
/// connected, i.e. whether a ship vehicle can travel from the center of the first tile to the
/// center of the second tile.
pub(crate) fn are_water_tiles_connected(w: &World<'_>, t1: TileIndex, t2: TileIndex) -> bool {
    if !w.is_valid_tile(t1) {
        return false;
    }
    if !w.is_valid_tile(t2) {
        return false;
    }

    /* Tiles not neighbouring */
    if w.dimensions.distance_manhattan(t1, t2) != 1 {
        return false;
    }

    let movement = crate::movement::table(w.shared);
    let mut to_other_tile = w.dimensions.diagdir_between_tiles(t2, t1);

    /* Determine the reachable tracks from the shared edge */
    let gtts1 =
        crate::track_func::track_status_to_track_bits(movement.get_tile_track_status_in_world(
            w,
            t1,
            TransportType::TRANSPORT_WATER,
            0,
            crate::direction_func::reverse_diag_dir(to_other_tile),
        )) & crate::track_func::diagdir_reaches_tracks(to_other_tile);
    if gtts1 == TrackBits::TRACK_BIT_NONE {
        return false;
    }

    to_other_tile = crate::direction_func::reverse_diag_dir(to_other_tile);
    let gtts2 =
        crate::track_func::track_status_to_track_bits(movement.get_tile_track_status_in_world(
            w,
            t2,
            TransportType::TRANSPORT_WATER,
            0,
            crate::direction_func::reverse_diag_dir(to_other_tile),
        )) & crate::track_func::diagdir_reaches_tracks(to_other_tile);

    gtts2 != TrackBits::TRACK_BIT_NONE
}

/// `ScriptMarine::BuildWaterDepot`: builds a water depot on tile.
pub(crate) fn build_water_depot(
    w: &World<'_>,
    tile: TileIndex,
    front: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    let m = w.dimensions;
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(front)) {
        return false;
    }
    if !enforce_precondition(
        (m.tile_x(front) == m.tile_x(tile)) != (m.tile_y(front) == m.tile_y(tile)),
    ) {
        return false;
    }

    plan.write(&CmdBuildShipDepot {
        tile,
        axis: if m.tile_x(front) == m.tile_x(tile) {
            Axis::AXIS_Y
        } else {
            Axis::AXIS_X
        },
    });
    true
}

/// `ScriptMarine::BuildDock`: builds a dock where tile is the tile still on land.
pub(crate) fn build_dock(
    w: &World<'_>,
    tile: TileIndex,
    station_id: StationID,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(
        station_id == STATION_NEW
            || station_id == STATION_JOIN_ADJACENT
            || is_valid_station(w.shared, station_id),
    ) {
        return false;
    }

    plan.write(&CmdBuildDock {
        tile,
        station_to_join: if is_valid_station(w.shared, station_id) {
            station_id
        } else {
            StationID::Invalid
        },
        adjacent: station_id != STATION_JOIN_ADJACENT,
    });
    true
}

/// `ScriptMarine::BuildBuoy`: builds a buoy on tile.
pub(crate) fn build_buoy(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }

    plan.write(&CmdBuildBuoy { tile });
    true
}

/// `ScriptMarine::BuildLock`: builds a lock on tile.
pub(crate) fn build_lock(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }

    plan.write(&CmdBuildLock { tile });
    true
}

/// `ScriptMarine::BuildCanal`: builds a canal on tile.
pub(crate) fn build_canal(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }

    plan.write(&CmdBuildCanal {
        tile,
        start_tile: tile,
        wc: WaterClass::Canal,
        diagonal: false,
    });
    true
}

/// `ScriptMarine::RemoveWaterDepot`: removes a water depot.
pub(crate) fn remove_water_depot(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_water_depot_tile(w, tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

/// `ScriptMarine::RemoveDock`: removes a dock.
pub(crate) fn remove_dock(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_dock_tile(w, tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

/// `ScriptMarine::RemoveBuoy`: removes a buoy.
pub(crate) fn remove_buoy(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_buoy_tile(w, tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

/// `ScriptMarine::RemoveLock`: removes a lock.
pub(crate) fn remove_lock(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_lock_tile(w, tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

/// `ScriptMarine::RemoveCanal`: removes a canal.
pub(crate) fn remove_canal(w: &World<'_>, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_company_mode_valid(w.shared) {
        return false;
    }
    if !enforce_precondition(w.is_valid_tile(tile)) {
        return false;
    }
    if !enforce_precondition(is_canal_tile(w, tile)) {
        return false;
    }

    plan.write(&CmdLandscapeClear { tile });
    true
}

/// `ScriptMarine::GetBuildCost`: get the base cost of building/clearing several things.
pub(crate) fn get_build_cost(shared: &crate::services::Services, build_type: BuildType) -> i64 {
    let price = |index| crate::economy_func::get_price(shared, index, 1, None, 0);
    match build_type {
        BuildType::BT_DOCK => price(Price::PR_BUILD_STATION_DOCK),
        BuildType::BT_DEPOT => price(Price::PR_BUILD_DEPOT_SHIP),
        BuildType::BT_BUOY => price(Price::PR_BUILD_WAYPOINT_BUOY),
        BuildType::BT_LOCK => price(Price::PR_BUILD_LOCK),
        BuildType::BT_CANAL => price(Price::PR_BUILD_CANAL),
        _ => -1,
    }
}

// The exports below are the native `ScriptMarine` facade's shims: each builds the entry's
// `World` and calls the body. `script_marine.hpp` passes tiles and the build type as their
// base integers, which their wrappers keep.

/// `ScriptMarine::IsWaterDepotTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_is_water_depot_tile(
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(is_water_depot_tile(&script_host::world(s), tile))
}

/// `ScriptMarine::IsDockTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_is_dock_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_dock_tile(&script_host::world(s), tile))
}

/// `ScriptMarine::IsBuoyTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_is_buoy_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_buoy_tile(&script_host::world(s), tile))
}

/// `ScriptMarine::IsLockTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_is_lock_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_lock_tile(&script_host::world(s), tile))
}

/// `ScriptMarine::IsCanalTile`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_is_canal_tile(s: &Services, tile: TileIndex) -> u8 {
    u8::from(is_canal_tile(&script_host::world(s), tile))
}

/// `ScriptMarine::AreWaterTilesConnected`, as a C byte.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_tiles_connected(
    s: &Services,
    t1: TileIndex,
    t2: TileIndex,
) -> u8 {
    u8::from(are_water_tiles_connected(&script_host::world(s), t1, t2))
}

/// `ScriptMarine::BuildWaterDepot`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_build_water_depot(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    front: TileIndex,
) -> u8 {
    u8::from(build_water_depot(&script_host::world(s), tile, front, plan))
}

/// `ScriptMarine::BuildDock`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_build_dock(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
    station_id: u16,
) -> u8 {
    u8::from(build_dock(
        &script_host::world(s),
        tile,
        StationID::from_base(station_id),
        plan,
    ))
}

/// `ScriptMarine::BuildBuoy`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_build_buoy(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(build_buoy(&script_host::world(s), tile, plan))
}

/// `ScriptMarine::BuildLock`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_build_lock(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(build_lock(&script_host::world(s), tile, plan))
}

/// `ScriptMarine::BuildCanal`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_build_canal(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(build_canal(&script_host::world(s), tile, plan))
}

/// `ScriptMarine::RemoveWaterDepot`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_remove_water_depot(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_water_depot(&script_host::world(s), tile, plan))
}

/// `ScriptMarine::RemoveDock`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_remove_dock(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_dock(&script_host::world(s), tile, plan))
}

/// `ScriptMarine::RemoveBuoy`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_remove_buoy(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_buoy(&script_host::world(s), tile, plan))
}

/// `ScriptMarine::RemoveLock`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_remove_lock(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_lock(&script_host::world(s), tile, plan))
}

/// `ScriptMarine::RemoveCanal`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_remove_canal(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(remove_canal(&script_host::world(s), tile, plan))
}

/// `ScriptMarine::GetBuildCost`.
#[allow(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_marine_build_cost(
    s: &Services,
    build_type: BuildType,
) -> i64 {
    get_build_cost(s.command.shared, build_type)
}
