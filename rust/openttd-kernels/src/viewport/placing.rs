/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Placing objects: the tool that is active, the selection of tiles that follows the cursor, and
//! what a click or a drag in a viewport does with it.
//!
//! The callbacks of a window can choose another tool, which writes `_thd`, or close the window.
//! So no value of `_thd` is kept over one: each is loaded where the original reads it.

use super::drag::hide_measurement_tooltips;
use super::highlight::{THD, get_autorail_ht};
use super::movement::{get_tile_below_cursor, translate_xy_to_tile_coord};
use super::signs::check_click_on_viewport_sign;
use super::{SIZE, mark_all_viewports_dirty, mark_tile_dirty_by_tile, mark_tile_dirty_in};
use crate::debug::debug;
use crate::game_state::GameState;
use crate::geometry_type::{Point, Rect};
use crate::gfx_func::cursor::{set_animated_mouse_cursor, set_mouse_cursor};
use crate::gfx_func::screen::{ctrl_pressed, left_button_down};
use crate::gfx_type::{CursorID, PaletteID};
use crate::landscape::remap_coords;
use crate::map_func::{Map, World};
use crate::math::clamp;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::sound::snd_click_beep;
use crate::sprites::{ANIMCURSOR_FLAG, PAL_NONE, SPR_CURSOR_MOUSE};
use crate::table::animcursors::ANIMCURSORS;
use crate::tile_cmd::click_tile;
use crate::tile_type::{TILE_HEIGHT, TILE_PIXELS, TILE_SIZE, TILE_UNIT_MASK, TileIndex};
use crate::tilehighlight_type::{
    HighLightStyle as Style, ViewportDragDropSelectionProcess, ViewportPlaceMethod as Method,
};
use crate::vehicle::viewport::check_click_on_vehicle;
use crate::vehicle_func::is_company_buildable_vehicle_type;
use crate::vehicle_gui::{show_vehicle_view_window, start_stop_vehicle, vehicle_clicked};
use crate::viewport_type::ViewportRef;
use crate::window::rust_window::assert_none_borrowed;
use crate::window_gui::{
    SpecialMouseMode, WindowRecord, WindowRef, set_special_mouse_mode, special_mouse_mode,
};
use crate::window_openers::openers;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};
use crate::zoom_type::ZOOM_BASE;

/// `TILE_UNIT_MASK`, as the `int` the coordinates are.
const UNIT_MASK: i32 = TILE_UNIT_MASK.cast_signed();

/// `_tile_fract_coords`: the place in its tile of the last click with a tool. The windows of rail
/// and road read it.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_tile_fract_coords")]
static TILE_FRACT_COORDS: GameState<Point> = GameState::new(Point { x: 0, y: 0 });

/// `_tile_fract_coords`.
#[expect(unsafe_code, reason = "one load of the module's static")]
#[must_use]
pub fn tile_fract_coords() -> Point {
    // SAFETY: The contract of `viewport`; the load takes no reference.
    unsafe { TILE_FRACT_COORDS.get().read() }
}

/// `_tile_fract_coords = pt`.
#[expect(unsafe_code, reason = "one store of the module's static")]
pub(super) fn set_tile_fract_coords(pt: Point) {
    // SAFETY: As for the load.
    unsafe { TILE_FRACT_COORDS.get().write(pt) }
}

