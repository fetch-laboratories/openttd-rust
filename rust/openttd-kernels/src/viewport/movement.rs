/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The movement of viewports: scrolling, following a vehicle, zoom limits and the tile at a place
//! on the screen.
//!
//! Repainting a part of the screen, zooming and rebuilding the overlay enter windows, so nothing
//! of a window or its viewport is borrowed over them: every member is loaded where the original
//! reads it.

use super::{SIZE, map_xyz_to_viewport, services};
use crate::base_station_base::{self, BaseStation};
use crate::geometry_type::Point;
use crate::gfx_func::cursor::cursor;
use crate::gfx_func::screen::{gfx_scroll, redraw_screen_rect, screen_size};
use crate::landscape::{inverse_remap_coords2, remap_coords, remap_coords2};
use crate::map_func::{Map, World};
use crate::math::{clamp, is_inside_bs, is_inside_mm};
use crate::movement;
use crate::services_assert::{native_assert, shared};
use crate::settings_type::settings_client;
use crate::tile_type::{TILE_PIXELS, TILE_SIZE, TileIndex};
use crate::vehicle_type::VehicleID;
use crate::viewport_func::do_zoom_in_out_window;
use crate::viewport_type::{Viewport, ViewportRef, ZoomStateChange};
use crate::widgets::vehicle_widget::VehicleViewWidgets;
use crate::window_func::{
    find_window_by_id, find_window_from_pt, get_main_window, window_in_front_of, windows_from_back,
};
use crate::window_gui::{WindowRecord, WindowRef};
use crate::window_openers::small_map_center_on_current_pos;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};
use crate::zoom_func::{scale_by_zoom, un_scale_by_zoom, un_scale_by_zoom_lower};
use crate::zoom_type::{ZOOM_BASE, ZoomLevel};

/// The viewport of a window that has one.
fn viewport_of(w: WindowRef) -> ViewportRef {
    w.viewport().expect("the window has a viewport")
}

/// `DoSetViewportPosition`: move the pixels of a rectangle of a viewport by `offs`, but for what
/// the window `above` and those in front of it cover, and repaint what comes into view.
fn do_set_viewport_position(
    mut above: Option<WindowRef>,
    offs: Point,
    mut left: i32,
    top: i32,
    mut width: i32,
    height: i32,
) {
    while let Some(w) = above {
        if left + width > w.left()
            && w.left() + w.width() > left
            && top + height > w.top()
            && w.top() + w.height() > top
        {
            // Both parts meet the same window again.
            if left < w.left() {
                do_set_viewport_position(above, offs, left, top, w.left() - left, height);
                let part = w.left() - left;
                do_set_viewport_position(above, offs, left + part, top, width - part, height);
                return;
            }

            if left + width > w.left() + w.width() {
                let part = w.left() + w.width() - left;
                do_set_viewport_position(above, offs, left, top, part, height);
                let part = w.left() + w.width() - left;
                do_set_viewport_position(above, offs, left + part, top, width - part, height);
                return;
            }

            if top < w.top() {
                do_set_viewport_position(above, offs, left, top, width, w.top() - top);
                let part = w.top() - top;
                do_set_viewport_position(above, offs, left, top + part, width, height - part);
                return;
            }

            if top + height > w.top() + w.height() {
                let part = w.top() + w.height() - top;
                do_set_viewport_position(above, offs, left, top, width, part);
                let part = w.top() + w.height() - top;
                do_set_viewport_position(above, offs, left, top + part, width, height - part);
                return;
            }

            return;
        }
        above = window_in_front_of(above);
    }

    let Point { x: xo, y: yo } = offs;

    if xo.wrapping_abs() >= width || yo.wrapping_abs() >= height {
        // fully_outside
        redraw_screen_rect(left, top, left + width, top + height);
        return;
    }

    gfx_scroll(left, top, width, height, xo, yo);

    if xo > 0 {
        redraw_screen_rect(left, top, xo + left, top + height);
        left += xo;
        width -= xo;
    } else if xo < 0 {
        redraw_screen_rect(left + width + xo, top, left + width, top + height);
        width += xo;
    }

    if yo > 0 {
        redraw_screen_rect(left, top, width + left, top + yo);
    } else if yo < 0 {
        redraw_screen_rect(left, top + height + yo, width + left, top + height);
    }
}

