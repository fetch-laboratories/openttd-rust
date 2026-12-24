/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Read helpers of `tree_map.h` for the audited map reader.
//! `None` routes to the original typed native accessor (including failed assertions).
use crate::bitmath_func::{sb, sb_u8};
use crate::company_type::Owner;
use crate::map_func::{TileTypeAccess, World};
use crate::services_assert::native_assert;
use crate::tile_type::TileIndex;
use crate::tile_type::TileType;
use crate::water_map::WaterClass;

/// Native `TreeType`, retaining every underlying `u8` value.
///
/// List of tree types along all landscape types.
///
/// This enumeration contains a list of the different tree types along
/// all landscape types. The values for the enumerations may be used for
/// offsets from the grfs files. These points to the start of
/// the tree list for a landscape. See the `TREE_COUNT_*` enumerations
/// for the amount of different trees for a specific landscape.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TreeType(u8);
crate::enum_type::impl_underlying!(TreeType, u8);

impl TreeType {
    /// temperate tree
    pub const TREE_TEMPERATE: Self = Self(0x00);
    /// tree on a `sub_arctic` landscape
    pub const TREE_SUB_ARCTIC: Self = Self(0x0C);
    /// tree on the 'green part' on a sub-tropical map
    pub const TREE_RAINFOREST: Self = Self(0x14);
    /// a cactus for the 'desert part' on a sub-tropical map
    pub const TREE_CACTUS: Self = Self(0x1B);
    /// tree on a sub-tropical map, non-rainforest, non-desert
    pub const TREE_SUB_TROPICAL: Self = Self(0x1C);
    /// tree on a toyland map
    pub const TREE_TOYLAND: Self = Self(0x20);
    /// An invalid tree
    pub const TREE_INVALID: Self = Self(0xFF);
}

/// Native `TreeGrowthStage`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TreeGrowthStage(u8);
crate::enum_type::impl_underlying!(TreeGrowthStage, u8);

#[allow(non_upper_case_globals, reason = "TreeGrowthStage enumerator spelling")]
impl TreeGrowthStage {
    /// First stage of growth
    pub const Growing1: Self = Self(0);
    /// Second stage of growth
    pub const Growing2: Self = Self(1);
    /// Third stage of growth
    pub const Growing3: Self = Self(2);
    /// Fully grown tree
    pub const Grown: Self = Self(3);
    /// First stage of dying
    pub const Dying1: Self = Self(4);
    /// Second stage of dying
    pub const Dying2: Self = Self(5);
    /// Dead tree
    pub const Dead: Self = Self(6);
}

/// Number of tree types on a temperate map (`TREE_COUNT_TEMPERATE`).
pub(crate) const TREE_COUNT_TEMPERATE: u32 =
    TreeType::TREE_SUB_ARCTIC.0 as u32 - TreeType::TREE_TEMPERATE.0 as u32;
/// Number of tree types on a sub arctic map (`TREE_COUNT_SUB_ARCTIC`).
pub(crate) const TREE_COUNT_SUB_ARCTIC: u32 =
    TreeType::TREE_RAINFOREST.0 as u32 - TreeType::TREE_SUB_ARCTIC.0 as u32;
/// Number of tree types for the 'rainforest part' of a sub-tropic map (`TREE_COUNT_RAINFOREST`).
pub(crate) const TREE_COUNT_RAINFOREST: u32 =
    TreeType::TREE_CACTUS.0 as u32 - TreeType::TREE_RAINFOREST.0 as u32;
/// Number of tree types for the 'sub-tropic part' of a sub-tropic map
/// (`TREE_COUNT_SUB_TROPICAL`).
pub(crate) const TREE_COUNT_SUB_TROPICAL: u32 =
    TreeType::TREE_TOYLAND.0 as u32 - TreeType::TREE_SUB_TROPICAL.0 as u32;
/// Number of tree types on a toyland map (`TREE_COUNT_TOYLAND`).
pub(crate) const TREE_COUNT_TOYLAND: u32 = 9;

/// `GetTreeType`: returns the treetype of a tile.
///
/// As there are more possible treetypes for a tile in a game as the
/// enumeration `TreeType` defines this function may be return a value which
/// isn't catch by an entry of the enumeration `TreeType`. But there is no
/// problem known about it.
#[inline]
pub(crate) fn get_tree_type(m: &TileTypeAccess, t: TileIndex) -> Option<TreeType> {
    m.require_type(t, TileType::MP_TREES)?;
    m.m3(t).map(TreeType)
}
/// `GetTreeGround`: returns the groundtype for tree tiles.
#[inline]
pub(crate) fn get_tree_ground(m: &TileTypeAccess, t: TileIndex) -> Option<TreeGround> {
    let fields = m.require_type(t, TileType::MP_TREES)?;
    Some(TreeGround(((fields.m2() >> 6) & 7) as u8))
}
/// `GetTreeDensity`: returns the 'density' of a tile with trees.
///
/// Note that this value doesn't count the number of trees on a tile, use
/// `GetTreeCount` instead. This function instead returns some kind of
/// groundtype of the tile: for sub arctic the type of snowline (0 to 3 for
/// all 4 types of snowtiles) and for sub tropical the value 3 for a desert
/// (and 0 for non-desert). The function name is not read as "get the tree
/// density of a tile" but "get the density of a tile which got trees".
#[inline]
pub(crate) fn get_tree_density(m: &TileTypeAccess, t: TileIndex) -> Option<u8> {
    let fields = m.require_type(t, TileType::MP_TREES)?;
    Some(((fields.m2() >> 4) & 3) as u8)
}
/// `GetTreeCount`.
#[inline]
pub(crate) fn get_tree_count(m: &TileTypeAccess, t: TileIndex) -> Option<u8> {
    let fields = m.require_type(t, TileType::MP_TREES)?;
    Some((fields.m5() >> 6) + 1)
}
/// `GetTreeGrowth`.
#[inline]
pub(crate) fn get_tree_growth(m: &TileTypeAccess, t: TileIndex) -> Option<TreeGrowthStage> {
    let fields = m.require_type(t, TileType::MP_TREES)?;
    Some(TreeGrowthStage(fields.m5() & 7))
}

