/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of all viewports (`viewport.cpp`): drawing them, creating them and marking what they
//! show for repaint, scrolling them, and the tools that select tiles in them.
//!
//! ```text
//! The in-game coordinate system looks like this
//!
//!                    ^ Z
//!                    |
//!                    |
//!                    |
//!                    |
//!                 /     \
//!              /           \
//!           /                 \
//!        /                       \
//!   X <                             > Y
//! ```
//!
//! # Rows and columns in the viewport
//!
//! Columns are vertical sections of the viewport that are half a tile wide.
//! The origin, i.e. column 0, is through the northern and southern most tile.
//! This means that the column of e.g. Tile(0, 0) and Tile(100, 100) are in
//! column number 0. The negative columns are towards the left of the screen,
//! or towards the west, whereas the positive ones are towards respectively
//! the right and east.
//! With half a tile wide is meant that the next column of tiles directly west
//! or east of the centre line are respectively column -1 and 1. Their tile
//! centers are only half a tile from the center of their adjoining tile when
//! looking only at the X-coordinate.
//!
//! ```text
//!        ╳
//!       ╱ ╲
//!      ╳ 0 ╳
//!     ╱ ╲ ╱ ╲
//!    ╳-1 ╳ 1 ╳
//!   ╱ ╲ ╱ ╲ ╱ ╲
//!  ╳-2 ╳ 0 ╳ 2 ╳
//!   ╲ ╱ ╲ ╱ ╲ ╱
//!    ╳-1 ╳ 1 ╳
//!     ╲ ╱ ╲ ╱
//!      ╳ 0 ╳
//!       ╲ ╱
//!        ╳
//! ```
//!
//! Rows are horizontal sections of the viewport, also half a tile wide.
//! This time the northern most tile on the map defines 0 and
//! everything south of that has a positive number.
//!
//! # Contract
//!
//! Everything here runs under the game-state mutex, drawing on the main thread alone. C++ writes
//! the statics it knows by name under the same mutex.
//!
//! The tile procedures and the vehicles are called while a view is drawn, and call back to add
//! sprites. So no borrow of the drawer lasts over a slot; the tile they draw ([`CUR_TI`]) and the
//! area they draw to ([`VD_DPI`]) are statics of their own that only raw pointers reach.

pub(crate) mod drag;
pub(crate) mod highlight;
pub(crate) mod kdtree;
pub(crate) mod movement;
pub(crate) mod placing;
pub(crate) mod signs;
mod sorter;
pub(crate) mod sprites;
#[cfg(test)]
pub(crate) mod testing;

use crate::backup_type::CurDpiBackup;
use crate::blitter::current_blitter;
use crate::clear_cmd::draw_tile_clear;
use crate::framerate_type::{PerformanceAccumulator, PerformanceElement};
use crate::game_state::{GameState, ServiceSlot};
use crate::geometry_type::{Point, Rect};
use crate::gfx_func::screen::{add_dirty_block, cur_dpi, cur_dpi_address, dirty_block_colour};
use crate::gfx_func::shapes::draw_box;
use crate::gfx_type::{DrawPixelInfo, SubSprite};
use crate::landscape::{inverse_remap_coords, remap_coords};
use crate::map_func::World;
use crate::math::{clamp, is_inside_bs};
use crate::newgrf_object::ObjectSpec;
use crate::rail_cmd::draw::draw_tile_track;
use crate::raw_field::{read_field, write_field};
use crate::road_cmd::draw::draw_tile_road;
use crate::services::Services as Shared;
use crate::services_assert::native_assert;
use crate::settings_type::{settings_client, settings_game};
use crate::sprite::{Coord3D, DrawTileSpriteSpan, SpriteBounds};
use crate::table::string_colours::STRING_COLOURMAP;
use crate::tile_cmd::TileInfo;
use crate::tile_type::{
    MAX_BUILDING_PIXELS, TILE_HEIGHT, TILE_PIXELS, TILE_SIZE, TileIndex, TileType,
};
use crate::town::draw::draw_tile_town;
use crate::tree_cmd::draw_tile_trees;
use crate::tunnelbridge_cmd::draw::draw_tile_tunnel_bridge;
use crate::vehicle_base;
use crate::vehicle_type::VehicleID;
use crate::viewport_type::{Viewport, ViewportRef};
use crate::void_cmd::draw_tile_void;
use crate::water_cmd::draw::draw_tile_water;
use crate::window::rust_window;
use crate::window_func::get_main_window;
use crate::window_gui::{WindowRecord, WindowRef};
use crate::zoom_func::{scale_by_zoom, un_scale_by_zoom, un_scale_by_zoom_lower};
use crate::zoom_type::{ZOOM_BASE, ZOOM_BASE_SHIFT, ZoomLevel};
use sprites::ViewportDrawer;
use std::mem::MaybeUninit;