/// `SetViewportPosition`: show the place `x`, `y` in the viewport of a window.
fn set_viewport_position(w: WindowRef, vp: ViewportRef, x: i32, y: i32) {
    let (old_left, old_top) = (vp.virtual_left(), vp.virtual_top());

    vp.set_virtual_left(x);
    vp.set_virtual_top(y);

    // Viewport is bound to its left top corner, so it must be rounded down
    // (un_scale_by_zoom_lower) else glitch described in FS#1412 will happen (offset by 1 pixel
    // with zoom level > NORMAL)
    let zoom = vp.zoom();
    let moved = |old, new| {
        un_scale_by_zoom_lower(old, zoom).wrapping_sub(un_scale_by_zoom_lower(new, zoom))
    };
    let offs = Point {
        x: moved(old_left, x),
        y: moved(old_top, y),
    };

    if offs.x == 0 && offs.y == 0 {
        return;
    }

    let (screen_width, screen_height) = screen_size();
    let (mut left, mut top) = (vp.left(), vp.top());
    let (mut width, mut height) = (vp.width(), vp.height());

    if left < 0 {
        width += left;
        left = 0;
    }

    let i = left + width - screen_width;
    if i >= 0 {
        width -= i;
    }

    if width > 0 {
        if top < 0 {
            height += top;
            top = 0;
        }

        let i = top + height - screen_height;
        if i >= 0 {
            height -= i;
        }

        if height > 0 {
            let above = window_in_front_of(Some(w));
            do_set_viewport_position(above, offs, left, top, width, height);
        }
    }
}

/// `IsPtInWindowViewport`: whether a place on the screen is inside the viewport.
#[expect(clippy::cast_sign_loss, reason = "IsInsideMM compares `size_t`s")]
fn is_pt_in_viewport(vp: ViewportRef, x: i32, y: i32) -> bool {
    let inside = |at: i32, start: i32, size: i32| {
        is_inside_mm(
            at as usize,
            start as usize,
            start.wrapping_add(size) as usize,
        )
    };
    inside(x, vp.left(), vp.width()) && inside(y, vp.top(), vp.height())
}

/// `TranslateXYToTileCoord`: translate screen coordinate in a viewport to underlying tile
/// coordinate, clamped to the closest, non-void tile within the map.
///
/// Returns exact point of the map that is visible in the given place of the viewport (3D
/// perspective), height of tiles and foundations matter, or none if given `x` or `y` is not
/// within viewport frame.
#[expect(clippy::cast_sign_loss, reason = "IsInsideBS compares `size_t`s")]
pub(super) fn translate_xy_to_tile_coord(vp: ViewportRef, x: i32, y: i32) -> Option<Point> {
    let vp = vp.get();
    if !is_inside_bs(x as usize, vp.left as usize, vp.width as usize)
        || !is_inside_bs(y as usize, vp.top as usize, vp.height as usize)
    {
        return None;
    }

    let (pt, _) = inverse_remap_coords2(
        &World::new(shared()),
        scale_by_zoom(x.wrapping_sub(vp.left), vp.zoom).wrapping_add(vp.virtual_left),
        scale_by_zoom(y.wrapping_sub(vp.top), vp.zoom).wrapping_add(vp.virtual_top),
        true,
    );
    // The original's callers take an X coordinate of -1 for no place, which a clamped one never
    // is.
    Some(pt)
}

