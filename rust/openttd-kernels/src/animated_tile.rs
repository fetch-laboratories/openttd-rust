/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `animated_tile.cpp`: everything related to animated tiles, with `tile_cmd.h`'s
//! `AnimateTile` and the two blocks of `AfterLoadGame` that repair the list.
//!
//! Every entry holds the game-state mutex, and `InitializeAnimatedTiles` installs the table
//! before any entry. An animation callback changes frames, sounds and the deferred state
//! only: it neither resets the map nor adds or erases a list entry.
use crate::animated_tile_map::AnimatedTileState;
use crate::framerate_type::{PerformanceAccumulator, PerformanceElement};
use crate::game_state::GameState;
use crate::map_func::{Map, World};
use crate::services_assert::native_assert;
use crate::tile_cmd::may_animate_tile;
use crate::tile_type::{TileIndex, TileType};
use crate::{
    industry::{Services as Industries, TileServices},
    services::Services as Shared,
    town::Leaves,
};
use std::mem::MaybeUninit;

/// The native tables `AnimateTile` hands to the tile types' animation procs.
#[repr(C)]
pub struct Services {
    /// `AnimateTile_Industry`'s industry table.
    pub industries: *const Industries,
    /// `AnimateTile_Industry`'s tile table.
    pub industry_tiles: *const TileServices,
    /// The shared table.
    pub shared: *const Shared,
    /// `AnimateTile_Town`'s tables.
    pub town: *const Leaves,
}
static REGISTRY: crate::game_state::ServiceSlot<Services> = crate::game_state::ServiceSlot::null();
/// Install the immutable native table at `InitializeAnimatedTiles`, before play.
/// Native fixtures temporarily install a stack table and restore its predecessor.
/// No owner borrow spans installation; the previous table is never dereferenced.
#[allow(unsafe_code, reason = "the exported table exchange")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_animation_exchange(
    table: *const Services,
) -> *const Services {
    exchange(table)
}
/// Install `table`, returning the previous one; [`openttd_rust_animation_exchange`]'s body.
/// The previous table is never dereferenced, and `services` reads the installed one under
/// the module's contract.
pub(crate) fn exchange(table: *const Services) -> *const Services {
    REGISTRY.exchange(table)
}
/// The installed table.
#[allow(unsafe_code, reason = "the registry read under the module's contract")]
pub(crate) fn services<'a>() -> &'a Services {
    // SAFETY: The module's contract: InitializeAnimatedTiles installs the process-lifetime
    // native table before any entry. A native test scope pins its replacement until restore.
    unsafe { REGISTRY.table() }
}

impl Services {
    /// The shared table.
    #[allow(unsafe_code, reason = "the installed table's shared table")]
    pub fn shared(&self) -> &Shared {
        // SAFETY: The installed table points at the process-lifetime shared table.
        unsafe { &*self.shared }
    }
}

/// The table/list with animated tiles.
static ANIMATED_TILES: GameState<Vec<TileIndex>> = GameState::new(Vec::new());

/// Run `operation` on `_animated_tiles`. The list is moved out of its static for the
/// operation and back after it, so no borrow of the static outlives one move; a nested call
/// sees an empty list rather than a second borrow. Moving a `Vec` allocates nothing.
#[allow(unsafe_code, reason = "the list under the module's contract")]
fn with_animated_tiles<R>(operation: impl FnOnce(&mut Vec<TileIndex>) -> R) -> R {
    // SAFETY: The module's contract: every entry holds the game-state mutex. Each access is
    // one move into or out of the static, with no reference held across `operation`.
    let mut list = unsafe { std::mem::take(&mut *ANIMATED_TILES.get()) };
    let result = operation(&mut list);
    // SAFETY: As above.
    unsafe { *ANIMATED_TILES.get() = list };
    result
}

/// `_animated_tiles.size()`, for the native loaders and fixtures.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_count() -> usize {
    with_animated_tiles(|list| list.len())
}
/// `_animated_tiles[i]`, for the native loaders and fixtures.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_at(i: usize) -> u32 {
    with_animated_tiles(|list| list[i].base())
}
/// `_animated_tiles.push_back(tile)`, for the native loaders and fixtures.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_append(tile: u32) {
    append(TileIndex::from_base(tile));
}
/// `_animated_tiles.push_back(tile)`.
pub(crate) fn append(tile: TileIndex) {
    with_animated_tiles(|list| list.push(tile));
}

