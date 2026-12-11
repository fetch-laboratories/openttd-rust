/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Native `track_type.h` values used by movement policies.

/// Native `Trackdir` with its unchanged uint8 representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Trackdir(u8);
crate::enum_type::impl_underlying!(Trackdir, u8);

/// Native `Track` with its unchanged uint8 representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Track(u8);
crate::enum_type::impl_underlying!(Track, u8);
crate::enum_type::impl_increment!(Track, u8; range);

/// Native `TrackBits` with its unchanged uint8 representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrackBits(u8);
crate::enum_type::impl_underlying!(TrackBits, u8);

impl Track {
    /// Used for iterations
    pub const TRACK_BEGIN: Self = Self(0);
    /// Track along the x-axis (north-east to south-west)
    pub const TRACK_X: Self = Self(0);
    /// Track along the y-axis (north-west to south-east)
    pub const TRACK_Y: Self = Self(1);
    /// Track in the upper corner of the tile (north)
    pub const TRACK_UPPER: Self = Self(2);
    /// Track in the lower corner of the tile (south)
    pub const TRACK_LOWER: Self = Self(3);
    /// Track in the left corner of the tile (west)
    pub const TRACK_LEFT: Self = Self(4);
    /// Track in the right corner of the tile (east)
    pub const TRACK_RIGHT: Self = Self(5);
    /// Used for iterations
    pub const TRACK_END: Self = Self(6);
    /// Flag for an invalid track
    pub const INVALID_TRACK: Self = Self(255);
}

impl TrackBits {
    /// No track
    pub const TRACK_BIT_NONE: Self = Self(0);
    /// X-axis track
    pub const TRACK_BIT_X: Self = Self(1 << Track::TRACK_X.0);
    /// Y-axis track
    pub const TRACK_BIT_Y: Self = Self(1 << Track::TRACK_Y.0);
    /// Upper track
    pub const TRACK_BIT_UPPER: Self = Self(1 << Track::TRACK_UPPER.0);
    /// Lower track
    pub const TRACK_BIT_LOWER: Self = Self(1 << Track::TRACK_LOWER.0);
    /// Left track
    pub const TRACK_BIT_LEFT: Self = Self(1 << Track::TRACK_LEFT.0);
    /// Right track
    pub const TRACK_BIT_RIGHT: Self = Self(1 << Track::TRACK_RIGHT.0);
    /// X-Y-axis cross
    pub const TRACK_BIT_CROSS: Self = Self(Self::TRACK_BIT_X.0 | Self::TRACK_BIT_Y.0);
    /// Upper and lower track
    pub const TRACK_BIT_HORZ: Self = Self(Self::TRACK_BIT_UPPER.0 | Self::TRACK_BIT_LOWER.0);
    /// Left and right track
    pub const TRACK_BIT_VERT: Self = Self(Self::TRACK_BIT_LEFT.0 | Self::TRACK_BIT_RIGHT.0);
    /// "Arrow" to the north-east
    pub const TRACK_BIT_3WAY_NE: Self =
        Self(Self::TRACK_BIT_X.0 | Self::TRACK_BIT_UPPER.0 | Self::TRACK_BIT_RIGHT.0);
    /// "Arrow" to the south-east
    pub const TRACK_BIT_3WAY_SE: Self =
        Self(Self::TRACK_BIT_Y.0 | Self::TRACK_BIT_LOWER.0 | Self::TRACK_BIT_RIGHT.0);
    /// "Arrow" to the south-west
    pub const TRACK_BIT_3WAY_SW: Self =
        Self(Self::TRACK_BIT_X.0 | Self::TRACK_BIT_LOWER.0 | Self::TRACK_BIT_LEFT.0);
    /// "Arrow" to the north-west
    pub const TRACK_BIT_3WAY_NW: Self =
        Self(Self::TRACK_BIT_Y.0 | Self::TRACK_BIT_UPPER.0 | Self::TRACK_BIT_LEFT.0);
    /// All possible tracks
    pub const TRACK_BIT_ALL: Self =
        Self(Self::TRACK_BIT_CROSS.0 | Self::TRACK_BIT_HORZ.0 | Self::TRACK_BIT_VERT.0);
    /// Bitmask for the first 6 bits
    pub const TRACK_BIT_MASK: Self = Self(63);
    /// Bitflag for a wormhole (used for tunnels)
    pub const TRACK_BIT_WORMHOLE: Self = Self(64);
    /// Bitflag for a depot
    pub const TRACK_BIT_DEPOT: Self = Self(128);
}

