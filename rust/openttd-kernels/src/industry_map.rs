/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Accessors for industry tiles and the industry graphics identities (`industry_map.h`).
#![allow(unsafe_code)]
use crate::bitmath_func::{gb, gb_u8, has_bit, sb_u8, set_bit8};
use crate::industry_type::{
    INDUSTRY_COMPLETED, IndustryGfx, IndustryID, IndustryRandomTriggers, IndustryType,
};
use crate::services_assert::{native_assert, native_check};
use crate::tile_type::{TileIndex, TileType};
use crate::water_map::WaterClass;

/// `GetIndustryIndex`: get the industry ID of the given tile, including its tile-type
/// assertion policy.
pub(crate) fn get_industry_index(
    m: &crate::map_func::TileTypeAccess,
    t: TileIndex,
) -> Option<IndustryID> {
    m.require_type(t, TileType::MP_INDUSTRY)?;
    Some(IndustryID::from_base(m.m2(t)?))
}
impl crate::map_func::World<'_> {
    /// `GetIndustryIndex`. Requires `IsTileType(t, MP_INDUSTRY)`.
    #[inline]
    pub(crate) fn get_industry_index(&self, t: TileIndex) -> IndustryID {
        self.asserted(move |m| get_industry_index(m, t))
    }
    /// `IsIndustryCompleted`: is this industry tile fully built?
    #[inline]
    pub(crate) fn is_industry_completed(&self, t: TileIndex) -> bool {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_INDUSTRY));
        has_bit(Self::byte(self.types.m1(t)), 7)
    }
    /// `SetIndustryCompleted`: set if the industry that owns the tile as under construction
    /// or not.
    #[inline]
    pub(crate) fn set_industry_completed(&self, tile: TileIndex) {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        let mut m1 = Self::byte(self.types.m1(tile));
        set_bit8(&mut m1, 7);
        let _ = self.types.set_m1(tile, m1);
    }
    /// `GetIndustryConstructionStage`: returns the industry construction stage of the
    /// specified tile.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "GetIndustryConstructionStage's (uint8_t) cast of INDUSTRY_COMPLETED"
    )]
    #[inline]
    pub(crate) fn get_industry_construction_stage(&self, tile: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        if self.is_industry_completed(tile) {
            INDUSTRY_COMPLETED as u8
        } else {
            gb_u8(Self::byte(self.types.m1(tile)), 0, 2)
        }
    }
    /// `SetIndustryConstructionStage`: sets the industry construction stage of the specified
    /// tile.
    #[inline]
    pub(crate) fn set_industry_construction_stage(&self, tile: TileIndex, value: u8) {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        let mut m1 = Self::byte(self.types.m1(tile));
        sb_u8(&mut m1, 0, 2, value);
        let _ = self.types.set_m1(tile, m1);
    }
    /// `GetCleanIndustryGfx`: get the industry graphics ID for the given industry tile as
    /// stored in the without translation.
    #[inline]
    pub(crate) fn get_clean_industry_gfx(&self, t: TileIndex) -> IndustryGfx {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_INDUSTRY));
        IndustryGfx::from_base(
            u16::from(Self::byte(self.types.m5(t)))
                | u16::from(gb_u8(Self::byte(self.types.m6(t)), 2, 1)) << 8,
        )
    }
    /// `GetIndustryGfx`: get the industry graphics ID for the given industry tile.
    #[inline]
    pub(crate) fn get_industry_gfx(&self, t: TileIndex) -> IndustryGfx {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_INDUSTRY));
        crate::industrytype::get_translated_industry_tile_id(self.get_clean_industry_gfx(t))
    }
    /// `SetIndustryGfx`: set the industry graphics ID for the given industry tile.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "SetIndustryGfx splits the gfx over the uint8_t m5 and a bit of m6"
    )]
    #[inline]
    pub(crate) fn set_industry_gfx(&self, t: TileIndex, gfx: IndustryGfx) {
        native_assert!(self.assertions() => self.is_tile_type(t, TileType::MP_INDUSTRY));
        let _ = self.types.set_m5(t, gb(u32::from(gfx.base()), 0, 8) as u8);
        let mut m6 = Self::byte(self.types.m6(t));
        sb_u8(&mut m6, 2, 1, gb(u32::from(gfx.base()), 8, 1) as u8);
        let _ = self.types.set_m6(t, m6);
    }
    /// `GetIndustryConstructionCounter`: returns this industry tile's construction counter
    /// value.
    #[inline]
    pub(crate) fn get_industry_construction_counter(&self, tile: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        gb_u8(Self::byte(self.types.m1(tile)), 2, 2)
    }
    /// `SetIndustryConstructionCounter`: sets this industry tile's construction counter value.
    #[inline]
    pub(crate) fn set_industry_construction_counter(&self, tile: TileIndex, value: u8) {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        let mut m1 = Self::byte(self.types.m1(tile));
        sb_u8(&mut m1, 2, 2, value);
        let _ = self.types.set_m1(tile, m1);
    }
    /// `ResetIndustryConstructionStage`: reset the construction stage counter of the industry,
    /// as well as the completion bit. In fact, it is the same as restarting construction from
    /// the ground up.
    #[inline]
    pub(crate) fn reset_industry_construction_stage(&self, tile: TileIndex) {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        let mut m1 = Self::byte(self.types.m1(tile));
        sb_u8(&mut m1, 0, 4, 0);
        let _ = self.types.set_m1(tile, m1);
        let mut m1 = Self::byte(self.types.m1(tile));
        sb_u8(&mut m1, 7, 1, 0);
        let _ = self.types.set_m1(tile, m1);
    }
    /// `GetIndustryAnimationLoop`: get the animation loop number.
    #[inline]
    pub(crate) fn get_industry_animation_loop(&self, tile: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        Self::byte(self.types.m4(tile))
    }
    /// `SetIndustryAnimationLoop`: set the animation loop number.
    #[inline]
    pub(crate) fn set_industry_animation_loop(&self, tile: TileIndex, count: u8) {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        let _ = self.types.set_m4(tile, count);
    }
    /// `GetIndustryRandomBits`: get the random bits for this tile. Used for grf callbacks.
    #[inline]
    pub(crate) fn get_industry_random_bits(&self, tile: TileIndex) -> u8 {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        Self::byte(self.types.m3(tile))
    }
    /// `SetIndustryRandomBits`: set the random bits for this tile. Used for grf callbacks.
    #[inline]
    pub(crate) fn set_industry_random_bits(&self, tile: TileIndex, bits: u8) {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        let _ = self.types.set_m3(tile, bits);
    }
    /// `GetIndustryRandomTriggers`: get the activated triggers bits for this industry tile.
    /// Used for grf callbacks.
    #[inline]
    pub(crate) fn get_industry_random_triggers(&self, tile: TileIndex) -> IndustryRandomTriggers {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        IndustryRandomTriggers::from_base(gb_u8(Self::byte(self.types.m6(tile)), 3, 3))
    }
    /// `SetIndustryRandomTriggers`: set the activated triggers bits for this industry tile.
    /// Used for grf callbacks.
    #[inline]
    pub(crate) fn set_industry_random_triggers(
        &self,
        tile: TileIndex,
        triggers: IndustryRandomTriggers,
    ) {
        native_assert!(self.assertions() => self.is_tile_type(tile, TileType::MP_INDUSTRY));
        let mut m6 = Self::byte(self.types.m6(tile));
        sb_u8(&mut m6, 3, 3, triggers.base());
        let _ = self.types.set_m6(tile, m6);
    }
    /// `MakeIndustry`: make the given tile an industry tile of the given industry, graphics,
    /// random value and water class (only useful when build on water).
    pub(crate) fn make_industry(
        &self,
        t: TileIndex,
        index: IndustryID,
        gfx: IndustryGfx,
        random: u8,
        wc: WaterClass,
    ) {
        self.set_tile_type(t, TileType::MP_INDUSTRY);
        let m = &self.types;
        let _ = (m.set_m1(t, 0), m.set_m2(t, index.base()));
        self.set_industry_random_bits(t, random); // m3
        let _ = m.set_m4(t, 0);
        self.set_industry_gfx(t, gfx); // m5, part of m6
        self.set_industry_random_triggers(t, IndustryRandomTriggers::from_base(0)); // rest of m6
        self.set_water_class(t, wc);
        let mut m6 = Self::byte(m.m6(t));
        sb_u8(&mut m6, 6, 2, 0);
        let _ = (m.set_m6(t, m6), m.set_m7(t, 0), m.set_m8(t, 0));
    }
}
/// `GetIndustryGfx`: get the industry graphics ID for the given industry tile.
#[must_use]
pub(crate) fn get_industry_gfx(shared: &crate::services::Services, t: TileIndex) -> IndustryGfx {
    IndustryGfx::from_base((shared.industry_gfx)(t.base()))
}
/// `GetIndustryType`: retrieve the type for this industry. Although it is called
/// `IndustryType`, it is in fact an index in the `_industry_specs` array. The source asserts
/// the tile type before and after its lookup.
pub(crate) fn get_industry_type(
    m: &crate::map_func::TileTypeAccess,
    tile: TileIndex,
) -> IndustryType {
    native_assert!(m.read(tile) == TileType::MP_INDUSTRY);
    let ind = crate::industry::get_by_tile(m, tile);
    native_check!(!ind.is_null());
    crate::industry::industry_type(ind)
}