/// `GetTileFromScreenXY`: when used for zooming, check area below current coordinates `at` and
/// return the tile of the zoomed out/in position `zoomed`. When you just want the tile, make both
/// the same.
fn get_tile_from_screen_xy(at: Point, zoomed: Point) -> Option<Point> {
    let vp = find_window_from_pt(at.x, at.y)?.viewport()?;
    is_pt_in_viewport(vp, at.x, at.y).then(|| translate_xy_to_tile_coord(vp, zoomed.x, zoomed.y))?
}

/// `GetTileBelowCursor`: the place on the map below the cursor, if there is one.
pub(super) fn get_tile_below_cursor() -> Option<Point> {
    let pos = cursor().pos.get();
    get_tile_from_screen_xy(pos, pos)
}

/// `GetTileZoomCenterWindow`: the place on the map that is the centre of the viewport of `w`
/// after zooming in, or out, on the cursor.
fn get_tile_zoom_center_window(zoom_in: bool, w: WindowRef) -> Option<Point> {
    let vp = viewport_of(w).get();
    let pos = cursor().pos.get();
    let from_corner = Point {
        x: pos.x.wrapping_sub(vp.left),
        y: pos.y.wrapping_sub(vp.top),
    };

    let (x, y) = if zoom_in {
        (
            (from_corner.x >> 1).wrapping_add(vp.width >> 2),
            (from_corner.y >> 1).wrapping_add(vp.height >> 2),
        )
    } else {
        (
            vp.width.wrapping_sub(from_corner.x),
            vp.height.wrapping_sub(from_corner.y),
        )
    };
    // Get the tile below the cursor and center on the zoomed-out center
    let zoomed = Point {
        x: x.wrapping_add(vp.left),
        y: y.wrapping_add(vp.top),
    };
    get_tile_from_screen_xy(pos, zoomed)
}

/// `HandleZoomMessage`: update the status of the zoom-buttons according to the zoom-level of the
/// viewport. This will update their status and invalidate accordingly. `w` is the window that has
/// the zoom buttons, whose widgets are `widget_zoom_in` and `widget_zoom_out`.
fn handle_zoom_message(
    w: WindowRef,
    vp: ViewportRef,
    widget_zoom_in: WidgetID,
    widget_zoom_out: WidgetID,
) {
    let gui = &settings_client().gui;
    w.set_widget_disabled_state(widget_zoom_in, vp.zoom() <= gui.zoom_min.get());
    w.set_widget_dirty(widget_zoom_in);

    w.set_widget_disabled_state(widget_zoom_out, vp.zoom() >= gui.zoom_max.get());
    w.set_widget_dirty(widget_zoom_out);
}

/// `ClampViewportToMap`: ensure that a given viewport has a valid scroll position.
///
/// There must be a visible piece of the map in the center of the viewport. If there isn't, the
/// viewport will be scrolled to nearest such location. Returns the place to scroll to.
fn clamp_viewport_to_map(world: &World<'_>, vp: ViewportRef, scroll: Point) -> Point {
    let (half_width, half_height) = (vp.virtual_width() / 2, vp.virtual_height() / 2);

    // Centre of the viewport is hot spot.
    // Find nearest tile that is within borders of the map.
    let (pt, clamped) = inverse_remap_coords2(
        world,
        scroll.x.wrapping_add(half_width),
        scroll.y.wrapping_add(half_height),
        true,
    );
    if !clamped {
        return scroll;
    }

    // Convert back to viewport coordinates and remove centering.
    let pt = remap_coords2(world, pt.x, pt.y);
    Point {
        x: pt.x.wrapping_sub(half_width),
        y: pt.y.wrapping_sub(half_height),
    }
}

