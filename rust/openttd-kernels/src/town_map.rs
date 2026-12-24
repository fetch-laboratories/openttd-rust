/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Inline helpers of `town_map.h`: the town index, the house type, completion, protection and lift fields read
//! and written in place through the shared map descriptor, and the house age through the
//! typed house map services.
use crate::bitmath_func::{gb, has_bit, sb_u8, sb_u16};
use crate::house_type::HouseID;
use crate::map_func::World;
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};
use crate::town::house::HouseServices;
use crate::town_type::TownID;

#[allow(
    clippy::cast_possible_truncation,
    reason = "GetCleanHouseType's GB of m8 returns a 12-bit HouseID"
)]
impl World<'_> {
    /// `SetTownIndex`: set the town index for a road or house tile. Requires
    /// `IsTileType(t, MP_HOUSE)` or `IsTileType(t, MP_ROAD)` but not a road depot.
    pub(crate) fn set_town_index(&self, t: TileIndex, index: TownID) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE)
            || (self.is_tile_type(t, TileType::MP_ROAD) && !self.is_road_depot(t)));
        let _ = self.types.set_m2(t, index.base());
    }

    /// `GetCleanHouseType`: get the type of this house, which is an index into the house spec
    /// array, without doing any `NewGRF` related translations.
    #[inline]
    pub(crate) fn get_clean_house_type(&self, t: TileIndex) -> HouseID {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        gb(u32::from(Self::word(self.types.m8(t))), 0, 12) as HouseID
    }

    /// `GetHouseType`: get the type of this house, which is an index into the house spec
    /// array.
    #[inline]
    pub(crate) fn get_house_type(&self, t: TileIndex) -> HouseID {
        crate::house::get_translated_house_id(self.get_clean_house_type(t))
    }

    /// `SetHouseType`: set the house type.
    #[inline]
    pub(crate) fn set_house_type(&self, t: TileIndex, house_id: HouseID) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        let mut m8 = Self::word(self.types.m8(t));
        sb_u16(&mut m8, 0, 12, house_id);
        let _ = self.types.set_m8(t, m8);
    }

    /// `SetHouseProtected`: set a house as protected from removal by towns.
    #[inline]
    pub(crate) fn set_house_protected(&self, t: TileIndex, house_protected: bool) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        let mut m3 = Self::byte(self.types.m3(t));
        sb_u8(&mut m3, 5, 1, u8::from(house_protected));
        let _ = self.types.set_m3(t, m3);
    }

    /// `SetLiftPosition`: set the position of the lift on this animated house.
    #[inline]
    pub(crate) fn set_lift_position(&self, t: TileIndex, pos: u8) {
        let mut m6 = Self::byte(self.types.m6(t));
        sb_u8(&mut m6, 2, 6, pos);
        let _ = self.types.set_m6(t, m6);
    }

    /// `IsHouseCompleted`: get the completion status of this house.
    #[inline]
    pub(crate) fn is_house_completed(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        has_bit(u32::from(Self::byte(self.types.m3(t))), 7)
    }

    /// `SetHouseCompleted`: mark this house as been completed.
    #[inline]
    pub(crate) fn set_house_completed(&self, t: TileIndex, status: bool) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        let mut m3 = Self::byte(self.types.m3(t));
        sb_u8(&mut m3, 7, 1, u8::from(status));
        let _ = self.types.set_m3(t, m3);
    }
}

/// Increments the age of the house (`IncrementHouseAge`).
/// `t` is the tile of this house.
/// One observation reads `IsHouseCompleted(t)` and, for a completed house, `t.m5()`.
pub fn increment_house_age(s: &crate::services::Services, h: &HouseServices, t: TileIndex) {
    let world = crate::map_func::World::new(s);
    native_assert!(world.assertions() => crate::tile_map::is_tile_type(s, t, crate::tile_type::TileType::MP_HOUSE));
    let house = (h.age)(t.base());
    if house.completed && house.age < 0xFF {
        (h.set_age)(t.base(), house.age + 1);
    }
}
