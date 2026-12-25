/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The screen of a test, for the tests of its users. Each test has a process of its own.

use super::screen::{replace_invalid_rect, screen_address, screen_size_changed};
use crate::geometry_type::Rect;
use crate::gfx_type::DrawPixelInfo;

/// Give the screen a size, with no block to repaint. The table of `gfxinit` that is bound says
/// that there is no video driver, so the interface scale stays.
#[expect(unsafe_code, reason = "a store to the process-wide screen")]
pub(crate) fn set_screen_size(width: i32, height: i32) {
    let screen = screen_address();
    // SAFETY: One test uses the screen of its process, and no borrow of it exists.
    unsafe {
        screen.write(DrawPixelInfo {
            width,
            height,
            pitch: width,
            ..screen.read()
        });
    }
    screen_size_changed();
    take_invalid_rect();
}

/// The rectangle for repaint since the last call, empty when nothing was marked.
pub(crate) fn take_invalid_rect() -> Option<Rect> {
    let rect = replace_invalid_rect();
    (rect.left < rect.right && rect.top < rect.bottom).then_some(rect)
}