/// Native `TreeGround` representation; every byte pattern is retained.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TreeGround(u8);
crate::enum_type::impl_underlying!(TreeGround, u8);

impl TreeGround {
    /// normal grass
    pub const TREE_GROUND_GRASS: Self = Self(0);
    /// some rough tile
    pub const TREE_GROUND_ROUGH: Self = Self(1);
    /// a desert or snow tile, depend on landscape
    pub const TREE_GROUND_SNOW_DESERT: Self = Self(2);
    /// shore
    pub const TREE_GROUND_SHORE: Self = Self(3);
    /// A snow tile that is rough underneath.
    pub const TREE_GROUND_ROUGH_SNOW: Self = Self(4);
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "each writer stores the original's promoted value back into its map field"
)]
impl World<'_> {
    /// `SetTreeGroundDensity`: set the density and ground type of a tile with trees.
    pub(crate) fn set_tree_ground_density(&self, t: TileIndex, g: TreeGround, d: u32) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TREES)); // XXX incomplete
        let mut m2 = u32::from(Self::word(self.types.m2(t)));
        sb(&mut m2, 4, 2, d);
        let _ = self.types.set_m2(t, m2 as u16);
        let mut m2 = u32::from(Self::word(self.types.m2(t)));
        sb(&mut m2, 6, 3, u32::from(g.0));
        let _ = self.types.set_m2(t, m2 as u16);
        self.set_water_class(t, tree_water_class(g));
    }

    /// `AddTreeCount`: add a amount to the tree-count value of a tile with trees.
    ///
    /// This value may be negative to reduce the tree-counter. If the resulting value reach 0 it
    /// doesn't get converted to a "normal" tile.
    #[inline]
    pub(crate) fn add_tree_count(&self, t: TileIndex, c: i32) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TREES)); // XXX incomplete
        let m5 = i32::from(Self::byte(self.types.m5(t)));
        let _ = self.types.set_m5(t, m5.wrapping_add(c << 6) as u8);
    }

    /// `AddTreeGrowth`: add a value to the tree growth stage.
    #[inline]
    pub(crate) fn add_tree_growth(&self, t: TileIndex, a: i32) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TREES)); // XXX incomplete
        let m5 = i32::from(Self::byte(self.types.m5(t)));
        let _ = self.types.set_m5(t, m5.wrapping_add(a) as u8);
    }

    /// `SetTreeGrowth`: sets the tree growth stage of a tile directly with the given value.
    #[inline]
    pub(crate) fn set_tree_growth(&self, t: TileIndex, g: TreeGrowthStage) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_TREES)); // XXX incomplete
        let mut m5 = Self::byte(self.types.m5(t));
        sb_u8(&mut m5, 0, 3, g.0);
        let _ = self.types.set_m5(t, m5);
    }

    /// `MakeTree`: make a tree-tile of the given tree type, number of trees, growth stage,
    /// ground type and density (not the number of trees).
    pub(crate) fn make_tree(
        &self,
        t: TileIndex,
        r#type: TreeType,
        count: u32,
        growth: TreeGrowthStage,
        ground: TreeGround,
        density: u32,
    ) {
        self.set_tile_type(t, TileType::MP_TREES);
        self.set_tile_owner(t, Owner::OWNER_NONE);
        self.set_water_class(t, tree_water_class(ground));
        let m = &self.types;
        let _ = (
            m.set_m2(t, (u32::from(ground.0) << 6 | density << 4) as u16),
            m.set_m3(t, r#type.0),
            m.set_m4(t, 0),
            m.set_m5(t, (count << 6 | u32::from(growth.0)) as u8),
        );
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }
}

/// `ground == TREE_GROUND_SHORE ? WaterClass::Sea : WaterClass::Invalid`, of
/// `SetTreeGroundDensity` and `MakeTree`.
fn tree_water_class(ground: TreeGround) -> WaterClass {
    if ground == TreeGround::TREE_GROUND_SHORE {
        WaterClass::Sea
    } else {
        WaterClass::Invalid
    }
}
