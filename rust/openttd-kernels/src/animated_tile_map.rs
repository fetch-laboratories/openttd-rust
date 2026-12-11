/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `animated_tile_map.h`: map accessors for animated tiles.
use crate::bitmath_func::{gb_u8, sb_u8};
use crate::map_func::World;
use crate::tile_type::TileIndex;

/// Animation state of a possibly-animated tile.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AnimatedTileState(u8);
crate::enum_type::impl_underlying!(AnimatedTileState, u8; #[cfg(test)] to_underlying);
#[allow(
    non_upper_case_globals,
    reason = "the original's enum class AnimatedTileState names its values in CamelCase"
)]
impl AnimatedTileState {
    /// Tile is not animated.
    pub const None: Self = Self(0);
    /// Tile was animated but should be removed.
    pub const Deleted: Self = Self(1);
    /// Tile is animated.
    pub const Animated: Self = Self(3);
}
crate::abi::layouts! {
    fn abi_layout;
    "AnimatedTileState" ["probe"] => AnimatedTileState {};
}

impl World<'_> {
    /// `GetAnimatedTileState`: get the animated state of a tile.
    #[inline]
    pub(crate) fn get_animated_tile_state(&self, t: TileIndex) -> AnimatedTileState {
        AnimatedTileState(gb_u8(Self::byte(self.types.m6(t)), 0, 2))
    }
    /// `SetAnimatedTileState`: set the animated state of a tile.
    #[inline]
    pub(crate) fn set_animated_tile_state(&self, t: TileIndex, state: AnimatedTileState) {
        let mut m6 = Self::byte(self.types.m6(t));
        sb_u8(&mut m6, 0, 2, state.0);
        let _ = self.types.set_m6(t, m6);
    }
}