crate::abi::service_table! {
    fn abi_service_table;
    /// The original bodies that a viewport or a window calls and that are still C++.
    "OpenTTDViewportServices" ["viewport"] => pub struct Services {
        /// `DrawNewObjectTileInGUI(x, y, spec, view)`.
        pub draw_new_object_tile_in_gui: extern "C" fn(i32, i32, *const ObjectSpec, u8),
        /// Draw the viewport's link graph overlay to an area in window coordinates, if it has
        /// one that shows anything.
        pub draw_overlay: extern "C" fn(*const Viewport, *mut DrawPixelInfo),
        /// `_tile_type_procs[tile_type]->draw_tile_proc(ti)`.
        pub draw_tile: extern "C" fn(TileType, *mut TileInfo),
        /// The table `_objects` (`table/object_land.h`).
        pub objects: *const DrawTileSpriteSpan,
        /// `RebuildViewportOverlay(w)`: the overlay of the window's viewport changed its place.
        pub rebuild_viewport_overlay: extern "C" fn(*mut WindowRecord),
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: C++ binds its table before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// Bind the native table.
///
/// # Safety
/// `services` lives for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_viewport_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// Maximum left   extent of tile relative to north corner.
const MAX_TILE_EXTENT_LEFT: i32 = ZOOM_BASE * TILE_PIXELS;
/// Maximum right  extent of tile relative to north corner.
const MAX_TILE_EXTENT_RIGHT: i32 = ZOOM_BASE * TILE_PIXELS;
/// Maximum top    extent of tile relative to north corner (not considering bridges).
const MAX_TILE_EXTENT_TOP: i32 = ZOOM_BASE * MAX_BUILDING_PIXELS;
/// Maximum bottom extent of tile relative to north corner (worst case: `SLOPE_STEEP_N`).
const MAX_TILE_EXTENT_BOTTOM: i32 = ZOOM_BASE * (TILE_PIXELS + 2 * HEIGHT);

/// `TILE_SIZE`, as the `int` the original casts it to.
const SIZE: i32 = TILE_SIZE.cast_signed();
/// `TILE_HEIGHT`, as the `int` the products with it are stored to.
const HEIGHT: i32 = TILE_HEIGHT.cast_signed();

/// `_vd`, without the area.
static VD: GameState<ViewportDrawer> = GameState::new(ViewportDrawer::new());

/// `_vd.dpi`: the area that is drawn, to which `_cur_dpi` points while the slots run.
static VD_DPI: GameState<DrawPixelInfo> = GameState::new(DrawPixelInfo {
    dst_ptr: std::ptr::null_mut(),
    left: 0,
    top: 0,
    width: 0,
    height: 0,
    pitch: 0,
    zoom: ZoomLevel::Min,
});

/// `_cur_ti`: the tile that is drawn. Drawing its foundation changes the slope and the height.
static CUR_TI: GameState<TileInfo> = GameState::new(TileInfo::new());

/// `_draw_bounding_boxes`.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_draw_bounding_boxes")]
static DRAW_BOUNDING_BOXES: GameState<bool> = GameState::new(false);

/// `_draw_dirty_blocks`.
static DRAW_DIRTY_BLOCKS: GameState<bool> = GameState::new(false);

/// The viewports of the open windows, from their creation until `Window::Close` takes their
/// window out of `Window::Iterate()`.
#[derive(Debug)]
struct OpenViewports {
    /// Each window's record, live while it is here.
    viewports: Vec<*const Viewport>,
}
static OPEN_VIEWPORTS: GameState<OpenViewports> = GameState::new(OpenViewports {
    viewports: Vec::new(),
});

/// Use the drawer. `access` calls no slot of this module.
#[expect(unsafe_code, reason = "the one mutable borrow of the module's static")]
#[inline]
fn with_drawer<R>(access: impl FnOnce(&mut ViewportDrawer) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends before a slot runs.
    access(unsafe { &mut *VD.get() })
}

/// `_draw_bounding_boxes`.
#[expect(unsafe_code, reason = "a load of the module's static")]
pub(crate) fn draw_bounding_boxes() -> bool {
    // SAFETY: The module's contract; one load.
    unsafe { DRAW_BOUNDING_BOXES.get().read() }
}

/// Store `_draw_bounding_boxes`.
#[expect(unsafe_code, reason = "a store to the module's static")]
pub(crate) fn set_draw_bounding_boxes(value: bool) {
    // SAFETY: The module's contract; one store.
    unsafe { DRAW_BOUNDING_BOXES.get().write(value) };
}

/// `_draw_dirty_blocks`.
#[expect(unsafe_code, reason = "a load of the module's static")]
pub(crate) fn draw_dirty_blocks() -> bool {
    // SAFETY: The module's contract; one load.
    unsafe { DRAW_DIRTY_BLOCKS.get().read() }
}

/// Store `_draw_dirty_blocks`.
#[expect(unsafe_code, reason = "a store to the module's static")]
pub(crate) fn set_draw_dirty_blocks(value: bool) {
    // SAFETY: The module's contract; one store.
    unsafe { DRAW_DIRTY_BLOCKS.get().write(value) };
}

/// A copy of `_cur_ti` as the last write left it.
#[expect(unsafe_code, reason = "copies the module's static")]
fn cur_ti() -> TileInfo {
    // SAFETY: The module's contract; the copy takes no reference.
    unsafe { CUR_TI.get().read() }
}

/// `_cur_ti = ti`, for a tile procedure whose copy of it a foundation has changed.
#[expect(unsafe_code, reason = "a store to the module's static")]
pub(crate) fn store_cur_ti(ti: TileInfo) {
    // SAFETY: The module's contract; one store.
    unsafe { CUR_TI.get().write(ti) };
}

/// `MapXYZToViewport`.
const fn map_xyz_to_viewport(vp: &Viewport, x: i32, y: i32, z: i32) -> Point {
    let p = remap_coords(x, y, z);
    Point {
        x: p.x.wrapping_sub(vp.virtual_width / 2),
        y: p.y.wrapping_sub(vp.virtual_height / 2),
    }
}

/// Where a viewport shows a live vehicle in its centre.
fn vehicle_place(vp: &Viewport, vehicle: VehicleID) -> Point {
    let pool = vehicle_base::pool(crate::services_assert::shared());
    let veh = vehicle_base::get_asserted(&pool, vehicle).expect("a view follows a live vehicle");
    map_xyz_to_viewport(vp, veh.x_pos(), veh.y_pos(), veh.z_pos())
}

/// What a new viewport shows.
#[derive(Clone, Copy, Debug)]
pub enum ViewportFocus {
    /// The tile, or the centre of the main view for `INVALID_TILE`.
    Tile(TileIndex),
    /// The vehicle, which the view follows.
    Vehicle(VehicleID),
}

/// What `InitializeWindowViewport` gives a viewport that has its place on the screen and its size
/// already, and is otherwise zero.
fn initialized_viewport(mut vp: Viewport, focus: ViewportFocus, zoom: ZoomLevel) -> Viewport {
    let gui = &settings_client().gui;
    vp.zoom = clamp(zoom, gui.zoom_min.get(), gui.zoom_max.get());

    vp.virtual_width = scale_by_zoom(vp.width, zoom);
    vp.virtual_height = scale_by_zoom(vp.height, zoom);

    vp.follow_vehicle = VehicleID::Invalid;
    let pt = match focus {
        ViewportFocus::Vehicle(vehicle) => {
            vp.follow_vehicle = vehicle;
            vehicle_place(&vp, vehicle)
        }
        // No tile? Use center of main viewport.
        ViewportFocus::Tile(TileIndex::INVALID_TILE) => {
            let main = get_main_window().viewport();
            let main = main.expect("the main window has a viewport").get();

            // center on same place as main window (zoom is maximum, no adjustment needed)
            Point {
                x: main
                    .scrollpos_x
                    .wrapping_add(main.virtual_width / 2)
                    .wrapping_sub(vp.virtual_width / 2),
                y: main
                    .scrollpos_y
                    .wrapping_add(main.virtual_height / 2)
                    .wrapping_sub(vp.virtual_height / 2),
            }
        }
        ViewportFocus::Tile(tile) => {
            let shared = crate::services_assert::shared();
            let map = shared.map();
            let x = map.tile_x(tile).wrapping_mul(TILE_SIZE).cast_signed();
            let y = map.tile_y(tile).wrapping_mul(TILE_SIZE).cast_signed();
            map_xyz_to_viewport(
                &vp,
                x,
                y,
                crate::movement::get_slope_pixel_z(shared, x, y, false),
            )
        }
    };

    vp.scrollpos_x = pt.x;
    vp.scrollpos_y = pt.y;
    vp.dest_scrollpos_x = pt.x;
    vp.dest_scrollpos_y = pt.y;

    vp.virtual_left = 0;
    vp.virtual_top = 0;
    vp
}

/// Use the list of open viewports. `access` calls no slot.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_open_viewports<R>(access: impl FnOnce(&mut OpenViewports) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends before anything else runs.
    access(unsafe { &mut *OPEN_VIEWPORTS.get() })
}

/// `GetViewportY`: returns the y coordinate in the viewport coordinate system where the given
/// tile, any tile, is painted.
fn get_viewport_y(world: &World<'_>, tile: Point) -> i32 {
    // Each increment in X or Y direction moves down by half a tile, i.e. TILE_PIXELS / 2.
    (tile.y * (TILE_PIXELS / 2) + tile.x * (TILE_PIXELS / 2)
        - world.tile_pixel_height_outside_map(tile.x, tile.y))
        << ZOOM_BASE_SHIFT
}

/// `_tile_type_procs[tile_type]->draw_tile_proc(&_cur_ti)`: draw the tile and its contents.
///
/// A Rust procedure gets a copy of `_cur_ti`, which [`sprites::draw_ground_sprite`] reads while
/// the procedure runs.
fn draw_tile(world: &World<'_>, tile_type: TileType) {
    match tile_type {
        TileType::MP_CLEAR => draw_tile_clear(world, &cur_ti()),
        TileType::MP_RAILWAY => draw_tile_track(world, &mut cur_ti()),
        TileType::MP_ROAD => draw_tile_road(world, &mut cur_ti()),
        TileType::MP_HOUSE => draw_tile_town(world, &mut cur_ti()),
        TileType::MP_TREES => draw_tile_trees(world, &cur_ti()),
        TileType::MP_WATER => draw_tile_water(world, &cur_ti()),
        TileType::MP_VOID => draw_tile_void(&cur_ti()),
        TileType::MP_TUNNELBRIDGE => draw_tile_tunnel_bridge(world, &mut cur_ti()),
        // Each other type gets an arm when its procedure is Rust.
        _ => (services().draw_tile)(tile_type, CUR_TI.get()),
    }
}

/// Whether a tile, or anything on it, may be visible, and whether one of a later row may be.
struct Visibility {
    /// The tile is drawn.
    tile: bool,
    /// The rows go on.
    more_rows: bool,
}

/// How far the area is from a tile, for [`visibility`].
struct Heights {
    /// The least height at which something on the tile is visible.
    min_visible: i32,
    /// `ZOOM_BASE * TILE_HEIGHT * max_bridge_height`.
    potential_bridge: i32,
}

/// Decide on a tile that is not above the area.
fn visibility(
    world: &World<'_>,
    tile_type: TileType,
    tile: TileIndex,
    tilecoord: Point,
    heights: &Heights,
) -> Visibility {
    let min_visible_height = heights.min_visible;
    let mut visible = Visibility {
        tile: min_visible_height <= 0,
        more_rows: false,
    };
    let below_potential_bridge =
        min_visible_height < heights.potential_bridge.wrapping_add(MAX_TILE_EXTENT_TOP);

    if tile_type == TileType::MP_VOID {
        // Outside of map. If we are on the north border of the map, there may still be a bridge
        // visible, so we need to loop over more rows to possibly find one.
        if (tilecoord.x <= 0 || tilecoord.y <= 0) && below_potential_bridge {
            visible.more_rows = true;
        }
    } else {
        // Is tile with buildings visible?
        if min_visible_height < MAX_TILE_EXTENT_TOP {
            visible.tile = true;
        }

        if world.is_bridge_above(tile) {
            // Is the bridge visible?
            let bridge_tile = world.get_northern_bridge_end(tile);
            let above = world
                .get_bridge_pixel_height(bridge_tile)
                .wrapping_sub(world.tile_pixel_height(tile));
            let bridge_height = ZOOM_BASE.wrapping_mul(above);
            if min_visible_height < bridge_height.wrapping_add(MAX_TILE_EXTENT_TOP) {
                visible.tile = true;
            }
        }

        // Would a higher bridge on a more southern tile be visible?
        // If yes, we need to loop over more rows to possibly find one.
        if below_potential_bridge {
            visible.more_rows = true;
        }
    }

    if visible.tile {
        visible.more_rows = true;
    }
    visible
}

/// Set `_cur_ti` to the tile at the coordinates, which may be outside the map, and return its
/// type.
#[expect(
    unsafe_code,
    clippy::cast_sign_loss,
    reason = "a store to the module's static; the original compares and passes `int` coordinates as unsigned"
)]
fn set_cur_ti(world: &World<'_>, tilecoord: Point) -> (TileIndex, TileType) {
    let (size_x, size_y) = world.size();
    let (tile, tile_type);
    if is_inside_bs(tilecoord.x as usize, 0, size_x as usize)
        && is_inside_bs(tilecoord.y as usize, 0, size_y as usize)
    {
        // This includes the south border at Map::MaxX / Map::MaxY. When terraforming we still
        // draw tile selections there.
        tile = world
            .dimensions
            .tile_xy(tilecoord.x as u32, tilecoord.y as u32);
        tile_type = world.kind(tile);
    } else {
        tile = TileIndex::INVALID_TILE;
        tile_type = TileType::MP_VOID;
    }

    let (tileh, z) = if tile_type == TileType::MP_VOID {
        // We are outside the map => paint black.
        world.tile_pixel_slope_outside_map(tilecoord.x, tilecoord.y)
    } else {
        // We are inside the map => paint landscape.
        world.tile_pixel_slope(tile)
    };
    // SAFETY: The module's contract; one store.
    unsafe {
        CUR_TI.get().write(TileInfo {
            x: tilecoord.x.wrapping_mul(SIZE),
            y: tilecoord.y.wrapping_mul(SIZE),
            z,
            tileh,
            tile,
        });
    }
    (tile, tile_type)
}

