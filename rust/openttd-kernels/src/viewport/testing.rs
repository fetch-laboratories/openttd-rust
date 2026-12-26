/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What a test sees of the tiles that are marked dirty and of the signs, and the viewports it
//! opens. Each test has a process of its own.

use super::kdtree::{ItemID, find_contained};
use super::{SERVICES, Services, with_open_viewports};
use crate::geometry_type::Rect;
use crate::test_kit::leak;
use crate::tile_type::TileIndex;
use crate::vehicle_type::VehicleID;
use crate::viewport_type::Viewport;
use crate::zoom_type::ZoomLevel;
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

/// Bind what moving a sign or a text effect needs: a table without callbacks, the unscaled
/// widget dimensions for a sign's bevel, and a shared table and empty strings where the test
/// has none.
pub(crate) fn bind() {
    if !crate::services_assert::is_shared_bound() {
        let not_reached = crate::test_tables::SHARED.not_reached;
        crate::services_assert::bind_test_table(not_reached, true);
    }
    crate::language::testing::install_empty_strings();
    crate::window_gui::testing::install_unscaled_dimensions();
    SERVICES.exchange(leak(Services::TEST_TABLE));
}

/// An open viewport of 100 by 400 pixels, whose view begins 800 above the map's north corner.
pub(crate) fn open_viewport(left: i32) -> *const Viewport {
    let vp = leak(Viewport {
        left,
        top: 20,
        width: 100,
        height: 400,
        virtual_left: 0,
        virtual_top: -800,
        virtual_width: 400,
        virtual_height: 1600,
        zoom: ZoomLevel::Normal,
        follow_vehicle: VehicleID::Invalid,
        scrollpos_x: 0,
        scrollpos_y: 0,
        dest_scrollpos_x: 0,
        dest_scrollpos_y: 0,
    });
    with_open_viewports(|open| open.viewports.push(vp));
    vp
}

/// Whose signs the tree holds, in the order it gives them.
pub(crate) fn signs_in_tree() -> Vec<ItemID> {
    let everywhere = Rect {
        left: i32::MIN,
        top: i32::MIN,
        right: i32::MAX,
        bottom: i32::MAX,
    };
    let mut signs = Vec::new();
    find_contained(everywhere, |id| signs.push(id));
    signs
}

/// Record a mark, before anything is drawn for it.
pub(super) fn record(mark: Mark) {
    if let Some(observe) = OBSERVER.get() {
        observe(mark.tile);
    }
    MARKS.with_borrow_mut(|marks| marks.push(mark));
}