/// Mark the tiles of a straight rectangle (or a single square) as dirty.
fn mark_straight_selection_dirty(world: &World<'_>) {
    /// part of selection sprites is drawn outside the selected area (in particular: terraforming)
    const OVERLAY_WIDTH: i32 = 4 * ZOOM_BASE;

    let mut size = THD.size();
    let mut start = THD.pos();

    let outersize = THD.outersize();
    if outersize.x != 0 {
        let offs = THD.offs();
        size.x += outersize.x;
        start.x += offs.x;
        size.y += outersize.y;
        start.y += offs.y;
    }

    size.x -= SIZE;
    size.y -= SIZE;

    native_assert!(size.x >= 0);
    native_assert!(size.y >= 0);

    let (size_x, size_y) = world.size();
    let last_x = size_x.cast_signed() * SIZE - SIZE;
    let last_y = size_y.cast_signed() * SIZE - SIZE;
    let x_end = clamp(start.x + size.x, 0, last_x);
    let y_end = clamp(start.y + size.y, 0, last_y);

    let x_start = clamp(start.x, 0, last_x);
    let y_start = clamp(start.y, 0, last_y);

    // make sure everything is multiple of TILE_SIZE
    native_assert!((x_end | y_end | x_start | y_start) % SIZE == 0);

    /* How it works:
     * Suppose we have to mark dirty rectangle of 3x4 tiles:
     *   x
     *  xxx
     * xxxxx
     *  xxxxx
     *   xxx
     *    x
     * This algorithm marks dirty columns of tiles, so it is done in 3+4-1 steps:
     * 1)  x     2)  x
     *    xxx       Oxx
     *   Oxxxx     xOxxx
     *    xxxxx     Oxxxx
     *     xxx       xxx
     *      x         x
     * And so forth...
     */

    let (mut top_x, mut top_y) = (x_end, y_start); // coordinates of top dirty tile
    let (mut bot_x, mut bot_y) = (top_x, top_y); // coordinates of bottom dirty tile

    let tile_at = |x: i32, y: i32| {
        world
            .dimensions
            .tile_virt_xy(x.cast_unsigned(), y.cast_unsigned())
    };
    loop {
        // topmost dirty point
        let [north, west, east, south] = world.tile_corners(tile_at(top_x, top_y));
        let top_z = north.max(west).max(east).max(south);
        let top = remap_coords(top_x, top_y, top_z * TILE_HEIGHT.cast_signed());

        // bottommost point, often of the same tile
        let bottom_z = if (bot_x, bot_y) == (top_x, top_y) {
            north.min(west).min(east).min(south) * TILE_HEIGHT.cast_signed()
        } else {
            world.tile_pixel_z(tile_at(bot_x, bot_y))
        };
        let bot = remap_coords(bot_x + SIZE, bot_y + SIZE, bottom_z);

        // the 'x' coordinate of 'top' and 'bot' is the same (and always in the same distance from
        // tile middle), tile height/slope affects only the 'y' on-screen coordinate!

        // For halftile foundations on SLOPE_STEEP_S the sprite extents some more towards the top
        mark_all_viewports_dirty(Rect {
            left: top.x - (TILE_PIXELS * ZOOM_BASE + OVERLAY_WIDTH),
            top: top.y - (OVERLAY_WIDTH + TILE_HEIGHT.cast_signed() * ZOOM_BASE),
            right: top.x + (TILE_PIXELS * ZOOM_BASE + OVERLAY_WIDTH),
            bottom: bot.y + OVERLAY_WIDTH,
        });

        // haven't we reached the topmost tile yet?
        if top_x == x_start {
            top_y += SIZE;
        } else {
            top_x -= SIZE;
        }

        // the way the bottom tile changes is different when we reach the bottommost tile
        if bot_y == y_end {
            bot_x -= SIZE;
        } else {
            bot_y += SIZE;
        }
        if bot_x < top_x {
            break;
        }
    }
}

/// Mark the tiles of a 45 degrees rotated (diagonal) rectangle as dirty.
fn mark_diagonal_selection_dirty(world: &World<'_>) {
    let (size, pos) = (THD.size(), THD.pos());
    let (max_x, max_y) = (world.dimensions.max_x(), Map::max_y(world.size_y()));

    // a_size, b_size describe a rectangle with rotated coordinates
    let a_size = size.x + size.y;
    let b_size = size.x - size.y;

    let interval_a = if a_size < 0 { -SIZE } else { SIZE };
    let interval_b = if b_size < 0 { -SIZE } else { SIZE };

    let mut a = -interval_a;
    while a != a_size + interval_a {
        let mut b = -interval_b;
        while b != b_size + interval_b {
            // A coordinate below 0 divides to a large one, as an unsigned one.
            let x = (pos.x + i32::midpoint(a, b)).cast_unsigned() / TILE_SIZE;
            let y = (pos.y + (a - b) / 2).cast_unsigned() / TILE_SIZE;

            if x < max_x && y < max_y {
                mark_tile_dirty_in(world, world.dimensions.tile_xy(x, y));
            }
            b += interval_b;
        }
        a += interval_a;
    }
}

/// `SetSelectionTilesDirty`: marks the selected tiles as dirty for repaint.
#[inline(never)] // Callgrind names it.
fn set_selection_tiles_dirty() {
    let world = World::new(shared());
    if THD.diagonal() {
        // Selecting in a 45 degrees rotated (diagonal) rectangle.
        mark_diagonal_selection_dirty(&world);
    } else {
        // Selecting in a straight rectangle (or a single square)
        mark_straight_selection_dirty(&world);
    }
}

/// `SetTileSelectSize`: highlight `w` by `h` tiles at the cursor.
pub fn set_tile_select_size(w: i32, h: i32) {
    THD.set_new_size(Point {
        x: w.wrapping_mul(SIZE),
        y: h.wrapping_mul(SIZE),
    });
    THD.set_new_outersize(Point { x: 0, y: 0 });
}

/// The style of the selection below the cursor, at the place `pt`, for a line tool.
fn line_drawstyle(pt: Point) -> Style {
    let (x, y) = (pt.x & UNIT_MASK, pt.y & UNIT_MASK);
    Style::HT_LINE.with(match THD.place_mode() & Style::HT_DIR_MASK {
        Style::HT_DIR_X => Style::HT_DIR_X,
        Style::HT_DIR_Y => Style::HT_DIR_Y,

        Style::HT_DIR_HU | Style::HT_DIR_HL if x + y <= SIZE => Style::HT_DIR_HU,
        Style::HT_DIR_HU | Style::HT_DIR_HL => Style::HT_DIR_HL,

        Style::HT_DIR_VL | Style::HT_DIR_VR if x > y => Style::HT_DIR_VL,
        Style::HT_DIR_VL | Style::HT_DIR_VR => Style::HT_DIR_VR,

        _ => not_reached(),
    })
}