/// `ClampSmoothScroll`: clamp the smooth scroll to a maximum speed and distance based on time
/// elapsed.
///
/// Every 30ms, we move 1/4th of the distance, to give a smooth movement experience. But we never
/// go over the `max_scroll` speed.
///
/// `delta_ms` is the time elapsed since last update, `delta_hi` the distance to move in highest
/// dimension (can't be zero), and `delta_lo` the distance to move in lowest dimension. Returns
/// the clamped distances to move in the highest and in the lowest dimension.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "the original's conversions: the product with a `double` to `int64_t`, and the operands of `Clamp` and the results to `int`"
)]
fn clamp_smooth_scroll(
    map: Map,
    size_y: u32,
    delta_ms: u32,
    delta_hi: i64,
    delta_lo: i64,
) -> (i32, i32) {
    /// A tile is 64 pixels in width at 1x zoom; viewport coordinates are in 4x zoom.
    const PIXELS_PER_TILE: i32 = TILE_PIXELS * 2 * ZOOM_BASE;

    native_assert!(delta_hi != 0);

    // Move at most 75% of the distance every 30ms, for a smooth experience
    let delta_left = (delta_hi as f64 * 0.75_f64.powf(f64::from(delta_ms) / 30.0)) as i64;
    // Move never more than 16 tiles per 30ms.
    let distance = (16 * PIXELS_PER_TILE)
        .cast_unsigned()
        .wrapping_mul(delta_ms)
        / 30;
    let max_scroll = map.scale_by_size_1d(size_y, distance).cast_signed();

    // We never go over the max_scroll speed.
    let delta_hi_clamped = clamp(
        delta_hi.wrapping_sub(delta_left) as i32,
        max_scroll.wrapping_neg(),
        max_scroll,
    );
    // The lower delta is in ratio of the higher delta, so we keep going straight at the
    // destination.
    let delta_lo_clamped = (delta_lo.wrapping_mul(i64::from(delta_hi_clamped)) / delta_hi) as i32;

    // Ensure we always move (delta_hi can't be zero).
    if delta_hi_clamped == 0 {
        (if delta_hi > 0 { 1 } else { -1 }, delta_lo_clamped)
    } else {
        (delta_hi_clamped, delta_lo_clamped)
    }
}

/// `UpdateViewportPosition`: update the viewport position being displayed. `w` owns the viewport,
/// and `delta_ms` is the milliseconds since the last update.
#[inline(never)] // Callgrind names it.
pub(crate) fn update_viewport_position(w: WindowRef, delta_ms: u32) {
    let vp = viewport_of(w);

    if vp.follow_vehicle() != VehicleID::Invalid {
        let pt = super::vehicle_place(&vp.get(), vp.follow_vehicle());

        vp.set_scrollpos_x(pt.x);
        vp.set_scrollpos_y(pt.y);
        set_viewport_position(w, vp, pt.x, pt.y);
        return;
    }

    let world = World::new(shared());
    // Ensure the destination location is within the map
    let dest = Point {
        x: vp.dest_scrollpos_x(),
        y: vp.dest_scrollpos_y(),
    };
    let dest = clamp_viewport_to_map(&world, vp, dest);
    vp.set_dest_scrollpos_x(dest.x);
    vp.set_dest_scrollpos_y(dest.y);

    let current = Point {
        x: vp.scrollpos_x(),
        y: vp.scrollpos_y(),
    };
    let delta = Point {
        x: dest.x.wrapping_sub(current.x),
        y: dest.y.wrapping_sub(current.y),
    };

    let mut scrollpos = current;
    let mut update_overlay = false;
    let moves = delta.x != 0 || delta.y != 0;
    if moves {
        if settings_client().gui.smooth_scroll.get() {
            let clamped = |hi: i32, lo: i32| {
                let (map, size_y) = (world.dimensions, world.size_y());
                clamp_smooth_scroll(map, size_y, delta_ms, hi.into(), lo.into())
            };
            let (x, y) = if delta.x.wrapping_abs() > delta.y.wrapping_abs() {
                clamped(delta.x, delta.y)
            } else {
                let (y, x) = clamped(delta.y, delta.x);
                (x, y)
            };

            scrollpos.x = scrollpos.x.wrapping_add(x);
            scrollpos.y = scrollpos.y.wrapping_add(y);
        } else {
            scrollpos = dest;
        }
        update_overlay = scrollpos == dest;
    }

    scrollpos = clamp_viewport_to_map(&world, vp, scrollpos);

    // When moving small amounts around the border we can get stuck, and not actually move. In
    // those cases, teleport to the destination.
    if moves && scrollpos == current {
        scrollpos = dest;
    }
    vp.set_scrollpos_x(scrollpos.x);
    vp.set_scrollpos_y(scrollpos.y);

    set_viewport_position(w, vp, scrollpos.x, scrollpos.y);
    if update_overlay {
        (services().rebuild_viewport_overlay)(w.as_ptr());
    }
}

