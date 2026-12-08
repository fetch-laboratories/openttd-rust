/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `map_type.h` map limits and landscape leveling modes; native compilation asserts the values.

/// `MIN_MAP_SIZE_BITS`: minimal size of map is equal to 2 ^ `MIN_MAP_SIZE_BITS`.
pub const MIN_MAP_SIZE_BITS: u32 = 6;
/// `MAX_MAP_SIZE_BITS`: maximal size of map is equal to 2 ^ `MAX_MAP_SIZE_BITS`.
pub const MAX_MAP_SIZE_BITS: u32 = 12;
/// `MAX_MAP_SIZE`.
pub const MAX_MAP_SIZE: u32 = 1 << 12;

/// Native `LevelMode`: argument for `CmdLevelLand` describing what to do,
/// retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LevelMode(pub u8);
impl LevelMode {
    /// Level the land.
    pub const LM_LEVEL: Self = Self(0);
    /// Lower the land.
    pub const LM_LOWER: Self = Self(1);
    /// Raise the land.
    pub const LM_RAISE: Self = Self(2);
}

/// `TileIndexDiffC` coordinate pair.
/// `TileIndexDiff`: an offset between two tile indices.
pub type TileIndexDiff = i32;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct TileIndexDiffC {
    pub x: i16,
    pub y: i16,
}
crate::abi::layouts! {
    fn abi_layout;
    "TileIndexDiffC" ["probe"] => TileIndexDiffC { x, y, };
}