/// `UpdateTileSelection`: updates tile highlighting for all cases.
///
/// Uses `_thd.selstart` and `_thd.selend` and `_thd.place_mode` (set elsewhere) to determine
/// `_thd.pos` and `_thd.size`. Also `drawstyle` is determined. Uses `_thd.new_*` as a buffer and
/// calls [`set_selection_tiles_dirty`] twice, once for the old and once for the new selection.
#[inline(never)] // Callgrind names it.
pub(crate) fn update_tile_selection() {
    let tile_corner = |pt: Point| Point {
        x: pt.x & !UNIT_MASK,
        y: pt.y & !UNIT_MASK,
    };

    if THD.freeze() {
        return;
    }

    let mut new_drawstyle = Style::HT_NONE;
    let mut new_diagonal = false;

    let kind = THD.place_mode() & Style::HT_DRAG_MASK;
    if kind == Style::HT_SPECIAL {
        let selend = THD.selend();
        if selend.x != -1 {
            let mut from = tile_corner(selend);
            let mut to = tile_corner(THD.selstart());

            if THD.is_dragging_diagonal() {
                new_diagonal = true;
            } else {
                if from.x >= to.x {
                    (from.x, to.x) = (to.x, from.x);
                }
                if from.y >= to.y {
                    (from.y, to.y) = (to.y, from.y);
                }
            }
            THD.set_new_pos(from);
            let tile = if new_diagonal { 0 } else { SIZE };
            THD.set_new_size(Point {
                x: to.x - from.x + tile,
                y: to.y - from.y + tile,
            });
            new_drawstyle = THD.next_drawstyle();
        }
    } else if kind != Style::HT_NONE
        && let Some(mut pt) = get_tile_below_cursor()
    {
        match kind {
            Style::HT_RECT => new_drawstyle = Style::HT_RECT,
            Style::HT_POINT => {
                new_drawstyle = Style::HT_POINT;
                pt.x += SIZE / 2;
                pt.y += SIZE / 2;
            }
            // Draw one highlighted tile in any direction
            Style::HT_RAIL => new_drawstyle = get_autorail_ht(pt.x, pt.y),
            Style::HT_LINE => {
                new_drawstyle = line_drawstyle(pt);
                THD.set_selstart(tile_corner(pt));
            }
            _ => not_reached(),
        }
        THD.set_new_pos(tile_corner(pt));
    }

    // redraw selection
    if THD.drawstyle() != new_drawstyle
        || THD.pos() != THD.new_pos()
        || THD.size() != THD.new_size()
        || THD.outersize() != THD.new_outersize()
        || THD.diagonal() != new_diagonal
    {
        // Clear the old tile selection?
        if THD.drawstyle() & Style::HT_DRAG_MASK != Style::HT_NONE {
            set_selection_tiles_dirty();
        }

        THD.set_drawstyle(new_drawstyle);
        THD.set_pos(THD.new_pos());
        THD.set_size(THD.new_size());
        THD.set_outersize(THD.new_outersize());
        THD.set_diagonal(new_diagonal);
        THD.set_dirty(0xff);

        // Draw the new tile selection?
        if new_drawstyle & Style::HT_DRAG_MASK != Style::HT_NONE {
            set_selection_tiles_dirty();
        }
    }
}

/// `PlaceObject`: tell the window of the tool that a place on the map was clicked.
fn place_object() {
    let Some(mut pt) = get_tile_below_cursor() else {
        return;
    };

    if THD.place_mode() & Style::HT_DRAG_MASK == Style::HT_POINT {
        pt.x += SIZE / 2;
        pt.y += SIZE / 2;
    }

    set_tile_fract_coords(Point {
        x: pt.x & UNIT_MASK,
        y: pt.y & UNIT_MASK,
    });

    if let Some(w) = THD.get_callback_wnd() {
        w.on_place_object(pt, tile_virt_xy(pt));
    }
}

/// `TileVirtXY` of a place.
#[must_use]
pub fn tile_virt_xy(pt: Point) -> TileIndex {
    shared()
        .map()
        .tile_virt_xy(pt.x.cast_unsigned(), pt.y.cast_unsigned())
}

/// `CheckClickOnLandscape`.
fn check_click_on_landscape(vp: ViewportRef, x: i32, y: i32) -> bool {
    match translate_xy_to_tile_coord(vp, x, y) {
        Some(pt) => click_tile(tile_virt_xy(pt)),
        None => true,
    }
}

