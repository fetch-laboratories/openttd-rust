/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Inline helpers of `town_map.h`: the house type, completion, protection and lift fields read
//! and written in place through the shared map descriptor, and the house age through the
//! typed house map services.
use crate::bitmath_func::{ab, gb, gb_u8, has_bit, sb_u8, sb_u16, set_bit8};
use crate::house::{HouseSpec, TOWN_HOUSE_COMPLETED};
use crate::house_type::{HouseID, HouseRandomTriggers};
use crate::map_func::World;
use crate::services_assert::native_assert;
use crate::tile_type::{TileIndex, TileType};
use crate::timer_game_calendar::CalendarYear;
use crate::town::house::HouseServices;
use crate::town_type::TownID;

#[allow(
    clippy::cast_possible_truncation,
    reason = "GetCleanHouseType's GB of m8 returns a 12-bit HouseID"
)]
impl World<'_> {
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

    /// The precondition `GetTownIndex` and `SetTownIndex` assert.
    fn has_town_index(&self, t: TileIndex) -> bool {
        self.is_tile_type(t, TileType::MP_HOUSE)
            || (self.is_tile_type(t, TileType::MP_ROAD) && !self.is_road_depot(t))
    }

    /// `GetTownIndex`: get the index of which town this house/street is attached to. Requires
    /// `IsTileType(t, MP_HOUSE)` or `IsTileType(t, MP_ROAD)` but not a road depot.
    #[inline]
    pub(crate) fn get_town_index(&self, t: TileIndex) -> TownID {
        native_assert!(self.assertions() => self.has_town_index(t));
        TownID::from_base(Self::word(self.types.m2(t)))
    }

    /// `SetTownIndex`: set the town index for a road or house tile. Requires
    /// `IsTileType(t, MP_HOUSE)` or `IsTileType(t, MP_ROAD)` but not a road depot.
    #[inline]
    pub(crate) fn set_town_index(&self, t: TileIndex, index: TownID) {
        native_assert!(self.assertions() => self.has_town_index(t));
        let _ = self.types.set_m2(t, index.base());
    }

    /// `IsHouseProtected`: check if the house is protected from removal by towns.
    #[inline]
    pub(crate) fn is_house_protected(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        has_bit(u32::from(Self::byte(self.types.m3(t))), 5)
    }

    /// `LiftHasDestination`: check if the lift of this animated house has a destination.
    #[inline]
    pub(crate) fn lift_has_destination(&self, t: TileIndex) -> bool {
        has_bit(u32::from(Self::byte(self.types.m7(t))), 0)
    }

    /// `SetLiftDestination`: set the new destination of the lift for this animated house, and
    /// activate the `LiftHasDestination` bit.
    #[inline]
    pub(crate) fn set_lift_destination(&self, t: TileIndex, dest: u8) {
        let mut m7 = Self::byte(self.types.m7(t));
        set_bit8(&mut m7, 0);
        let _ = self.types.set_m7(t, m7);
        let mut m7 = Self::byte(self.types.m7(t));
        sb_u8(&mut m7, 1, 3, dest);
        let _ = self.types.set_m7(t, m7);
    }

    /// `GetLiftDestination`: get the current destination for this lift.
    #[inline]
    pub(crate) fn get_lift_destination(&self, t: TileIndex) -> u8 {
        gb_u8(Self::byte(self.types.m7(t)), 1, 3)
    }

    /// `HaltLift`: stop the lift of this animated house from moving. Clears the first 4 bits
    /// of m7 at once, clearing the `LiftHasDestination` bit and the destination.
    #[inline]
    pub(crate) fn halt_lift(&self, t: TileIndex) {
        let mut m7 = Self::byte(self.types.m7(t));
        sb_u8(&mut m7, 0, 4, 0);
        let _ = self.types.set_m7(t, m7);
    }

    /// `GetLiftPosition`: get the position of the lift on this animated house, from 0 to 36.
    #[inline]
    pub(crate) fn get_lift_position(&self, t: TileIndex) -> u8 {
        gb_u8(Self::byte(self.types.m6(t)), 2, 6)
    }

    /* House Construction Scheme.
     *  Construction counter, for buildings under construction. Incremented on every
     *  periodic tile processing.
     *  On wraparound, the stage of building in is increased.
     *  GetHouseBuildingStage is taking care of the real stages,
     *  (as the sprite for the next phase of house building)
     *  (Get|Inc)HouseConstructionTick is simply a tick counter between the
     *  different stages */

    /// `GetHouseBuildingStage`: gets the building stage of a house.
    ///
    /// Since the stage is used for determining what sprite to use, if the house is complete
    /// (and that stage no longer is available), fool the system by returning the
    /// `TOWN_HOUSE_COMPLETE` (3), thus showing a beautiful complete house.
    #[inline]
    pub(crate) fn get_house_building_stage(&self, t: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        if self.is_house_completed(t) {
            TOWN_HOUSE_COMPLETED
        } else {
            gb_u8(Self::byte(self.types.m5(t)), 3, 2)
        }
    }

    /// `GetHouseConstructionTick`: gets the construction stage of a house.
    #[inline]
    pub(crate) fn get_house_construction_tick(&self, t: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        if self.is_house_completed(t) {
            0
        } else {
            gb_u8(Self::byte(self.types.m5(t)), 0, 3)
        }
    }

    /// `IncHouseConstructionTick`: sets the increment stage of a house. It is working with the
    /// whole counter + stage 5 bits, making it easier to work: the wraparound is automatic.
    pub(crate) fn inc_house_construction_tick(&self, t: TileIndex) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        let mut m5 = u32::from(Self::byte(self.types.m5(t)));
        ab(&mut m5, 0, 5, 1);
        let _ = self.types.set_m5(t, m5 as u8);

        if gb_u8(Self::byte(self.types.m5(t)), 3, 2) == TOWN_HOUSE_COMPLETED {
            /* House is now completed.
             * Store the year of construction as well, for newgrf house purpose */
            self.set_house_completed(t, true);
        }
    }

    /// `ResetHouseAge`: sets the age of the house to zero. Needs to be called after the house
    /// is completed. During construction stages the map space is used otherwise.
    #[inline]
    pub(crate) fn reset_house_age(&self, t: TileIndex) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE)
            && self.is_house_completed(t));
        let _ = self.types.set_m5(t, 0);
    }

    /// `IncrementHouseAge`: increments the age of the house.
    pub(crate) fn increment_house_age(&self, t: TileIndex) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        if self.is_house_completed(t) {
            let m5 = Self::byte(self.types.m5(t));
            if m5 < 0xFF {
                let _ = self.types.set_m5(t, m5 + 1);
            }
        }
    }

    /// `GetHouseAge`: get the age of the house.
    #[inline]
    pub(crate) fn get_house_age(&self, t: TileIndex) -> CalendarYear {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        CalendarYear::from_base(if self.is_house_completed(t) {
            i32::from(Self::byte(self.types.m5(t)))
        } else {
            0
        })
    }

    /// `SetHouseRandomBits`: set the random bits for this house. This is required for newgrf
    /// house.
    #[inline]
    pub(crate) fn set_house_random_bits(&self, t: TileIndex, random: u8) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        let _ = self.types.set_m1(t, random);
    }

    /// `GetHouseRandomBits`: get the random bits for this house. This is required for newgrf
    /// house.
    #[inline]
    pub(crate) fn get_house_random_bits(&self, t: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        Self::byte(self.types.m1(t))
    }

    /// `SetHouseRandomTriggers`: set the activated triggers bits for this house. This is
    /// required for newgrf house.
    #[inline]
    pub(crate) fn set_house_random_triggers(&self, t: TileIndex, triggers: HouseRandomTriggers) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        let mut m3 = Self::byte(self.types.m3(t));
        sb_u8(&mut m3, 0, 5, triggers.base());
        let _ = self.types.set_m3(t, m3);
    }

    /// `GetHouseRandomTriggers`: get the already activated triggers bits for this house. This
    /// is required for newgrf house.
    #[inline]
    pub(crate) fn get_house_random_triggers(&self, t: TileIndex) -> HouseRandomTriggers {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        HouseRandomTriggers::from_base(gb_u8(Self::byte(self.types.m3(t)), 0, 5))
    }

    /// `GetHouseProcessingTime`: get the amount of time remaining before the tile loop
    /// processes this tile.
    #[inline]
    pub(crate) fn get_house_processing_time(&self, t: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        gb_u8(Self::byte(self.types.m6(t)), 2, 6)
    }

    /// `SetHouseProcessingTime`: set the amount of time remaining before the tile loop
    /// processes this tile.
    #[inline]
    pub(crate) fn set_house_processing_time(&self, t: TileIndex, time: u8) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        let mut m6 = Self::byte(self.types.m6(t));
        sb_u8(&mut m6, 2, 6, time);
        let _ = self.types.set_m6(t, m6);
    }

    /// `DecHouseProcessingTime`: decrease the amount of time remaining before the tile loop
    /// processes this tile.
    #[inline]
    pub(crate) fn dec_house_processing_time(&self, t: TileIndex) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_HOUSE));
        let m6 = Self::byte(self.types.m6(t));
        let _ = self.types.set_m6(t, m6.wrapping_sub(1 << 2));
    }

    /// `MakeHouseTile`: make the tile a house. Requires `IsTileType(t, MP_CLEAR)`.
    #[expect(unsafe_code, reason = "one field-sized load of the house's spec")]
    pub(crate) fn make_house_tile(&self, t: TileIndex, args: MakeHouseTile) {
        let MakeHouseTile {
            tid,
            counter,
            stage,
            r#type,
            random_bits,
            house_protected,
        } = args;
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_CLEAR));

        self.set_tile_type(t, TileType::MP_HOUSE);
        let m = &self.types;
        let _ = (
            m.set_m1(t, random_bits),
            m.set_m2(t, tid.base()),
            m.set_m3(t, 0),
        );
        self.set_house_type(t, r#type);
        self.set_house_completed(t, stage == TOWN_HOUSE_COMPLETED);
        let _ = m.set_m5(
            t,
            if self.is_house_completed(t) {
                0
            } else {
                stage << 3 | counter
            },
        );
        self.set_house_protected(t, house_protected);
        self.set_animation_frame(t, 0);
        // SAFETY: The spec storage's contract (`house.rs`): a live spec; one field-sized load.
        let processing_time = unsafe { (*HouseSpec::get(r#type)).processing_time };
        self.set_house_processing_time(t, processing_time);
        let mut m8 = Self::word(m.m8(t));
        sb_u16(&mut m8, 12, 4, 0);
        let _ = m.set_m8(t, m8);
    }
}

/// `MakeHouseTile`'s arguments after the tile.
#[derive(Clone, Copy)]
pub(crate) struct MakeHouseTile {
    /// Town index.
    pub(crate) tid: TownID,
    /// Counter of construction step.
    pub(crate) counter: u8,
    /// Stage of construction (used for drawing).
    pub(crate) stage: u8,
    /// Type of house. Index into house specs array.
    pub(crate) r#type: HouseID,
    /// Required for newgrf houses.
    pub(crate) random_bits: u8,
    /// Whether the house is protected from the town upgrading it.
    pub(crate) house_protected: bool,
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
