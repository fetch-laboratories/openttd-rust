/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Map accessors for water tiles (`water_map.h`), as `World` methods over the shared map
//! descriptor.
//!
//! Each reader reads its field in place at the original's observation point and keeps the
//! original's assertions: one whose condition reads the map is `World::assert_with`, so that
//! the read runs only where the native build asserts. A reader whose precondition the native
//! test fixtures probe, or that a caller holding only a `TileTypeAccess` reads, keeps its body
//! as a function over `TileTypeAccess`, where `None` is a failed precondition, and its method
//! runs that body through `World::asserted`. The setters and tile builders write their fields
//! in place in the original's order.
use crate::bitmath_func::{assign_bit8, gb_u8, has_bit, sb_u8};
use crate::company_type::Owner;
use crate::depot_type::DepotID;
use crate::direction_func::xyns_to_diag_dir;
use crate::direction_type::{Axis, DiagDirection};
use crate::map_func::{TileTypeAccess, World};
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};

/* Bit field layout of m5 for water tiles. */
/// Start of the 'type' bitfield.
const WBL_TYPE_BEGIN: u8 = 4;
/// Length of the 'type' bitfield.
const WBL_TYPE_COUNT: u8 = 4;

/// Start of lock orientation bitfield.
const WBL_LOCK_ORIENT_BEGIN: u8 = 0;
/// Length of lock orientation bitfield.
const WBL_LOCK_ORIENT_COUNT: u8 = 2;
/// Start of lock part bitfield.
const WBL_LOCK_PART_BEGIN: u8 = 2;
/// Length of lock part bitfield.
const WBL_LOCK_PART_COUNT: u8 = 2;

/// Depot part flag.
const WBL_DEPOT_PART: u8 = 0;
/// Depot axis flag.
const WBL_DEPOT_AXIS: u8 = 1;

/// Available water tile types.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WaterTileType(u8);
crate::enum_type::impl_underlying!(WaterTileType, u8; to_underlying);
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

/// Classes of water (for `WaterTileType::Clear` water tile type).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WaterClass(u8);
crate::enum_type::impl_underlying!(WaterClass, u8; to_underlying, from_underlying);
#[allow(non_upper_case_globals, reason = "WaterClass enumerator spelling")]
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

/// `IsValidWaterClass`: checks if a water class is valid.
#[must_use]
pub fn is_valid_water_class(wc: WaterClass) -> bool {
    wc < WaterClass::Invalid
}

/// Sections of the water depot.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DepotPart(u8);
crate::enum_type::impl_underlying!(DepotPart, u8; #[cfg(test)] to_underlying);
#[allow(non_upper_case_globals, reason = "DepotPart enumerator spelling")]
impl DepotPart {
    /// Northern part of a depot.
    pub const North: Self = Self(0);
    /// Southern part of a depot.
    pub const South: Self = Self(1);
}

/// Sections of the water lock.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LockPart(u8);
crate::enum_type::impl_underlying!(LockPart, u8; to_underlying);
crate::enum_type::impl_increment!(LockPart, u8; increment);
#[allow(non_upper_case_globals, reason = "LockPart enumerator spelling")]
impl LockPart {
    /// Middle part of a lock.
    pub const Middle: Self = Self(0);
    /// Lower part of a lock.
    #[allow(
        dead_code,
        reason = "water_map.h's whole enum; Rust code steps from Middle"
    )]
    pub const Lower: Self = Self(1);
    /// Upper part of a lock.
    #[allow(
        dead_code,
        reason = "water_map.h's whole enum; Rust code steps from Middle"
    )]
    pub const Upper: Self = Self(2);
    /// End marker.
    pub const End: Self = Self(3);
}

/// `GetWaterTileType`: get the water tile type of a tile.
#[allow(clippy::inline_always)]
#[inline(always)]
fn get_water_tile_type(m: &TileTypeAccess, t: TileIndex) -> Option<WaterTileType> {
    let fields = m.require_type(t, TileType::MP_WATER)?;
    Some(WaterTileType(gb_u8(
        fields.m5(),
        WBL_TYPE_BEGIN,
        WBL_TYPE_COUNT,
    )))
}

