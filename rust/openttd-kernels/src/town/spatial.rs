/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Simulation town index. The game-state mutex serializes every access, including
//! load rebuilds. Coordinate services read live records and cannot reenter this index.
use super::{TOWN_POOL, Town};
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};
use crate::{game_state::GameState, kdtree::Kdtree, services::Services, town_type::TownID};
use std::ptr;
static TREE: GameState<Kdtree<TownID>> = GameState::new(Kdtree::new());

/// Kd-tree coordinate of a town: `TileX` or `TileY` of its `xy`.
fn coordinate(map: crate::map_func::Map, id: TownID, dim: usize) -> u16 {
    // SAFETY: The kd-tree holds only live town IDs; one field-sized load.
    let tile = unsafe { super::position(TOWN_POOL.get(id)) };
    if dim == 0 {
        map.tile_x(tile) as u16
    } else {
        map.tile_y(tile) as u16
    }
}
/// `RebuildTownKdtree`.
pub(crate) fn rebuild_town_kdtree(s: &Services) {
    let map = s.map();
    let ids = TOWN_POOL.iter().map(|t| super::index(t));
    // SAFETY: The module's contract: the mutex serializes the tree, and the closures read only
    // live towns.
    unsafe {
        (*TREE.get()).build(ids, &|id, dim| coordinate(map, id, dim), &|keys| {
            crate::kdtree::native_split(s, keys)
        });
    }
}
/// `_town_kdtree.Insert`.
pub(crate) fn insert(s: &Services, id: TownID) {
    let map = s.map();
    // SAFETY: The module's contract: the mutex serializes the tree, and the closures read only
    // live towns.
    unsafe {
        (*TREE.get()).insert(id, &|id, dim| coordinate(map, id, dim), &|keys| {
            crate::kdtree::native_split(s, keys)
        });
    }
}
/// `_town_kdtree.Remove`.
pub(crate) fn remove(s: &Services, id: TownID) {
    let map = s.map();
    // SAFETY: The module's contract: the mutex serializes the tree, and the closures read only
    // live towns.
    unsafe {
        (*TREE.get()).remove(id, &|id, dim| coordinate(map, id, dim), &|keys| {
            crate::kdtree::native_split(s, keys)
        });
    }
}
/// `_town_kdtree.FindNearest(TileX(tile), TileY(tile))`.
fn find_nearest(map: crate::map_func::Map, tile: TileIndex) -> TownID {
    // SAFETY: The module's contract: the mutex serializes the tree, and the closures read only
    // live towns.
    unsafe {
        (*TREE.get()).nearest(
            [map.tile_x(tile) as u16, map.tile_y(tile) as u16],
            &|id, dim| coordinate(map, id, dim),
        )
    }
}
/// Determines if a town is close to a tile (`IsCloseToTown`).
/// `dist` is the maximum distance to be accepted.
/// Return true if the tile is within the specified distance.
pub(crate) fn is_close_to_town(s: &Services, tile: TileIndex, dist: u32) -> bool {
    if unsafe { (*TREE.get()).count() } == 0 {
        return false;
    }
    let map = s.map();
    let t = find_nearest(map, tile);
    // SAFETY: As in `calc_closest_town_from_tile_in`.
    let xy = unsafe { super::position(TOWN_POOL.get(t)) };
    map.distance_manhattan(tile, xy) < dist
}
/// Return the town closest to the given tile within `threshold`
/// (`CalcClosestTownFromTile`), or null if there is no such town.
/// This function only uses distance; `closest_town_from_tile` also takes town
/// ownership into account.
pub(crate) fn calc_closest_town_from_tile(
    s: &Services,
    tile: TileIndex,
    threshold: u32,
) -> *const Town {
    calc_closest_town_from_tile_in(s.map(), tile, threshold)
}
/// [`calc_closest_town_from_tile`] over map dimensions the caller has already read.
fn calc_closest_town_from_tile_in(
    map: crate::map_func::Map,
    tile: TileIndex,
    threshold: u32,
) -> *const Town {
    if TOWN_POOL.num_items() == 0 {
        return ptr::null();
    }
    let tid = find_nearest(map, tile);
    let town = TOWN_POOL.get(tid);
    // SAFETY: The kd-tree holds only live town IDs; one field-sized load.
    let xy = unsafe { super::position(town) };
    if map.distance_manhattan(tile, xy) < threshold {
        town
    } else {
        ptr::null()
    }
}
/// Return the town closest (in distance or ownership) to a given tile, within a
/// given threshold (`ClosestTownFromTile`), or null if there is no such town.
/// If you only care about distance, use `calc_closest_town_from_tile`.
pub(crate) fn closest_town_from_tile(s: &Services, tile: TileIndex, threshold: u32) -> *const Town {
    closest_town_from_tile_in(&crate::map_func::World::new(s), tile, threshold)
}
/// [`closest_town_from_tile`] over the entry's map view, for a caller that has one.
pub(crate) fn closest_town_from_tile_in(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    threshold: u32,
) -> *const Town {
    let s = world.shared;
    match world.kind(tile) {
        TileType::MP_ROAD => {
            if world.is_road_depot(tile) {
                return calc_closest_town_from_tile_in(world.dimensions, tile, threshold);
            }
            if !world.has_town_owned_road(tile) {
                let tid = TownID::from_base((s.town_index)(tile.base()));
                if tid == TownID::Invalid {
                    // In the case we are generating "many random towns", this value may be
                    // TownID::Invalid().
                    if crate::genworld::generating() {
                        return calc_closest_town_from_tile_in(world.dimensions, tile, threshold);
                    }
                    native_assert!(world.assertions() => TOWN_POOL.num_items() == 0);
                    return ptr::null();
                }
                native_assert!(world.assertions() => TOWN_POOL.get_if_valid(tid).is_some());
                let town = TOWN_POOL.get(tid);
                // SAFETY: The road tile's town index names a live town.
                let xy = unsafe { super::position(town) };
                if world.dimensions.distance_manhattan(tile, xy) >= threshold {
                    return ptr::null();
                }
                return town;
            }
            // Fall through to `MP_HOUSE`.
            super::record::get_by_tile(world, tile)
        }
        TileType::MP_HOUSE => super::record::get_by_tile(world, tile),
        _ => calc_closest_town_from_tile_in(world.dimensions, tile, threshold),
    }
}
/// `Town::GetRandom`: a uniformly chosen live town, or null without towns.
pub(crate) fn get_random_town(s: &Services) -> *mut Town {
    if TOWN_POOL.num_items() == 0 {
        return ptr::null_mut();
    }
    // The iterator yields valid towns only.
    let num = s.random_range(u32::from(TOWN_POOL.num_items() as u16));
    TOWN_POOL
        .iter()
        .nth(num as usize)
        .expect("the draw is below the number of towns")
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_rebuild_index(s: *const Services) {
    rebuild_town_kdtree(unsafe { &*s });
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_calc_closest(
    s: *const Services,
    tile: u32,
    threshold: u32,
) -> *const Town {
    calc_closest_town_from_tile(unsafe { &*s }, TileIndex::from_base(tile), threshold)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_closest(
    s: *const Services,
    tile: u32,
    threshold: u32,
) -> *const Town {
    closest_town_from_tile(unsafe { &*s }, TileIndex::from_base(tile), threshold)
}
