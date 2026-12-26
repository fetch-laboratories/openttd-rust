/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The screen of a test that marks it. Each test has a process of its own.

use super::screen::{resize_dirty_blocks, screen_address};

pub(crate) use super::screen::{take_invalid_rect, take_whole_screen_dirty};

/// Give the screen a small size, with nothing marked for repaint.
pub(crate) fn watch_screen() {
    watch_screen_of(128, 8);
}

/// Give the screen a size, with nothing marked for repaint.
#[expect(unsafe_code, reason = "stores to the process-wide screen")]
pub(crate) fn watch_screen_of(width: i32, height: i32) {
    let screen = screen_address();
    // SAFETY: One test uses the screen of its process, and no borrow of it exists.
    unsafe { ((*screen).width, (*screen).height) = (width, height) };
    resize_dirty_blocks();
    take_whole_screen_dirty();
}