/// `ViewportAddLandscape`: add the landscape to the viewport, i.e. all ground tiles and
/// buildings.
fn viewport_add_landscape(world: &World<'_>, area: Rect) {
    native_assert!(area.top <= area.bottom);
    native_assert!(area.left <= area.right);

    let upper_left = inverse_remap_coords(area.left, area.top);
    let upper_right = inverse_remap_coords(area.right, area.top);

    /* Transformations between tile coordinates and viewport rows/columns: See the module's
     * description
     *   column = y - x
     *   row    = x + y
     *   x      = (row - column) / 2
     *   y      = (row + column) / 2
     * Note: (row, columns) pairs are only valid, if they are both even or both odd.
     */

    /* Columns overlap with neighbouring columns by a half tile.
     *  - Left column is column of upper_left (rounded down) and one column to the left.
     *  - Right column is column of upper_right (rounded up) and one column to the right.
     * Note: Integer-division does not round down for negative numbers, so ensure rounding with
     * another increment/decrement.
     */
    let left_column = upper_left.y.wrapping_sub(upper_left.x) / SIZE - 2;
    let right_column = upper_right.y.wrapping_sub(upper_right.x) / SIZE + 2;

    let max_bridge_height = settings_game().construction.max_bridge_height.get();
    let potential_bridge = ZOOM_BASE * HEIGHT * i32::from(max_bridge_height);

    /* Rows overlap with neighbouring rows by a half tile.
     * The first row that could possibly be visible is the row above upper_left (if it is at height
     * 0). Due to integer-division not rounding down for negative numbers, we need another
     * decrement.
     */
    let mut row = upper_left.x.wrapping_add(upper_left.y) / SIZE - 2;
    let mut last_row = false;
    while !last_row {
        last_row = true;
        for column in left_column..=right_column {
            // Valid row/column?
            if (row + column) % 2 != 0 {
                continue;
            }

            let tilecoord = Point {
                x: (row - column) / 2,
                y: i32::midpoint(row, column),
            };
            native_assert!(column == tilecoord.y - tilecoord.x);
            native_assert!(row == tilecoord.y + tilecoord.x);

            let (tile, tile_type) = set_cur_ti(world, tilecoord);

            let viewport_y = get_viewport_y(world, tilecoord);

            if viewport_y + MAX_TILE_EXTENT_BOTTOM < area.top {
                // The tile in this column is not visible yet.
                // Tiles in other columns may be visible, but we need more rows in any case.
                last_row = false;
                continue;
            }

            let heights = Heights {
                min_visible: viewport_y.wrapping_sub(area.bottom),
                potential_bridge,
            };
            let visible = visibility(world, tile_type, tile, tilecoord, &heights);
            if visible.more_rows {
                last_row = false;
            }

            if visible.tile {
                with_drawer(ViewportDrawer::begin_tile);

                draw_tile(world, tile_type);
                // The tile's foundation may have changed its slope and height.
                let ti = cur_ti();
                if ti.tile != TileIndex::INVALID_TILE {
                    highlight::draw_tile_selection(world, &ti);
                }
            }
        }
        row += 1;
    }
}