/// `DeleteAnimatedTile`, for the native facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_delete(tile: u32, immediate: bool) {
    delete_animated_tile(TileIndex::from_base(tile), immediate);
}
/// `DeleteAnimatedTile`: stops animation on the given tile. `immediate` is whether to
/// immediately delete the tile from the animated tile list instead of waiting for the next
/// tick.
pub(crate) fn delete_animated_tile(tile: TileIndex, immediate: bool) {
    let map = World::new(services().shared());
    if immediate {
        if map.get_animated_tile_state(tile) == AnimatedTileState::None {
            return;
        }

        /* The tile may be switched to a non-animatable tile soon, so we should remove it from the
         * animated tile list early. */
        map.set_animated_tile_state(tile, AnimatedTileState::None);

        /* To avoid having to move everything after this tile in the animated tile list, look for this tile
         * in the animated tile list and replace with last entry if not last. */
        with_animated_tiles(|list| {
            let Some(it) = list.iter().position(|t| *t == tile) else {
                return;
            };

            list.swap_remove(it);
        });

        return;
    }

    /* If the tile was animated, mark it for deletion from the tile list on the next animation loop. */
    if map.get_animated_tile_state(tile) == AnimatedTileState::Animated {
        map.set_animated_tile_state(tile, AnimatedTileState::Deleted);
    }
}

/// `AddAnimatedTile`, for the native facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_add(tile: u32, mark_dirty: bool) {
    add_animated_tile(TileIndex::from_base(tile), mark_dirty);
}
/// `AddAnimatedTile`: add the given tile to the animated tile table (if it does not exist
/// yet). `mark_dirty` is whether to also mark the tile dirty.
pub(crate) fn add_animated_tile(tile: TileIndex, mark_dirty: bool) {
    let s = services().shared();
    if mark_dirty {
        (s.mark_dirty)(tile.base());
    }

    let map = World::new(s);
    let state = map.get_animated_tile_state(tile);

    /* Tile is already animated so nothing needs to happen. */
    if state == AnimatedTileState::Animated {
        return;
    }

    /* Tile has no previous animation state, so add to the tile list. If the state is anything
     * other than None (e.g. Deleted) then the tile will still be in the list and does not need to be added again. */
    if state == AnimatedTileState::None {
        with_animated_tiles(|list| list.push(tile));
    }

    map.set_animated_tile_state(tile, AnimatedTileState::Animated);
}

/// `AnimateAnimatedTiles`: animate all tiles in the animated tile list, i.e. call
/// `AnimateTile` on them.
#[allow(
    unsafe_code,
    reason = "the framerate guard of the serialized game loop"
)]
pub(crate) fn animate_animated_tiles() {
    let mut storage = MaybeUninit::uninit();
    // SAFETY: `AnimateAnimatedTiles` runs in the game loop, serialized by the game-state
    // mutex; the guard drops at the end of this body.
    let _landscape_framerate =
        unsafe { PerformanceAccumulator::new(&mut storage, PerformanceElement::PFE_GL_LANDSCAPE) };

    if with_animated_tiles(|list| list.is_empty()) {
        return;
    }
    let a = services();
    let map = World::new(a.shared());

    let animated_tiles = ANIMATED_TILES.get();
    let mut it = 0;
    loop {
        // SAFETY: The module's contract: the game-state mutex is held. This borrow is the
        // list's only one and ends before `AnimateTile`, the one call that could reach it.
        let list = unsafe { &mut *animated_tiles };
        if it == list.len() {
            break;
        }
        let tile = list[it];

        if map.get_animated_tile_state(tile) != AnimatedTileState::Animated {
            /* Tile should not be animated any more, mark it as not animated and erase it from the list. */
            map.set_animated_tile_state(tile, AnimatedTileState::None);

            /* Removing the last entry, no need to swap and continue. */
            if it + 1 == list.len() {
                list.pop();
                break;
            }

            /* Replace the current list entry with the back of the list to avoid moving elements. */
            list.swap_remove(it);
            continue;
        }

        animate_tile(a, &map, tile);
        it += 1;
    }
}

