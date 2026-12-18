/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Simulation town index. The game-state mutex serializes every access, including
//! load rebuilds. Coordinate services read live records and cannot reenter this index.
use super::TownRef;
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};
use crate::{game_state::GameState, kdtree::Kdtree, services::Services, town_type::TownID};
use std::ptr;
static TREE: GameState<Kdtree<TownID>> = GameState::new(Kdtree::new());

/// Kd-tree coordinate of a town: `TileX` or `TileY` of its `xy`.
fn coordinate(s: &Services, map: crate::map_func::Map, id: TownID, dim: usize) -> u16 {
    let owner = (s.town_owner_by_id)(u32::from(id.base()));
    let tile = unsafe { super::position(owner) };
    if dim == 0 {
        map.tile_x(tile) as u16
    } else {
        map.tile_y(tile) as u16
    }
}
/// `RebuildTownKdtree`.
pub(crate) fn rebuild_town_kdtree(s: &Services) {
    let map = s.map();
    let ids = super::iterate(|from| (s.town_next_id)(from));
    unsafe {
        (*TREE.get()).build(ids, &|id, dim| coordinate(s, map, id, dim), &|keys| {
            crate::kdtree::native_split(s, keys)
        });
    }
}
/// `_town_kdtree.Insert`.
pub(crate) fn insert(s: &Services, id: TownID) {
    let map = s.map();
    unsafe {
        (*TREE.get()).insert(id, &|id, dim| coordinate(s, map, id, dim), &|keys| {
            crate::kdtree::native_split(s, keys)
        });
    }
}
/// `_town_kdtree.Remove`.
pub(crate) fn remove(s: &Services, id: TownID) {
    let map = s.map();
    unsafe {
        (*TREE.get()).remove(id, &|id, dim| coordinate(s, map, id, dim), &|keys| {
            crate::kdtree::native_split(s, keys)
        });
    }
}
/// `_town_kdtree.FindNearest(TileX(tile), TileY(tile))`.
fn find_nearest(s: &Services, map: crate::map_func::Map, tile: TileIndex) -> TownID {
    unsafe {
        (*TREE.get()).nearest(
            [map.tile_x(tile) as u16, map.tile_y(tile) as u16],
            &|id, dim| coordinate(s, map, id, dim),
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
    let t = find_nearest(s, map, tile);
    let xy = unsafe { super::position((s.town_owner_by_id)(u32::from(t.base()))) };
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
) -> *const crate::town_type::TownHandle {
    calc_closest_town_from_tile_in(s, s.map(), tile, threshold)
}
/// [`calc_closest_town_from_tile`] over map dimensions the caller has already read.
fn calc_closest_town_from_tile_in(
    s: &Services,
    map: crate::map_func::Map,
    tile: TileIndex,
    threshold: u32,
) -> *const crate::town_type::TownHandle {
    if (s.town_count)() == 0 {
        return ptr::null();
    }
    let tid = find_nearest(s, map, tile);
    // SAFETY: The kd-tree holds only live town IDs, so the owner record is live.
    let xy = unsafe { super::position((s.town_owner_by_id)(u32::from(tid.base()))) };
    if map.distance_manhattan(tile, xy) < threshold {
        (s.town_by_id)(u32::from(tid.base()))
    } else {
        ptr::null()
    }
}
/// Return the town closest (in distance or ownership) to a given tile, within a
/// given threshold (`ClosestTownFromTile`), or null if there is no such town.
/// If you only care about distance, use `calc_closest_town_from_tile`.
pub(crate) fn closest_town_from_tile(
    s: &Services,
    tile: TileIndex,
    threshold: u32,
) -> *const crate::town_type::TownHandle {
    closest_town_from_tile_in(&crate::map_func::World::new(s), tile, threshold)
}
/// [`closest_town_from_tile`] over the entry's map view, for a caller that has one.
pub(crate) fn closest_town_from_tile_in(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    threshold: u32,
) -> *const crate::town_type::TownHandle {
    let s = world.shared;
    match world.kind(tile) {
        TileType::MP_ROAD => {
            if world.is_road_depot(tile) {
                return calc_closest_town_from_tile_in(s, world.dimensions, tile, threshold);
            }
            if !world.has_town_owned_road(tile) {
                let tid = TownID::from_base((s.town_index)(tile.base()));
                if tid == TownID::Invalid {
                    // In the case we are generating "many random towns", this value may be
                    // TownID::Invalid().
                    if crate::genworld::generating() {
                        return calc_closest_town_from_tile_in(
                            s,
                            world.dimensions,
                            tile,
                            threshold,
                        );
                    }
                    native_assert!(world.assertions() => (s.town_count)() == 0);
                    return ptr::null();
                }
                native_assert!(world.assertions() => (s.town_next_id)(u32::from(tid.base())) == u32::from(tid.base()));
                let town = (s.town_by_id)(u32::from(tid.base()));
                // SAFETY: The road tile's town index names a live town.
                let xy = unsafe { super::position((s.town_owner)(town)) };
                if world.dimensions.distance_manhattan(tile, xy) >= threshold {
                    return ptr::null();
                }
                return town;
            }
            // Fall through to `MP_HOUSE`.
            (s.town_by_id)(u32::from((s.town_index)(tile.base())))
        }
        TileType::MP_HOUSE => (s.town_by_id)(u32::from((s.town_index)(tile.base()))),
        _ => calc_closest_town_from_tile_in(s, world.dimensions, tile, threshold),
    }
}
/// `GetRandomTown`: a uniformly chosen live town, or an empty reference without towns.
pub(crate) fn get_random_town(s: &Services) -> TownRef {
    let count = (s.town_count)();
    if count == 0 {
        return TownRef {
            shell: ptr::null_mut(),
            state: ptr::null_mut(),
            id: TownID::Invalid,
        };
    }
    let mut num = s.random_range(u32::from(count as u16));
    let mut id = (s.town_next_id)(u32::from(TownID::Begin.base()));
    while num != 0 {
        num -= 1;
        id = (s.town_next_id)(id + 1);
    }
    TownRef {
        shell: (s.town_by_id)(id),
        state: (s.town_owner_by_id)(id),
        id: TownID::from_base(id as u16),
    }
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
) -> *const crate::town_type::TownHandle {
    calc_closest_town_from_tile(unsafe { &*s }, TileIndex::from_base(tile), threshold)
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_town_closest(
    s: *const Services,
    tile: u32,
    threshold: u32,
) -> *const crate::town_type::TownHandle {
    closest_town_from_tile(unsafe { &*s }, TileIndex::from_base(tile), threshold)
}