/// `ViewportDrawBoundingBoxes`: draws the bounding boxes of all `ParentSprites`.
fn viewport_draw_bounding_boxes(vd: &ViewportDrawer) {
    for ps in vd.sorted_boxes() {
        let [xmin, ymin, zmin] = ps.min();
        let [xmax, ymax, zmax] = ps.max().map(|max| max.wrapping_add(1));
        let pt1 = remap_coords(xmax, ymax, zmax); // top front corner
        let pt2 = remap_coords(xmin, ymax, zmax); // top left corner
        let pt3 = remap_coords(xmax, ymin, zmax); // top right corner
        let pt4 = remap_coords(xmax, ymax, zmin); // bottom front corner

        let edges = [pt2, pt3, pt4].map(|pt| Point {
            x: pt.x.wrapping_sub(pt1.x),
            y: pt.y.wrapping_sub(pt1.y),
        });
        draw_box(pt1, &edges);
    }
}

/// `ViewportDrawDirtyBlocks`: draw/colour the blocks that have been redrawn.
fn viewport_draw_dirty_blocks() {
    let blitter = current_blitter();
    let dpi = cur_dpi();
    let right = un_scale_by_zoom(dpi.width, dpi.zoom);
    let mut bottom = un_scale_by_zoom(dpi.height, dpi.zoom);

    let colour = STRING_COLOURMAP[(dirty_block_colour() & 0xF) as usize];

    let mut dst = dpi.dst_ptr;

    let mut bo = un_scale_by_zoom(dpi.left.wrapping_add(dpi.top), dpi.zoom) & 1;
    loop {
        bo ^= 1;
        let mut i = bo;
        while i < right {
            blitter.set_pixel(dst, i, 0, colour);
            i += 2;
        }
        dst = blitter.move_to(dst, 0, 1);
        bottom -= 1;
        if bottom <= 0 {
            break;
        }
    }
}

