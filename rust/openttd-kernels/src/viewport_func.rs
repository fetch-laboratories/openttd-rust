/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions and values of `viewport_func.h` whose bodies are not in `viewport.cpp`.
//! `services.cpp` asserts every value.

use crate::openttd::GameMode;
use crate::services_assert::native_assert;
use crate::session::game_mode;
use crate::settings_type::settings_client;
use crate::viewport::movement::{get_tile_zoom_center_window, scroll_window_to};
use crate::viewport_type::ZoomStateChange;
use crate::window_gui::{WindowRecord, WindowRef};
use crate::window_openers::openers;

/// `TILE_HEIGHT_STEP`: one Z unit is displayed as 50m.
pub const TILE_HEIGHT_STEP: i32 = 50;

/// `DoZoomInOutWindow` (`main_gui.cpp`): zooms a viewport in a window in or out. Returns true if
/// the zoom level was changed. No button handling or what so ever is done, but the window's
/// data is invalidated.
#[expect(
    clippy::must_use_candidate,
    reason = "the original's callers ignore the result"
)]
pub fn do_zoom_in_out_window(how: ZoomStateChange, w: WindowRef) -> bool {
    (openers().do_zoom_in_out_window)(how.to_underlying(), w.as_ptr()) != 0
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
            scroll_window_to(pt.x, pt.y, -1, w, true);

            let how = if r#in {
                ZoomStateChange::ZOOM_IN
            } else {
                ZoomStateChange::ZOOM_OUT
            };
            do_zoom_in_out_window(how, w);
        }
    }
}

/// `ZoomInOrOutToCursorWindow`.
///
/// # Safety
/// `w` is a live window, or null, which the original asserts it is not.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_zoom_in_or_out_to_cursor_window(
    r#in: bool,
    w: *mut WindowRecord,
) {
    let w = WindowRef::from_ptr(w);
    native_assert!(w.is_some());
    zoom_in_or_out_to_cursor_window(r#in, w.expect("a live window"));
}