/// `ConstrainAllViewportsZoom`: bring the zoom of every viewport within the limits of the
/// settings.
pub(crate) fn constrain_all_viewports_zoom() {
    for w in windows_from_back() {
        let Some(vp) = w.viewport() else { continue };

        let gui = &settings_client().gui;
        let zoom = clamp(vp.zoom(), gui.zoom_min.get(), gui.zoom_max.get());
        while vp.zoom() < zoom {
            do_zoom_in_out_window(ZoomStateChange::ZOOM_OUT, w);
        }
        while vp.zoom() > zoom {
            do_zoom_in_out_window(ZoomStateChange::ZOOM_IN, w);
        }
    }
}

/// `ViewportData::CancelFollow`: cancel viewport vehicle following, and raise follow location
/// widget if needed. `window_class` is that of the window of this viewport.
fn cancel_follow(vp: ViewportRef, window_class: WindowClass) {
    if vp.follow_vehicle() == VehicleID::Invalid {
        return;
    }

    if window_class == WindowClass::WC_MAIN_WINDOW {
        // We're cancelling follow in the main viewport, so we need to check for a vehicle view
        // window to raise the location follow widget.
        let number = WindowNumber::from(vp.follow_vehicle());
        if let Some(vehicle_window) = find_window_by_id(WindowClass::WC_VEHICLE_VIEW, number) {
            vehicle_window
                .raise_widget_when_lowered(VehicleViewWidgets::WID_VV_LOCATION.to_underlying());
        }
    }

    vp.set_follow_vehicle(VehicleID::Invalid);
}

/// `ScrollWindowTo`: scrolls the viewport in a window to a given location.
///
/// `x`, `y` and `z` are the desired location of the map to scroll to (world coordinate). Use -1
/// for `z` to scroll to the height of the map at the `x`, `y` location. With `instant` jump to the
/// location instead of slowly moving to it. Returns whether the destination of the viewport was
/// changed (to activate other actions when the viewport is already at the desired position).
fn scroll_window_to(x: i32, y: i32, mut z: i32, w: WindowRef, instant: bool) -> bool {
    // The slope cannot be acquired outside of the map, so make sure we are always within the map.
    if z == -1 {
        let world = World::new(shared());
        let (size_x, size_y) = world.size();
        let last = |size: u32| size.cast_signed() * SIZE - 1;
        z = if (0..=last(size_x)).contains(&x) && (0..=last(size_y)).contains(&y) {
            movement::table(shared()).get_slope_pixel_z_in(&world, x, y, false)
        } else {
            world.tile_height_outside_map(x / SIZE, y / SIZE)
        };
    }

    let vp = viewport_of(w);
    let pt = map_xyz_to_viewport(&vp.get(), x, y, z);
    cancel_follow(vp, w.window_class());

    if vp.dest_scrollpos_x() == pt.x && vp.dest_scrollpos_y() == pt.y {
        return false;
    }

    if instant {
        vp.set_scrollpos_x(pt.x);
        vp.set_scrollpos_y(pt.y);
        (services().rebuild_viewport_overlay)(w.as_ptr());
    }

    vp.set_dest_scrollpos_x(pt.x);
    vp.set_dest_scrollpos_y(pt.y);
    true
}

