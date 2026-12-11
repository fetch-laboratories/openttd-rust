/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `tile_cmd.h`: vehicle tile-admission results and the tile-type cargo procedures.
#![allow(unsafe_code)]
use crate::cargo_type::{CargoArray, CargoTypes};
use crate::tile_type::{TileIndex, TileType};

/// `MayAnimateTile`: test if a tile may be animated: whether the type of the tile has a
/// handler for tile animation.
pub(crate) fn may_animate_tile(map: &crate::map_func::World<'_>, tile: TileIndex) -> bool {
    has_animate_tile_proc(map.kind(tile))
}
/// `_tile_type_procs[kind]->animate_tile_proc != nullptr`: whether tiles of `kind` have a
/// handler for tile animation.
pub(crate) const fn has_animate_tile_proc(kind: TileType) -> bool {
    matches!(
        kind,
        TileType::MP_HOUSE | TileType::MP_STATION | TileType::MP_INDUSTRY | TileType::MP_OBJECT
    )
}
/// `MayAnimateTile`, for `tile_cmd.h`'s inline facade.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_may_animate_abi(tile: u32) -> u8 {
    let map = crate::map_func::World::new(crate::animated_tile::services().shared());
    u8::from(may_animate_tile(&map, TileIndex::from_base(tile)))
}

/// Native `VehicleEnterTileState`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleEnterTileState(u8);
crate::enum_type::impl_underlying!(VehicleEnterTileState, u8; #[cfg(test)] from_underlying);
#[allow(
    non_upper_case_globals,
    reason = "VehicleEnterTileState enumerator spelling"
)]
impl VehicleEnterTileState {
    /// The vehicle entered a station
    pub const EnteredStation: Self = Self(0);
    /// The vehicle either entered a bridge, tunnel or depot tile (this includes the last
    /// tile of the bridge/tunnel)
    pub const EnteredWormhole: Self = Self(1);
    /// The vehicle cannot enter the tile
    pub const CannotEnter: Self = Self(2);
}
/// Native `VehicleEnterTileStates`; elements are `VehicleEnterTileState` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleEnterTileStates(u8);
crate::strong_typedef_type::impl_base!(VehicleEnterTileStates, u8);
impl VehicleEnterTileStates {
    /// Native bit set containing one element.
    #[must_use]
    pub const fn from_element(element: VehicleEnterTileState) -> Self {
        Self(1 << element.0)
    }
    /// Native `BaseBitSet::Test` of one element.
    #[must_use]
    pub const fn test(self, element: VehicleEnterTileState) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
}

/// `AddAcceptedCargo`: the tile type's `add_accepted_cargo_proc`, with a fresh
/// dummy mask when the caller passes none. Only houses, industries and objects
/// have one. The type is read through the caller's entry descriptor.
pub(crate) fn add_accepted_cargo(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    acceptance: &mut CargoArray,
    always_accepted: *mut CargoTypes,
    c: &crate::station::Ctx<'_>,
) {
    let kind = world.kind(tile);
    if !matches!(
        kind,
        TileType::MP_HOUSE | TileType::MP_INDUSTRY | TileType::MP_OBJECT
    ) {
        return;
    }
    let mut dummy = CargoTypes::from_base(0);
    let always = if always_accepted.is_null() {
        &raw mut dummy
    } else {
        always_accepted
    };
    // SAFETY: Live immutable tables; both outputs outlive the synchronous procs.
    unsafe {
        let always = &mut *always;
        match kind {
            TileType::MP_HOUSE => {
                crate::town::house::add_accepted_cargo_town(
                    c.c.town, c.s, tile, acceptance, always,
                );
            }
            TileType::MP_INDUSTRY => {
                crate::industry::tile::add_accepted_cargo_industry(
                    tile,
                    acceptance,
                    always,
                    &*c.c.industry_tile,
                );
            }
            _ => {
                crate::objects::add_accepted_cargo_object(&*c.c.object, tile, acceptance, always);
            }
        }
    }
}

/// `AddProducedCargo`: the tile type's `add_produced_cargo_proc`. Only houses
/// and objects have one. The type is read through the caller's entry descriptor.
pub(crate) fn add_produced_cargo(
    world: &crate::map_func::World<'_>,
    tile: TileIndex,
    produced: &mut CargoArray,
    c: &crate::station::Ctx<'_>,
) {
    // SAFETY: Live immutable tables; the output outlives the synchronous procs.
    unsafe {
        match world.kind(tile) {
            TileType::MP_HOUSE => {
                crate::town::house::add_produced_cargo_town(c.c.town, c.s, tile, produced);
            }
            TileType::MP_OBJECT => {
                crate::objects::add_produced_cargo_object(&*c.c.object, tile, &mut *produced);
            }
            _ => {}
        }
    }
}