/// `InitializeAnimatedTiles`: initialize all animated tile variables to some known begin
/// point.
pub(crate) fn initialize_animated_tiles() {
    with_animated_tiles(Vec::clear);
}

/// A copy of `_animated_tiles` as tile indices, for the save code's staged table.
pub(crate) fn animated_tile_indices() -> Vec<u32> {
    with_animated_tiles(|list| list.iter().map(|tile| tile.base()).collect())
}

/// `_animated_tiles` becomes `tiles`: [`initialize_animated_tiles`], then each tile appended
/// in order, for the save code's staged table.
pub(crate) fn publish_animated_tiles(tiles: &[u32]) {
    initialize_animated_tiles();
    with_animated_tiles(|list| list.extend(tiles.iter().map(|&tile| TileIndex::from_base(tile))));
}

/// [`initialize_animated_tiles`], for the native facade.
#[allow(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_initialize() {
    initialize_animated_tiles();
}

/// `AnimateTile` (`tile_cmd.h`): call the animation proc of the tile's type.
#[allow(unsafe_code, reason = "the installed table's native tables")]
pub(crate) fn animate_tile(a: &Services, map: &World<'_>, tile: TileIndex) {
    match map.kind(tile) {
        // SAFETY: The installed table points at the process-lifetime town tables.
        TileType::MP_HOUSE => unsafe { crate::town::house::animate(a.town, a.shared, tile) },
        // SAFETY: The installed table points at the process-lifetime industry tables.
        TileType::MP_INDUSTRY => unsafe {
            crate::industry::tile::animate_tile_industry(tile, &*a.industries, &*a.industry_tiles);
        },
        TileType::MP_OBJECT => crate::objects::animate_tile_object(tile),
        TileType::MP_STATION => crate::station_lifecycle::animate_tile_station(map, tile),
        // `assert(proc != nullptr)`: no other tile type has an animation proc.
        kind => native_assert!(crate::tile_cmd::has_animate_tile_proc(kind)),
    }
}

/// `AfterLoadGame`'s repair of saves before `SLV_122`.
pub(crate) fn afterload_remove_invalid() {
    /* Animated tiles would sometimes not be actually animated or
     * in case of old savegames duplicate. */
    let map = World::new(services().shared());
    with_animated_tiles(|list| {
        let mut tile = 0;
        while tile < list.len() {
            /* Remove if tile is not animated */
            let mut remove = !may_animate_tile(&map, list[tile]);

            /* and remove if duplicate */
            let mut j = 0;
            while !remove && j < tile {
                remove = list[tile] == list[j];
                j += 1;
            }

            if remove {
                list.remove(tile);
            } else {
                tile += 1;
            }
        }
    });
}

/// [`afterload_remove_invalid`], for the native fixture that runs it alone.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_afterload_remove_invalid() {
    afterload_remove_invalid();
}

/// `AfterLoadGame`'s repair of saves before `SLV_ANIMATED_TILE_STATE_IN_MAP`.
pub(crate) fn afterload_set_state() {
    /* Animated tile state is stored in the map array, allowing
     * quicker addition and deletion of animated tiles. */
    let map = World::new(services().shared());

    for t in Map::iterate(map.types.count()) {
        /* Ensure there is no spurious animated tile state. */
        if may_animate_tile(&map, t) {
            map.set_animated_tile_state(t, AnimatedTileState::None);
        }
    }

    /* Set animated flag for all valid animated tiles. */
    with_animated_tiles(|list| {
        for &tile in list.iter() {
            if tile != TileIndex::INVALID_TILE {
                map.set_animated_tile_state(tile, AnimatedTileState::Animated);
            }
        }
    });
}

/// [`afterload_set_state`], for the native fixture that runs it alone.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_animation_afterload_set_state() {
    afterload_set_state();
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDAnimationServices" ["probe"] => Services {
        industries,
        industry_tiles,
        shared,
        town,
    };
}