/// `IsWater`: is it a plain water tile?
pub(crate) fn is_water(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    Some(get_water_tile_type(m, t)? == WaterTileType::Clear)
}

/// `IsCoast`: is it a coast tile?
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn is_coast(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    Some(get_water_tile_type(m, t)? == WaterTileType::Coast)
}

/// `IsNonFloodingWaterTile`: checks whether the tile is marked as a non-flooding water tile.
#[allow(clippy::inline_always)]
#[inline(always)]
pub(crate) fn is_non_flooding_water_tile(m: &TileTypeAccess, t: TileIndex) -> Option<bool> {
    let fields = m.require_type(t, TileType::MP_WATER)?;
    Some(has_bit(fields.m3(), 0))
}

impl World<'_> {
    /// `GetWaterTileType`: get the water tile type of a tile.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn get_water_tile_type(&self, t: TileIndex) -> WaterTileType {
        self.asserted(move |m| get_water_tile_type(m, t))
    }

    /// `HasTileWaterClass`: checks whether the tile has an waterclass associated.
    /// You can then subsequently call `GetWaterClass`.
    #[inline]
    pub(crate) fn has_tile_water_class(&self, t: TileIndex) -> bool {
        matches!(
            self.kind(t),
            TileType::MP_WATER
                | TileType::MP_STATION
                | TileType::MP_INDUSTRY
                | TileType::MP_OBJECT
                | TileType::MP_TREES
        )
    }

    /// `GetWaterClass`: get the water class at a tile.
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn get_water_class(&self, t: TileIndex) -> WaterClass {
        native_assert!(self.assertions() => self.has_tile_water_class(t));
        WaterClass(gb_u8(self.asserted(move |m| m.m1(t)), 5, 2))
    }

    /// `IsTileOnWater`: tests if the tile was built on water.
    #[inline]
    pub(crate) fn is_tile_on_water(&self, t: TileIndex) -> bool {
        self.get_water_class(t) != WaterClass::Invalid
    }

    /// `IsWater`: is it a plain water tile?
    #[inline]
    pub(crate) fn is_water(&self, t: TileIndex) -> bool {
        self.asserted(move |m| is_water(m, t))
    }

    /// `IsSea`: is it a sea water tile?
    #[inline]
    pub(crate) fn is_sea(&self, t: TileIndex) -> bool {
        self.is_water(t) && self.get_water_class(t) == WaterClass::Sea
    }

    /// `IsCanal`: is it a canal tile?
    #[inline]
    pub(crate) fn is_canal(&self, t: TileIndex) -> bool {
        self.is_water(t) && self.get_water_class(t) == WaterClass::Canal
    }

    /// `IsRiver`: is it a river water tile?
    #[inline]
    pub(crate) fn is_river(&self, t: TileIndex) -> bool {
        self.is_water(t) && self.get_water_class(t) == WaterClass::River
    }

    /// `IsWaterTile`: is it a water tile with plain water?
    #[inline]
    pub(crate) fn is_water_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_WATER) && self.is_water(t)
    }

    /// `IsCoast`: is it a coast tile?
    #[inline]
    pub(crate) fn is_coast(&self, t: TileIndex) -> bool {
        self.asserted(move |m| is_coast(m, t))
    }

    /// `IsCoastTile`: is it a coast tile?
    #[inline]
    pub(crate) fn is_coast_tile(&self, t: TileIndex) -> bool {
        (self.is_tile_type(t, TileType::MP_WATER) && self.is_coast(t))
            || (self.is_tile_type(t, TileType::MP_TREES)
                && self.get_water_class(t) != WaterClass::Invalid)
    }

    /// `IsShipDepot`: is it a water tile with a ship depot on it?
    #[inline]
    pub(crate) fn is_ship_depot(&self, t: TileIndex) -> bool {
        self.get_water_tile_type(t) == WaterTileType::Depot
    }

    /// `IsShipDepotTile`: is it a ship depot tile?
    #[inline]
    pub(crate) fn is_ship_depot_tile(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_WATER) && self.is_ship_depot(t)
    }

    /// `GetShipDepotAxis`: get the axis of the ship depot.
    #[inline]
    pub(crate) fn get_ship_depot_axis(&self, t: TileIndex) -> Axis {
        native_assert!(self.assertions() => self.is_ship_depot_tile(t));
        Axis::from_underlying(gb_u8(Self::byte(self.types.m5(t)), WBL_DEPOT_AXIS, 1))
    }

    /// `GetShipDepotPart`: get the part of a ship depot.
    #[inline]
    pub(crate) fn get_ship_depot_part(&self, t: TileIndex) -> DepotPart {
        native_assert!(self.assertions() => self.is_ship_depot_tile(t));
        DepotPart(gb_u8(Self::byte(self.types.m5(t)), WBL_DEPOT_PART, 1))
    }

    /// `GetShipDepotDirection`: get the direction of the ship depot.
    #[inline]
    pub(crate) fn get_ship_depot_direction(&self, t: TileIndex) -> DiagDirection {
        xyns_to_diag_dir(
            self.get_ship_depot_axis(t),
            u32::from(self.get_ship_depot_part(t).0),
        )
    }

    /// `GetOtherShipDepotTile`: get the other tile of the ship depot.
    #[inline]
    pub(crate) fn get_other_ship_depot_tile(&self, t: TileIndex) -> TileIndex {
        t + (if self.get_ship_depot_part(t) == DepotPart::North {
            1_i32
        } else {
            -1
        })
        .wrapping_mul(self.dimensions.offs_by_axis(self.get_ship_depot_axis(t)))
    }

    /// `GetShipDepotNorthTile`: get the most northern tile of a ship depot.
    #[inline]
    pub(crate) fn get_ship_depot_north_tile(&self, t: TileIndex) -> TileIndex {
        native_assert!(self.assertions() => self.is_ship_depot(t));
        let tile2 = self.get_other_ship_depot_tile(t);

        if t < tile2 { t } else { tile2 }
    }

    /// `IsLock`: is there a lock on a given water tile?
    #[inline]
    pub(crate) fn is_lock(&self, t: TileIndex) -> bool {
        self.get_water_tile_type(t) == WaterTileType::Lock
    }

    /// `GetLockDirection`: get the direction of the water lock.
    #[inline]
    pub(crate) fn get_lock_direction(&self, t: TileIndex) -> DiagDirection {
        native_assert!(self.assertions() => self.is_lock(t));
        DiagDirection::from_underlying(gb_u8(
            Self::byte(self.types.m5(t)),
            WBL_LOCK_ORIENT_BEGIN,
            WBL_LOCK_ORIENT_COUNT,
        ))
    }

    /// `GetLockPart`: get the part of a lock.
    #[inline]
    pub(crate) fn get_lock_part(&self, t: TileIndex) -> LockPart {
        native_assert!(self.assertions() => self.is_lock(t));
        LockPart(gb_u8(
            Self::byte(self.types.m5(t)),
            WBL_LOCK_PART_BEGIN,
            WBL_LOCK_PART_COUNT,
        ))
    }

    /// `HasTileWaterGround`: checks whether the tile has water at the ground.
    /// That is, it is either some plain water tile, or a object/industry/station/... with water
    /// under it. Coast tiles are not considered waterish, even if there is water on a halftile.
    #[inline]
    pub(crate) fn has_tile_water_ground(&self, t: TileIndex) -> bool {
        self.has_tile_water_class(t) && self.is_tile_on_water(t) && !self.is_coast_tile(t)
    }

    /// `IsDockingTile`: checks whether the tile is marked as a docking tile. Always inlined:
    /// the ship search's cost callback reads it per node, and an outlined call costs 13.2M
    /// instructions under the 1996 Padhattan Ridge scenario, where the original's header
    /// inline has none (#977).
    #[allow(clippy::inline_always)]
    #[inline(always)]
    pub(crate) fn is_docking_tile(&self, t: TileIndex) -> bool {
        (self.is_tile_type(t, TileType::MP_WATER)
            || self.is_tile_type(t, TileType::MP_RAILWAY)
            || self.is_tile_type(t, TileType::MP_STATION)
            || self.is_tile_type(t, TileType::MP_TUNNELBRIDGE))
            && has_bit(Self::byte(self.types.m1(t)), 7)
    }

    /// `SetWaterTileType`: set the water tile type of a tile.
    #[inline]
    pub(crate) fn set_water_tile_type(&self, t: TileIndex, r#type: WaterTileType) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_WATER));
        let mut m5 = Self::byte(self.types.m5(t));
        sb_u8(
            &mut m5,
            WBL_TYPE_BEGIN,
            WBL_TYPE_COUNT,
            r#type.to_underlying(),
        );
        let _ = self.types.set_m5(t, m5);
    }

    /// `SetWaterClass`: set the water class at a tile.
    #[inline]
    pub(crate) fn set_water_class(&self, t: TileIndex, wc: WaterClass) {
        native_assert!(self.assertions() => self.has_tile_water_class(t));
        let mut m1 = Self::byte(self.types.m1(t));
        sb_u8(&mut m1, 5, 2, wc.to_underlying());
        let _ = self.types.set_m1(t, m1);
    }

    /// `SetDockingTile`: set the docking tile state of a tile. This is used by pathfinding to
    /// find suitable water tiles near docks/buoys.
    #[inline]
    pub(crate) fn set_docking_tile(&self, t: TileIndex, b: bool) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_WATER)
            || self.is_tile_type(t, TileType::MP_RAILWAY)
            || self.is_tile_type(t, TileType::MP_STATION)
            || self.is_tile_type(t, TileType::MP_TUNNELBRIDGE));
        let mut m1 = Self::byte(self.types.m1(t));
        assign_bit8(&mut m1, 7, b);
        let _ = self.types.set_m1(t, m1);
    }

    /// `SetNonFloodingWaterTile`: set the non-flooding water tile state of a tile.
    #[inline]
    pub(crate) fn set_non_flooding_water_tile(&self, t: TileIndex, b: bool) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_WATER));
        let mut m3 = Self::byte(self.types.m3(t));
        assign_bit8(&mut m3, 0, b);
        let _ = self.types.set_m3(t, m3);
    }

    /// `MakeWater`: make a clear water tile of the given owner, water class and random bits.
    /// `freeform_edges` reads
    /// `construction.freeform_edges` for `SetTileType`'s assertion, only in asserting builds.
    pub(crate) fn make_water(
        &self,
        t: TileIndex,
        o: Owner,
        wc: WaterClass,
        random_bits: u8,
        freeform_edges: impl FnOnce() -> bool,
    ) {
        crate::tile_map::set_tile_type(self, t, TileType::MP_WATER, freeform_edges);
        self.set_tile_owner(t, o);
        self.set_water_class(t, wc);
        self.set_docking_tile(t, false);
        let m = &self.types;
        let _ = (
            m.set_m2(t, 0),
            m.set_m3(t, 0),
            m.set_m4(t, random_bits),
            m.set_m5(t, 0),
        );
        self.set_water_tile_type(t, WaterTileType::Clear);
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }

    /// `MakeSea`: make a sea tile.
    #[inline]
    pub(crate) fn make_sea(&self, t: TileIndex, freeform_edges: impl FnOnce() -> bool) {
        self.make_water(t, Owner::OWNER_WATER, WaterClass::Sea, 0, freeform_edges);
    }

    /// `MakeShore`: helper function to make a coast tile.
    pub(crate) fn make_shore(&self, t: TileIndex) {
        self.set_tile_type(t, TileType::MP_WATER);
        self.set_tile_owner(t, Owner::OWNER_WATER);
        self.set_water_class(t, WaterClass::Sea);
        self.set_docking_tile(t, false);
        let m = &self.types;
        let _ = (
            m.set_m2(t, 0),
            m.set_m3(t, 0),
            m.set_m4(t, 0),
            m.set_m5(t, 0),
        );
        self.set_water_tile_type(t, WaterTileType::Coast);
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }

    /// `MakeRiver`: make a river tile.
    #[inline]
    pub(crate) fn make_river(&self, t: TileIndex, random_bits: u8) {
        self.make_water(
            t,
            Owner::OWNER_WATER,
            WaterClass::River,
            random_bits,
            || self.shared.settings().freeform_edges(),
        );
    }

    /// `MakeShipDepot`: make a ship depot section, `DepotPart::North` or `DepotPart::South`,
    /// of a depot on the axis `a`.
    pub(crate) fn make_ship_depot(
        &self,
        t: TileIndex,
        o: Owner,
        did: DepotID,
        part: DepotPart,
        a: Axis,
        original_water_class: WaterClass,
    ) {
        self.set_tile_type(t, TileType::MP_WATER);
        self.set_tile_owner(t, o);
        self.set_water_class(t, original_water_class);
        self.set_docking_tile(t, false);
        let m = &self.types;
        let _ = (
            m.set_m2(t, did.base()),
            m.set_m3(t, 0),
            m.set_m4(t, 0),
            m.set_m5(
                t,
                part.0 << WBL_DEPOT_PART | a.to_underlying() << WBL_DEPOT_AXIS,
            ),
        );
        self.set_water_tile_type(t, WaterTileType::Depot);
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }

    /// `MakeLockTile`: make a lock section.
    fn make_lock_tile(
        &self,
        t: TileIndex,
        o: Owner,
        part: LockPart,
        dir: DiagDirection,
        original_water_class: WaterClass,
    ) {
        self.set_tile_type(t, TileType::MP_WATER);
        self.set_tile_owner(t, o);
        self.set_water_class(t, original_water_class);
        self.set_docking_tile(t, false);
        let m = &self.types;
        let _ = (
            m.set_m2(t, 0),
            m.set_m3(t, 0),
            m.set_m4(t, 0),
            m.set_m5(
                t,
                part.0 << WBL_LOCK_PART_BEGIN | dir.to_underlying() << WBL_LOCK_ORIENT_BEGIN,
            ),
        );
        self.set_water_tile_type(t, WaterTileType::Lock);
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 2, 6, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }

    /// `MakeLock`: make a water lock of the direction `d`, with the original water classes of
    /// its lower, upper and middle parts.
    pub(crate) fn make_lock(
        &self,
        t: TileIndex,
        o: Owner,
        d: DiagDirection,
        wc_lower: WaterClass,
        wc_upper: WaterClass,
        wc_middle: WaterClass,
    ) {
        let delta = self.dimensions.tile_offs_by_diag_dir(d);
        let lower_tile = t - delta;
        let upper_tile = t + delta;

        /* Keep the current waterclass and owner for the tiles.
         * It allows to restore them after the lock is deleted */
        let owner_of = |tile: TileIndex| {
            if self.is_water_tile(tile) {
                self.owner(tile)
            } else {
                o
            }
        };
        self.make_lock_tile(t, o, LockPart::Middle, d, wc_middle);
        self.make_lock_tile(
            lower_tile,
            owner_of(lower_tile),
            LockPart::Lower,
            d,
            wc_lower,
        );
        self.make_lock_tile(
            upper_tile,
            owner_of(upper_tile),
            LockPart::Upper,
            d,
            wc_upper,
        );
    }

    /// `MakeCanal`: make a canal tile.
    #[inline]
    pub(crate) fn make_canal(
        &self,
        t: TileIndex,
        o: Owner,
        random_bits: u8,
        freeform_edges: impl FnOnce() -> bool,
    ) {
        native_assert!(self.assertions() => o != Owner::OWNER_WATER);
        self.make_water(t, o, WaterClass::Canal, random_bits, freeform_edges);
    }
}

