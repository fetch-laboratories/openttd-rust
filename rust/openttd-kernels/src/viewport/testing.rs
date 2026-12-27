/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What a test sees of the tiles that are marked dirty, of the signs and of the C++ windows that a
//! viewport calls, and the viewports it opens. Each test has a process of its own.

use super::kdtree::{ItemID, find_contained};
use super::{CUR_TI, SERVICES, Services, cur_ti, store_cur_ti, with_drawer, with_open_viewports};
use crate::geometry_type::Rect;
use crate::gfx_type::SpriteID;
use crate::services::ByteSpan;
use crate::test_kit::leak;
use crate::test_tables::{noop0, noop1};
use crate::tile_cmd::TileInfo;
use crate::tile_type::TileIndex;
use crate::vehicle_type::VehicleID;
use crate::viewport_type::Viewport;
use crate::window_gui::WindowRecord;
use crate::window_openers::{Openers, openttd_rust_window_openers_bind};
use crate::zoom_func::scale_by_zoom;
use crate::zoom_type::ZoomLevel;
use std::cell::{Cell, RefCell};

/// A viewport at a place on the screen that shows the map's north corner in its own.
pub(crate) fn view(place: Rect) -> Viewport {
    let (width, height) = (place.right - place.left, place.bottom - place.top);
    Viewport {
        left: place.left,
        top: place.top,
        width,
        height,
        virtual_left: 0,
        virtual_top: 0,
        virtual_width: scale_by_zoom(width, ZoomLevel::Normal),
        virtual_height: scale_by_zoom(height, ZoomLevel::Normal),
        zoom: ZoomLevel::Normal,
        follow_vehicle: VehicleID::Invalid,
        scrollpos_x: 0,
        scrollpos_y: 0,
        dest_scrollpos_x: 0,
        dest_scrollpos_y: 0,
    }
}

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
    /// The text of the last tip that was shown, encoded.
    static TIP: RefCell<Option<Vec<u8>>> = const { RefCell::new(None) };
}

#[expect(
    unsafe_code,
    reason = "copies the text that the code under test passes"
)]
extern "C" fn gui_show_tooltips(_: *mut WindowRecord, text: ByteSpan, _: u8) {
    // SAFETY: The text lives for the call.
    TIP.set(Some(unsafe { text.bytes() }.to_vec()));
}
extern "C" fn small_map_center_on_current_pos() {}
static OPENERS: Openers = Openers {
    gui_show_tooltips,
    iconsole_close: noop0,
    init_depot_window_block_sizes: noop0,
    network_reinit_chat_box_size: noop0,
    show_first_error: noop0,
    small_map_center_on_current_pos,
    unshow_critical_error: noop0,
    ..Openers::TEST_TABLE
};

/// Bind openers that record the tips and do without a small map.
#[expect(unsafe_code, reason = "binds a table of the process")]
pub(crate) fn bind_window_openers() {
    // SAFETY: The table is a static.
    unsafe { openttd_rust_window_openers_bind(&raw const OPENERS) };
}

/// The encoded text of the tip that this thread was shown since the last call.
pub(crate) fn take_tip() -> Option<Vec<u8>> {
    TIP.take()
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

/// Bind a table in which the test has its own slots.
pub(crate) fn bind_slots(services: Services) {
    SERVICES.exchange(leak(services));
}

/// Begin a tile of a view that shows nothing, so that it clips every sprite.
pub(crate) fn begin_empty_view() {
    with_drawer(|vd| {
        vd.begin(Rect::default());
        vd.begin_tile();
    });
}

/// Begin a tile of a view that shows 100,000 virtual pixels to each side of the map's north corner,
/// without the sprites of the last one.
pub(crate) fn begin_wide_view() {
    with_drawer(|vd| {
        vd.clear();
        vd.begin(Rect {
            left: -100_000,
            top: -100_000,
            right: 100_000,
            bottom: 100_000,
        });
        vd.begin_tile();
    });
}

/// The images on the ground and those with a box of their own that the view shows, each in the
/// order in which they were added.
pub(crate) fn shown_images() -> (Vec<SpriteID>, Vec<SpriteID>) {
    with_drawer(|vd| vd.images())
}

/// `_cur_ti = ti`. Returns the address C++ passes to a tile procedure.
pub(crate) fn place_current_tile(ti: TileInfo) -> *mut TileInfo {
    store_cur_ti(ti);
    CUR_TI.get()
}

/// `_cur_ti`.
pub(crate) fn current_tile() -> TileInfo {
    cur_ti()
}

/// Bind a table for viewports that are scrolled: they have no overlay.
pub(crate) fn bind_viewport_services() {
    bind_slots(Services {
        rebuild_viewport_overlay: noop1,
        ..Services::TEST_TABLE
    });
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

/// No assertion fails in these tests.
extern "C" fn fail(_: *const u8, _: usize, _: *const u8, _: usize, line: u32) {
    panic!("a native assertion failed at line {line}");
}

/// Install a map of 64 by 64 tiles whose heights come from their indices, for the readers of the
/// shared table as well as for its own. The test has a process of its own (`isolate_test!`).
pub(crate) fn install_map(height: impl Fn(u32) -> u8) -> &'static crate::services::Services {
    crate::map_func::fixture::install(6, 64 * 64, 64 * 64, true, |tiles, _| {
        for (tile, base) in (0..).zip(tiles) {
            base.height = height(tile);
        }
    });
    let movement = Box::leak(Box::new(crate::test_tables::MOVEMENT));
    let shared = leak(crate::services::Services {
        movement: &raw const *movement,
        ..*crate::map_func::fixture::recording()
    });
    movement.shared = shared;
    bind_shared(shared);
    shared
}

/// Make a table, whose map lives for the process, the one of the callers that get none.
#[expect(unsafe_code, reason = "binds a table that lives for the process")]
pub(crate) fn bind_shared(shared: &'static crate::services::Services) {
    // SAFETY: The map lives for the process, whose one test runs on this thread.
    unsafe { crate::services_assert::bind_test_policy(fail, shared) };
}
