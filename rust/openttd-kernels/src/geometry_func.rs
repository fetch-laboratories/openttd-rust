/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Geometry functions (`core/geometry_func.cpp`, `core/geometry_func.hpp`).

use crate::geometry_type::Dimension;
#[cfg(any(feature = "opengl", test))]
use crate::geometry_type::Rect;

/// `maxdim`: compute bounding box of both dimensions.
#[must_use]
pub fn maxdim(d1: Dimension, d2: Dimension) -> Dimension {
    Dimension {
        width: d1.width.max(d2.width),
        height: d1.height.max(d2.height),
    }
}

/// `IsEmptyRect`: check if a rectangle is empty. True if and only if the rectangle doesn't define
/// space.
#[cfg(any(feature = "opengl", test))]
pub(crate) const fn is_empty_rect(r: &Rect) -> bool {
    (r.left | r.top | r.right | r.bottom) == 0
}