#[cfg(test)]
mod plain_water_tests {
    use super::{LockPart, WaterClass};
    use crate::map_func::World;
    use crate::tile_type::TileIndex;

    /// A 4x4 map whose tiles 0 to 9 hold the type, m1 and m5 bytes the pinned
    /// `water_map.h` tile makers write: clear land (`MP_CLEAR`, 0x00); `MakeSea` and
    /// `MakeRiver` (owner `OWNER_WATER` 0x11, water class in m1 bits 5..6, m5 0);
    /// `MakeCanal` for company 0; `MakeShore` (`WaterTileType::Coast` in m5 bits 4..7);
    /// `MakeShipDepot` north and south parts on `AXIS_X` (m5 0x30 | part); and
    /// `MakeLockTile` lower, middle and upper parts facing `DIAGDIR_NE`
    /// (m5 0x20 | part << 2). Every water tile's type byte is `MP_WATER << 4`, 0x60. Tiles 10 to
    /// 13 are the other tiles that have a water class, here a river's, by their type byte.
    fn map() -> World<'static> {
        // (type byte, m1, m5)
        let tiles: [(u8, u8, u8); 15] = [
            (0x00, 0x00, 0x00), // SetTileType(tile, MP_CLEAR)
            (0x60, 0x11, 0x00), // MakeSea
            (0x60, 0x20, 0x00), // MakeCanal(tile, Owner(0), 0)
            (0x60, 0x51, 0x00), // MakeRiver
            (0x60, 0x11, 0x10), // MakeShore
            (0x60, 0x00, 0x30), // MakeShipDepot(.., DepotPart::North, AXIS_X, WaterClass::Sea)
            (0x60, 0x00, 0x31), // MakeShipDepot(.., DepotPart::South, AXIS_X, WaterClass::Sea)
            (0x60, 0x00, 0x24), // MakeLockTile(.., LockPart::Lower, DIAGDIR_NE, WaterClass::Sea)
            (0x60, 0x00, 0x20), // MakeLockTile(.., LockPart::Middle, DIAGDIR_NE, WaterClass::Sea)
            (0x60, 0x00, 0x28), // MakeLockTile(.., LockPart::Upper, DIAGDIR_NE, WaterClass::Sea)
            (0x40, 0x40, 0x00), // MP_TREES
            (0x50, 0x40, 0x00), // MP_STATION
            (0x80, 0x40, 0x00), // MP_INDUSTRY
            (0xA0, 0x40, 0x00), // MP_OBJECT
            (0x90, 0x40, 0x00), // MP_TUNNELBRIDGE, which has none
        ];
        crate::map_func::fixture::install(2, 16, 16, true, |base, _| {
            for (tile, (kind, m1, m5)) in base.iter_mut().zip(tiles) {
                (tile.r#type, tile.m1, tile.m5) = (kind, m1, m5);
            }
        });
        World::new(crate::map_func::fixture::recording())
    }