/// `HandleViewportClicked`: handle a click at a place on the screen that is in the viewport.
/// Returns whether something was clicked, so that the view does not scroll.
pub(crate) fn handle_viewport_clicked(vp: ViewportRef, x: i32, y: i32) -> bool {
    let v = check_click_on_vehicle(&vp.get(), x, y);

    if THD.place_mode().any(Style::HT_VEHICLE)
        && let Some(v) = v
        && vehicle_clicked(v)
    {
        return true;
    }

    // Vehicle placement mode already handled above.
    if THD.place_mode() & Style::HT_DRAG_MASK != Style::HT_NONE {
        place_object();
        return true;
    }

    if check_click_on_viewport_sign(&vp.get(), x, y) {
        return true;
    }
    let result = check_click_on_landscape(vp, x, y);

    let Some(v) = v else { return result };
    debug!(
        misc,
        2,
        "Vehicle {} (index {}) at {:p}",
        v.unitnumber(),
        v.index().base(),
        v.0
    );
    if is_company_buildable_vehicle_type(v.r#type()) {
        let v = v.first();
        if ctrl_pressed() && v.owner().base() == (shared().local_company)() {
            start_stop_vehicle(v, true);
        } else {
            show_vehicle_view_window(v);
        }
    }
    true
}

/// `VpStartPlaceSizing`: highlighting tiles while only going over them with the mouse
pub fn vp_start_place_sizing(
    tile: TileIndex,
    method: Method,
    process: ViewportDragDropSelectionProcess,
) {
    THD.set_select_method(method);
    THD.set_select_proc(process);
    let map = shared().map();
    let mut start = Point {
        x: map.tile_x(tile).wrapping_mul(TILE_SIZE).cast_signed(),
        y: map.tile_y(tile).wrapping_mul(TILE_SIZE).cast_signed(),
    };

    // Needed so several things (road, autoroad, bridges, ...) are placed correctly.
    // In effect, placement starts from the centre of a tile
    if matches!(
        method,
        Method::VPM_X_OR_Y | Method::VPM_FIX_X | Method::VPM_FIX_Y
    ) {
        start.x += SIZE / 2;
        start.y += SIZE / 2;
    }
    THD.set_selend(start);
    THD.set_selstart(start);

    let place_mode = THD.place_mode();
    let others = place_mode.without(Style::HT_DRAG_MASK.with(Style::HT_DIR_MASK));
    THD.set_place_mode(Style::HT_SPECIAL.with(others));
    THD.set_next_drawstyle(
        if place_mode & Style::HT_DRAG_MASK == Style::HT_RECT {
            Style::HT_RECT
        } else if place_mode.any(Style::HT_RAIL.with(Style::HT_LINE)) {
            THD.drawstyle()
        } else {
            Style::HT_POINT
        }
        .with(others),
    );
    set_special_mouse_mode(SpecialMouseMode::WSM_SIZING);
}

/// `VpStartDragging`: drag over the map while holding the left mouse down.
fn vp_start_dragging(process: ViewportDragDropSelectionProcess) {
    THD.set_select_method(Method::VPM_X_AND_Y);
    THD.set_select_proc(process);
    THD.set_selstart(Point { x: 0, y: 0 });
    THD.set_next_drawstyle(Style::HT_RECT);

    set_special_mouse_mode(SpecialMouseMode::WSM_DRAGGING);
}

/// `VpStartPreSizing`.
fn vp_start_pre_sizing() {
    THD.set_selend(Point {
        x: -1,
        y: THD.selend().y,
    });
    set_special_mouse_mode(SpecialMouseMode::WSM_PRESIZE);
}

/// `VpHandlePlaceSizingDrag`: handle the mouse while dragging for placement/resizing. Returns
/// whether the event was handled.
pub(crate) fn vp_handle_place_sizing_drag() -> bool {
    let mode = special_mouse_mode();
    if mode != SpecialMouseMode::WSM_SIZING && mode != SpecialMouseMode::WSM_DRAGGING {
        return false;
    }
    place_sizing_drag(mode)
}

/// The rest of `VpHandlePlaceSizingDrag`, in one of the two modes that drag.
#[inline(never)] // Most passes of the mouse loop drag nothing.
fn place_sizing_drag(mode: SpecialMouseMode) -> bool {
    // stop drag mode if the window has been closed
    let Some(w) = THD.get_callback_wnd() else {
        reset_object_to_place();
        return true;
    };

    // while dragging execute the drag procedure of the corresponding window (mostly
    // vp_select_tiles_with_method() )
    if left_button_down() {
        if mode == SpecialMouseMode::WSM_DRAGGING {
            // Only register a drag event when the mouse moved.
            let new_pos = THD.new_pos();
            if new_pos == THD.selstart() {
                return true;
            }
            THD.set_selstart(new_pos);
        }

        let below = get_tile_below_cursor().unwrap_or(Point { x: -1, y: -1 });
        w.on_place_drag(THD.select_method(), THD.select_proc(), below);
        return true;
    }

    // Mouse button released. The original tests the mode for WSM_DRAGGING only after this store,
    // so the end of a drag over the map goes on below too.
    set_special_mouse_mode(SpecialMouseMode::WSM_NONE);

    // Keep the selected tool, but reset it to the original mode.
    let others = THD
        .place_mode()
        .without(Style::HT_DRAG_MASK.with(Style::HT_DIR_MASK));
    let method = THD.select_method();
    THD.set_place_mode(
        if THD.next_drawstyle() & Style::HT_DRAG_MASK == Style::HT_RECT
            || method.any(Method::VPM_SIGNALDIRS)
        {
            Style::HT_RECT.with(others)
        } else if method.any(Method::VPM_RAILDIRS) {
            if method == Method::VPM_RAILDIRS {
                Style::HT_RAIL.with(others)
            } else {
                THD.next_drawstyle()
            }
        } else {
            Style::HT_POINT.with(others)
        },
    );
    set_tile_select_size(1, 1);

    hide_measurement_tooltips();
    let selend = THD.selend();
    w.on_place_mouse_up(
        THD.select_method(),
        THD.select_proc(),
        selend,
        tile_virt_xy(THD.selstart()),
        tile_virt_xy(selend),
    );

    true
}

