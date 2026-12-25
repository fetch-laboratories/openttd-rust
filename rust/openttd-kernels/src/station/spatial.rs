/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Station simulation index. All accesses hold the game-state mutex. Coordinate
//! readers and radius visitors cannot mutate this index; no tree borrow spans
//! the native sign update that `BaseStation::MoveSign` ends with.
#![allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
use crate::base_station_base::{self, BaseStation, Station};
use crate::company_type::Owner;
use crate::tile_type::TileIndex;
use crate::{game_state::GameState, kdtree::Kdtree, services::Services, station_type::StationID};
static TREE: GameState<Kdtree<StationID>> = GameState::new(Kdtree::new());
/// `Kdtree_StationXYFunc`: the sign tile's X or Y coordinate.
fn coordinate(s: &Services, map: crate::map_func::Map, id: StationID, dim: usize) -> u16 {
    let tile = base_station_base::xy(BaseStation::get(s, id));
    if dim == 0 {
        map.tile_x(tile) as u16
    } else {
        map.tile_y(tile) as u16
    }
}
/// `RebuildStationKdtree`: rebuild the station index from every station in
/// pool order.
pub(crate) fn rebuild_station_kdtree(s: &Services) {
    let map = s.map();
    let ids = Station::iterate(s).map(|st| base_station_base::index(st));
    unsafe {
        (*TREE.get()).build(ids, &|id, dim| coordinate(s, map, id, dim), &|keys| {
            crate::kdtree::native_split(s, keys)
        });
    }
}
/// `_station_kdtree.Insert(st->index)`.
pub(crate) fn insert(s: &Services, st: *mut BaseStation) {
    let map = s.map();
    unsafe {
        (*TREE.get()).insert(
            base_station_base::index(st),
            &|id, dim| coordinate(s, map, id, dim),
            &|keys| crate::kdtree::native_split(s, keys),
        );
    }
}
/// `_station_kdtree.Remove(id)`.
pub(crate) fn remove(s: &Services, id: StationID) {
    let map = s.map();
    unsafe {
        (*TREE.get()).remove(id, &|id, dim| coordinate(s, map, id, dim), &|keys| {
            crate::kdtree::native_split(s, keys)
        });
    }
}
/// `ForAllStationsRadius`: call a function on all stations whose sign is
/// within a radius of a center tile.
pub(crate) fn for_all_stations_radius(
    s: &Services,
    center: TileIndex,
    radius: u32,
    mut func: impl FnMut(*mut BaseStation),
) {
    let map = s.map();
    // Native unsigned arithmetic converts to int before clipping, then narrows to u16.
    let bounds = |v: u32, size: u32| {
        [
            (v.wrapping_sub(radius).cast_signed().max(0)) as u16,
            (v.wrapping_add(radius)
                .wrapping_add(1)
                .cast_signed()
                .min(size.cast_signed())) as u16,
        ]
    };
    let x = bounds(map.tile_x(center), map.size_x());
    let y = bounds(map.tile_y(center), crate::map_func::World::new(s).size_y());
    unsafe {
        (*TREE.get()).contained(
            [x[0], y[0]],
            [x[1], y[1]],
            &|id, dim| coordinate(s, map, id, dim),
            |id| func(Station::get_if_valid(s, id)),
        );
    }
}
/// `BaseStation::MoveSign`: set the sign's tile and update its position on the map.
#[expect(unsafe_code, reason = "borrows the process-lifetime command table")]
fn base_station_move_sign(s: &Services, st: *mut BaseStation, new_xy: TileIndex) {
    base_station_base::set_xy(st, new_xy);
    // SAFETY: The shared table returns the process-lifetime station command table.
    (unsafe { &*(s.station_commands)() }.virtual_coord)(st);
}
/// `Station::MoveSign`, dispatching a waypoint to `Waypoint::MoveSign`: both return when the
/// sign does not move, and only a station is in the index.
pub(crate) fn station_move_sign(s: &Services, st: *mut BaseStation, new_xy: TileIndex) {
    if base_station_base::xy(st) == new_xy {
        return;
    }
    // The virtual `MoveSign` of a waypoint.
    if !Station::is_expected(st) {
        base_station_move_sign(s, st, new_xy);
        return;
    }
    let id = base_station_base::index(st);
    remove(s, id);
    base_station_move_sign(s, st, new_xy);
    insert(s, st);
}
/// `ModifyStationRatingAround`: forcibly modify station ratings near a given
/// tile. Used when a crash hurts a company's station ratings nearby, or when
/// local authority actions affect nearby ratings.
pub(crate) fn modify_station_rating_around(
    s: &Services,
    tile: TileIndex,
    owner: Owner,
    amount: i32,
    radius: u32,
) {
    let map = s.map();
    for_all_stations_radius(s, tile, radius, |st| {
        if base_station_base::owner(st) == owner
            && map.distance_manhattan(tile, base_station_base::xy(st)) <= radius
        {
            unsafe {
                crate::station_service::modify_rating(st, amount);
            }
        }
    });
}
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_station_rebuild_index(s: *const Services) {
    rebuild_station_kdtree(unsafe { &*s });
}

#[cfg(test)]
mod tests;