/// Indices into `table/industry_land.h::_industry_draw_tile_data`: gfx << 2 | stage (0 to 3).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct IndustryGraphics(u8);
impl IndustryGraphics {
    /// Native `GFX_COAL_MINE_TOWER_NOT_ANIMATED`.
    pub const GFX_COAL_MINE_TOWER_NOT_ANIMATED: Self = Self(0);
    /// Native `GFX_COAL_MINE_TOWER_ANIMATED`.
    pub const GFX_COAL_MINE_TOWER_ANIMATED: Self = Self(1);
    /// Native `GFX_POWERPLANT_CHIMNEY`.
    pub const GFX_POWERPLANT_CHIMNEY: Self = Self(8);
    /// Native `GFX_POWERPLANT_SPARKS`.
    pub const GFX_POWERPLANT_SPARKS: Self = Self(10);
    /// Native `GFX_OILRIG_1`.
    pub const GFX_OILRIG_1: Self = Self(24);
    /// Native `GFX_OILRIG_2`.
    pub const GFX_OILRIG_2: Self = Self(25);
    /// Native `GFX_OILRIG_3`.
    pub const GFX_OILRIG_3: Self = Self(26);
    /// Native `GFX_OILRIG_4`.
    pub const GFX_OILRIG_4: Self = Self(27);
    /// Native `GFX_OILRIG_5`.
    pub const GFX_OILRIG_5: Self = Self(28);
    /// Native `GFX_OILWELL_NOT_ANIMATED`.
    pub const GFX_OILWELL_NOT_ANIMATED: Self = Self(29);
    /// Native `GFX_OILWELL_ANIMATED_1`.
    pub const GFX_OILWELL_ANIMATED_1: Self = Self(30);
    /// Native `GFX_OILWELL_ANIMATED_2`.
    pub const GFX_OILWELL_ANIMATED_2: Self = Self(31);
    /// Native `GFX_OILWELL_ANIMATED_3`.
    pub const GFX_OILWELL_ANIMATED_3: Self = Self(32);
    /// Native `GFX_COPPER_MINE_TOWER_NOT_ANIMATED`.
    pub const GFX_COPPER_MINE_TOWER_NOT_ANIMATED: Self = Self(47);
    /// Native `GFX_COPPER_MINE_TOWER_ANIMATED`.
    pub const GFX_COPPER_MINE_TOWER_ANIMATED: Self = Self(48);
    /// Native `GFX_COPPER_MINE_CHIMNEY`.
    pub const GFX_COPPER_MINE_CHIMNEY: Self = Self(49);
    /// Native `GFX_GOLD_MINE_TOWER_NOT_ANIMATED`.
    pub const GFX_GOLD_MINE_TOWER_NOT_ANIMATED: Self = Self(79);
    /// Native `GFX_GOLD_MINE_TOWER_ANIMATED`.
    pub const GFX_GOLD_MINE_TOWER_ANIMATED: Self = Self(88);
    /// Native `GFX_TOY_FACTORY`.
    pub const GFX_TOY_FACTORY: Self = Self(143);
    /// Native `GFX_PLASTIC_FOUNTAIN_ANIMATED_1`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_1: Self = Self(148);
    /// Native `GFX_PLASTIC_FOUNTAIN_ANIMATED_2`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_2: Self = Self(149);
    /// Native `GFX_PLASTIC_FOUNTAIN_ANIMATED_3`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_3: Self = Self(150);
    /// Native `GFX_PLASTIC_FOUNTAIN_ANIMATED_4`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_4: Self = Self(151);
    /// Native `GFX_PLASTIC_FOUNTAIN_ANIMATED_5`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_5: Self = Self(152);
    /// Native `GFX_PLASTIC_FOUNTAIN_ANIMATED_6`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_6: Self = Self(153);
    /// Native `GFX_PLASTIC_FOUNTAIN_ANIMATED_7`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_7: Self = Self(154);
    /// Native `GFX_PLASTIC_FOUNTAIN_ANIMATED_8`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_8: Self = Self(155);
    /// Native `GFX_BUBBLE_GENERATOR`.
    pub const GFX_BUBBLE_GENERATOR: Self = Self(161);
    /// Native `GFX_BUBBLE_CATCHER`.
    pub const GFX_BUBBLE_CATCHER: Self = Self(162);
    /// Native `GFX_TOFFEE_QUARRY`.
    pub const GFX_TOFFEE_QUARRY: Self = Self(165);
    /// Native `GFX_SUGAR_MINE_SIEVE`.
    pub const GFX_SUGAR_MINE_SIEVE: Self = Self(174);
    /// not really a tile, but rather a very special check
    pub const GFX_WATERTILE_SPECIALCHECK: Self = Self(255);
}

