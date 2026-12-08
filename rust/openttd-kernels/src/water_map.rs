/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Read helpers of `water_map.h` for the audited map reader.
//! `None` routes to the original typed native accessor (including failed assertions).
use crate::map_func::{TileFields, TileTypeAccess};
use crate::tile_type::TileIndex;
use crate::tile_type::TileType;

/// Native `WaterTileType`: available water tile types, retaining every
/// underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WaterTileType(pub u8);
#[allow(non_upper_case_globals, reason = "WaterTileType enumerator spelling")]
impl WaterTileType {
    /// Plain water.
    pub const Clear: Self = Self(0);
    /// Coast.
    pub const Coast: Self = Self(1);
    /// Water lock.
    pub const Lock: Self = Self(2);
    /// Water Depot.
    pub const Depot: Self = Self(3);
}
/// Native `DepotPart`: sections of the water depot, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepotPart(pub u8);
#[allow(non_upper_case_globals, reason = "DepotPart enumerator spelling")]
impl DepotPart {
    /// Northern part of a depot.
    pub const North: Self = Self(0);
    /// Southern part of a depot.
    pub const South: Self = Self(1);
}
/// Depot part flag.
const WBL_DEPOT_PART: u8 = 0;
/// Depot axis flag.
const WBL_DEPOT_AXIS: u8 = 1;
/// Raw adapter: `WaterTileType::Lock`, until `water_map.rs`'s pass.
pub(crate) const WATER_TILE_LOCK: u8 = WaterTileType::Lock.0;
/// Raw adapter: `WaterTileType::Depot`, until `water_map.rs`'s pass.
pub(crate) const WATER_TILE_DEPOT: u8 = WaterTileType::Depot.0;
/// `WaterTileType::Coast`.
const COAST: u8 = WaterTileType::Coast.0;
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_water_tile_type(m: &TileTypeAccess, t: u32) -> Option<u8> {
    let fields = m.require_type(TileIndex(t), TileType::MP_WATER)?;
    Some(fields.m5() >> 4)
}
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn has_tile_water_class(m: &TileTypeAccess, t: u32) -> Option<bool> {
    let probe = m.without_native_assert();
    if let Some(fields) = probe.require_range(TileIndex(t)) {
        return Some(has_tile_water_class_from_fields(&fields));
    }
    has_tile_water_class_slow(m, t)
}
// Each IsTileType in the original || expression has its own range assertion.
// A returning handler can change the type before the following observation.
#[cold]
#[inline(never)]
fn has_tile_water_class_slow(m: &TileTypeAccess, t: u32) -> Option<bool> {
    Some(
        crate::tile_map::get_tile_type(m, TileIndex(t))? == TileType::MP_WATER
            || crate::tile_map::get_tile_type(m, TileIndex(t))? == TileType::MP_STATION
            || crate::tile_map::get_tile_type(m, TileIndex(t))? == TileType::MP_INDUSTRY
            || crate::tile_map::get_tile_type(m, TileIndex(t))? == TileType::MP_OBJECT
            || crate::tile_map::get_tile_type(m, TileIndex(t))? == TileType::MP_TREES,
    )
}
#[allow(clippy::inline_always)]
#[inline(always)]
fn has_tile_water_class_from_fields(fields: &TileFields<'_>) -> bool {
    matches!(
        crate::tile_map::get_tile_type_from_fields(fields),
        TileType::MP_WATER
            | TileType::MP_STATION
            | TileType::MP_INDUSTRY
            | TileType::MP_OBJECT
            | TileType::MP_TREES
    )
}
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn get_water_class(m: &TileTypeAccess, t: u32) -> Option<u8> {
    if m.assertions() {
        let probe = m.without_native_assert();
        if let Some(fields) = probe.require_range(TileIndex(t)) {
            m.check(has_tile_water_class_from_fields(&fields))?;
            return Some((fields.m1() >> 5) & 3);
        }
        m.check(has_tile_water_class_slow(m, t)?)?;
    }
    Some((m.fields(TileIndex(t))?.m1() >> 5) & 3)
}
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn is_coast(m: &TileTypeAccess, t: u32) -> Option<bool> {
    Some(get_water_tile_type(m, t)? == COAST)
}
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn is_non_flooding_water_tile(m: &TileTypeAccess, t: u32) -> Option<bool> {
    let fields = m.require_type(TileIndex(t), TileType::MP_WATER)?;
    Some(fields.m3() & 1 != 0)
}

/// `IsWater`.
pub(crate) fn is_water(m: &TileTypeAccess, tile: u32) -> Option<bool> {
    Some(get_water_tile_type(m, tile)? == 0)
}

/// `IsSea`.
pub(crate) fn is_sea(m: &TileTypeAccess, tile: u32) -> Option<bool> {
    Some(is_water(m, tile)? && get_water_class(m, tile)? == crate::water_type::WATER_CLASS_SEA.0)
}