/// `SetObjectToPlace`: change the cursor and mouse click/drag handling to a mode for performing
/// special operations like tile area selection, object placement, etc.
///
/// `icon` is the new shape of the mouse cursor, `pal` the palette to use, `mode` the mode to
/// perform, and `window_class` and `window_num` those of the window requesting the mode change.
pub fn set_object_to_place(
    icon: CursorID,
    pal: PaletteID,
    mut mode: Style,
    window_class: WindowClass,
    window_num: WindowNumber,
) {
    assert_none_borrowed();
    if THD.window_class() != WindowClass::WC_INVALID {
        // Undo clicking on button and drag & drop
        let w = THD.get_callback_wnd();
        // Call the abort function, but set the window class to something that will never be used
        // to avoid infinite loops. Setting it to the 'next' window class must not be done because
        // recursion into this function might in some cases reset the newly set object to place or
        // not properly reset the original selection.
        THD.set_window_class(WindowClass::WC_INVALID);
        if let Some(w) = w {
            w.on_place_object_abort();
            hide_measurement_tooltips();
        }
    }

    // Mark the old selection dirty, in case the selection shape or colour changes
    if THD.drawstyle() & Style::HT_DRAG_MASK != Style::HT_NONE {
        set_selection_tiles_dirty();
    }

    set_tile_select_size(1, 1);

    THD.set_make_square_red(false);

    if mode == Style::HT_DRAG {
        // HT_DRAG is for dragdropping trains in the depot window
        mode = Style::HT_NONE;
        set_special_mouse_mode(SpecialMouseMode::WSM_DRAGDROP);
    } else {
        set_special_mouse_mode(SpecialMouseMode::WSM_NONE);
    }

    THD.set_place_mode(mode);
    THD.set_window_class(window_class);
    THD.set_window_number(window_num);

    if mode & Style::HT_DRAG_MASK == Style::HT_SPECIAL {
        // special tools, like tunnels or docks start with presizing mode
        vp_start_pre_sizing();
    }

    if icon & ANIMCURSOR_FLAG == 0 {
        set_mouse_cursor(icon, pal);
    } else {
        set_animated_mouse_cursor(ANIMCURSORS[(icon & !ANIMCURSOR_FLAG) as usize]);
    }
}

/// `ResetObjectToPlace`: reset the cursor and mouse mode handling back to default (normal
/// cursor, only clicking in windows).
pub fn reset_object_to_place() {
    set_object_to_place(
        SPR_CURSOR_MOUSE,
        PAL_NONE,
        Style::HT_NONE,
        WindowClass::WC_MAIN_WINDOW,
        WindowNumber::from_base(0),
    );
}

/// `HandlePlacePushButton` (`main_gui.cpp`): this code is shared for the majority of the
/// pushbuttons.
///
/// Handles e.g. the pressing of a button (to build things), playing of click sound and
/// sets certain parameters.
///
/// `widget` is the button of the window `w` that was clicked, `cursor` how the cursor image should
/// change, e.g. a cursor with a depot image in it, and `mode` the tile highlighting mode, e.g.
/// drawing a rectangle or a dot on the ground. Returns true if the button is clicked, false if it's
/// unclicked.
#[expect(
    clippy::must_use_candidate,
    reason = "the original's callers ignore the result"
)]
pub fn handle_place_push_button(
    w: WindowRef,
    widget: WidgetID,
    cursor: CursorID,
    mode: Style,
) -> bool {
    if w.is_widget_disabled(widget) {
        return false;
    }

    snd_click_beep();
    w.set_dirty();

    if w.is_widget_lowered(widget) {
        reset_object_to_place();
        return false;
    }

    set_object_to_place(cursor, PAL_NONE, mode, w.window_class(), w.window_number());
    w.lower_widget(widget);
    true
}