/// `IndustryGraphics` values promoted to `IndustryGfx`, as the original compares and
/// switches on them; the promotion widens every value unchanged.
impl IndustryGfx {
    /// `GFX_COAL_MINE_TOWER_NOT_ANIMATED` promoted to `IndustryGfx`.
    pub const GFX_COAL_MINE_TOWER_NOT_ANIMATED: Self =
        Self::from_base(IndustryGraphics::GFX_COAL_MINE_TOWER_NOT_ANIMATED.0 as u16);
    /// `GFX_COAL_MINE_TOWER_ANIMATED` promoted to `IndustryGfx`.
    pub const GFX_COAL_MINE_TOWER_ANIMATED: Self =
        Self::from_base(IndustryGraphics::GFX_COAL_MINE_TOWER_ANIMATED.0 as u16);
    /// `GFX_POWERPLANT_CHIMNEY` promoted to `IndustryGfx`.
    pub const GFX_POWERPLANT_CHIMNEY: Self =
        Self::from_base(IndustryGraphics::GFX_POWERPLANT_CHIMNEY.0 as u16);
    /// `GFX_POWERPLANT_SPARKS` promoted to `IndustryGfx`.
    pub const GFX_POWERPLANT_SPARKS: Self =
        Self::from_base(IndustryGraphics::GFX_POWERPLANT_SPARKS.0 as u16);
    /// `GFX_OILRIG_1` promoted to `IndustryGfx`.
    pub const GFX_OILRIG_1: Self = Self::from_base(IndustryGraphics::GFX_OILRIG_1.0 as u16);
    /// `GFX_OILRIG_2` promoted to `IndustryGfx`.
    pub const GFX_OILRIG_2: Self = Self::from_base(IndustryGraphics::GFX_OILRIG_2.0 as u16);
    /// `GFX_OILRIG_3` promoted to `IndustryGfx`.
    pub const GFX_OILRIG_3: Self = Self::from_base(IndustryGraphics::GFX_OILRIG_3.0 as u16);
    /// `GFX_OILRIG_4` promoted to `IndustryGfx`.
    pub const GFX_OILRIG_4: Self = Self::from_base(IndustryGraphics::GFX_OILRIG_4.0 as u16);
    /// `GFX_OILRIG_5` promoted to `IndustryGfx`.
    pub const GFX_OILRIG_5: Self = Self::from_base(IndustryGraphics::GFX_OILRIG_5.0 as u16);
    /// `GFX_OILWELL_NOT_ANIMATED` promoted to `IndustryGfx`.
    pub const GFX_OILWELL_NOT_ANIMATED: Self =
        Self::from_base(IndustryGraphics::GFX_OILWELL_NOT_ANIMATED.0 as u16);
    /// `GFX_OILWELL_ANIMATED_1` promoted to `IndustryGfx`.
    pub const GFX_OILWELL_ANIMATED_1: Self =
        Self::from_base(IndustryGraphics::GFX_OILWELL_ANIMATED_1.0 as u16);
    /// `GFX_OILWELL_ANIMATED_2` promoted to `IndustryGfx`.
    pub const GFX_OILWELL_ANIMATED_2: Self =
        Self::from_base(IndustryGraphics::GFX_OILWELL_ANIMATED_2.0 as u16);
    /// `GFX_OILWELL_ANIMATED_3` promoted to `IndustryGfx`.
    pub const GFX_OILWELL_ANIMATED_3: Self =
        Self::from_base(IndustryGraphics::GFX_OILWELL_ANIMATED_3.0 as u16);
    /// `GFX_COPPER_MINE_TOWER_NOT_ANIMATED` promoted to `IndustryGfx`.
    pub const GFX_COPPER_MINE_TOWER_NOT_ANIMATED: Self =
        Self::from_base(IndustryGraphics::GFX_COPPER_MINE_TOWER_NOT_ANIMATED.0 as u16);
    /// `GFX_COPPER_MINE_TOWER_ANIMATED` promoted to `IndustryGfx`.
    pub const GFX_COPPER_MINE_TOWER_ANIMATED: Self =
        Self::from_base(IndustryGraphics::GFX_COPPER_MINE_TOWER_ANIMATED.0 as u16);
    /// `GFX_COPPER_MINE_CHIMNEY` promoted to `IndustryGfx`.
    pub const GFX_COPPER_MINE_CHIMNEY: Self =
        Self::from_base(IndustryGraphics::GFX_COPPER_MINE_CHIMNEY.0 as u16);
    /// `GFX_GOLD_MINE_TOWER_NOT_ANIMATED` promoted to `IndustryGfx`.
    pub const GFX_GOLD_MINE_TOWER_NOT_ANIMATED: Self =
        Self::from_base(IndustryGraphics::GFX_GOLD_MINE_TOWER_NOT_ANIMATED.0 as u16);
    /// `GFX_GOLD_MINE_TOWER_ANIMATED` promoted to `IndustryGfx`.
    pub const GFX_GOLD_MINE_TOWER_ANIMATED: Self =
        Self::from_base(IndustryGraphics::GFX_GOLD_MINE_TOWER_ANIMATED.0 as u16);
    /// `GFX_TOY_FACTORY` promoted to `IndustryGfx`.
    pub const GFX_TOY_FACTORY: Self = Self::from_base(IndustryGraphics::GFX_TOY_FACTORY.0 as u16);
    /// `GFX_PLASTIC_FOUNTAIN_ANIMATED_1` promoted to `IndustryGfx`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_1: Self =
        Self::from_base(IndustryGraphics::GFX_PLASTIC_FOUNTAIN_ANIMATED_1.0 as u16);
    /// `GFX_PLASTIC_FOUNTAIN_ANIMATED_2` promoted to `IndustryGfx`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_2: Self =
        Self::from_base(IndustryGraphics::GFX_PLASTIC_FOUNTAIN_ANIMATED_2.0 as u16);
    /// `GFX_PLASTIC_FOUNTAIN_ANIMATED_3` promoted to `IndustryGfx`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_3: Self =
        Self::from_base(IndustryGraphics::GFX_PLASTIC_FOUNTAIN_ANIMATED_3.0 as u16);
    /// `GFX_PLASTIC_FOUNTAIN_ANIMATED_4` promoted to `IndustryGfx`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_4: Self =
        Self::from_base(IndustryGraphics::GFX_PLASTIC_FOUNTAIN_ANIMATED_4.0 as u16);
    /// `GFX_PLASTIC_FOUNTAIN_ANIMATED_5` promoted to `IndustryGfx`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_5: Self =
        Self::from_base(IndustryGraphics::GFX_PLASTIC_FOUNTAIN_ANIMATED_5.0 as u16);
    /// `GFX_PLASTIC_FOUNTAIN_ANIMATED_6` promoted to `IndustryGfx`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_6: Self =
        Self::from_base(IndustryGraphics::GFX_PLASTIC_FOUNTAIN_ANIMATED_6.0 as u16);
    /// `GFX_PLASTIC_FOUNTAIN_ANIMATED_7` promoted to `IndustryGfx`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_7: Self =
        Self::from_base(IndustryGraphics::GFX_PLASTIC_FOUNTAIN_ANIMATED_7.0 as u16);
    /// `GFX_PLASTIC_FOUNTAIN_ANIMATED_8` promoted to `IndustryGfx`.
    pub const GFX_PLASTIC_FOUNTAIN_ANIMATED_8: Self =
        Self::from_base(IndustryGraphics::GFX_PLASTIC_FOUNTAIN_ANIMATED_8.0 as u16);
    /// `GFX_BUBBLE_GENERATOR` promoted to `IndustryGfx`.
    pub const GFX_BUBBLE_GENERATOR: Self =
        Self::from_base(IndustryGraphics::GFX_BUBBLE_GENERATOR.0 as u16);
    /// `GFX_BUBBLE_CATCHER` promoted to `IndustryGfx`.
    pub const GFX_BUBBLE_CATCHER: Self =
        Self::from_base(IndustryGraphics::GFX_BUBBLE_CATCHER.0 as u16);
    /// `GFX_TOFFEE_QUARRY` promoted to `IndustryGfx`.
    pub const GFX_TOFFEE_QUARRY: Self =
        Self::from_base(IndustryGraphics::GFX_TOFFEE_QUARRY.0 as u16);
    /// `GFX_SUGAR_MINE_SIEVE` promoted to `IndustryGfx`.
    pub const GFX_SUGAR_MINE_SIEVE: Self =
        Self::from_base(IndustryGraphics::GFX_SUGAR_MINE_SIEVE.0 as u16);
    /// `GFX_WATERTILE_SPECIALCHECK` promoted to `IndustryGfx`.
    pub const GFX_WATERTILE_SPECIALCHECK: Self =
        Self::from_base(IndustryGraphics::GFX_WATERTILE_SPECIALCHECK.0 as u16);
}
