/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The installed `HarfBuzz` library.
//!
//! The feature `harfbuzz-library` builds this module, and `CMake` sets it where it finds the
//! library. [`layout`] lays text out, which also needs `FreeType` and ICU.

#[cfg(feature = "harfbuzz")]
mod layout;
#[cfg(feature = "harfbuzz")]
pub(crate) use layout::{Buffer, Direction, Font};

use std::ffi::{CStr, c_char};

/// `hb_version_string`: the version of the installed library.
#[expect(unsafe_code, reason = "a call of the library without arguments")]
pub(crate) fn version() -> &'static CStr {
    unsafe extern "C" {
        fn hb_version_string() -> *const c_char;
    }
    // SAFETY: The call has no precondition, and gives a constant of the library.
    unsafe { CStr::from_ptr(hb_version_string()) }
}
