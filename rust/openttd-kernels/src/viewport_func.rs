/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions and values of `viewport_func.h` whose bodies are not in `viewport.cpp`.
//! `services.cpp` asserts every value.

use crate::viewport_type::ZoomStateChange;
use crate::window_gui::WindowRef;
use crate::window_openers::openers;

/// `TILE_HEIGHT_STEP`: one Z unit is displayed as 50m.
pub const TILE_HEIGHT_STEP: i32 = 50;

/// `DoZoomInOutWindow` (`main_gui.cpp`): zooms a viewport in a window in or out. Returns true if
/// the zoom level was changed. No button handling or what so ever is done, but the window's
/// data is invalidated.
pub(crate) fn do_zoom_in_out_window(how: ZoomStateChange, w: WindowRef) -> bool {
    (openers().do_zoom_in_out_window)(how.to_underlying(), w.as_ptr()) != 0
}