/// `HandlePlacePushButton`.
///
/// # Safety
/// `w` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_handle_place_push_button(
    w: *mut WindowRecord,
    widget: WidgetID,
    cursor: CursorID,
    mode: Style,
) -> u8 {
    handle_place_push_button(WindowRef::new(w), widget, cursor, mode).into()
}

/// `_thd.place_mode`: what the mouse places or selects.
pub(crate) fn place_mode() -> Style {
    THD.place_mode()
}

/// `_thd.GetCallbackWnd()`: the window that started the current highlighting, if it is available.
pub(crate) fn callback_window() -> Option<WindowRef> {
    THD.get_callback_wnd()
}

/// `HandlePlacePresize`: tell the window of a tool whose selection has a size of its own, as that
/// of a dock, over which tile the mouse is.
pub(crate) fn handle_place_presize() {
    if special_mouse_mode() != SpecialMouseMode::WSM_PRESIZE {
        return;
    }

    let Some(w) = THD.get_callback_wnd() else {
        return;
    };

    let Some(pt) = get_tile_below_cursor() else {
        THD.set_selend(Point {
            x: -1,
            ..THD.selend()
        });
        return;
    };

    w.on_place_presize(pt, tile_virt_xy(pt));
}

/// Whether a window started the current highlighting, by its class and number.
pub(crate) fn is_callback_window(cls: WindowClass, number: WindowNumber) -> bool {
    THD.window_class() == cls && THD.window_number() == number
}

/// `ResetObjectToPlace`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_reset_object_to_place() {
    reset_object_to_place();
}

/// `SetObjectToPlace`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_object_to_place(
    icon: u32,
    pal: u32,
    mode: u16,
    window_class: u16,
    window_num: i32,
) {
    set_object_to_place(
        icon,
        pal,
        Style::from_underlying(mode),
        WindowClass::from_underlying(window_class),
        WindowNumber::from_base(window_num),
    );
}

/// `SetObjectToPlaceWnd`: as [`set_object_to_place`], for the window `w` requesting the mode change.
pub fn set_object_to_place_wnd(icon: CursorID, pal: PaletteID, mode: Style, w: WindowRef) {
    set_object_to_place(icon, pal, mode, w.window_class(), w.window_number());
}

/// `SetObjectToPlaceWnd`.
///
/// # Safety
/// `w` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_set_object_to_place_wnd(
    icon: u32,
    pal: u32,
    mode: u16,
    w: *mut WindowRecord,
) {
    let w = WindowRef::from_ptr(w).expect("a live window");
    set_object_to_place_wnd(icon, pal, Style::from_underlying(mode), w);
}

/// `InitializeGame`'s `_thd.redsq = INVALID_TILE`: the map that had the square is gone.
pub(crate) fn forget_red_error_square() {
    THD.set_redsq(TileIndex::INVALID_TILE);
}

/// `SetRedErrorSquare`: set a tile to display a red error square, or none for `INVALID_TILE`.
pub fn set_red_error_square(tile: TileIndex) {
    let old = THD.redsq();
    THD.set_redsq(tile);

    if tile != old {
        if tile != TileIndex::INVALID_TILE {
            mark_tile_dirty_by_tile(shared(), tile);
        }
        if old != TileIndex::INVALID_TILE {
            mark_tile_dirty_by_tile(shared(), old);
        }
    }
}

/// `SetRedErrorSquare`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_red_error_square(tile: u32) {
    set_red_error_square(TileIndex::from_base(tile));
}

/// `SetSelectionRed`: sets or clears the 'red' colour of the selected tiles, as when removing.
pub fn set_selection_red(red: bool) {
    THD.set_make_square_red(red);
    set_selection_tiles_dirty();
}

/// `SetSelectionRed`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_selection_red(red: bool) {
    set_selection_red(red);
}

/// `SetTileSelectBigSize`: highlight also the area around the selected one, in tiles.
pub fn set_tile_select_big_size(offs: Point, size: Point) {
    let in_units = |tiles: Point| Point {
        x: tiles.x.wrapping_mul(SIZE),
        y: tiles.y.wrapping_mul(SIZE),
    };
    THD.set_offs(in_units(offs));
    THD.set_new_outersize(in_units(size));
}

/// `SetTileSelectBigSize`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_tile_select_big_size(ox: i32, oy: i32, sx: i32, sy: i32) {
    set_tile_select_big_size(Point { x: ox, y: oy }, Point { x: sx, y: sy });
}

/// `SetTileSelectSize`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_tile_select_size(w: i32, h: i32) {
    set_tile_select_size(w, h);
}

/// `UpdateTileSelection`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_update_tile_selection() {
    update_tile_selection();
}

/// `VpSetPlaceSizingLimit`: limit the selection of an area to `limit` tiles each way. The callers'
/// -1, for no limit, becomes 255.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "`_thd.sizelimit` is a `uint8_t`"
)]
pub fn vp_set_place_sizing_limit(limit: i32) {
    THD.set_sizelimit(limit as u8);
}