    /// `IsWaterTile` is true for sea, canal and river, and false for clear land, shore, both
    /// ship depot parts and the three lock parts. `GetLockPart` reads each lock's part.
    #[test]
    fn is_water_tile_is_plain_water_only() {
        let w = map();
        let plain: Vec<bool> = (0..10)
            .map(|t| w.is_water_tile(TileIndex::from_base(t)))
            .collect();
        assert_eq!(
            plain,
            [
                false, true, true, true, false, false, false, false, false, false
            ]
        );
        assert_eq!(
            [7, 8, 9].map(|t| w.get_lock_part(TileIndex::from_base(t))),
            [LockPart::Lower, LockPart::Middle, LockPart::Upper]
        );
    }

    /// `HasTileWaterClass` is true for water, trees, stations, industries and objects, and
    /// `GetWaterClass` reads m1 bits 5 and 6 of each.
    #[test]
    fn water_station_industry_object_and_tree_tiles_have_a_water_class() {
        let w = map();
        let at = TileIndex::from_base;
        let without: Vec<u32> = (0..16)
            .filter(|&t| !w.has_tile_water_class(at(t)))
            .collect();
        assert_eq!(without, [0, 14, 15]);
        assert_eq!(
            [1, 2, 3].map(|t| w.get_water_class(at(t))),
            [WaterClass::Sea, WaterClass::Canal, WaterClass::River]
        );
        assert_eq!(
            [10, 11, 12, 13].map(|t| w.get_water_class(at(t))),
            [WaterClass::River; 4]
        );
        assert_eq!(
            [1, 2, 3].map(|t| (w.is_sea(at(t)), w.is_canal(at(t)), w.is_river(at(t)))),
            [
                (true, false, false),
                (false, true, false),
                (false, false, true)
            ]
        );
    }
}
