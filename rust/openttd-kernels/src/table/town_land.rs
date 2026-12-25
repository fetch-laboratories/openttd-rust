/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/town_land.h`: the specifications of the original houses. The sprite tables of
//! `town_land.h` stay with the C++ drawing.

use crate::cargo_type::{CargoLabel, CargoType};
use crate::house::{
    BuildingFlag, BuildingFlags, HOUSE_NO_CLASS, HOUSE_NUM_ACCEPTS, HOUSE_ORIGINAL_NUM_ACCEPTS,
    HouseSpec, HouseZone, HouseZones, INVALID_HOUSE_ID, NEW_HOUSE_OFFSET,
};
use crate::industrytype::SubstituteProps;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_TOWN_BUILDING_NAME_CHURCH_1, STR_TOWN_BUILDING_NAME_CINEMA_1,
    STR_TOWN_BUILDING_NAME_COTTAGES_1, STR_TOWN_BUILDING_NAME_FLATS_1,
    STR_TOWN_BUILDING_NAME_FOUNTAIN_1, STR_TOWN_BUILDING_NAME_HOTEL_1,
    STR_TOWN_BUILDING_NAME_HOUSES_1, STR_TOWN_BUILDING_NAME_HOUSES_2,
    STR_TOWN_BUILDING_NAME_IGLOO_1, STR_TOWN_BUILDING_NAME_LARGE_OFFICE_BLOCK_1,
    STR_TOWN_BUILDING_NAME_MODERN_OFFICE_BUILDING_1, STR_TOWN_BUILDING_NAME_OFFICE_BLOCK_1,
    STR_TOWN_BUILDING_NAME_OFFICE_BLOCK_2, STR_TOWN_BUILDING_NAME_OFFICE_BLOCK_3,
    STR_TOWN_BUILDING_NAME_OFFICES_1, STR_TOWN_BUILDING_NAME_OLD_HOUSES_1,
    STR_TOWN_BUILDING_NAME_PARK_1, STR_TOWN_BUILDING_NAME_PIGGY_BANK_1,
    STR_TOWN_BUILDING_NAME_SHOPPING_MALL_1, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,
    STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_2, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_3,
    STR_TOWN_BUILDING_NAME_SMALL_BLOCK_OF_FLATS_1, STR_TOWN_BUILDING_NAME_STADIUM_1,
    STR_TOWN_BUILDING_NAME_STADIUM_2, STR_TOWN_BUILDING_NAME_STATUE_1,
    STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_2,
    STR_TOWN_BUILDING_NAME_TEAPOT_HOUSE_1, STR_TOWN_BUILDING_NAME_TEPEES_1,
    STR_TOWN_BUILDING_NAME_THEATER_1, STR_TOWN_BUILDING_NAME_TOWN_HOUSES_1,
    STR_TOWN_BUILDING_NAME_WAREHOUSE_1,
};
use crate::timer_game_calendar::{CalendarTime, CalendarYear};

/// A row of `_original_house_specs`: the members of [`HouseSpec`] that the macro `MS` sets from
/// its parameters.
pub(crate) struct OriginalHouseSpec {
    min_year: CalendarYear,
    max_year: CalendarYear,
    population: u8,
    removal_cost: u8,
    building_name: StringID,
    remove_rating_decrease: u16,
    mail_generation: u8,
    cargo_acceptance: [u8; HOUSE_ORIGINAL_NUM_ACCEPTS as usize],
    building_flags: BuildingFlags,
    building_availability: HouseZones,
    accepts_cargo_label: [CargoLabel; HOUSE_ORIGINAL_NUM_ACCEPTS as usize],
}

impl OriginalHouseSpec {
    /// The row's `HouseSpec`.
    pub(crate) fn spec(&self) -> HouseSpec {
        let mut cargo_acceptance = [0; HOUSE_NUM_ACCEPTS as usize];
        cargo_acceptance[..self.cargo_acceptance.len()].copy_from_slice(&self.cargo_acceptance);
        HouseSpec {
            min_year: self.min_year,
            max_year: self.max_year,
            population: self.population,
            removal_cost: self.removal_cost,
            building_name: self.building_name,
            remove_rating_decrease: self.remove_rating_decrease,
            mail_generation: self.mail_generation,
            cargo_acceptance,
            accepts_cargo: [CargoType::INVALID_CARGO; HOUSE_NUM_ACCEPTS as usize],
            building_flags: self.building_flags,
            building_availability: self.building_availability,
            enabled: true,
            grf_prop: SubstituteProps::new(INVALID_HOUSE_ID),
            probability: 16,
            class_id: HOUSE_NO_CLASS,
            accepts_cargo_label: self.accepts_cargo_label,
            ..HouseSpec::EMPTY
        }
    }
}

/// Describes the data that defines each house in the game.
/// `mnd` introduction year of the house, `mxd` last year it can be built, `p` population,
/// `rc` cost multiplier for removing it, `bn` building name, `rr` rating decrease if removed,
/// `mg` mail generation multiplier, `ca1`..`ca3` acceptance for 1st to 3rd `CargoType`,
/// `bf` building flags (size, stadium etc...), `ba` building availability (zone, climate...),
/// `cg1`..`cg3` 1st to 3rd `CargoType` available.
macro_rules! MS {
    ($mnd:literal, $mxd:expr, $p:literal, $rc:literal, $bn:ident, $rr:literal, $mg:literal,
     $ca1:literal, $ca2:literal, $ca3:literal, [$($bf:ident),*], [$($ba:ident),*],
     $cg1:ident, $cg2:ident, $cg3:ident) => {
        OriginalHouseSpec {
            min_year: CalendarYear::from_base($mnd),
            max_year: CalendarYear::from_base($mxd),
            population: $p,
            removal_cost: $rc,
            building_name: $bn,
            remove_rating_decrease: $rr,
            mail_generation: $mg,
            cargo_acceptance: [$ca1, $ca2, $ca3],
            building_flags: BuildingFlags::from_base(0)
                $(.with(BuildingFlags::from_element(BuildingFlag::$bf)))*,
            building_availability: HouseZones::from_base(0)
                $(.with(HouseZones::from_element(HouseZone::$ba)))*,
            accepts_cargo_label: [CargoLabel::$cg1, CargoLabel::$cg2, CargoLabel::$cg3],
        }
    };
}

const MAX_YEAR: i32 = CalendarTime::MAX_YEAR.base();

/// `_original_house_specs`: house specifications from original data.
#[rustfmt::skip]
pub(crate) static ORIGINAL_HOUSE_SPECS: [OriginalHouseSpec; NEW_HOUSE_OFFSET as usize] = [
    /*                                                                             remove_rating_decrease
     *                                                                             |     mail_generation
     *                                                                             |     |    1st CargoType acceptance
     *                                                                             |     |    |   2nd CargoType acceptance
     *                                                                             |     |    |   |   3th CargoType acceptance
     *  min_year                                                                   |     |    |   |   |
     *  |     MAX_YEAR                                                             |     |    |   |   |
     *  |     |         population                                                 |     |    |   |   |
     *  |     |         |    removal_cost                                          |     |    |   |   |
     *  |     |         |    |    building_name                                    |     |    |   |   |
     * +-building_flags
     * +-building_availability
     * +-cargo type accepted
     */
    MS!(1963, MAX_YEAR, 187, 150, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      140,  70,  8,  3,  4,
        [Size1x1],
        [ClimateTemperate, TownCentre],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 00
    MS!(1957, MAX_YEAR,  85, 140, STR_TOWN_BUILDING_NAME_OFFICE_BLOCK_1,           130,  55,  8,  3,  4,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 01
    MS!(1968, MAX_YEAR,  40, 100, STR_TOWN_BUILDING_NAME_SMALL_BLOCK_OF_FLATS_1,    90,  20,  8,  3,  1,
        [Size1x1],
        [ClimateTemperate, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 02
    MS!(   0, MAX_YEAR,   5,  90, STR_TOWN_BUILDING_NAME_CHURCH_1,                 230,   2,  2,  0,  0,
        [IsChurch, Size1x1],
        [ClimateTemperate, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 03
    MS!(1975, MAX_YEAR, 220, 160, STR_TOWN_BUILDING_NAME_LARGE_OFFICE_BLOCK_1,     160,  85, 10,  4,  6,
        [IsAnimated, Size1x1],
        [ClimateTemperate, ClimateSubarcticBelowSnow, ClimateSubtropic, TownCentre],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 04
    MS!(1975, MAX_YEAR, 220, 160, STR_TOWN_BUILDING_NAME_LARGE_OFFICE_BLOCK_1,     160,  85, 10,  4,  6,
        [IsAnimated, Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 05
    MS!(   0, MAX_YEAR,  30,  80, STR_TOWN_BUILDING_NAME_TOWN_HOUSES_1,             80,  12,  4,  1,  0,
        [Size1x1],
        [ClimateTemperate, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 06
    MS!(1959, MAX_YEAR, 140, 180, STR_TOWN_BUILDING_NAME_HOTEL_1,                  150,  22,  6,  1,  2,
        [Size1x2],
        [ClimateTemperate, TownCentre, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 07
    MS!(1959, MAX_YEAR,   0, 180, STR_TOWN_BUILDING_NAME_HOTEL_1,                  150,  22,  6,  1,  2,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 08
    MS!(1945, MAX_YEAR,   0,  65, STR_TOWN_BUILDING_NAME_STATUE_1,                  40,   0,  2,  0,  0,
        [Size1x1],
        [ClimateTemperate, ClimateSubarcticBelowSnow, ClimateSubtropic, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 09
    MS!(1945, MAX_YEAR,   0,  65, STR_TOWN_BUILDING_NAME_FOUNTAIN_1,                40,   0,  2,  0,  0,
        [Size1x1],
        [ClimateTemperate, ClimateSubarcticBelowSnow, ClimateSubtropic, TownCentre],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 0A
    MS!(   0, MAX_YEAR,   0,  60, STR_TOWN_BUILDING_NAME_PARK_1,                    75,   0,  2,  0,  0,
        [Size1x1],
        [ClimateTemperate, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 0B
    MS!(1935, MAX_YEAR,   0,  60, STR_TOWN_BUILDING_NAME_PARK_1,                    75,   0,  2,  0,  0,
        [Size1x1],
        [ClimateTemperate, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 0C
    MS!(1951, MAX_YEAR, 150, 130, STR_TOWN_BUILDING_NAME_OFFICE_BLOCK_2,           110,  65,  8,  2,  4,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 0D
    MS!(1930,     1960,  95, 110, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      100,  48,  6,  2,  3,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 0E
    MS!(1930,     1960,  95, 105, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      100,  48,  6,  2,  3,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 0F
    MS!(1930,     1960,  95, 107, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      100,  48,  6,  2,  3,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 10
    MS!(1977, MAX_YEAR, 130, 200, STR_TOWN_BUILDING_NAME_MODERN_OFFICE_BUILDING_1, 150,  50, 10,  3,  6,
        [Size1x1],
        [ClimateTemperate, ClimateSubarcticBelowSnow, ClimateSubtropic, TownCentre],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 11
    MS!(1983, MAX_YEAR,   6, 145, STR_TOWN_BUILDING_NAME_WAREHOUSE_1,              110,  10,  6,  3,  8,
        [Size1x1],
        [ClimateTemperate, TownCentre],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 12
    MS!(1985, MAX_YEAR, 110, 155, STR_TOWN_BUILDING_NAME_OFFICE_BLOCK_3,           110,  55,  6,  2,  6,
        [Size1x1],
        [ClimateTemperate, TownCentre],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 13
    MS!(   0, MAX_YEAR,  65, 250, STR_TOWN_BUILDING_NAME_STADIUM_1,                300,   5,  4,  0,  0,
        [IsStadium, Size2x2],
        [ClimateTemperate, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 14
    MS!(   0, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_STADIUM_1,                300,   5,  4,  0,  0,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 15
    MS!(   0, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_STADIUM_1,                300,   5,  4,  0,  0,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 16
    MS!(   0, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_STADIUM_1,                300,   5,  4,  0,  0,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 17
    MS!(   0,     1951,  15,  70, STR_TOWN_BUILDING_NAME_OLD_HOUSES_1,              75,   6,  3,  1,  0,
        [Size1x1],
        [ClimateTemperate, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 18
    MS!(   0,     1952,  12,  75, STR_TOWN_BUILDING_NAME_COTTAGES_1,                75,   7,  3,  1,  0,
        [Size1x1],
        [ClimateTemperate, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 19
    MS!(1931, MAX_YEAR,  13,  71, STR_TOWN_BUILDING_NAME_HOUSES_1,                  75,   8,  3,  1,  0,
        [Size1x1],
        [ClimateTemperate, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 1A
    MS!(1935, MAX_YEAR, 100, 135, STR_TOWN_BUILDING_NAME_FLATS_1,                  100,  35,  7,  2,  2,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 1B
    MS!(1963, MAX_YEAR, 170, 145, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_2,      170,  50,  8,  3,  3,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 1C
    MS!(   0,     1955, 100, 132, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_2,      135,  40,  6,  2,  3,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 1D
    MS!(1973, MAX_YEAR, 180, 155, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_3,      180,  64,  8,  3,  3,
        [Size1x1],
        [ClimateTemperate, ClimateSubtropic, TownCentre, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 1E
    MS!(   0, MAX_YEAR,  35, 220, STR_TOWN_BUILDING_NAME_THEATER_1,                230,  23,  8,  2,  2,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 1F
    MS!(1958, MAX_YEAR,  65, 250, STR_TOWN_BUILDING_NAME_STADIUM_2,                300,   5,  4,  0,  0,
        [IsStadium, Size2x2],
        [ClimateTemperate, ClimateSubarcticBelowSnow, ClimateSubtropic, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 20
    MS!(1958, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_STADIUM_2,                300,   5,  4,  0,  0,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 21
    MS!(1958, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_STADIUM_2,                300,   5,  4,  0,  0,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 22
    MS!(1958, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_STADIUM_2,                300,   5,  4,  0,  0,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 23
    MS!(2000, MAX_YEAR, 140, 170, STR_TOWN_BUILDING_NAME_OFFICES_1,                250,  65,  8,  3,  2,
        [Size1x1],
        [ClimateTemperate, ClimateSubarcticBelowSnow, ClimateSubtropic, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 24
    MS!(   0,     1960,  15,  70, STR_TOWN_BUILDING_NAME_HOUSES_2,                  75,   6,  3,  1,  1,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 25
    MS!(   0,     1960,  15,  70, STR_TOWN_BUILDING_NAME_HOUSES_2,                  75,   6,  3,  1,  1,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 26
    MS!(1945, MAX_YEAR,  35, 210, STR_TOWN_BUILDING_NAME_CINEMA_1,                 230,  23,  8,  2,  2,
        [Size1x1],
        [ClimateTemperate, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 27
    MS!(1983, MAX_YEAR, 180, 250, STR_TOWN_BUILDING_NAME_SHOPPING_MALL_1,          300,   5,  8,  2,  3,
        [Size2x2],
        [ClimateTemperate, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 28
    MS!(1983, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_SHOPPING_MALL_1,          300,   5,  8,  2,  3,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 29
    MS!(1983, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_SHOPPING_MALL_1,          300,   5,  8,  2,  3,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 2A
    MS!(1983, MAX_YEAR,   0, 250, STR_TOWN_BUILDING_NAME_SHOPPING_MALL_1,          300,   5,  8,  2,  3,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 2B
    MS!(   0, MAX_YEAR,  80, 100, STR_TOWN_BUILDING_NAME_FLATS_1,                   90,  20,  5,  2,  2,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 2C
    MS!(   0, MAX_YEAR,  80, 100, STR_TOWN_BUILDING_NAME_FLATS_1,                   90,  20,  5,  2,  2,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 2D
    MS!(   0, MAX_YEAR,  16,  70, STR_TOWN_BUILDING_NAME_HOUSES_2,                  70,   6,  3,  1,  2,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 2E
    MS!(   0, MAX_YEAR,  16,  70, STR_TOWN_BUILDING_NAME_HOUSES_2,                  70,   6,  3,  1,  2,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 2F
    MS!(   0,     1963,  14,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  70,   6,  3,  1,  2,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 30
    MS!(   0,     1963,  14,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  70,   6,  3,  1,  2,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 31
    MS!(1966, MAX_YEAR, 135, 150, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      120,  60,  8,  3,  4,
        [Size1x1],
        [ClimateSubarcticBelowSnow, ClimateSubtropic, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 32
    MS!(1966, MAX_YEAR, 135, 150, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      120,  60,  8,  3,  4,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 33
    MS!(1970, MAX_YEAR, 170, 170, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      130,  70,  9,  3,  4,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 34
    MS!(1970, MAX_YEAR, 170, 170, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      130,  70,  9,  3,  4,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 35
    MS!(1974, MAX_YEAR, 210, 200, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      140,  80, 10,  3,  5,
        [Size1x1],
        [ClimateSubarcticBelowSnow, ClimateSubtropic, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 36
    MS!(1974, MAX_YEAR, 210, 200, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      140,  80, 10,  3,  5,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 37
    MS!(   0, MAX_YEAR,  10,  60, STR_TOWN_BUILDING_NAME_HOUSES_2,                  60,   5,  2,  1,  1,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 38
    MS!(   0, MAX_YEAR,  10,  60, STR_TOWN_BUILDING_NAME_HOUSES_2,                  60,   5,  2,  1,  1,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 39
    MS!(   0, MAX_YEAR,  25, 100, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,       80,  20,  3,  1,  1,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 3A
    MS!(   0, MAX_YEAR,  25, 100, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,       80,  20,  3,  1,  1,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 3B
    MS!(   0, MAX_YEAR,   6,  85, STR_TOWN_BUILDING_NAME_CHURCH_1,                 230,   2,  2,  0,  0,
        [IsChurch, Size1x1],
        [ClimateSubarcticBelowSnow, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 3C
    MS!(   0, MAX_YEAR,   6,  85, STR_TOWN_BUILDING_NAME_CHURCH_1,                 230,   2,  2,  0,  0,
        [IsChurch, Size1x1],
        [ClimateSubarcticAboveSnow, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 3D
    MS!(   0, MAX_YEAR,  17,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  80,   7,  3,  1,  1,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 3E
    MS!(   0, MAX_YEAR,  17,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  80,   7,  3,  1,  1,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 3F
    MS!(   0,     1960,  90, 140, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      110,  45,  6,  2,  3,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 40
    MS!(   0,     1960,  90, 140, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      110,  45,  6,  2,  3,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 41
    MS!(1972, MAX_YEAR, 140, 160, STR_TOWN_BUILDING_NAME_HOTEL_1,                  160,  25,  6,  1,  3,
        [Size1x2],
        [ClimateSubarcticBelowSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 42
    MS!(1972, MAX_YEAR,   0, 160, STR_TOWN_BUILDING_NAME_HOTEL_1,                  160,  25,  6,  1,  2,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 43
    MS!(1972, MAX_YEAR, 140, 160, STR_TOWN_BUILDING_NAME_HOTEL_1,                  160,  25,  6,  1,  3,
        [Size1x2],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 44
    MS!(1972, MAX_YEAR,   0, 160, STR_TOWN_BUILDING_NAME_HOTEL_1,                  160,  25,  6,  1,  2,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 45
    MS!(1963, MAX_YEAR, 105, 130, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      105,  50,  7,  2,  3,
        [Size1x1],
        [ClimateSubarcticBelowSnow, ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 46
    MS!(1963, MAX_YEAR, 105, 130, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      105,  50,  7,  2,  3,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 47
    MS!(1978, MAX_YEAR, 190, 190, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      135,  75,  9,  3,  4,
        [Size1x1],
        [ClimateSubarcticBelowSnow, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 48
    MS!(1978, MAX_YEAR, 190, 190, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      135,  75,  9,  3,  4,
        [Size1x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 49
    MS!(1967, MAX_YEAR, 250, 140, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      200,  60,  7,  2,  2,
        [Size2x1],
        [ClimateSubarcticBelowSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 4A
    MS!(1967, MAX_YEAR,   0, 140, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      200,  60,  7,  2,  2,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 4B
    MS!(1967, MAX_YEAR, 250, 140, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      200,  60,  7,  2,  2,
        [Size2x1],
        [ClimateSubarcticAboveSnow, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 4C
    MS!(1967, MAX_YEAR,   0, 140, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      200,  60,  7,  2,  2,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 4D
    MS!(   0, MAX_YEAR,  16,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  80,   6,  3,  1,  2,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 4E
    MS!(   0, MAX_YEAR,  16,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  80,   6,  3,  1,  2,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 4F
    MS!(   0, MAX_YEAR,  16,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  80,   5,  3,  1,  2,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 50
    MS!(   0, MAX_YEAR,   7,  30, STR_TOWN_BUILDING_NAME_HOUSES_2,                  30,   4,  3,  1,  1,
        [Size1x1],
        [ClimateSubtropic, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 51
    MS!(   0, MAX_YEAR,  45, 130, STR_TOWN_BUILDING_NAME_FLATS_1,                   95,  15,  6,  2,  1,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 52
    MS!(   0, MAX_YEAR,   8,  90, STR_TOWN_BUILDING_NAME_CHURCH_1,                 200,   3,  2,  0,  0,
        [IsChurch, Size1x1],
        [ClimateSubtropic, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 53
    MS!(   0, MAX_YEAR,  18,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  80,   7,  3,  1,  2,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt],
        CT_PASSENGERS, CT_MAIL, CT_FOOD), // 54
    MS!(1973, MAX_YEAR,  90, 110, STR_TOWN_BUILDING_NAME_FLATS_1,                   95,  24,  6,  2,  1,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 55
    MS!(1962, MAX_YEAR, 120, 120, STR_TOWN_BUILDING_NAME_FLATS_1,                   95,  25,  6,  2,  1,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 56
    MS!(1984, MAX_YEAR, 250, 190, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      140,  80,  8,  3,  4,
        [Size2x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 57
    MS!(1984, MAX_YEAR,   0, 190, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      140,  80,  8,  3,  4,
        [],
        [ClimateSubtropic],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 58
    MS!(   0, MAX_YEAR,  80, 110, STR_TOWN_BUILDING_NAME_FLATS_1,                   95,  23,  6,  2,  1,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 59
    MS!(1993, MAX_YEAR, 180, 180, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      150,  90,  8,  3,  4,
        [Size1x1],
        [ClimateSubtropic, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_GOODS), // 5A
    MS!(   0, MAX_YEAR,   8,  90, STR_TOWN_BUILDING_NAME_CHURCH_1,                 200,   3,  2,  0,  0,
        [IsChurch, Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 5B
    MS!(   0, MAX_YEAR,  18,  90, STR_TOWN_BUILDING_NAME_HOUSES_2,                  90,   5,  6,  2,  2,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 5C
    MS!(   0, MAX_YEAR,   7,  70, STR_TOWN_BUILDING_NAME_HOUSES_2,                  50,   3,  3,  1,  1,
        [Size1x1],
        [ClimateToyland, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 5D
    MS!(   0, MAX_YEAR,  15,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  75,   6,  3,  1,  2,
        [Size1x1],
        [ClimateToyland, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 5E
    MS!(   0, MAX_YEAR,  17,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  75,   6,  3,  1,  2,
        [Size1x1],
        [ClimateToyland, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 5F
    MS!(   0, MAX_YEAR,  19,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  75,   6,  3,  1,  2,
        [Size1x1],
        [ClimateToyland, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 60
    MS!(   0, MAX_YEAR,  21,  80, STR_TOWN_BUILDING_NAME_HOUSES_2,                  75,   6,  3,  1,  2,
        [Size1x1],
        [ClimateToyland, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 61
    MS!(   0, MAX_YEAR,  75, 160, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      130,  20,  8,  4,  2,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 62
    MS!(   0, MAX_YEAR,  35,  90, STR_TOWN_BUILDING_NAME_HOUSES_2,                  80,   9,  4,  1,  2,
        [Size1x2],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 63
    MS!(   0, MAX_YEAR,   0,  90, STR_TOWN_BUILDING_NAME_HOUSES_2,                  80,   0,  4,  1,  2,
        [],
        [],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 64
    MS!(   0, MAX_YEAR,  85, 150, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      130,  18,  8,  4,  2,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 65
    MS!(   0, MAX_YEAR,  11,  60, STR_TOWN_BUILDING_NAME_IGLOO_1,                   45,   3,  3,  1,  1,
        [Size1x1],
        [ClimateToyland, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 66
    MS!(   0, MAX_YEAR,  10,  60, STR_TOWN_BUILDING_NAME_TEPEES_1,                  45,   3,  3,  1,  1,
        [Size1x1],
        [ClimateToyland, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 67
    MS!(   0, MAX_YEAR,  67, 140, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      130,  22,  8,  4,  4,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_FIZZY_DRINKS), // 68
    MS!(   0, MAX_YEAR,  86, 145, STR_TOWN_BUILDING_NAME_SHOPS_AND_OFFICES_1,      130,  23,  8,  4,  4,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_FIZZY_DRINKS), // 69
    MS!(   0, MAX_YEAR,  95, 165, STR_TOWN_BUILDING_NAME_TALL_OFFICE_BLOCK_1,      130,  28,  8,  4,  2,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 6A
    MS!(   0, MAX_YEAR,  30,  90, STR_TOWN_BUILDING_NAME_STATUE_1,                  70,  10,  4,  1,  2,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 6B
    MS!(   0, MAX_YEAR,  25,  75, STR_TOWN_BUILDING_NAME_TEAPOT_HOUSE_1,            65,   8,  3,  1,  2,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_CANDY), // 6C
    MS!(   0, MAX_YEAR,  18,  85, STR_TOWN_BUILDING_NAME_PIGGY_BANK_1,              95,   7,  3,  2,  4,
        [Size1x1],
        [ClimateToyland, TownCentre, TownInnerSuburb, TownOuterSuburb, TownOutskirt, TownEdge],
        CT_PASSENGERS, CT_MAIL, CT_FIZZY_DRINKS), // 6D
];
