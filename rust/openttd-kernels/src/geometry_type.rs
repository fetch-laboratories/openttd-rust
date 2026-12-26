/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared inline geometry helpers declared in `core/geometry_type.hpp`.

/// `Rect::Contains`, with the original unsigned comparison of coordinate deltas.
#[allow(
    clippy::cast_sign_loss,
    reason = "Rect::Contains compares (uint)(x - left) <= (uint)(right - left) (core/geometry_type.hpp)"
)]
pub fn rect_contains(left: i32, top: i32, right: i32, bottom: i32, x: i32, y: i32) -> bool {
    x.wrapping_sub(left) as u32 <= right.wrapping_sub(left) as u32
        && y.wrapping_sub(top) as u32 <= bottom.wrapping_sub(top) as u32
}

/// `Rect::Width`.
pub fn rect_width(left: i32, right: i32) -> i32 {
    right.wrapping_sub(left).wrapping_add(1)
}

/// `Rect::Height`.
pub fn rect_height(top: i32, bottom: i32) -> i32 {
    bottom.wrapping_sub(top).wrapping_add(1)
}

/// `CentreBounds`: determine where to position a centred object. `min` is the top or left
/// coordinate, `max` the bottom or right one and `size` the height or width of the object to draw.
pub(crate) const fn centre_bounds(min: i32, max: i32, size: i32) -> i32 {
    min.wrapping_add(max).wrapping_sub(size).wrapping_add(1) / 2
}

/// `Point`: coordinates of a point in 2D.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Point {
    /// X coordinate.
    pub x: i32,
    /// Y coordinate.
    pub y: i32,
}

/// `Dimension`: dimensions (a width and height) of a rectangle in 2D
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Dimension {
    /// The width.
    pub width: u32,
    /// The height.
    pub height: u32,
}

/// `Rect`: specification of a rectangle with absolute coordinates of all edges
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    /// Left edge.
    pub left: i32,
    /// Top edge.
    pub top: i32,
    /// Right edge.
    pub right: i32,
    /// Bottom edge.
    pub bottom: i32,
}

/// `RectPadding`: padding dimensions to apply to each side of a `Rect`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RectPadding {
    /// The left side.
    pub left: u8,
    /// The top side.
    pub top: u8,
    /// The right side.
    pub right: u8,
    /// The bottom side.
    pub bottom: u8,
}

impl RectPadding {
    /// `RectPadding::zero`: no padding.
    pub(crate) const ZERO: Self = Self {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    /// `Horizontal`: get total horizontal padding.
    pub(crate) fn horizontal(self) -> u32 {
        u32::from(self.left) + u32::from(self.right)
    }

    /// `Vertical`: get total vertical padding.
    pub(crate) fn vertical(self) -> u32 {
        u32::from(self.top) + u32::from(self.bottom)
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "Dimension" ["gfx"] => Dimension { width, height };
    "Point" ["gfx"] => Point { x, y };
    "Rect" ["scheduler"] => Rect { left, top, right, bottom };
    "RectPadding" ["widget"] => RectPadding { left, top, right, bottom };
}
