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
#[must_use]
pub const fn centre_bounds(min: i32, max: i32, size: i32) -> i32 {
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

impl Dimension {
    /// `Dimension::operator<`: compare widths by the sign of the wrapped difference, as the
    /// original does (`core/geometry_type.hpp`), then heights.
    #[cfg(any(
        test,
        all(
            not(openttd_dedicated),
            any(windows, feature = "sdl2", feature = "allegro")
        )
    ))]
    #[must_use]
    pub(crate) fn cmp_original(self, other: Self) -> std::cmp::Ordering {
        let x = self.width.wrapping_sub(other.width).cast_signed();
        if x != 0 {
            x.cmp(&0)
        } else {
            self.height.cmp(&other.height)
        }
    }
}

/// `PointDimension`: specification of a rectangle with an absolute top-left coordinate and a
/// (relative) width/height.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct PointDimension {
    /// X coordinate.
    pub(crate) x: i32,
    /// Y coordinate.
    pub(crate) y: i32,
    /// Width.
    pub(crate) width: i32,
    /// Height.
    pub(crate) height: i32,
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

/// The operations of `Rect`, each of which gives a new one.
impl Rect {
    /// `Width`: get width of `Rect`.
    #[must_use]
    pub fn width(self) -> i32 {
        rect_width(self.left, self.right)
    }

    /// `Height`: get height of `Rect`.
    #[must_use]
    pub fn height(self) -> i32 {
        rect_height(self.top, self.bottom)
    }

    /// `Shrink(h, v)`: copy and shrink `Rect` by `h` horizontal and `v` vertical pixels.
    #[must_use]
    pub const fn shrink_by(self, h: i32, v: i32) -> Self {
        Self {
            left: self.left.wrapping_add(h),
            top: self.top.wrapping_add(v),
            right: self.right.wrapping_sub(h),
            bottom: self.bottom.wrapping_sub(v),
        }
    }

    /// `Shrink(left, top, right, bottom)`: copy and shrink `Rect` by different amounts on each
    /// side.
    #[must_use]
    pub const fn shrink_sides(self, left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left: self.left.wrapping_add(left),
            top: self.top.wrapping_add(top),
            right: self.right.wrapping_sub(right),
            bottom: self.bottom.wrapping_sub(bottom),
        }
    }

    /// `Shrink(horz, vert)`: copy and shrink `Rect` by a different horizontal and vertical
    /// `RectPadding`.
    #[must_use]
    pub fn shrink_across(self, horz: RectPadding, vert: RectPadding) -> Self {
        Self {
            left: self.left.wrapping_add(horz.left.into()),
            top: self.top.wrapping_add(vert.top.into()),
            right: self.right.wrapping_sub(horz.right.into()),
            bottom: self.bottom.wrapping_sub(vert.bottom.into()),
        }
    }

    /// `Shrink(other)`: copy and shrink `Rect` by a `RectPadding`.
    #[must_use]
    pub fn shrink(self, other: RectPadding) -> Self {
        self.shrink_across(other, other)
    }

    /// `Expand(other)`: copy and expand `Rect` by a `RectPadding`.
    #[must_use]
    pub fn expand(self, other: RectPadding) -> Self {
        Self {
            left: self.left.wrapping_sub(other.left.into()),
            top: self.top.wrapping_sub(other.top.into()),
            right: self.right.wrapping_add(other.right.into()),
            bottom: self.bottom.wrapping_add(other.bottom.into()),
        }
    }

    /// `WithWidth`: copy `Rect` and set its width, at the end of `Rect`, i.e. on right, if `end`
    /// is set.
    #[must_use]
    pub const fn with_width(self, width: i32, end: bool) -> Self {
        if end {
            self.with_x(self.right.wrapping_sub(width).wrapping_add(1), self.right)
        } else {
            self.with_x(self.left, self.left.wrapping_add(width).wrapping_sub(1))
        }
    }

    /// `Indent`: copy `Rect` and indent it from its position, at the end of `Rect`, i.e. on right,
    /// if `end` is set.
    #[must_use]
    pub const fn indent(self, indent: i32, end: bool) -> Self {
        if end {
            self.with_x(self.left, self.right.wrapping_sub(indent))
        } else {
            self.with_x(self.left.wrapping_add(indent), self.right)
        }
    }

    /// `WithHeight`: copy `Rect` and set its height, at the end of `Rect`, i.e. at bottom, if
    /// `end` is set.
    #[must_use]
    pub const fn with_height(self, height: i32, end: bool) -> Self {
        if end {
            self.with_y(
                self.bottom.wrapping_sub(height).wrapping_add(1),
                self.bottom,
            )
        } else {
            self.with_y(self.top, self.top.wrapping_add(height).wrapping_sub(1))
        }
    }

    /// `Translate`: copy and translate `Rect` by `x`,`y` pixels.
    #[must_use]
    pub const fn translate(self, x: i32, y: i32) -> Self {
        Self {
            left: self.left.wrapping_add(x),
            top: self.top.wrapping_add(y),
            right: self.right.wrapping_add(x),
            bottom: self.bottom.wrapping_add(y),
        }
    }

    /// `Contains`: test if a point falls inside this `Rect`.
    #[must_use]
    pub fn contains(self, pt: Point) -> bool {
        rect_contains(self.left, self.top, self.right, self.bottom, pt.x, pt.y)
    }

    /// `CentreToHeight`: centre a vertical dimension within this `Rect`.
    #[must_use]
    pub const fn centre_to_height(self, height: i32) -> Self {
        let top = centre_bounds(self.top, self.bottom, height);
        self.with_y(top, top.wrapping_add(height).wrapping_sub(1))
    }

    /// `WithX`: create a new `Rect`, replacing the left and right coordinates.
    #[must_use]
    pub const fn with_x(self, left: i32, right: i32) -> Self {
        Self {
            left,
            right,
            ..self
        }
    }

    /// `WithY`: create a new `Rect`, replacing the top and bottom coordinates.
    #[must_use]
    pub const fn with_y(self, top: i32, bottom: i32) -> Self {
        Self {
            top,
            bottom,
            ..self
        }
    }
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
    pub const ZERO: Self = Self {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    /// `Horizontal`: get total horizontal padding.
    #[must_use]
    pub const fn horizontal(self) -> u32 {
        self.left as u32 + self.right as u32
    }

    /// `Vertical`: get total vertical padding.
    #[must_use]
    pub const fn vertical(self) -> u32 {
        self.top as u32 + self.bottom as u32
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "Dimension" ["gfx"] => Dimension { width, height };
    "Point" ["gfx"] => Point { x, y };
    "Rect" ["scheduler"] => Rect { left, top, right, bottom };
    "RectPadding" ["widget"] => RectPadding { left, top, right, bottom };
}
