/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `OpenGL` video-driver factory registration.
//!
//! Kept in its own unconditional submodule so `video_driver.rs` does not name `feature = "opengl"`
//! alongside non-GL video driver features.

use crate::driver::DriverFactory;

/// The `OpenGL` video-driver factories enabled in this build.
pub(super) fn factories() -> impl Iterator<Item = DriverFactory> {
    [
        #[cfg(all(feature = "sdl2", feature = "opengl", not(openttd_dedicated)))]
        Some(crate::sdl2_opengl_v::factory()),
        #[cfg(all(windows, feature = "opengl", not(openttd_dedicated)))]
        Some(crate::win32_opengl_v::factory()),
        None::<DriverFactory>,
    ]
    .into_iter()
    .flatten()
}