/// `ViewportDoDraw`: draw the part of the world between the given virtual coordinates to
/// `_cur_dpi`, at its place in the viewport `vp`.
///
/// `of_window` says whether it is a window's, which alone can have an overlay: the original's
/// screenshots of the world have none.
///
/// It is never inlined: `tools/simulation/instructions.py` counts what runs below it.
#[expect(
    unsafe_code,
    reason = "writes the module's statics, and an area of its own that the slots reach"
)]
#[inline(never)]
pub(crate) fn viewport_do_draw(viewport: *const Viewport, part: Rect, of_window: bool) {
    // SAFETY: The caller's viewport is live, and nothing changes it while it is drawn.
    let vp = unsafe { viewport.read() };
    let zoom = vp.zoom;
    let mask = scale_by_zoom(-1, zoom);

    let width = part.right.wrapping_sub(part.left) & mask;
    let height = part.bottom.wrapping_sub(part.top) & mask;
    let left = part.left & mask;
    let top = part.top & mask;
    let area = Rect {
        left,
        top,
        right: left.wrapping_add(width),
        bottom: top.wrapping_add(height),
    };

    let x = un_scale_by_zoom(left.wrapping_sub(vp.virtual_left & mask), zoom).wrapping_add(vp.left);
    let y = un_scale_by_zoom(top.wrapping_sub(vp.virtual_top & mask), zoom).wrapping_add(vp.top);

    let old = cur_dpi();
    let vd_dpi = VD_DPI.get();
    // SAFETY: The module's contract; one store.
    unsafe {
        vd_dpi.write(DrawPixelInfo {
            dst_ptr: current_blitter().move_to(
                old.dst_ptr,
                x.wrapping_sub(old.left),
                y.wrapping_sub(old.top),
            ),
            left,
            top,
            width,
            height,
            pitch: old.pitch,
            zoom,
        });
    }
    let dpi_backup = CurDpiBackup::with(vd_dpi);
    with_drawer(|vd| vd.begin(area));

    let shared = crate::services_assert::shared();
    viewport_add_landscape(&World::new(shared), area);
    // SAFETY: The module's contract; one copy.
    let dpi = unsafe { vd_dpi.read() };
    crate::vehicle::viewport::viewport_add_vehicles(&dpi);
    signs::viewport_add_kdtree_signs(shared, &dpi);
    crate::texteff::draw_text_effects(&dpi);

    with_drawer(|vd| {
        vd.draw_tile_sprites();
        vd.sort();
        vd.draw_parent_sprites();
        if draw_bounding_boxes() {
            viewport_draw_bounding_boxes(vd);
        }
        vd.clear();
    });
    if draw_dirty_blocks() {
        viewport_draw_dirty_blocks();
    }

    // SAFETY: The module's contract; one copy.
    let mut dp = unsafe { vd_dpi.read() };
    dp.zoom = ZoomLevel::Min;
    dp.width = un_scale_by_zoom(dp.width, zoom);
    dp.height = un_scale_by_zoom(dp.height, zoom);
    // translate to window coordinates
    dp.left = x;
    dp.top = y;
    // From here on only this pointer reaches the area.
    let dp = &raw mut dp;
    let overlay_backup = CurDpiBackup::with(dp);
    viewport_draw_overlay(viewport, dp, of_window);

    // translate to world coordinates
    write_field!(dp, left, un_scale_by_zoom(left, zoom));
    write_field!(dp, top, un_scale_by_zoom(top, zoom));
    signs::viewport_draw_strings(zoom);
    drop(overlay_backup);
    drop(dpi_backup);
}

