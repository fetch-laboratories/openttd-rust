/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What a test sees of the tiles that are marked dirty. Each test has a process of its own.

use crate::tile_type::TileIndex;
use std::cell::{Cell, RefCell};

/// One `MarkTileDirtyByTile(tile, bridge_level_offset, tile_height_override)`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    /// The marked tile.
    pub(crate) tile: TileIndex,
    /// Height of bridge on tile to also mark dirty.
    pub(crate) bridge_level_offset: i32,
    /// Height of the tile.
    pub(crate) tile_height: i32,
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    static MARKS: RefCell<Vec<Mark>> = const { RefCell::new(Vec::new()) };
    static OBSERVER: Cell<Option<fn(TileIndex)>> = const { Cell::new(None) };
}

/// Call `observe` with each tile that this thread marks as it does, so that a test can read its
/// own state there.
pub(crate) fn observe_marks(observe: fn(TileIndex)) {
    OBSERVER.set(Some(observe));
}

/// The marks of this thread since the last call.
pub(crate) fn take_marks() -> Vec<Mark> {
    MARKS.take()
}

/// The tiles of [`take_marks`].
pub(crate) fn take_marked_tiles() -> Vec<TileIndex> {
    take_marks().into_iter().map(|mark| mark.tile).collect()
}

/// Record a mark, before anything is drawn for it.
pub(super) fn record(mark: Mark) {
    if let Some(observe) = OBSERVER.get() {
        observe(mark.tile);
    }
    MARKS.with_borrow_mut(|marks| marks.push(mark));
}