impl Trackdir {
    /// Used for iterations
    pub const TRACKDIR_BEGIN: Self = Self(0);
    /// X-axis and direction to north-east
    pub const TRACKDIR_X_NE: Self = Self(0);
    /// Y-axis and direction to south-east
    pub const TRACKDIR_Y_SE: Self = Self(1);
    /// Upper track and direction to east
    pub const TRACKDIR_UPPER_E: Self = Self(2);
    /// Lower track and direction to east
    pub const TRACKDIR_LOWER_E: Self = Self(3);
    /// Left track and direction to south
    pub const TRACKDIR_LEFT_S: Self = Self(4);
    /// Right track and direction to south
    pub const TRACKDIR_RIGHT_S: Self = Self(5);
    /// (Road vehicle) reverse direction north-east
    pub const TRACKDIR_RVREV_NE: Self = Self(6);
    /// (Road vehicle) reverse direction south-east
    pub const TRACKDIR_RVREV_SE: Self = Self(7);
    /// X-axis and direction to south-west
    pub const TRACKDIR_X_SW: Self = Self(8);
    /// Y-axis and direction to north-west
    pub const TRACKDIR_Y_NW: Self = Self(9);
    /// Upper track and direction to west
    pub const TRACKDIR_UPPER_W: Self = Self(10);
    /// Lower track and direction to west
    pub const TRACKDIR_LOWER_W: Self = Self(11);
    /// Left track and direction to north
    pub const TRACKDIR_LEFT_N: Self = Self(12);
    /// Right track and direction to north
    pub const TRACKDIR_RIGHT_N: Self = Self(13);
    /// (Road vehicle) reverse direction south-west
    pub const TRACKDIR_RVREV_SW: Self = Self(14);
    /// (Road vehicle) reverse direction north-west
    pub const TRACKDIR_RVREV_NW: Self = Self(15);
    /// Used for iterations
    pub const TRACKDIR_END: Self = Self(16);
    /// Flag for an invalid trackdir
    pub const INVALID_TRACKDIR: Self = Self(255);
}

/// Native `TrackdirBits`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TrackdirBits(u16);
crate::enum_type::impl_underlying!(TrackdirBits, u16);

impl TrackdirBits {
    /// No track build
    pub const TRACKDIR_BIT_NONE: Self = Self(0);
    /// Track x-axis, direction north-east
    pub const TRACKDIR_BIT_X_NE: Self = Self(1 << Trackdir::TRACKDIR_X_NE.0);
    /// Track y-axis, direction south-east
    pub const TRACKDIR_BIT_Y_SE: Self = Self(1 << Trackdir::TRACKDIR_Y_SE.0);
    /// Track upper, direction east
    pub const TRACKDIR_BIT_UPPER_E: Self = Self(1 << Trackdir::TRACKDIR_UPPER_E.0);
    /// Track lower, direction east
    pub const TRACKDIR_BIT_LOWER_E: Self = Self(1 << Trackdir::TRACKDIR_LOWER_E.0);
    /// Track left, direction south
    pub const TRACKDIR_BIT_LEFT_S: Self = Self(1 << Trackdir::TRACKDIR_LEFT_S.0);
    /// Track right, direction south
    pub const TRACKDIR_BIT_RIGHT_S: Self = Self(1 << Trackdir::TRACKDIR_RIGHT_S.0);
    /// Track x-axis, direction south-west
    pub const TRACKDIR_BIT_X_SW: Self = Self(1 << Trackdir::TRACKDIR_X_SW.0);
    /// Track y-axis, direction north-west
    pub const TRACKDIR_BIT_Y_NW: Self = Self(1 << Trackdir::TRACKDIR_Y_NW.0);
    /// Track upper, direction west
    pub const TRACKDIR_BIT_UPPER_W: Self = Self(1 << Trackdir::TRACKDIR_UPPER_W.0);
    /// Track lower, direction west
    pub const TRACKDIR_BIT_LOWER_W: Self = Self(1 << Trackdir::TRACKDIR_LOWER_W.0);
    /// Track left, direction north
    pub const TRACKDIR_BIT_LEFT_N: Self = Self(1 << Trackdir::TRACKDIR_LEFT_N.0);
    /// Track right, direction north
    pub const TRACKDIR_BIT_RIGHT_N: Self = Self(1 << Trackdir::TRACKDIR_RIGHT_N.0);
    /// Bitmask for bit-operations
    pub const TRACKDIR_BIT_MASK: Self = Self(16191);
    /// Flag for an invalid trackdirbit value
    pub const INVALID_TRACKDIR_BIT: Self = Self(65535);
}

/// `TrackStatus`: the status of a tile for a transport type, with the available
/// trackdirs in the low 16 bits and the red signals in the high 16 bits.
pub type TrackStatus = u32;

crate::base_bitset_type::impl_bitset_ops!(TrackBits; union);
crate::base_bitset_type::impl_bitset_ops!(TrackdirBits; union);

impl TrackBits {
    /// `KillFirstBit<TrackBits>`: the set without its lowest track.
    #[must_use]
    pub const fn kill_first_bit(self) -> Self {
        Self(crate::bitmath_func::kill_first_bit(self.0))
    }
}

impl TrackdirBits {
    /// `KillFirstBit<TrackdirBits>`: the set without its lowest trackdir.
    #[must_use]
    pub const fn kill_first_bit(self) -> Self {
        Self(crate::bitmath_func::kill_first_bit_u16(self.0))
    }
}
