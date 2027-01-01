/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions and values of `viewport_func.h` whose bodies are not in `viewport.cpp`.
//! `services.cpp` asserts every value.

use crate::gfx_func::screen::gui_zoom;
use crate::openttd::GameMode;
use crate::services_assert::native_assert;
use crate::session::game_mode;
use crate::settings_type::settings_client;
use crate::viewport::movement::{get_tile_zoom_center_window, scroll_window_to};
use crate::viewport_type::{ViewportRef, ZoomStateChange};
use crate::window_func::get_main_window;
use crate::window_gui::{WindowRecord, WindowRef};
use crate::zoom_func::scale_by_zoom;

/// `TILE_HEIGHT_STEP`: one Z unit is displayed as 50m.
pub const TILE_HEIGHT_STEP: i32 = 50;

/// `DoZoomInOutWindow` (`main_gui.cpp`): zooms a viewport in a window in or out.
///
/// Returns true if zooming step could be done, false if further zooming is not possible. No button
/// handling or what so ever is done.
#[expect(
    clippy::must_use_candidate,
    reason = "the original's callers ignore the result"
)]
pub fn do_zoom_in_out_window(how: ZoomStateChange, w: WindowRef) -> bool {
    match how {
        ZoomStateChange::ZOOM_IN => {
            let vp = w.viewport_data();
            if vp.zoom() <= settings_client().gui.zoom_min.get() {
                return false;
            }
            vp.set_zoom(vp.zoom().decremented());
            vp.set_virtual_width(vp.virtual_width() >> 1);
            vp.set_virtual_height(vp.virtual_height() >> 1);

            let x = vp.scrollpos_x().wrapping_add(vp.virtual_width() >> 1);
            let y = vp.scrollpos_y().wrapping_add(vp.virtual_height() >> 1);
            set_scrollpos(vp, x, y);
        }

        ZoomStateChange::ZOOM_OUT => {
            let vp = w.viewport_data();
            if vp.zoom() >= settings_client().gui.zoom_max.get() {
                return false;
            }
            vp.set_zoom(vp.zoom().incremented());

            let x = vp.scrollpos_x().wrapping_sub(vp.virtual_width() >> 1);
            let y = vp.scrollpos_y().wrapping_sub(vp.virtual_height() >> 1);
            set_scrollpos(vp, x, y);

            vp.set_virtual_width(vp.virtual_width().wrapping_shl(1));
            vp.set_virtual_height(vp.virtual_height().wrapping_shl(1));
        }

        // `ZOOM_NONE`: on initialisation of the viewport we don't do anything.
        _ => {}
    }

    // the viewport can be null when how == ZOOM_NONE
    if let Some(vp) = w.viewport() {
        vp.set_virtual_left(vp.scrollpos_x());
        vp.set_virtual_top(vp.scrollpos_y());
    }

    // Update the windows that have zoom-buttons to perhaps disable their buttons
    w.invalidate_data(0, true);
    true
}

/// Move a view to a place at once.
fn set_scrollpos(vp: ViewportRef, x: i32, y: i32) {
    vp.set_scrollpos_x(x);
    vp.set_scrollpos_y(y);
    vp.set_dest_scrollpos_x(x);
    vp.set_dest_scrollpos_y(y);
}

/// `MaxZoomInOut`: zoom a viewport as far in or out as the settings allow.
pub fn max_zoom_in_out(how: ZoomStateChange, w: WindowRef) {
    while do_zoom_in_out_window(how, w) {}
}

/// `FixTitleGameZoom` (`main_gui.cpp`): give the view of the title screen the zoom of the
/// interface, `zoom_adjust` levels further out.
pub fn fix_title_game_zoom(mut zoom_adjust: i32) {
    if game_mode() != GameMode::GM_MENU {
        return;
    }

    let vp = get_main_window().viewport_data();
    let gui = &settings_client().gui;

    // Adjust the zoom in/out.
    // Can't simply add, since operator+ is not defined on the ZoomLevel type.
    vp.set_zoom(gui_zoom());
    while zoom_adjust < 0 && vp.zoom() != gui.zoom_min.get() {
        vp.set_zoom(vp.zoom().decremented());
        zoom_adjust += 1;
    }
    while zoom_adjust > 0 && vp.zoom() != gui.zoom_max.get() {
        vp.set_zoom(vp.zoom().incremented());
        zoom_adjust -= 1;
    }

    vp.set_virtual_width(scale_by_zoom(vp.width(), vp.zoom()));
    vp.set_virtual_height(scale_by_zoom(vp.height(), vp.zoom()));
}

/// `ZoomInOrOutToCursorWindow` (`main_gui.cpp`): zooms the viewport of a window in or out, and keeps
/// what is below the mouse in its place.
pub fn zoom_in_or_out_to_cursor_window(r#in: bool, w: WindowRef) {
    if game_mode() != GameMode::GM_MENU {
        let (zoom, gui) = (w.viewport_data().zoom(), &settings_client().gui);
        if (r#in && zoom <= gui.zoom_min.get()) || (!r#in && zoom >= gui.zoom_max.get()) {
            return;
        }

        if let Some(pt) = get_tile_zoom_center_window(r#in, w) {
            let _ = scroll_window_to(pt.x, pt.y, -1, w, true);

            let how = if r#in {
                ZoomStateChange::ZOOM_IN
            } else {
                ZoomStateChange::ZOOM_OUT
            };
            do_zoom_in_out_window(how, w);
        }
    }
}

/// `DoZoomInOutWindow`.
///
/// # Safety
/// `w` is a live window, or null, which the original asserts it is not.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_do_zoom_in_out_window(how: u8, w: *mut WindowRecord) -> u8 {
    let w = WindowRef::from_ptr(w);
    native_assert!(w.is_some());
    let how = ZoomStateChange::from_underlying(how);
    do_zoom_in_out_window(how, w.expect("a live window")).into()
}
