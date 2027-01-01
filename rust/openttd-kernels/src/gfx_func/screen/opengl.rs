/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Screen-size mutation used only by the `OpenGL` back-end.
//!
//! Kept in its own unconditional submodule so `gfx_func/screen.rs` does not name `feature = "opengl"`
//! alongside non-GL video driver features.

/// Give `_screen` another size, for which the driver has yet to lock a buffer.
#[cfg(all(
    not(openttd_dedicated),
    any(
        all(feature = "sdl2", feature = "opengl"),
        all(windows, any(feature = "opengl", test))
    )
))]
#[expect(unsafe_code, reason = "field-sized stores to `_screen`")]
pub(crate) fn set_screen_size(width: i32, height: i32, pitch: i32) {
    let screen = super::SCREEN.get();
    crate::raw_field::write_field!(screen, height, height);
    crate::raw_field::write_field!(screen, width, width);
    crate::raw_field::write_field!(screen, pitch, pitch);
    crate::raw_field::write_field!(screen, dst_ptr, std::ptr::null_mut());
}