/// Draw the overlay of a window's viewport. Only C++'s own `Viewport` has one, behind the record.
fn viewport_draw_overlay(viewport: *const Viewport, dp: *mut DrawPixelInfo, of_window: bool) {
    if of_window {
        (services().draw_overlay)(viewport, dp);
    }
}

/// `ViewportDraw`: draw the part of a viewport within `area`, in screen coordinates.
#[expect(unsafe_code, reason = "copies the live viewport")]
fn viewport_draw(viewport: *const Viewport, area: Rect) {
    // SAFETY: The caller's viewport is live.
    let vp = unsafe { viewport.read() };
    let Rect {
        mut left,
        mut top,
        mut right,
        mut bottom,
    } = area;
    if right <= vp.left || bottom <= vp.top {
        return;
    }

    let vp_right = vp.left.wrapping_add(vp.width);
    if left >= vp_right {
        return;
    }

    left = left.max(vp.left);
    right = right.min(vp_right);

    let vp_bottom = vp.top.wrapping_add(vp.height);
    if top >= vp_bottom {
        return;
    }

    top = top.max(vp.top);
    bottom = bottom.min(vp_bottom);

    let across =
        |x: i32| scale_by_zoom(x.wrapping_sub(vp.left), vp.zoom).wrapping_add(vp.virtual_left);
    let down = |y: i32| scale_by_zoom(y.wrapping_sub(vp.top), vp.zoom).wrapping_add(vp.virtual_top);
    viewport_do_draw(
        viewport,
        Rect {
            left: across(left),
            top: down(top),
            right: across(right),
            bottom: down(bottom),
        },
        true,
    );
}

/// `Window::DrawViewport`: draw the viewport of the window whose corner is at `corner`.
#[expect(
    unsafe_code,
    reason = "moves the corner of the area that `_cur_dpi` points at"
)]
pub(crate) fn draw_window_viewport(viewport: *const Viewport, corner: Point) {
    let mut storage = MaybeUninit::uninit();
    // SAFETY: The storage outlives the measurement and is used by it alone.
    let _framerate =
        unsafe { PerformanceAccumulator::new(&mut storage, PerformanceElement::PFE_DRAWWORLD) };

    let dpi = cur_dpi_address();
    write_field!(dpi, left, read_field!(dpi, left).wrapping_add(corner.x));
    write_field!(dpi, top, read_field!(dpi, top).wrapping_add(corner.y));

    let (left, top) = (read_field!(dpi, left), read_field!(dpi, top));
    viewport_draw(
        viewport,
        Rect {
            left,
            top,
            right: left.wrapping_add(read_field!(dpi, width)),
            bottom: top.wrapping_add(read_field!(dpi, height)),
        },
    );

    write_field!(dpi, left, read_field!(dpi, left).wrapping_sub(corner.x));
    write_field!(dpi, top, read_field!(dpi, top).wrapping_sub(corner.y));
}

/// `MarkViewportDirty`: marks a viewport as dirty for repaint if it displays (a part of) the area
/// the needs to be repainted. Returns true if the viewport contains a dirty block.
fn mark_viewport_dirty(vp: &Viewport, area: Rect) -> bool {
    // Rounding wrt. zoom-out level
    let rounding = scale_by_zoom(1, vp.zoom) - 1;

    let right = area
        .right
        .wrapping_add(rounding)
        .wrapping_sub(vp.virtual_left);
    if right <= 0 {
        return false;
    }

    let bottom = area
        .bottom
        .wrapping_add(rounding)
        .wrapping_sub(vp.virtual_top);
    if bottom <= 0 {
        return false;
    }

    let left = area.left.wrapping_sub(vp.virtual_left).max(0);
    if left >= vp.virtual_width {
        return false;
    }

    let top = area.top.wrapping_sub(vp.virtual_top).max(0);
    if top >= vp.virtual_height {
        return false;
    }

    add_dirty_block(
        un_scale_by_zoom_lower(left, vp.zoom).wrapping_add(vp.left),
        un_scale_by_zoom_lower(top, vp.zoom).wrapping_add(vp.top),
        un_scale_by_zoom(right, vp.zoom)
            .wrapping_add(vp.left)
            .wrapping_add(1),
        un_scale_by_zoom(bottom, vp.zoom)
            .wrapping_add(vp.top)
            .wrapping_add(1),
    );

    true
}

