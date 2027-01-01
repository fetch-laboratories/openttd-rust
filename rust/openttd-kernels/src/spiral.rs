/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Complete scalar spiral traversal; map storage stays in C++.

use crate::direction_type::{DiagDirection, Direction};
use crate::map_func::{tile_index_diff_c_by_diag_dir, tile_index_diff_c_by_dir};
use crate::map_type::TileIndexDiffC;
use crate::services_assert::{native_assert, native_check};

/// Copyable traversal state, with all original unsigned arithmetic at 32 bits.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct SpiralState {
    /// Shell limit; constant after initialization.
    pub max_radius: u32,
    /// Inner extents in NE, SE, SW, NW direction order.
    pub extent: [u32; 4],
    /// Current shell, before the end-state comparison.
    pub cur_radius: u32,
    /// Remaining movements in the current direction.
    pub position: u32,
    /// Tile x coordinate; outside positions preserve unsigned wrapping.
    pub x: u32,
    /// Tile y coordinate; outside positions preserve unsigned wrapping.
    pub y: u32,
    /// Direction 0..3, or 255 for the initial odd-diameter tile.
    pub direction: u8,
}

const _: () = {
    assert!(std::mem::size_of::<SpiralState>() == 40);
    assert!(std::mem::align_of::<SpiralState>() == 4);
    assert!(std::mem::offset_of!(SpiralState, direction) == 36);
};

impl SpiralState {
    /// End is exactly the radius limit with a non-invalid direction.
    #[must_use]
    pub fn is_end(self) -> bool {
        self.cur_radius == self.max_radius
            && DiagDirection::from_underlying(self.direction) != DiagDirection::INVALID_DIAGDIR
    }

    /// `SpiralTileIterator::InitPosition`: initialise `position` after `direction` was changed.
    fn init_position(&mut self) {
        self.position = self.extent[usize::from(self.direction)]
            .wrapping_add(self.cur_radius.wrapping_mul(2))
            .wrapping_add(1);
    }

    /// Add a `TileIndexDiffC` to the unsigned coordinates.
    fn step(&mut self, diff: TileIndexDiffC) {
        self.x = self.x.wrapping_add_signed(i32::from(diff.x));
        self.y = self.y.wrapping_add_signed(i32::from(diff.y));
    }
    /// One step by `TileIndexDiffCByDir(DIR_W)`.
    fn west(&mut self) {
        self.step(tile_index_diff_c_by_dir(Direction::DIR_W));
    }

    /// `SpiralTileIterator::Increment`: advance the internal state to the next
    /// potential tile. The tile may be outside the map though.
    fn increment(&mut self) {
        native_assert!(!self.is_end());
        /* Special value for first tile in areas with odd diameter */
        if DiagDirection::from_underlying(self.direction) == DiagDirection::INVALID_DIAGDIR {
            self.west();
            self.direction = DiagDirection::DIAGDIR_BEGIN.to_underlying();
            self.init_position();
            return;
        }
        /* Step to the next 'neighbour' in the circular line */
        self.step(tile_index_diff_c_by_diag_dir(
            DiagDirection::from_underlying(self.direction),
        ));
        self.position = self.position.wrapping_sub(1);
        if self.position > 0 {
            return;
        }

        /* Corner reached, switch direction */
        // Valid directions are 0..3 before this increment.
        self.direction += 1;

        if DiagDirection::from_underlying(self.direction) == DiagDirection::DIAGDIR_END {
            /* Jump to next circle */
            self.west();
            self.cur_radius = self.cur_radius.wrapping_add(1);
            self.direction = DiagDirection::DIAGDIR_BEGIN.to_underlying();
        }
        self.init_position();
    }

    /// `SpiralTileIterator::SkipOutsideMap`: advance the internal state until it
    /// reaches a valid tile or the end.
    fn skip_outside(&mut self, size_x: u32, size_y: u32) {
        while !self.is_end() && (self.x >= size_x || self.y >= size_y) {
            self.increment();
        }
    }

    /// Advance a non-ended state, clipping against the current map dimensions.
    #[must_use]
    pub fn advance(mut self, size_x: u32, size_y: u32) -> Self {
        self.increment();
        self.skip_outside(size_x, size_y);
        self
    }
}

/// `SpiralTileIterator(center, diameter)`, from the center's coordinates and the
/// live map dimensions.
pub fn square(x: u32, y: u32, diameter: u32, size_x: u32, size_y: u32) -> SpiralState {
    native_check!(diameter != 0);
    let odd = diameter % 2 == 1;
    let mut state = SpiralState {
        max_radius: diameter / 2,
        extent: [u32::from(odd); 4],
        cur_radius: 0,
        position: 0,
        // Odd diameters start at the center (see increment); even ones at the
        // west corner of the center 2x2 rect.
        x: if odd { x } else { x.wrapping_add(1) },
        y,
        direction: if odd {
            DiagDirection::INVALID_DIAGDIR.to_underlying()
        } else {
            DiagDirection::DIAGDIR_BEGIN.to_underlying()
        },
    };
    if !odd {
        state.init_position();
    }
    state.skip_outside(size_x, size_y);
    state
}