/// The world coordinates of the northern corner of a tile.
fn corner_of(tile: TileIndex) -> Point {
    let map = shared().map();
    Point {
        x: map.tile_x(tile).wrapping_mul(TILE_SIZE).cast_signed(),
        y: map.tile_y(tile).wrapping_mul(TILE_SIZE).cast_signed(),
    }
}

/// `ScrollMainWindowTo` (`smallmap_gui.cpp`): scrolls the main window to given coordinates. Use
/// -1 for `z` to scroll to terrain height. Returns whether the viewport position changed.
fn scroll_main_window_to(x: i32, y: i32, z: i32, instant: bool) -> bool {
    let res = scroll_window_to(x, y, z, get_main_window(), instant);

    // If a user scrolls to a tile (via what way what so ever) and already is on that tile (e.g.:
    // pressed twice), move the smallmap to that location, so you directly see where you are on
    // the smallmap.
    if !res {
        small_map_center_on_current_pos();
    }

    res
}

/// `ScrollMainWindowToTile`: scrolls the viewport of the main window to a given location: `tile`
/// is the tile to center on. With `instant` jump to the location instead of slowly moving to it.
/// Returns whether the destination of the viewport was changed (to activate other actions when
/// the viewport is already at the desired position).
pub(crate) fn scroll_main_window_to_tile(tile: TileIndex, instant: bool) -> bool {
    let corner = corner_of(tile);
    scroll_main_window_to(
        corner.x.wrapping_add(SIZE / 2),
        corner.y.wrapping_add(SIZE / 2),
        -1,
        instant,
    )
}

/// `GetViewportStationMiddle`: where on the screen the place of a station's sign is.
fn get_viewport_station_middle(vp: &Viewport, st: *const BaseStation) -> Point {
    let world = World::new(shared());
    let (size_x, size_y) = world.size();
    let last = |size: u32| size.cast_signed() * SIZE - 1;
    let Point { x, y } = corner_of(base_station_base::xy(st));
    let z = movement::table(shared()).get_slope_pixel_z_in(
        &world,
        clamp(x, 0, last(size_x)),
        clamp(y, 0, last(size_y)),
        false,
    );

    let p = remap_coords(x, y, z);
    Point {
        x: un_scale_by_zoom(p.x.wrapping_sub(vp.virtual_left), vp.zoom).wrapping_add(vp.left),
        y: un_scale_by_zoom(p.y.wrapping_sub(vp.virtual_top), vp.zoom).wrapping_add(vp.top),
    }
}

/// `SaveViewportBeforeSaveGame` (`misc_sl.cpp`) reads the main window's view: where it is and its
/// zoom, or none without a main window or a viewport of it.
pub(crate) fn main_view() -> Option<(Point, ZoomLevel)> {
    // Don't use get_main_window() in case the window does not exist.
    let w = find_window_by_id(WindowClass::WC_MAIN_WINDOW, WindowNumber::from_base(0))?;
    let vp = w.viewport()?;
    let scrollpos = Point {
        x: vp.scrollpos_x(),
        y: vp.scrollpos_y(),
    };
    Some((scrollpos, vp.zoom()))
}

/// The window that C++ passed, which is live.
fn window_ref(w: *mut WindowRecord) -> WindowRef {
    WindowRef::from_ptr(w).expect("a live window")
}

/// The viewport that C++ passed, which is live.
fn viewport_ref(vp: *mut Viewport) -> ViewportRef {
    ViewportRef::from_ptr(vp).expect("a live viewport")
}

/// Store a place on the map, whose coordinates the original leaves at -1 where there is none.
#[expect(unsafe_code, reason = "stores to the caller's point")]
fn store_place(place: Option<Point>, pt: *mut Point) {
    let place = place.unwrap_or(Point { x: -1, y: -1 });
    // SAFETY: Each export that calls this has a writable `pt`.
    unsafe { pt.write(place) };
}

