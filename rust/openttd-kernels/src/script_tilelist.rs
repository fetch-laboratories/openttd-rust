/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! List tiles (`script_tilelist.cpp`): the rectangle and single-tile edits of
//! `ScriptTileList`.
//!
//! The list is the Rust owner of the calling `ScriptTileList`; native code passes it from
//! `GetRustListOwner` for the duration of the call, and no other reference to it is live.

use crate::map_func::World;
use crate::script_host::{self, Services};
use crate::script_list::List;
use crate::tile_type::TileIndex;
use crate::tilearea::TileArea;

/// `ScriptTileList::AddRectangle`: adds the rectangle between `t1` and `t2` to the
/// to-be-evaluated tiles.
pub(crate) fn add_rectangle(w: &World<'_>, list: &mut List, t1: TileIndex, t2: TileIndex) {
    if !w.is_valid_tile(t1) {
        return;
    }
    if !w.is_valid_tile(t2) {
        return;
    }

    let ta = TileArea::from_corners(w.dimensions, w.types.count(), t1, t2, |ok| w.check(ok));
    for t in ta.tiles(w.dimensions) {
        list.add_item(i64::from(t.base()), 0);
    }
}

/// `ScriptTileList::AddTile`: add a tile to the to-be-evaluated tiles.
pub(crate) fn add_tile(w: &World<'_>, list: &mut List, tile: TileIndex) {
    if !w.is_valid_tile(tile) {
        return;
    }

    list.add_item(i64::from(tile.base()), 0);
}

/// `ScriptTileList::RemoveRectangle`: remove the tiles inside the rectangle between `t1` and
/// `t2` from the list.
pub(crate) fn remove_rectangle(w: &World<'_>, list: &mut List, t1: TileIndex, t2: TileIndex) {
    if !w.is_valid_tile(t1) {
        return;
    }
    if !w.is_valid_tile(t2) {
        return;
    }

    let ta = TileArea::from_corners(w.dimensions, w.types.count(), t1, t2, |ok| w.check(ok));
    for t in ta.tiles(w.dimensions) {
        list.remove_item(i64::from(t.base()));
    }
}

/// `ScriptTileList::RemoveTile`: remove a tile from the list.
pub(crate) fn remove_tile(w: &World<'_>, list: &mut List, tile: TileIndex) {
    if !w.is_valid_tile(tile) {
        return;
    }

    list.remove_item(i64::from(tile.base()));
}

// The exports below are the native `ScriptTileList` facade's shims. Each borrows the list the
// facade passes for the call.

/// `ScriptTileList::AddRectangle`.
/// # Safety
/// `list` is the live list of the calling object, with no other reference to it.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_add_rectangle(
    s: &Services,
    list: *mut List,
    t1: TileIndex,
    t2: TileIndex,
) {
    // SAFETY: caller contract.
    add_rectangle(&script_host::world(s), unsafe { &mut *list }, t1, t2);
}

/// `ScriptTileList::AddTile`.
/// # Safety
/// `list` is the live list of the calling object, with no other reference to it.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_add_tile(
    s: &Services,
    list: *mut List,
    tile: TileIndex,
) {
    // SAFETY: caller contract.
    add_tile(&script_host::world(s), unsafe { &mut *list }, tile);
}

/// `ScriptTileList::RemoveRectangle`.
/// # Safety
/// `list` is the live list of the calling object, with no other reference to it.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_remove_rectangle(
    s: &Services,
    list: *mut List,
    t1: TileIndex,
    t2: TileIndex,
) {
    // SAFETY: caller contract.
    remove_rectangle(&script_host::world(s), unsafe { &mut *list }, t1, t2);
}

/// `ScriptTileList::RemoveTile`.
/// # Safety
/// `list` is the live list of the calling object, with no other reference to it.
#[allow(unsafe_code, reason = "the native facade's export and its list borrow")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_tile_list_remove_tile(
    s: &Services,
    list: *mut List,
    tile: TileIndex,
) {
    // SAFETY: caller contract.
    remove_tile(&script_host::world(s), unsafe { &mut *list }, tile);
}