/// `SpiralTileIterator(start_north, radius, w, h)`, from the north tile's
/// coordinates and the live map dimensions.
pub fn hole(
    x: u32,
    y: u32,
    radius: u32,
    width: u32,
    height: u32,
    size_x: u32,
    size_y: u32,
) -> SpiralState {
    native_check!(radius != 0);
    let mut state = SpiralState {
        max_radius: radius,
        extent: [width, height, width, height],
        cur_radius: 0,
        position: 0,
        /* first tile is the west corner */
        x: x.wrapping_add(width).wrapping_add(1),
        y,
        direction: DiagDirection::DIAGDIR_BEGIN.to_underlying(),
    };
    state.init_position();
    state.skip_outside(size_x, size_y);
    state
}

/// `SpiralTileSequence` (`tilearea_type.h`): the tiles of a spiral around a center or hole,
/// clipped to the map.
///
/// The spiral advances only when the next tile is asked for, so a `break` in a `for` over it takes
/// no step after the tile it stops at.
pub struct SpiralTileSequence {
    state: SpiralState,
    started: bool,
    map: crate::map_func::Map,
    size_y: u32,
}

impl std::fmt::Debug for SpiralTileSequence {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SpiralTileSequence")
            .field("state", &self.state)
            .field("started", &self.started)
            .field("size_y", &self.size_y)
            .finish_non_exhaustive()
    }
}

/// `SpiralTileSequence(center, diameter)` over the live map's dimensions.
pub(crate) fn spiral_tile_sequence(
    map: &crate::map_func::World<'_>,
    center: crate::tile_type::TileIndex,
    diameter: u32,
) -> SpiralTileSequence {
    let dimensions = map.dimensions;
    let size_y = map.size_y();
    SpiralTileSequence {
        state: square(
            dimensions.tile_x(center),
            dimensions.tile_y(center),
            diameter,
            dimensions.size_x(),
            size_y,
        ),
        started: false,
        map: dimensions,
        size_y,
    }
}

/// `SpiralTileSequence(start_north, radius, w, h)` over the live map's dimensions.
#[must_use]
pub fn spiral_tile_sequence_hole(
    map: &crate::map_func::World<'_>,
    start_north: crate::tile_type::TileIndex,
    radius: u32,
    w: u32,
    h: u32,
) -> SpiralTileSequence {
    let dimensions = map.dimensions;
    let size_y = map.size_y();
    SpiralTileSequence {
        state: hole(
            dimensions.tile_x(start_north),
            dimensions.tile_y(start_north),
            radius,
            w,
            h,
            dimensions.size_x(),
            size_y,
        ),
        started: false,
        map: dimensions,
        size_y,
    }
}

impl Iterator for SpiralTileSequence {
    type Item = crate::tile_type::TileIndex;
    /// `SpiralTileIterator::operator++` before every tile but the first, then
    /// `operator*`'s `TileXY(x, y)` until the iterator is at its end.
    fn next(&mut self) -> Option<Self::Item> {
        if self.state.is_end() {
            return None;
        }
        if self.started {
            self.state = self.state.advance(self.map.size_x(), self.size_y);
            if self.state.is_end() {
                return None;
            }
        }
        self.started = true;
        Some(self.map.tile_xy(self.state.x, self.state.y))
    }
}

/// Whether two traversals are at the same tile.
pub fn equal(left: SpiralState, right: SpiralState) -> bool {
    left.x == right.x && left.y == right.y
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDRustSpiralState" ["probe"] => SpiralState {
        max_radius,
        extent,
        cur_radius,
        position,
        x,
        y,
        direction,
    };
}

/// `SpiralTileIterator::SpiralTileIterator(TileIndex, uint)` for C++, with the live map
/// dimensions. The diameter is positive.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_spiral_square(
    x: u32,
    y: u32,
    diameter: u32,
    size_x: u32,
    size_y: u32,
) -> SpiralState {
    square(x, y, diameter, size_x, size_y)
}

/// `SpiralTileIterator::SpiralTileIterator(TileIndex, uint, uint, uint)` for C++, with the
/// live map dimensions. The radius is positive.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_spiral_hole(
    x: u32,
    y: u32,
    radius: u32,
    width: u32,
    height: u32,
    size_x: u32,
    size_y: u32,
) -> SpiralState {
    hole(x, y, radius, width, height, size_x, size_y)
}

/// `SpiralTileIterator::operator++` for C++, on a state that has not ended.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_spiral_advance(
    state: SpiralState,
    size_x: u32,
    size_y: u32,
) -> SpiralState {
    state.advance(size_x, size_y)
}

/// `SpiralTileIterator::IsEnd` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_spiral_end(state: SpiralState) -> u8 {
    u8::from(state.is_end())
}

/// `SpiralTileIterator::operator==` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_spiral_equal(left: SpiralState, right: SpiralState) -> u8 {
    u8::from(equal(left, right))
}
