/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/airporttile_ids.h`: enum of the default airport tiles.

/// Native `AirportTiles`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AirportTiles(u8);
crate::enum_type::impl_underlying!(AirportTiles, u8; to_underlying);
impl AirportTiles {
    /// `APT_APRON`.
    pub const APT_APRON: Self = Self(0);
    /// `APT_APRON_FENCE_NW`.
    pub const APT_APRON_FENCE_NW: Self = Self(1);
    /// `APT_APRON_FENCE_SW`.
    pub const APT_APRON_FENCE_SW: Self = Self(2);
    /// `APT_STAND`.
    pub const APT_STAND: Self = Self(3);
    /// `APT_APRON_W`.
    pub const APT_APRON_W: Self = Self(4);
    /// `APT_APRON_S`.
    pub const APT_APRON_S: Self = Self(5);
    /// `APT_APRON_VER_CROSSING_S`.
    pub const APT_APRON_VER_CROSSING_S: Self = Self(6);
    /// `APT_APRON_HOR_CROSSING_W`.
    pub const APT_APRON_HOR_CROSSING_W: Self = Self(7);
    /// `APT_APRON_VER_CROSSING_N`.
    pub const APT_APRON_VER_CROSSING_N: Self = Self(8);
    /// `APT_APRON_HOR_CROSSING_E`.
    pub const APT_APRON_HOR_CROSSING_E: Self = Self(9);
    /// `APT_APRON_E`.
    pub const APT_APRON_E: Self = Self(10);
    /// `APT_ARPON_N`.
    pub const APT_ARPON_N: Self = Self(11);
    /// `APT_APRON_HOR`.
    pub const APT_APRON_HOR: Self = Self(12);
    /// `APT_APRON_N_FENCE_SW`.
    pub const APT_APRON_N_FENCE_SW: Self = Self(13);
    /// `APT_RUNWAY_1`.
    pub const APT_RUNWAY_1: Self = Self(14);
    /// `APT_RUNWAY_2`.
    pub const APT_RUNWAY_2: Self = Self(15);
    /// `APT_RUNWAY_3`.
    pub const APT_RUNWAY_3: Self = Self(16);
    /// `APT_RUNWAY_4`.
    pub const APT_RUNWAY_4: Self = Self(17);
    /// `APT_RUNWAY_END_FENCE_SE`.
    pub const APT_RUNWAY_END_FENCE_SE: Self = Self(18);
    /// `APT_BUILDING_2`.
    pub const APT_BUILDING_2: Self = Self(19);
    /// `APT_TOWER_FENCE_SW`.
    pub const APT_TOWER_FENCE_SW: Self = Self(20);
    /// `APT_ROUND_TERMINAL`.
    pub const APT_ROUND_TERMINAL: Self = Self(21);
    /// `APT_BUILDING_3`.
    pub const APT_BUILDING_3: Self = Self(22);
    /// `APT_BUILDING_1`.
    pub const APT_BUILDING_1: Self = Self(23);
    /// `APT_DEPOT_SE`.
    pub const APT_DEPOT_SE: Self = Self(24);
    /// `APT_STAND_1`.
    pub const APT_STAND_1: Self = Self(25);
    /// `APT_STAND_PIER_NE`.
    pub const APT_STAND_PIER_NE: Self = Self(26);
    /// `APT_PIER_NW_NE`.
    pub const APT_PIER_NW_NE: Self = Self(27);
    /// `APT_PIER`.
    pub const APT_PIER: Self = Self(28);
    /// `APT_EMPTY`.
    pub const APT_EMPTY: Self = Self(29);
    /// `APT_EMPTY_FENCE_NE`.
    pub const APT_EMPTY_FENCE_NE: Self = Self(30);
    /// `APT_RADAR_GRASS_FENCE_SW`.
    pub const APT_RADAR_GRASS_FENCE_SW: Self = Self(31);
    /// `APT_RADIO_TOWER_FENCE_NE`.
    pub const APT_RADIO_TOWER_FENCE_NE: Self = Self(32);
    /// `APT_SMALL_BUILDING_3`.
    pub const APT_SMALL_BUILDING_3: Self = Self(33);
    /// `APT_SMALL_BUILDING_2`.
    pub const APT_SMALL_BUILDING_2: Self = Self(34);
    /// `APT_SMALL_BUILDING_1`.
    pub const APT_SMALL_BUILDING_1: Self = Self(35);
    /// `APT_GRASS_FENCE_SW`.
    pub const APT_GRASS_FENCE_SW: Self = Self(36);
    /// `APT_GRASS_2`.
    pub const APT_GRASS_2: Self = Self(37);
    /// `APT_GRASS_1`.
    pub const APT_GRASS_1: Self = Self(38);
    /// `APT_GRASS_FENCE_NE_FLAG`.
    pub const APT_GRASS_FENCE_NE_FLAG: Self = Self(39);
    /// `APT_RUNWAY_SMALL_NEAR_END`.
    pub const APT_RUNWAY_SMALL_NEAR_END: Self = Self(40);
    /// `APT_RUNWAY_SMALL_MIDDLE`.
    pub const APT_RUNWAY_SMALL_MIDDLE: Self = Self(41);
    /// `APT_RUNWAY_SMALL_FAR_END`.
    pub const APT_RUNWAY_SMALL_FAR_END: Self = Self(42);
    /// `APT_SMALL_DEPOT_SE`.
    pub const APT_SMALL_DEPOT_SE: Self = Self(43);
    /// `APT_HELIPORT`.
    pub const APT_HELIPORT: Self = Self(44);
    /// `APT_RUNWAY_END`.
    pub const APT_RUNWAY_END: Self = Self(45);
    /// `APT_RUNWAY_5`.
    pub const APT_RUNWAY_5: Self = Self(46);
    /// `APT_TOWER`.
    pub const APT_TOWER: Self = Self(47);
    /// `APT_APRON_FENCE_NE`.
    pub const APT_APRON_FENCE_NE: Self = Self(48);
    /// `APT_RUNWAY_END_FENCE_NW`.
    pub const APT_RUNWAY_END_FENCE_NW: Self = Self(49);
    /// `APT_RUNWAY_FENCE_NW`.
    pub const APT_RUNWAY_FENCE_NW: Self = Self(50);
    /// `APT_RADAR_FENCE_SW`.
    pub const APT_RADAR_FENCE_SW: Self = Self(51);
    /// `APT_RADAR_FENCE_NE`.
    pub const APT_RADAR_FENCE_NE: Self = Self(52);
    /// `APT_HELIPAD_1`.
    pub const APT_HELIPAD_1: Self = Self(53);
    /// `APT_HELIPAD_2_FENCE_NW`.
    pub const APT_HELIPAD_2_FENCE_NW: Self = Self(54);
    /// `APT_HELIPAD_2`.
    pub const APT_HELIPAD_2: Self = Self(55);
    /// `APT_APRON_FENCE_NE_SW`.
    pub const APT_APRON_FENCE_NE_SW: Self = Self(56);
    /// `APT_RUNWAY_END_FENCE_NW_SW`.
    pub const APT_RUNWAY_END_FENCE_NW_SW: Self = Self(57);
    /// `APT_RUNWAY_END_FENCE_SE_SW`.
    pub const APT_RUNWAY_END_FENCE_SE_SW: Self = Self(58);
    /// `APT_RUNWAY_END_FENCE_NE_NW`.
    pub const APT_RUNWAY_END_FENCE_NE_NW: Self = Self(59);
    /// `APT_RUNWAY_END_FENCE_NE_SE`.
    pub const APT_RUNWAY_END_FENCE_NE_SE: Self = Self(60);
    /// `APT_HELIPAD_2_FENCE_NE_SE`.
    pub const APT_HELIPAD_2_FENCE_NE_SE: Self = Self(61);
    /// `APT_APRON_FENCE_SE_SW`.
    pub const APT_APRON_FENCE_SE_SW: Self = Self(62);
    /// `APT_LOW_BUILDING_FENCE_N`.
    pub const APT_LOW_BUILDING_FENCE_N: Self = Self(63);
    /// `APT_LOW_BUILDING_FENCE_NW`.
    pub const APT_LOW_BUILDING_FENCE_NW: Self = Self(64);
    /// `APT_APRON_FENCE_SE`.
    pub const APT_APRON_FENCE_SE: Self = Self(65);
    /// `APT_HELIPAD_3_FENCE_SE_SW`.
    pub const APT_HELIPAD_3_FENCE_SE_SW: Self = Self(66);
    /// `APT_HELIPAD_3_FENCE_NW_SW`.
    pub const APT_HELIPAD_3_FENCE_NW_SW: Self = Self(67);
    /// `APT_HELIPAD_3_FENCE_NW`.
    pub const APT_HELIPAD_3_FENCE_NW: Self = Self(68);
    /// `APT_LOW_BUILDING`.
    pub const APT_LOW_BUILDING: Self = Self(69);
    /// `APT_APRON_FENCE_NE_SE`.
    pub const APT_APRON_FENCE_NE_SE: Self = Self(70);
    /// `APT_APRON_HALF_EAST`.
    pub const APT_APRON_HALF_EAST: Self = Self(71);
    /// `APT_APRON_HALF_WEST`.
    pub const APT_APRON_HALF_WEST: Self = Self(72);
    /// `APT_GRASS_FENCE_NE_FLAG_2`.
    pub const APT_GRASS_FENCE_NE_FLAG_2: Self = Self(73);
}