/// `MarkAllViewportsDirty`: mark all viewports that display an area as dirty (in need of
/// repaint). The area is in viewport coordinates, that is wrt. `ZoomLevel::Min`. Returns true if
/// at least one viewport has a dirty block.
#[expect(unsafe_code, reason = "reads the open windows' viewports")]
pub(crate) fn mark_all_viewports_dirty(area: Rect) -> bool {
    with_open_viewports(|open| {
        let mut dirty = false;
        for &vp in &open.viewports {
            // SAFETY: A viewport on the list is live, and marking a block changes none.
            let vp = unsafe { &*vp };
            native_assert!(vp.width != 0);
            if mark_viewport_dirty(vp, area) {
                dirty = true;
            }
        }
        dirty
    })
}

/// `MarkTileDirtyByTile(tile, bridge_level_offset, tile_height_override)`: mark a tile given by
/// its index dirty for repaint. `bridge_level_offset` is the height of bridge on tile to also mark
/// dirty (height level relative to north corner), and `tile_height_override` the height of the
/// tile.
pub(crate) fn mark_tile_dirty_at_height(
    shared: &Shared,
    tile: TileIndex,
    bridge_level_offset: i32,
    tile_height_override: i32,
) {
    #[cfg(test)]
    testing::record(testing::Mark {
        tile,
        bridge_level_offset,
        tile_height: tile_height_override,
    });
    let map = shared.map();
    let pt = remap_coords(
        map.tile_x(tile).wrapping_mul(TILE_SIZE).cast_signed(),
        map.tile_y(tile).wrapping_mul(TILE_SIZE).cast_signed(),
        tile_height_override.wrapping_mul(HEIGHT),
    );
    mark_all_viewports_dirty(Rect {
        left: pt.x.wrapping_sub(MAX_TILE_EXTENT_LEFT),
        top: pt
            .y
            .wrapping_sub(MAX_TILE_EXTENT_TOP)
            .wrapping_sub(bridge_level_offset.wrapping_mul(ZOOM_BASE * HEIGHT)),
        right: pt.x.wrapping_add(MAX_TILE_EXTENT_RIGHT),
        bottom: pt.y.wrapping_add(MAX_TILE_EXTENT_BOTTOM),
    });
}

/// `MarkTileDirtyByTile(tile, bridge_level_offset)`: mark a tile given by its index dirty for
/// repaint, with a bridge at an offset over it.
pub(crate) fn mark_tile_dirty_with_bridge(
    shared: &Shared,
    tile: TileIndex,
    bridge_level_offset: i32,
) {
    let height = World::new(shared).tile_height(tile);
    mark_tile_dirty_at_height(shared, tile, bridge_level_offset, height);
}

/// `MarkTileDirtyByTile(tile)` for a caller that already holds the map view.
fn mark_tile_dirty_in(world: &World<'_>, tile: TileIndex) {
    mark_tile_dirty_at_height(world.shared, tile, 0, world.tile_height(tile));
}

/// `MarkTileDirtyByTile(tile)`: mark a tile given by its index dirty for repaint.
pub(crate) fn mark_tile_dirty_by_tile(shared: &Shared, tile: TileIndex) {
    mark_tile_dirty_with_bridge(shared, tile, 0);
}

/// `AddChildSpriteScreen(image, pal, x, y, transparent)`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_add_child_sprite(
    image: u32,
    pal: u32,
    x: i32,
    y: i32,
    transparent: bool,
) {
    sprites::add_child_sprite_screen(image, pal, x, y, transparent);
}

/// `AddSortableSpriteToDraw`.
///
/// # Safety
/// `world` and `bounds` are readable, and `sub` is null or lives for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_add_sortable_sprite(
    image: u32,
    pal: u32,
    world: *const Coord3D<i32>,
    bounds: *const SpriteBounds,
    transparent: bool,
    sub: *const SubSprite,
) {
    // SAFETY: This function's contract. The position may be that of the tile in `CUR_TI`, which
    // no reference reaches.
    let (world, bounds, sub) = unsafe { (world.read(), &*bounds, sub.as_ref()) };
    sprites::add_sortable_sprite_to_draw(image, pal, world, bounds, transparent, sub);
}

/// `DrawGroundSpriteAt`.
///
/// # Safety
/// `offset` is readable, and `sub` is null or lives for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_ground_sprite_at(
    image: u32,
    pal: u32,
    offset: *const Coord3D<i32>,
    sub: *const SubSprite,
    extra_offs_x: i32,
    extra_offs_y: i32,
) {
    // SAFETY: This function's contract.
    let (offset, sub) = unsafe { (offset.read(), sub.as_ref()) };
    let extra_offs = Point {
        x: extra_offs_x,
        y: extra_offs_y,
    };
    sprites::draw_ground_sprite_at(image, pal, offset, sub, extra_offs);
}

/// `OffsetGroundSprite`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_offset_ground_sprite(x: i32, y: i32) {
    sprites::offset_ground_sprite(x, y);
}

/// `StartSpriteCombine`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_start_sprite_combine() {
    sprites::start_sprite_combine();
}