/// `VpSetPlaceSizingLimit`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vp_set_place_sizing_limit(limit: i32) {
    vp_set_place_sizing_limit(limit);
}

/// `PlaceProc_DemolishArea` (`terraform_gui.cpp`): start a drag for demolishing an area. `tile` is
/// the position of one corner.
pub fn place_proc_demolish_area(tile: TileIndex) {
    vp_start_place_sizing(
        tile,
        Method::VPM_X_AND_Y,
        ViewportDragDropSelectionProcess::DDSP_DEMOLISH_AREA,
    );
}

/// `PlaceProc_DemolishArea`, for the C++ toolbars.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_place_proc_demolish_area(tile: u32) {
    place_proc_demolish_area(TileIndex::from_base(tile));
}

/// `GUIPlaceProcDragXY` (`terraform_gui.cpp`): a central place to handle all `X_AND_Y` dragged GUI
/// functions. It goes with #1514.
///
/// `proc` is the procedure related to the dragging, `start_tile` the begin of the
/// dragging and `end_tile` its end.
pub fn gui_place_proc_drag_xy(
    proc: ViewportDragDropSelectionProcess,
    start_tile: TileIndex,
    end_tile: TileIndex,
) {
    (openers().gui_place_proc_drag_xy)(proc, start_tile, end_tile);
}

/// `VpStartDragging`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vp_start_dragging(process: u8) {
    vp_start_dragging(ViewportDragDropSelectionProcess::from_underlying(process));
}

/// `VpStartPlaceSizing`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vp_start_place_sizing(tile: u32, method: u8, process: u8) {
    vp_start_place_sizing(
        TileIndex::from_base(tile),
        Method::from_underlying(method),
        ViewportDragDropSelectionProcess::from_underlying(process),
    );
}

#[cfg(test)]
mod tests {
    use super::super::highlight::THD;
    use super::super::testing::{bind_window_openers, install_map, take_marked_tiles};
    use super::{
        Method, Style, reset_object_to_place, set_object_to_place, set_selection_tiles_dirty,
        vp_handle_place_sizing_drag, vp_start_dragging,
    };
    use crate::geometry_type::{Point, Rect};
    use crate::gfx_func::screen::set_ctrl_and_left_button;
    use crate::map_func::Map;
    use crate::services_assert::isolate_test;
    use crate::sprites::{PAL_NONE, SPR_CURSOR_MOUSE, SPR_CURSOR_ZZZ};
    use crate::tilehighlight_type::ViewportDragDropSelectionProcess;
    use crate::window_func::testing::{close_window, open_window, take};
    use crate::window_gui::{
        SpecialMouseMode, WindowHandlerTable, WindowRecord, WindowRef, special_mouse_mode,
    };
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::RefCell;

    #[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
    thread_local! {
        /// What the callbacks of the window were told, and what they saw.
        static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    }
    fn call(entry: String) {
        CALLS.with_borrow_mut(|calls| calls.push(entry));
    }

    const TOOL: WindowClass = WindowClass::WC_BUILD_TOOLBAR;
    const NUMBER: WindowNumber = WindowNumber::from_base(3);
    fn open(callbacks: &'static WindowHandlerTable) -> WindowRef {
        let place = Rect {
            left: 0,
            top: 0,
            right: 100,
            bottom: 40,
        };
        open_window(TOOL, NUMBER, place, None, callbacks)
    }

    /// The abort of a tool resets the tool itself and changes the selection.
    extern "C" fn abort_and_reset(_: *mut WindowRecord) {
        call(format!("abort with {:?}", THD.window_class()));
        reset_object_to_place();
        THD.set_drawstyle(Style::HT_RECT);
    }
    extern "C" fn mouse_up(
        _: *mut WindowRecord,
        method: u8,
        process: u8,
        pt: Point,
        a: u32,
        b: u32,
    ) {
        let mode = special_mouse_mode();
        call(format!(
            "up {method} {process} {} {} {a} {b} {mode:?}",
            pt.x, pt.y
        ));
    }
    /// The drag of a tool ends in choosing another one.
    extern "C" fn drag_and_reset(_: *mut WindowRecord, method: u8, process: u8, pt: Point) {
        call(format!("drag {method} {process} {} {}", pt.x, pt.y));
        reset_object_to_place();
    }
    extern "C" fn abort(_: *mut WindowRecord) {
        call("abort".to_owned());
    }
    static ABORTS_AND_RESETS: WindowHandlerTable = WindowHandlerTable {
        on_place_object_abort: abort_and_reset,
        ..WindowHandlerTable::TEST_TABLE
    };
    static DRAGS: WindowHandlerTable = WindowHandlerTable {
        on_place_drag: drag_and_reset,
        on_place_mouse_up: mouse_up,
        on_place_object_abort: abort,
        ..WindowHandlerTable::TEST_TABLE
    };