/// `IsRiver`.
pub(crate) fn is_river(m: &TileTypeAccess, tile: u32) -> Option<bool> {
    Some(is_water(m, tile)? && get_water_class(m, tile)? == crate::water_type::WATER_CLASS_RIVER.0)
}

/// `IsCanal`.
pub(crate) fn is_canal(m: &TileTypeAccess, tile: u32) -> Option<bool> {
    Some(is_water(m, tile)? && get_water_class(m, tile)? == crate::water_type::WATER_CLASS_CANAL.0)
}

impl crate::map_func::World<'_> {
    /// `GetWaterTileType`.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn water_tile_type(&self, t: u32) -> u8 {
        self.asserted(|m| get_water_tile_type(m, t))
    }
    /// `GetWaterClass`.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn water_class(&self, t: u32) -> u8 {
        self.asserted(|m| get_water_class(m, t))
    }
    /// `IsSea`.
    pub(crate) fn is_sea(&self, t: u32) -> bool {
        self.asserted(|m| is_sea(m, t))
    }
    /// `IsCanal`.
    pub(crate) fn is_canal(&self, t: TileIndex) -> bool {
        self.asserted(|m| is_canal(m, t.0))
    }
    /// `HasTileWaterClass`: checks whether the tile has a water class associated.
    /// You should never call `GetWaterClass` or `SetWaterClass` on a tile where this is
    /// false.
    pub(crate) fn has_tile_water_class(&self, t: TileIndex) -> bool {
        self.asserted(|m| has_tile_water_class(m, t.0))
    }
    /// `IsTileOnWater`: tests if the tile was built on water.
    pub(crate) fn is_tile_on_water(&self, t: TileIndex) -> bool {
        WaterClass(self.water_class(t.0)) != WaterClass::Invalid
    }
    /// `IsCoastTile`: is it a coast tile, water or trees on the shore? Each arm keeps
    /// its callee's assertion, and the second is evaluated only when the first fails.
    pub(crate) fn is_coast_tile(&self, t: TileIndex) -> bool {
        (self.is_tile_type(t, TileType::MP_WATER) && self.asserted(|m| is_coast(m, t.0)))
            || (self.is_tile_type(t, TileType::MP_TREES)
                && WaterClass(self.water_class(t.0)) != WaterClass::Invalid)
    }
    /// `IsWaterTile`: is it a water tile with plain water?
    pub(crate) fn is_water_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_WATER) && self.asserted(|m| is_water(m, t.0))
    }
    /// `IsDockingTile`: checks whether the tile is marked as a destination tile
    /// for ships. Always inlined: the ship search's cost callback reads it per
    /// node, and an outlined call costs 13.2M instructions under the 1996 Padhattan
    /// Ridge scenario, where the original's header inline has none (#977).
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn is_docking_tile(&self, t: TileIndex) -> bool {
        (self.kind(t) == TileType::MP_WATER
            || self.kind(t) == TileType::MP_RAILWAY
            || self.kind(t) == TileType::MP_STATION
            || self.kind(t) == TileType::MP_TUNNELBRIDGE)
            && crate::bitmath_func::has_bit(Self::byte(self.types.m1(t)), 7)
    }
    /// `GetLockDirection`, with its `IsLock` assertion.
    pub(crate) fn lock_direction(&self, t: u32) -> u8 {
        self.check(self.water_tile_type(t) == WATER_TILE_LOCK);
        Self::byte(self.types.m5(TileIndex(t))) & 3
    }
    /// `IsShipDepot`: is it a water tile with a ship depot on it? Keeps `GetWaterTileType`'s
    /// tile-type assertion.
    pub(crate) fn is_ship_depot(&self, t: TileIndex) -> bool {
        self.water_tile_type(t.0) == WATER_TILE_DEPOT
    }
    /// `IsShipDepotTile`: is it a ship depot tile?
    pub(crate) fn is_ship_depot_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_WATER) && self.is_ship_depot(t)
    }
    /// `GetShipDepotAxis`: get the axis of the ship depot `t`, with its `IsShipDepotTile`
    /// assertion.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "GetShipDepotAxis's (Axis) cast of GB"
    )]
    pub(crate) fn get_ship_depot_axis(&self, t: TileIndex) -> crate::direction_type::Axis {
        self.assert_with(|| self.is_ship_depot_tile(t));
        crate::direction_type::Axis(crate::bitmath_func::gb(
            u32::from(Self::byte(self.types.m5(t))),
            WBL_DEPOT_AXIS,
            1,
        ) as u8)
    }
    /// `GetShipDepotPart`: get the part of the ship depot `t`, with its `IsShipDepotTile`
    /// assertion.
    #[allow(
        clippy::cast_possible_truncation,
        reason = "GetShipDepotPart's static_cast<DepotPart> of GB"
    )]
    pub(crate) fn get_ship_depot_part(&self, t: TileIndex) -> DepotPart {
        self.assert_with(|| self.is_ship_depot_tile(t));
        DepotPart(crate::bitmath_func::gb(
            u32::from(Self::byte(self.types.m5(t))),
            WBL_DEPOT_PART,
            1,
        ) as u8)
    }
    /// `GetShipDepotDirection`: get the direction of the ship depot `t`.
    pub(crate) fn get_ship_depot_direction(
        &self,
        t: TileIndex,
    ) -> crate::direction_type::DiagDirection {
        crate::direction_func::xyns_to_diag_dir(
            self.get_ship_depot_axis(t),
            u32::from(self.get_ship_depot_part(t).0),
            |ok| self.check(ok),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{get_water_class, has_tile_water_class};
    use crate::map_func::{BaseTileLayout, ExtendedTileLayout, TileTypeAccess, TileTypeAllocation};
    use crate::tile_type::{MP_CLEAR, MP_INDUSTRY, MP_OBJECT, MP_STATION, MP_TREES, MP_WATER};
    use std::cell::Cell;

    thread_local! {
        static ASSERTS: Cell<u32> = const { Cell::new(0) };
        static MUTATE: Cell<*mut BaseTileLayout> = const { Cell::new(std::ptr::null_mut()) };
    }
    extern "C" fn no_callback(_: u32) -> u8 {
        std::process::abort()
    }
    extern "C" fn returning_assert(ok: bool) {
        assert!(!ok);
        let calls = ASSERTS.get() + 1;
        ASSERTS.set(calls);
        let tile = MUTATE.get();
        if !tile.is_null() {
            // SAFETY: The test supplies live backing, without a tile reference.
            #[allow(unsafe_code)]
            unsafe {
                (*tile).kind = if calls < 3 { MP_TREES } else { MP_INDUSTRY } << 4;
                (*tile).m1 = 2 << 5;
            }
        }
    }

    // Tile 1 is readable but outside the logical one-tile map. This distinguishes
    // the original repeated GetTileType assertions without out-of-allocation reads.
    #[test]
    #[allow(unsafe_code)]
    fn water_class_returning_assertions_keep_short_circuit_observations() {
        let mut base = std::array::from_fn::<_, 2, _>(|_| BaseTileLayout {
            kind: 0,
            height: 0,
            m2: 0,
            m1: 1 << 5,
            m3: 0,
            m4: 0,
            m5: 0,
        });
        let extended = std::array::from_fn::<_, 2, _>(|_| ExtendedTileLayout {
            m6: 0,
            m7: 0,
            m8: 0,
        });
        let base_pointer = base.as_mut_ptr();
        for assertions in [true, false] {
            let map = unsafe {
                TileTypeAccess::raw(
                    TileTypeAllocation {
                        base: base_pointer,
                        extended: extended.as_ptr(),
                        count: 1,
                        assertions,
                    },
                    no_callback,
                )
            };
            for (kind, checks) in [
                (MP_WATER, 1),
                (MP_STATION, 2),
                (MP_INDUSTRY, 3),
                (MP_OBJECT, 4),
                (MP_TREES, 5),
                (MP_CLEAR, 5),
            ] {
                unsafe {
                    (*base_pointer.add(1)).kind = kind << 4;
                    (*base_pointer.add(1)).m1 = 1 << 5;
                }
                ASSERTS.set(0);
                assert_eq!(
                    map.with_native_assert(returning_assert, |m| has_tile_water_class(m, 1)),
                    Some(kind != MP_CLEAR)
                );
                assert_eq!(ASSERTS.get(), if assertions { checks } else { 0 });
                ASSERTS.set(0);
                assert_eq!(
                    map.with_native_assert(returning_assert, |m| get_water_class(m, 1)),
                    Some(1)
                );
                assert_eq!(
                    ASSERTS.get(),
                    if assertions {
                        checks + u32::from(kind == MP_CLEAR)
                    } else {
                        0
                    }
                );
            }
            if assertions {
                unsafe { (*base_pointer.add(1)).kind = MP_STATION << 4 };
                MUTATE.set(base_pointer.wrapping_add(1));
                ASSERTS.set(0);
                assert_eq!(
                    map.with_native_assert(returning_assert, |m| get_water_class(m, 1)),
                    Some(2)
                );
                MUTATE.set(std::ptr::null_mut());
                assert_eq!(ASSERTS.get(), 3);
            }
        }
    }
}

/// Native `WaterClass` representation; every byte pattern is retained.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WaterClass(pub u8);

#[allow(non_upper_case_globals)]
impl WaterClass {
    /// Sea.
    pub const Sea: Self = Self(0);
    /// Canal.
    pub const Canal: Self = Self(1);
    /// River.
    pub const River: Self = Self(2);
    /// Used for industry tiles on land (also for oilrig if newgrf says so).
    pub const Invalid: Self = Self(3);
}