/// `EndSpriteCombine`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_end_sprite_combine() {
    sprites::end_sprite_combine();
}

/// `InitializeWindowViewport`: initialize viewport of the window for use.
///
/// `place` is the place of the viewport with respect to the window, `focus` the tile or the vehicle
/// to focus, and `zoom` the zoom level to display. C++ makes the viewport, for its member `overlay`,
/// and it is an open one until [`close_viewport`].
#[expect(unsafe_code, reason = "fills the viewport that this function made")]
pub(crate) fn initialize_window_viewport(
    w: WindowRef,
    place: Rect,
    focus: ViewportFocus,
    zoom: ZoomLevel,
) {
    native_assert!(w.viewport().is_none());

    let vp = ViewportRef::from_ptr((rust_window::services().new_viewport_data)());
    let vp = vp.expect("`new` throws if it fails");

    vp.set_left(place.left.wrapping_add(w.left()));
    vp.set_top(place.top.wrapping_add(w.top()));
    vp.set_width(place.right.wrapping_sub(place.left));
    vp.set_height(place.bottom.wrapping_sub(place.top));

    let filled = initialized_viewport(vp.get(), focus, zoom);
    // SAFETY: The viewport is new, and only this function knows its address.
    unsafe { vp.as_ptr().write(filled) };
    with_open_viewports(|open| open.viewports.push(vp.as_ptr()));

    w.set_viewport(vp);
}

/// Forget the viewport of a window that closes, if it has one.
pub(crate) fn close_viewport(vp: Option<ViewportRef>) {
    let Some(vp) = vp else { return };
    with_open_viewports(|open| open.viewports.retain(|&open| open != vp.as_ptr()));
}

/// `MarkTileDirtyByTile(tile)`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_mark_tile_dirty(tile: u32) {
    mark_tile_dirty_by_tile(crate::services_assert::shared(), TileIndex::from_base(tile));
}

#[cfg(test)]
mod tests {
    use super::{
        SERVICES, Services, close_viewport, mark_all_viewports_dirty, mark_tile_dirty_by_tile,
        mark_tile_dirty_with_bridge, testing::open_viewport, viewport_draw_overlay,
    };
    use crate::geometry_type::Rect;
    use crate::gfx_func::testing::{take_invalid_rect, watch_screen_of};
    use crate::gfx_type::DrawPixelInfo;
    use crate::map_func::fixture::TestMap;
    use crate::test_kit::leak;
    use crate::tile_type::TileIndex;
    use crate::viewport_type::{Viewport, ViewportRef};
    use std::sync::atomic::{AtomicU32, Ordering};

    const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
        Rect {
            left,
            top,
            right,
            bottom,
        }
    }

    /// The slot reads behind the record, where a viewport that Rust made has nothing.
    #[test]
    fn only_a_windows_viewport_reaches_the_overlay() {
        static DRAWN: AtomicU32 = AtomicU32::new(0);
        extern "C" fn draw_overlay(_: *const Viewport, _: *mut DrawPixelInfo) {
            DRAWN.fetch_add(1, Ordering::Relaxed);
        }
        SERVICES.exchange(leak(Services {
            draw_overlay,
            ..Services::TEST_TABLE
        }));
        let (viewport, dp) = (std::ptr::null(), std::ptr::null_mut());
        viewport_draw_overlay(viewport, dp, false);
        assert_eq!(DRAWN.load(Ordering::Relaxed), 0);
        viewport_draw_overlay(viewport, dp, true);
        assert_eq!(DRAWN.load(Ordering::Relaxed), 1);
    }

    /// Every open viewport that shows the area is marked, and the result says whether there is
    /// one. A closed one is neither marked nor counted.
    #[test]
    fn only_open_viewports_are_marked() {
        watch_screen_of(640, 480);
        let area = rect(40, 0, 80, 40);
        assert!(!mark_all_viewports_dirty(area));

        let (first, second) = (open_viewport(10), open_viewport(300));
        assert!(mark_all_viewports_dirty(area));
        assert_eq!(take_invalid_rect(), rect(20, 220, 322, 232));
        // Beside what both show.
        assert!(!mark_all_viewports_dirty(rect(400, 0, 500, 40)));

        close_viewport(ViewportRef::from_ptr(first.cast_mut()));
        assert!(mark_all_viewports_dirty(area));
        assert_eq!(take_invalid_rect(), rect(310, 220, 322, 232));

        close_viewport(ViewportRef::from_ptr(second.cast_mut()));
        assert!(!mark_all_viewports_dirty(area));
        close_viewport(None);
    }

    /// A tile's area begins higher with the tile's height, and with that of a bridge over it.
    #[test]
    fn a_marked_tile_includes_its_height_and_its_bridge() {
        watch_screen_of(640, 480);
        open_viewport(10);
        let tile = TileIndex::from_base(2 * 64 + 1);
        let mut map = TestMap::new(6, 6);

        mark_tile_dirty_by_tile(map.shared(), tile);
        assert_eq!(take_invalid_rect(), rect(10, 68, 76, 318));
        map.set_height(tile, 1);
        mark_tile_dirty_by_tile(map.shared(), tile);
        assert_eq!(take_invalid_rect(), rect(10, 60, 76, 310));
        mark_tile_dirty_with_bridge(map.shared(), tile, 2);
        assert_eq!(take_invalid_rect(), rect(10, 44, 76, 310));
    }
}