    /// Give the selection the size of one tile, turned by 45 degrees, whose marks are recorded.
    fn select_one_diagonal_tile() {
        THD.set_diagonal(true);
        THD.set_pos(Point { x: 160, y: 320 });
        THD.set_size(Point { x: 0, y: 0 });
    }

    /// The window of the old tool is told once, while no window has the tool, though it resets the
    /// tool. The selection is marked by its style after that, and the new tool is the last.
    #[test]
    fn a_tool_that_resets_the_tool_is_aborted_once() {
        isolate_test!(isolate_test_record);
        install_map(|_| 0);
        bind_window_openers();
        take();
        open(&ABORTS_AND_RESETS);
        set_object_to_place(SPR_CURSOR_ZZZ, PAL_NONE, Style::HT_POINT, TOOL, NUMBER);
        CALLS.take();
        select_one_diagonal_tile();
        THD.set_drawstyle(Style::HT_NONE);
        take_marked_tiles();

        let (class, number) = (WindowClass::WC_BUILD_INDUSTRY, WindowNumber::from_base(1));
        set_object_to_place(SPR_CURSOR_MOUSE, PAL_NONE, Style::HT_DRAG, class, number);

        let invalid = WindowClass::WC_INVALID;
        assert_eq!(CALLS.take(), [format!("abort with {invalid:?}")]);
        assert_ne!(take_marked_tiles().len(), 0);
        assert_eq!((THD.window_class(), THD.window_number()), (class, number));
        assert_eq!(THD.place_mode(), Style::HT_NONE);
        assert_eq!(special_mouse_mode(), SpecialMouseMode::WSM_DRAGDROP);
    }

    /// A drag tells the window only of another place, whatever the window then does to the tool.
    /// Its end goes on as the end of a selection, though the original means to leave it out.
    #[test]
    fn the_end_of_a_drag_over_the_map_is_told() {
        isolate_test!(isolate_test_record);
        install_map(|_| 0);
        bind_window_openers();
        take();
        let w = open(&DRAGS);
        let begin = || {
            set_object_to_place(SPR_CURSOR_ZZZ, PAL_NONE, Style::HT_POINT, TOOL, NUMBER);
            vp_start_dragging(ViewportDragDropSelectionProcess::from_underlying(7));
            CALLS.take();
        };

        // At rest nothing is told.
        begin();
        set_ctrl_and_left_button(false, true);
        THD.set_new_pos(Point { x: 0, y: 0 });
        assert!(vp_handle_place_sizing_drag());
        assert_eq!(CALLS.take(), Vec::<String>::new());

        // At another place it is, here with no map below the cursor.
        THD.set_new_pos(Point { x: 32, y: 48 });
        assert!(vp_handle_place_sizing_drag());
        assert_eq!(CALLS.take(), ["drag 3 7 -1 -1", "abort"]);
        assert_eq!(THD.selstart(), Point { x: 32, y: 48 });
        assert_eq!(special_mouse_mode(), SpecialMouseMode::WSM_NONE);
        assert!(!vp_handle_place_sizing_drag());

        begin();
        THD.set_selstart(Point { x: 32, y: 48 });
        THD.set_selend(Point { x: 160, y: 16 });
        set_ctrl_and_left_button(false, false);
        assert!(vp_handle_place_sizing_drag());
        let none = SpecialMouseMode::WSM_NONE;
        let (from, to) = (3 * 64 + 2, 64 + 10);
        assert_eq!(
            CALLS.take(),
            [format!("up 3 7 160 16 {from} {to} {none:?}")]
        );
        assert_eq!(THD.place_mode(), Style::HT_RECT);

        // Without its window the tool ends.
        begin();
        close_window(w);
        assert!(vp_handle_place_sizing_drag());
        assert_eq!(CALLS.take(), Vec::<String>::new());
        assert_eq!(THD.window_class(), WindowClass::WC_MAIN_WINDOW);
        assert_eq!(THD.select_method(), Method::VPM_X_AND_Y);
    }

    /// Of a diagonal selection over the northern edge the tiles on the map are marked and no
    /// others: a coordinate below 0 is no large one.
    #[test]
    fn a_diagonal_selection_marks_only_tiles_of_the_map() {
        isolate_test!(isolate_test_record);
        install_map(|_| 0);
        THD.set_diagonal(true);
        THD.set_pos(Point { x: 16, y: 32 });
        THD.set_size(Point { x: -32, y: 16 });
        take_marked_tiles();
        set_selection_tiles_dirty();

        let map = Map::from_log_x(6);
        let marked: Vec<_> = take_marked_tiles()
            .into_iter()
            .map(|tile| (map.tile_x(tile), map.tile_y(tile)))
            .collect();
        // The two loops of the original, by hand: each step of `a` a row.
        assert_eq!(
            marked,
            [
                (2, 2),
                (1, 2),
                (1, 3),
                (0, 3),
                (0, 4),
                (1, 1),
                (1, 2),
                (0, 2),
                (0, 3),
                (1, 1),
                (0, 1),
                (0, 2),
            ]
        );
    }
}
