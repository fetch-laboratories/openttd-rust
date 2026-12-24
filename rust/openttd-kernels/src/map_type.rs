/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `map_type.h` map limits and landscape leveling modes; native compilation asserts the values.

/// `MIN_MAP_SIZE_BITS`: minimal size of map is equal to 2 ^ `MIN_MAP_SIZE_BITS`.
pub const MIN_MAP_SIZE_BITS: u32 = 6;
/// `MAX_MAP_SIZE_BITS`: maximal size of map is equal to 2 ^ `MAX_MAP_SIZE_BITS`.
pub const MAX_MAP_SIZE_BITS: u32 = 12;
/// `MIN_MAP_SIZE`: minimal map size = 64.
pub const MIN_MAP_SIZE: u32 = 1 << MIN_MAP_SIZE_BITS;
/// `MAX_MAP_SIZE`: maximal map size = 4096.
pub const MAX_MAP_SIZE: u32 = 1 << MAX_MAP_SIZE_BITS;

/// Native `LevelMode`: argument for `CmdLevelLand` describing what to do,
/// retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LevelMode(u8);
crate::enum_type::impl_underlying!(LevelMode, u8);
impl LevelMode {
    /// Level the land.
    pub const LM_LEVEL: Self = Self(0);
    /// Lower the land.
    pub const LM_LOWER: Self = Self(1);
    /// Raise the land.
    pub const LM_RAISE: Self = Self(2);
}

/// `TileIndexDiff`: an offset between two tile indices.
pub type TileIndexDiff = i32;

/// `TileIndexDiffC`: a pair-construct of a `TileIndexDiff`, the difference between two tiles
/// as a pair of x and y value.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct TileIndexDiffC {
    /// The x value of the coordinate
    pub x: i16,
    /// The y value of the coordinate
    pub y: i16,
}
crate::abi::layouts! {
    fn abi_layout;
    "TileIndexDiffC" ["probe"] => TileIndexDiffC { x, y, };
}
