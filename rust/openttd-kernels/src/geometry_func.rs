/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Geometry functions (`core/geometry_func.cpp`, `core/geometry_func.hpp`).

use crate::geometry_type::Dimension;
#[cfg(any(
    feature = "opengl",
    all(feature = "sdl2", not(openttd_dedicated)),
    test
))]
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
#[cfg(any(
    feature = "opengl",
    all(feature = "sdl2", not(openttd_dedicated)),
    test
))]
pub(crate) const fn is_empty_rect(r: &Rect) -> bool {
    (r.left | r.top | r.right | r.bottom) == 0
}

/// `BoundingRect`: compute the bounding rectangle around two rectangles, the smallest rectangle
/// that contains both arguments.
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
pub(crate) const fn bounding_rect(r1: Rect, r2: Rect) -> Rect {
    // If either the first or the second is empty, return the other.
    if is_empty_rect(&r1) {
        return r2;
    }
    if is_empty_rect(&r2) {
        return r1;
    }

    Rect {
        left: if r1.left < r2.left { r1.left } else { r2.left },
        top: if r1.top < r2.top { r1.top } else { r2.top },
        right: if r1.right > r2.right {
            r1.right
        } else {
            r2.right
        },
        bottom: if r1.bottom > r2.bottom {
            r1.bottom
        } else {
            r2.bottom
        },
    }
}
