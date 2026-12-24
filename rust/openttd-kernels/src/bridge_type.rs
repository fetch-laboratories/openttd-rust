/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Header file for bridge types (`bridge_type.h`).

/// Bridge spec number.
pub type BridgeType = u32;

/// `BridgePillarFlag`: obstructed bridge pillars information.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BridgePillarFlag(u8);
#[expect(
    non_upper_case_globals,
    reason = "BridgePillarFlag enumerator spelling"
)]
impl BridgePillarFlag {
    /* Corners are in the same order as Corner enum. */
    /// West corner is obstructed.
    pub const CornerW: Self = Self(0);
    /// South corner is obstructed.
    pub const CornerS: Self = Self(1);
    /// East corner is obstructed.
    pub const CornerE: Self = Self(2);
    /// North corner is obstructed.
    pub const CornerN: Self = Self(3);
    /* Edges are in the same order as DiagDirection enum. */
    /// Northeast edge is obstructed.
    pub const EdgeNE: Self = Self(4);
    /// Southeast edge is obstructed.
    pub const EdgeSE: Self = Self(5);
    /// Southwest edge is obstructed.
    pub const EdgeSW: Self = Self(6);
    /// Northwest edge is obstructed.
    pub const EdgeNW: Self = Self(7);
}

/// `BridgePillarFlags`, `EnumBitSet<BridgePillarFlag, uint8_t>`: the corners and edges of a
/// bridge piece that have pillars.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BridgePillarFlags(u8);
crate::strong_typedef_type::impl_base!(BridgePillarFlags, u8);
crate::base_bitset_type::impl_enum_bitset!(BridgePillarFlags, BridgePillarFlag, u8; EMPTY, set; bitset_ops);

/// This enum is related to the definition of bridge pieces, which is used to determine the
/// proper sprite table to use while drawing a given bridge part.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BridgePieces(u8);
crate::enum_type::impl_underlying!(BridgePieces, u8; to_underlying);

#[allow(
    dead_code,
    reason = "bridge_type.h's whole enum; Rust reads the two head pieces only"
)]
impl BridgePieces {
    /// `BRIDGE_PIECE_NORTH`.
    pub const BRIDGE_PIECE_NORTH: Self = Self(0);
    /// `BRIDGE_PIECE_SOUTH`.
    pub const BRIDGE_PIECE_SOUTH: Self = Self(1);
    /// `BRIDGE_PIECE_INNER_NORTH`.
    pub const BRIDGE_PIECE_INNER_NORTH: Self = Self(2);
    /// `BRIDGE_PIECE_INNER_SOUTH`.
    pub const BRIDGE_PIECE_INNER_SOUTH: Self = Self(3);
    /// `BRIDGE_PIECE_MIDDLE_ODD`.
    pub const BRIDGE_PIECE_MIDDLE_ODD: Self = Self(4);
    /// `BRIDGE_PIECE_MIDDLE_EVEN`.
    pub const BRIDGE_PIECE_MIDDLE_EVEN: Self = Self(5);
    /// `BRIDGE_PIECE_HEAD`.
    pub const BRIDGE_PIECE_HEAD: Self = Self(6);
    /// `NUM_BRIDGE_PIECES`.
    pub const NUM_BRIDGE_PIECES: Self = Self(7);
}

/// `NUM_BRIDGE_MIDDLE_PIECES`: the number of bridge middle pieces, which excludes the head.
pub const NUM_BRIDGE_MIDDLE_PIECES: u32 = BridgePieces::NUM_BRIDGE_PIECES.0 as u32 - 1;

impl BridgePillarFlags {
    /// `BRIDGEPILLARFLAGS_ALL`: every corner and edge.
    pub const BRIDGEPILLARFLAGS_ALL: Self = Self(0xFF);
}

/// `BridgeableTileInfo`: information about a tile structure that may have a bridge above.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BridgeableTileInfo {
    /// Minimum height for a bridge above. 0 means a bridge is not allowed.
    pub height: u8,
    /// Disallowed pillar flags for a bridge above.
    pub disallowed_pillars: BridgePillarFlags,
}

impl BridgeableTileInfo {
    /// `BridgeableTileInfo{}`: no bridge allowed, every pillar disallowed.
    pub const DEFAULT: Self = Self {
        height: 0,
        disallowed_pillars: BridgePillarFlags::BRIDGEPILLARFLAGS_ALL,
    };
}

impl Default for BridgeableTileInfo {
    fn default() -> Self {
        Self::DEFAULT
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "BridgeableTileInfo" ["probe"] => BridgeableTileInfo { height, disallowed_pillars };
}
