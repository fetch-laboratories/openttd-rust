/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The installed `FreeType` library, through its C functions.
//!
//! The feature `freetype` builds this module, and `CMake` sets it where it finds the library.

use std::ffi::c_void;

/// `FT_Face`: a font face that the library opened.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Face(*mut c_void);