/// `ViewportData::CancelFollow`.
///
/// # Safety
/// `vp` is a live viewport of a window of the class.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_viewport_cancel_follow(vp: *mut Viewport, window_class: u16) {
    cancel_follow(viewport_ref(vp), WindowClass::from_underlying(window_class));
}

/// `ConstrainAllViewportsZoom`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_constrain_all_viewports_zoom() {
    constrain_all_viewports_zoom();
}

/// `GetTileBelowCursor`.
///
/// # Safety
/// `pt` is writable.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_tile_below_cursor(pt: *mut Point) {
    store_place(get_tile_below_cursor(), pt);
}

/// `GetTileZoomCenterWindow`.
///
/// # Safety
/// `w` is a live window with a viewport, and `pt` is writable.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_tile_zoom_center_window(
    zoom_in: bool,
    w: *mut WindowRecord,
    pt: *mut Point,
) {
    store_place(get_tile_zoom_center_window(zoom_in, window_ref(w)), pt);
}

/// `GetViewportStationMiddle`.
///
/// # Safety
/// `vp` and `st` are live, and `pt` is writable.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_viewport_station_middle(
    vp: *const Viewport,
    st: *const BaseStation,
    pt: *mut Point,
) {
    // SAFETY: This function's contract; the copy ends the read.
    let vp = unsafe { vp.read() };
    store_place(Some(get_viewport_station_middle(&vp, st)), pt);
}

/// `HandleZoomMessage`.
///
/// # Safety
/// `w` is a live window, and `vp` a live viewport.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_handle_zoom_message(
    w: *mut WindowRecord,
    vp: *const Viewport,
    widget_zoom_in: WidgetID,
    widget_zoom_out: WidgetID,
) {
    let vp = viewport_ref(vp.cast_mut());
    handle_zoom_message(window_ref(w), vp, widget_zoom_in, widget_zoom_out);
}

/// `IsPtInWindowViewport`, for the viewport of the window.
///
/// # Safety
/// `vp` is a live viewport.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_is_pt_in_viewport(vp: *const Viewport, x: i32, y: i32) -> u8 {
    is_pt_in_viewport(viewport_ref(vp.cast_mut()), x, y).into()
}

/// `ScrollMainWindowTo`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_scroll_main_window_to(x: i32, y: i32, z: i32, instant: bool) -> u8 {
    scroll_main_window_to(x, y, z, instant).into()
}

/// `ScrollMainWindowToTile`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_scroll_main_window_to_tile(tile: u32, instant: bool) -> u8 {
    scroll_main_window_to_tile(TileIndex::from_base(tile), instant).into()
}

/// `ScrollWindowTo`.
///
/// # Safety
/// `w` is a live window with a viewport.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_scroll_window_to(
    x: i32,
    y: i32,
    z: i32,
    w: *mut WindowRecord,
    instant: bool,
) -> u8 {
    scroll_window_to(x, y, z, window_ref(w), instant).into()
}

/// `ScrollWindowToTile`: scrolls the viewport in a window to the northern corner of a tile.
///
/// # Safety
/// `w` is a live window with a viewport.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_scroll_window_to_tile(
    tile: u32,
    w: *mut WindowRecord,
    instant: bool,
) -> u8 {
    let corner = corner_of(TileIndex::from_base(tile));
    scroll_window_to(corner.x, corner.y, -1, window_ref(w), instant).into()
}

/// `UpdateViewportPosition`.
///
/// # Safety
/// `w` is a live window with a viewport.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_update_viewport_position(
    w: *mut WindowRecord,
    delta_ms: u32,
) {
    update_viewport_position(window_ref(w), delta_ms);
}

#[cfg(test)]
mod tests {
    use super::super::testing::{install_map, view};
    use super::{clamp_smooth_scroll, clamp_viewport_to_map, update_viewport_position};
    use crate::geometry_type::{Point, Rect};
    use crate::map_func::{Map, World};
    use crate::oracle;
    use crate::services_assert::isolate_test;
    use crate::settings_type::settings_client;
    use crate::window_func::testing::{NO_HANDLER, open_window};
    use crate::window_type::{WindowClass, WindowNumber};

    /// Both distances of a scroll are the original's, for short and long times and distances of
    /// either sign.
    #[test]
    fn a_smooth_scroll_moves_as_the_original() {
        let map = Map::from_log_x(6);
        let mut rows = Vec::new();
        for ms in [1, 15, 30, 31, 100, 1000, 100_000] {
            for hi in [1, 2, 3, 5, 40, 1000, 70_000, -1, -2, -4, -41, -70_000] {
                let moved = [0, 1, -7, 900].map(|lo| {
                    let (hi, lo) = clamp_smooth_scroll(map, 64, ms, hi, lo);
                    format!("{hi} {lo}")
                });
                rows.push((format!("{hi} in {ms} ms"), moved.join(" ")));
            }
        }
        let oracle = oracle::parse(include_str!("drag-oracle.txt"));
        assert_eq!(oracle::check(&oracle, "scroll", rows), 84);
    }

    /// At the border of the map a small step is clamped back to where the view is. The view then
    /// jumps to its destination, or it would never get there.
    #[test]
    fn a_view_stuck_at_the_border_jumps_to_its_destination() {
        isolate_test!(isolate_test_record);
        let shared = install_map(|_| 0);
        settings_client().gui.smooth_scroll.set(true);
        // Beside the screen, so that nothing is drawn.
        let place = Rect {
            left: 1000,
            top: 0,
            right: 1100,
            bottom: 100,
        };
        let (class, number) = (WindowClass::WC_MAIN_WINDOW, WindowNumber::from_base(0));
        let w = open_window(class, number, place, Some(view(place)), &NO_HANDLER);
        let vp = w.viewport().expect("the window has a viewport");
        let world = World::new(shared);

        let mut stuck = 0;
        for x in 0..64 {
            // Beyond the north-western border, which the view is brought back to.
            let start = clamp_viewport_to_map(
                &world,
                vp,
                Point {
                    x: -4000 - x,
                    y: 900,
                },
            );
            // Along that border, whose places are 8 and 4 apart. A step of 1 is beyond it.
            for (dx, dy) in [(8, 4), (16, 8), (-8, -4), (24, 12)] {
                let to = Point {
                    x: start.x + dx,
                    y: start.y + dy,
                };
                let dest = clamp_viewport_to_map(&world, vp, to);
                let delta = (i64::from(dest.x - start.x), i64::from(dest.y - start.y));
                if delta == (0, 0) || start != clamp_viewport_to_map(&world, vp, start) {
                    continue;
                }
                let scroll = |hi, lo| clamp_smooth_scroll(world.dimensions, 64, 1, hi, lo);
                let (step_x, step_y) = if delta.0.abs() > delta.1.abs() {
                    scroll(delta.0, delta.1)
                } else {
                    let (y, x) = scroll(delta.1, delta.0);
                    (x, y)
                };
                let step = Point {
                    x: start.x + step_x,
                    y: start.y + step_y,
                };
                if clamp_viewport_to_map(&world, vp, step) != start {
                    continue;
                }
                stuck += 1;
                vp.set_scrollpos_x(start.x);
                vp.set_scrollpos_y(start.y);
                vp.set_dest_scrollpos_x(dest.x);
                vp.set_dest_scrollpos_y(dest.y);
                update_viewport_position(w, 1);
                let shown = Point {
                    x: vp.scrollpos_x(),
                    y: vp.scrollpos_y(),
                };
                assert_eq!(shown, dest, "from {start:?}");
            }
        }
        assert_ne!(stuck, 0, "no step was clamped back");
    }
}
