/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/build_industry.h`: tables with default industry layouts and behaviours.

use crate::cargo_type::CargoType;
use crate::industry_type::{
    INDUSTRY_NUM_INPUTS, INDUSTRY_NUM_OUTPUTS, INDUSTRY_ORIGINAL_NUM_INPUTS,
    INDUSTRY_ORIGINAL_NUM_OUTPUTS, IndustryGfx, IndustryType,
};
use crate::industrytype::{
    AnimationInfo, CheckProc, EMPTY_INDUSTRY, INDUSTRYLIFE_BLACK_HOLE, IndustryBehaviour,
    IndustryBehaviours, IndustryLifeType, IndustryLifeTypes, IndustrySpec, IndustryTileSpec,
    LayoutTile, NativeVec, SubstituteProps,
};
use crate::landscape_type::{LandscapeType, LandscapeTypes, NUM_LANDSCAPE};
use crate::map_type::TileIndexDiffC;
use crate::newgrf::{CargoLabelChoice, cargo_label};
use crate::newgrf_animation_type::AnimationStatus;
use crate::slope_type::Slope;
use crate::sound_type::SoundFx;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_INDUSTRY_NAME_BANK, STR_INDUSTRY_NAME_BANK_TROPIC_ARCTIC, STR_INDUSTRY_NAME_BATTERY_FARM,
    STR_INDUSTRY_NAME_BUBBLE_GENERATOR, STR_INDUSTRY_NAME_CANDY_FACTORY,
    STR_INDUSTRY_NAME_COAL_MINE, STR_INDUSTRY_NAME_COLA_WELLS, STR_INDUSTRY_NAME_COPPER_ORE_MINE,
    STR_INDUSTRY_NAME_COTTON_CANDY_FOREST, STR_INDUSTRY_NAME_DIAMOND_MINE,
    STR_INDUSTRY_NAME_FACTORY, STR_INDUSTRY_NAME_FACTORY_2, STR_INDUSTRY_NAME_FARM,
    STR_INDUSTRY_NAME_FARM_2, STR_INDUSTRY_NAME_FIZZY_DRINK_FACTORY,
    STR_INDUSTRY_NAME_FOOD_PROCESSING_PLANT, STR_INDUSTRY_NAME_FOREST,
    STR_INDUSTRY_NAME_FRUIT_PLANTATION, STR_INDUSTRY_NAME_GOLD_MINE,
    STR_INDUSTRY_NAME_IRON_ORE_MINE, STR_INDUSTRY_NAME_LUMBER_MILL, STR_INDUSTRY_NAME_OIL_REFINERY,
    STR_INDUSTRY_NAME_OIL_RIG, STR_INDUSTRY_NAME_OIL_WELLS, STR_INDUSTRY_NAME_PAPER_MILL,
    STR_INDUSTRY_NAME_PLASTIC_FOUNTAINS, STR_INDUSTRY_NAME_POWER_STATION,
    STR_INDUSTRY_NAME_PRINTING_WORKS, STR_INDUSTRY_NAME_RUBBER_PLANTATION,
    STR_INDUSTRY_NAME_SAWMILL, STR_INDUSTRY_NAME_STEEL_MILL, STR_INDUSTRY_NAME_SUGAR_MINE,
    STR_INDUSTRY_NAME_TOFFEE_QUARRY, STR_INDUSTRY_NAME_TOY_FACTORY, STR_INDUSTRY_NAME_TOY_SHOP,
    STR_INDUSTRY_NAME_WATER_SUPPLY, STR_INDUSTRY_NAME_WATER_TOWER,
    STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_CLOSURE_LACK_OF_TREES,
    STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_CONSTRUCTION,
    STR_NEWS_INDUSTRY_PLANTED, STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM,
    STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_COAL,
    STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
    STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_OIL, STR_UNDEFINED,
};

/// The layouts of an industry.
type Layouts = &'static [&'static [LayoutTile]];

/// Definition of the layouts of each industry: every tile is the parameters `(x, y, m)` of the
/// macro `MK`, its offsets x and y and its index.
macro_rules! layouts {
    ($($(#[$doc:meta])* $table:ident = [$([$(($x:literal, $y:literal, $m:literal)),*],)*];)*) => {
        $($(#[$doc])* static $table: Layouts = &[$(&[$(LayoutTile {
            ti: TileIndexDiffC { x: $x, y: $y },
            gfx: $m,
        }),*]),*];)*
    };
}

layouts! {
    /// `_tile_table_coal_mine`.
    TILE_TABLE_COAL_MINE = [
        [(1, 1, 0), (1, 2, 2), (0, 0, 5), (1, 0, 6), (2, 0, 3), (2, 2, 3)],
        [(1, 1, 0), (1, 2, 2), (2, 0, 0), (2, 1, 2), (1, 0, 3), (0, 0, 3), (0, 1, 4), (0, 2, 4),
         (2, 2, 4)],
        [(0, 0, 0), (0, 1, 2), (0, 2, 5), (1, 0, 3), (1, 1, 3), (1, 2, 6)],
        [(0, 1, 0), (0, 2, 2), (0, 3, 4), (1, 0, 5), (1, 1, 0), (1, 2, 2), (1, 3, 3), (2, 0, 6),
         (2, 1, 4), (2, 2, 3)],
    ];
    /// `_tile_table_power_station`.
    TILE_TABLE_POWER_STATION = [
        [(0, 0, 7), (0, 1, 9), (1, 0, 7), (1, 1, 8), (2, 0, 7), (2, 1, 8), (3, 0, 10), (3, 1, 10)],
        [(0, 1, 7), (0, 2, 7), (1, 0, 8), (1, 1, 8), (1, 2, 7), (2, 0, 9), (2, 1, 10), (2, 2, 9)],
        [(0, 0, 7), (0, 1, 7), (1, 0, 9), (1, 1, 8), (2, 0, 10), (2, 1, 9)],
    ];
    /// `_tile_table_sawmill`.
    TILE_TABLE_SAWMILL = [
        [(1, 0, 14), (1, 1, 12), (1, 2, 11), (2, 0, 14), (2, 1, 13), (0, 0, 15), (0, 1, 15),
         (0, 2, 12)],
        [(0, 0, 15), (0, 1, 11), (0, 2, 14), (1, 0, 15), (1, 1, 13), (1, 2, 12), (2, 0, 11),
         (2, 1, 13)],
    ];
    /// `_tile_table_forest`.
    TILE_TABLE_FOREST = [
        [(0, 0, 16), (0, 1, 16), (0, 2, 16), (0, 3, 16), (1, 0, 16), (1, 1, 16), (1, 2, 16),
         (1, 3, 16), (2, 0, 16), (2, 1, 16), (2, 2, 16), (2, 3, 16), (3, 0, 16), (3, 1, 16),
         (3, 2, 16), (3, 3, 16), (1, 4, 16), (2, 4, 16)],
        [(0, 0, 16), (1, 0, 16), (2, 0, 16), (3, 0, 16), (4, 0, 16), (0, 1, 16), (1, 1, 16),
         (2, 1, 16), (3, 1, 16), (4, 1, 16), (0, 2, 16), (1, 2, 16), (2, 2, 16), (3, 2, 16),
         (4, 2, 16), (0, 3, 16), (1, 3, 16), (2, 3, 16), (3, 3, 16), (4, 3, 16), (1, 4, 16),
         (2, 4, 16), (3, 4, 16)],
    ];
    /// `_tile_table_oil_refinery`.
    TILE_TABLE_OIL_REFINERY = [
        [(0, 0, 20), (0, 1, 21), (0, 2, 22), (0, 3, 21), (1, 0, 20), (1, 1, 19), (1, 2, 22),
         (1, 3, 20), (2, 1, 18), (2, 2, 18), (2, 3, 18), (3, 2, 18), (3, 3, 18), (2, 0, 23),
         (3, 1, 23)],
        [(0, 0, 18), (0, 1, 18), (0, 2, 21), (0, 3, 22), (0, 4, 20), (1, 0, 18), (1, 1, 18),
         (1, 2, 19), (1, 3, 20), (2, 0, 18), (2, 1, 18), (2, 2, 19), (2, 3, 22), (1, 4, 23),
         (2, 4, 23)],
    ];
    /// `_tile_table_oil_rig`.
    TILE_TABLE_OIL_RIG = [
        [(0, 0, 24), (0, 1, 24), (0, 2, 25), (1, 0, 26), (1, 1, 27), (1, 2, 28), (-4, -4, 255),
         (-4, -3, 255), (-4, -2, 255), (-4, -1, 255), (-4, 0, 255), (-4, 1, 255), (-4, 2, 255),
         (-4, 3, 255), (-4, 4, 255), (-4, 5, 255), (-4, 6, 255), (-3, 6, 255), (-2, 6, 255),
         (-1, 6, 255), (0, 6, 255), (1, 6, 255), (2, 6, 255), (3, 6, 255), (4, 6, 255),
         (5, 6, 255), (5, 5, 255), (5, 4, 255), (5, 3, 255), (5, 2, 255), (5, 1, 255), (5, 0, 255),
         (5, -1, 255), (5, -2, 255), (5, -3, 255), (5, -4, 255), (4, -4, 255), (3, -4, 255),
         (2, -4, 255), (1, -4, 255), (0, -4, 255), (-1, -4, 255), (-2, -4, 255), (-3, -4, 255),
         (2, 0, 255), (2, -1, 255), (1, -1, 255), (0, -1, 255), (-1, -1, 255), (-1, 0, 255),
         (-1, 1, 255), (-1, 2, 255), (-1, 3, 255), (0, 3, 255), (1, 3, 255), (2, 3, 255),
         (2, 2, 255), (2, 1, 255)],
    ];
    /// `_tile_table_factory`.
    TILE_TABLE_FACTORY = [
        [(0, 0, 39), (0, 1, 40), (1, 0, 41), (1, 1, 42), (0, 2, 39), (0, 3, 40), (1, 2, 41),
         (1, 3, 42), (2, 1, 39), (2, 2, 40), (3, 1, 41), (3, 2, 42)],
        [(0, 0, 39), (0, 1, 40), (1, 0, 41), (1, 1, 42), (2, 0, 39), (2, 1, 40), (3, 0, 41),
         (3, 1, 42), (1, 2, 39), (1, 3, 40), (2, 2, 41), (2, 3, 42)],
    ];
    /// `_tile_table_printing_works`.
    TILE_TABLE_PRINTING_WORKS = [
        [(0, 0, 43), (0, 1, 44), (1, 0, 45), (1, 1, 46), (0, 2, 43), (0, 3, 44), (1, 2, 45),
         (1, 3, 46), (2, 1, 43), (2, 2, 44), (3, 1, 45), (3, 2, 46)],
        [(0, 0, 43), (0, 1, 44), (1, 0, 45), (1, 1, 46), (2, 0, 43), (2, 1, 44), (3, 0, 45),
         (3, 1, 46), (1, 2, 43), (1, 3, 44), (2, 2, 45), (2, 3, 46)],
    ];
    /// `_tile_table_steel_mill`.
    TILE_TABLE_STEEL_MILL = [
        [(2, 1, 52), (2, 2, 53), (3, 1, 54), (3, 2, 55), (0, 0, 56), (1, 0, 57), (0, 1, 56),
         (1, 1, 57), (0, 2, 56), (1, 2, 57), (2, 0, 56), (3, 0, 57)],
        [(0, 0, 52), (0, 1, 53), (1, 0, 54), (1, 1, 55), (2, 0, 52), (2, 1, 53), (3, 0, 54),
         (3, 1, 55), (0, 2, 56), (1, 2, 57), (2, 2, 56), (3, 2, 57), (1, 3, 56), (2, 3, 57)],
    ];
    /// `_tile_table_farm`.
    TILE_TABLE_FARM = [
        [(1, 0, 33), (1, 1, 34), (1, 2, 36), (0, 0, 37), (0, 1, 37), (0, 2, 36), (2, 0, 35),
         (2, 1, 38), (2, 2, 38)],
        [(1, 1, 33), (1, 2, 34), (0, 0, 35), (0, 1, 36), (0, 2, 36), (0, 3, 35), (1, 0, 37),
         (1, 3, 38), (2, 0, 37), (2, 1, 37), (2, 2, 38), (2, 3, 38)],
        [(2, 0, 33), (2, 1, 34), (0, 0, 36), (0, 1, 36), (0, 2, 37), (0, 3, 37), (1, 0, 35),
         (1, 1, 38), (1, 2, 38), (1, 3, 37), (2, 2, 37), (2, 3, 35)],
    ];
    /// `_tile_table_copper_mine`.
    TILE_TABLE_COPPER_MINE = [
        [(0, 0, 47), (0, 1, 49), (0, 2, 51), (1, 0, 47), (1, 1, 49), (1, 2, 50), (2, 0, 51),
         (2, 1, 51)],
        [(0, 0, 50), (0, 1, 47), (0, 2, 49), (1, 0, 47), (1, 1, 49), (1, 2, 51), (2, 0, 51),
         (2, 1, 47), (2, 2, 49)],
    ];
    /// `_tile_table_oil_well`.
    TILE_TABLE_OIL_WELL = [
        [(0, 0, 29), (1, 0, 29), (2, 0, 29), (0, 1, 29), (0, 2, 29)],
        [(0, 0, 29), (1, 0, 29), (1, 1, 29), (2, 2, 29), (2, 3, 29)],
    ];
    /// `_tile_table_bank`.
    TILE_TABLE_BANK = [
        [(0, 0, 58), (1, 0, 59)],
    ];
    /// `_tile_table_food_process`.
    TILE_TABLE_FOOD_PROCESS = [
        [(0, 0, 60), (1, 0, 60), (2, 0, 60), (0, 1, 60), (1, 1, 60), (2, 1, 60), (0, 2, 61),
         (1, 2, 61), (2, 2, 63), (0, 3, 62), (1, 3, 62), (2, 3, 63)],
        [(0, 0, 61), (1, 0, 60), (2, 0, 61), (3, 0, 61), (0, 1, 62), (1, 1, 63), (2, 1, 63),
         (3, 1, 63), (0, 2, 60), (1, 2, 60), (2, 2, 60), (3, 2, 60), (0, 3, 62), (1, 3, 62)],
    ];
    /// `_tile_table_paper_mill`.
    TILE_TABLE_PAPER_MILL = [
        [(0, 0, 64), (1, 0, 65), (2, 0, 66), (3, 0, 67), (0, 1, 68), (1, 1, 69), (2, 1, 67),
         (3, 1, 67), (0, 2, 66), (1, 2, 71), (2, 2, 71), (3, 2, 70)],
    ];
    /// `_tile_table_gold_mine`.
    TILE_TABLE_GOLD_MINE = [
        [(0, 0, 72), (0, 1, 73), (0, 2, 74), (0, 3, 75), (1, 0, 76), (1, 1, 77), (1, 2, 78),
         (1, 3, 79), (2, 0, 80), (2, 1, 81), (2, 2, 82), (2, 3, 83), (3, 0, 84), (3, 1, 85),
         (3, 2, 86), (3, 3, 87)],
    ];
    /// `_tile_table_bank2`.
    TILE_TABLE_BANK2 = [
        [(0, 0, 89), (1, 0, 90)],
    ];
    /// `_tile_table_diamond_mine`.
    TILE_TABLE_DIAMOND_MINE = [
        [(0, 0, 91), (0, 1, 92), (0, 2, 93), (1, 0, 94), (1, 1, 95), (1, 2, 96), (2, 0, 97),
         (2, 1, 98), (2, 2, 99)],
    ];
    /// `_tile_table_iron_mine`.
    TILE_TABLE_IRON_MINE = [
        [(0, 0, 100), (0, 1, 101), (0, 2, 102), (0, 3, 103), (1, 0, 104), (1, 1, 105), (1, 2, 106),
         (1, 3, 107), (2, 0, 108), (2, 1, 109), (2, 2, 110), (2, 3, 111), (3, 0, 112), (3, 1, 113),
         (3, 2, 114), (3, 3, 115)],
    ];
    /// `_tile_table_fruit_plantation`.
    TILE_TABLE_FRUIT_PLANTATION = [
        [(0, 0, 116), (0, 1, 116), (0, 2, 116), (0, 3, 116), (1, 0, 116), (1, 1, 116), (1, 2, 116),
         (1, 3, 116), (2, 0, 116), (2, 1, 116), (2, 2, 116), (2, 3, 116), (3, 0, 116), (3, 1, 116),
         (3, 2, 116), (3, 3, 116), (4, 0, 116), (4, 1, 116), (4, 2, 116), (4, 3, 116)],
    ];
    /// `_tile_table_rubber_plantation`.
    TILE_TABLE_RUBBER_PLANTATION = [
        [(0, 0, 117), (0, 1, 117), (0, 2, 117), (0, 3, 117), (1, 0, 117), (1, 1, 117), (1, 2, 117),
         (1, 3, 117), (2, 0, 117), (2, 1, 117), (2, 2, 117), (2, 3, 117), (3, 0, 117), (3, 1, 117),
         (3, 2, 117), (3, 3, 117), (4, 0, 117), (4, 1, 117), (4, 2, 117), (4, 3, 117)],
    ];
    /// `_tile_table_water_supply`.
    TILE_TABLE_WATER_SUPPLY = [
        [(0, 0, 118), (0, 1, 119), (1, 0, 118), (1, 1, 119)],
    ];
    /// `_tile_table_water_tower`.
    TILE_TABLE_WATER_TOWER = [
        [(0, 0, 120)],
    ];
    /// `_tile_table_factory2`.
    TILE_TABLE_FACTORY2 = [
        [(0, 0, 121), (0, 1, 122), (1, 0, 123), (1, 1, 124), (0, 2, 121), (0, 3, 122), (1, 2, 123),
         (1, 3, 124)],
        [(0, 0, 121), (0, 1, 122), (1, 0, 123), (1, 1, 124), (2, 0, 121), (2, 1, 122), (3, 0, 123),
         (3, 1, 124)],
    ];
    /// `_tile_table_farm2`.
    TILE_TABLE_FARM2 = [
        [(1, 0, 33), (1, 1, 34), (1, 2, 36), (0, 0, 37), (0, 1, 37), (0, 2, 36), (2, 0, 35),
         (2, 1, 38), (2, 2, 38)],
        [(1, 1, 33), (1, 2, 34), (0, 0, 35), (0, 1, 36), (0, 2, 36), (0, 3, 35), (1, 0, 37),
         (1, 3, 38), (2, 0, 37), (2, 1, 37), (2, 2, 38), (2, 3, 38)],
        [(2, 0, 33), (2, 1, 34), (0, 0, 36), (0, 1, 36), (0, 2, 37), (0, 3, 37), (1, 0, 35),
         (1, 1, 38), (1, 2, 38), (1, 3, 37), (2, 2, 37), (2, 3, 35)],
    ];
    /// `_tile_table_lumber_mill`.
    TILE_TABLE_LUMBER_MILL = [
        [(0, 0, 125), (0, 1, 126), (1, 0, 127), (1, 1, 128)],
    ];
    /// `_tile_table_cotton_candy`.
    TILE_TABLE_COTTON_CANDY = [
        [(0, 0, 129), (0, 1, 129), (0, 2, 129), (0, 3, 129), (1, 0, 129), (1, 1, 129), (1, 2, 129),
         (1, 3, 129), (2, 0, 129), (2, 1, 129), (2, 2, 129), (2, 3, 129), (3, 0, 129), (3, 1, 129),
         (3, 2, 129), (3, 3, 129), (1, 4, 129), (2, 4, 129)],
        [(0, 0, 129), (1, 0, 129), (2, 0, 129), (3, 0, 129), (4, 0, 129), (0, 1, 129), (1, 1, 129),
         (2, 1, 129), (3, 1, 129), (4, 1, 129), (0, 2, 129), (1, 2, 129), (2, 2, 129), (3, 2, 129),
         (4, 2, 129), (0, 3, 129), (1, 3, 129), (2, 3, 129), (3, 3, 129), (4, 3, 129), (1, 4, 129),
         (2, 4, 129), (3, 4, 129)],
    ];
    /// `_tile_table_candy_factory`.
    TILE_TABLE_CANDY_FACTORY = [
        [(0, 0, 131), (0, 1, 132), (1, 0, 133), (1, 1, 134), (0, 2, 131), (0, 3, 132), (1, 2, 133),
         (1, 3, 134), (2, 1, 131), (2, 2, 132), (3, 1, 133), (3, 2, 134)],
        [(0, 0, 131), (0, 1, 132), (1, 0, 133), (1, 1, 134), (2, 0, 131), (2, 1, 132), (3, 0, 133),
         (3, 1, 134), (1, 2, 131), (1, 3, 132), (2, 2, 133), (2, 3, 134)],
    ];
    /// `_tile_table_battery_farm`.
    TILE_TABLE_BATTERY_FARM = [
        [(0, 0, 135), (0, 1, 135), (0, 2, 135), (0, 3, 135), (1, 0, 135), (1, 1, 135), (1, 2, 135),
         (1, 3, 135), (2, 0, 135), (2, 1, 135), (2, 2, 135), (2, 3, 135), (3, 0, 135), (3, 1, 135),
         (3, 2, 135), (3, 3, 135), (4, 0, 135), (4, 1, 135), (4, 2, 135), (4, 3, 135)],
    ];
    /// `_tile_table_cola_wells`.
    TILE_TABLE_COLA_WELLS = [
        [(0, 0, 137), (0, 1, 137), (0, 2, 137), (1, 0, 137), (1, 1, 137), (1, 2, 137), (2, 1, 137),
         (2, 2, 137)],
        [(0, 1, 137), (0, 2, 137), (0, 3, 137), (1, 0, 137), (1, 1, 137), (1, 2, 137), (2, 1, 137)],
    ];
    /// `_tile_table_toy_shop`.
    TILE_TABLE_TOY_SHOP = [
        [(0, 0, 138), (0, 1, 139), (1, 0, 140), (1, 1, 141)],
    ];
    /// `_tile_table_toy_factory`.
    TILE_TABLE_TOY_FACTORY = [
        [(0, 0, 147), (0, 1, 142), (1, 0, 147), (1, 1, 143), (2, 0, 147), (2, 1, 144), (3, 0, 146),
         (3, 1, 145)],
    ];
    /// `_tile_table_plastic_fountain`.
    TILE_TABLE_PLASTIC_FOUNTAIN = [
        [(0, 0, 148), (0, 1, 151), (0, 2, 154)],
        [(0, 0, 148), (1, 0, 151), (2, 0, 154)],
    ];
    /// `_tile_table_fizzy_drink`.
    TILE_TABLE_FIZZY_DRINK = [
        [(0, 0, 156), (0, 1, 157), (1, 0, 158), (1, 1, 159)],
    ];
    /// `_tile_table_bubble_generator`.
    TILE_TABLE_BUBBLE_GENERATOR = [
        [(0, 0, 163), (0, 1, 160), (1, 0, 163), (1, 1, 161), (2, 0, 163), (2, 1, 162), (0, 2, 163),
         (0, 3, 160), (1, 2, 163), (1, 3, 161), (2, 2, 163), (2, 3, 162)],
    ];
    /// `_tile_table_toffee_quarry`.
    TILE_TABLE_TOFFEE_QUARRY = [
        [(0, 0, 164), (1, 0, 165), (2, 0, 166)],
    ];
    /// `_tile_table_sugar_mine`.
    TILE_TABLE_SUGAR_MINE = [
        [(0, 0, 167), (0, 1, 168), (1, 0, 169), (1, 1, 170), (2, 0, 171), (2, 1, 172), (3, 0, 173),
         (3, 1, 174)],
    ];
}

/// Array with saw sound, for sawmill
static SAWMILL_SOUNDS: &[SoundFx] = &[SoundFx::SND_28_SAWMILL];

/// Array with whistle sound, for factory
static FACTORY_SOUNDS: &[SoundFx] = &[SoundFx::SND_03_FACTORY];

/// Array with 3 animal sounds, for farms
static FARM_SOUNDS: &[SoundFx] = &[
    SoundFx::SND_24_FARM_1,
    SoundFx::SND_25_FARM_2,
    SoundFx::SND_26_FARM_3,
];

/// Array with... hem... a sound of toyland
static PLASTIC_MINE_SOUNDS: &[SoundFx] = &[SoundFx::SND_33_PLASTIC_MINE];

// `IndustryTypes`: the original industries that a row names; each row's comment has its own.
const IT_COAL_MINE: IndustryType = IndustryType::from_base(0);
const IT_POWER_STATION: IndustryType = IndustryType::from_base(1);
const IT_SAWMILL: IndustryType = IndustryType::from_base(2);
const IT_FOREST: IndustryType = IndustryType::from_base(3);
const IT_OIL_REFINERY: IndustryType = IndustryType::from_base(4);
const IT_OIL_RIG: IndustryType = IndustryType::from_base(5);
const IT_FACTORY: IndustryType = IndustryType::from_base(6);
const IT_PRINTING_WORKS: IndustryType = IndustryType::from_base(7);
const IT_STEEL_MILL: IndustryType = IndustryType::from_base(8);
const IT_FARM: IndustryType = IndustryType::from_base(9);
const IT_COPPER_MINE: IndustryType = IndustryType::from_base(10);
const IT_BANK_TEMP: IndustryType = IndustryType::from_base(12);
const IT_FOOD_PROCESS: IndustryType = IndustryType::from_base(13);
const IT_PAPER_MILL: IndustryType = IndustryType::from_base(14);
const IT_GOLD_MINE: IndustryType = IndustryType::from_base(15);
const IT_BANK_TROPIC_ARCTIC: IndustryType = IndustryType::from_base(16);
const IT_DIAMOND_MINE: IndustryType = IndustryType::from_base(17);
const IT_IRON_MINE: IndustryType = IndustryType::from_base(18);
const IT_FRUIT_PLANTATION: IndustryType = IndustryType::from_base(19);
const IT_RUBBER_PLANTATION: IndustryType = IndustryType::from_base(20);
const IT_WATER_SUPPLY: IndustryType = IndustryType::from_base(21);
const IT_WATER_TOWER: IndustryType = IndustryType::from_base(22);
const IT_FACTORY_2: IndustryType = IndustryType::from_base(23);
const IT_FARM_2: IndustryType = IndustryType::from_base(24);
const IT_LUMBER_MILL: IndustryType = IndustryType::from_base(25);
const IT_COTTON_CANDY: IndustryType = IndustryType::from_base(26);
const IT_CANDY_FACTORY: IndustryType = IndustryType::from_base(27);
const IT_BATTERY_FARM: IndustryType = IndustryType::from_base(28);
const IT_COLA_WELLS: IndustryType = IndustryType::from_base(29);
const IT_TOY_SHOP: IndustryType = IndustryType::from_base(30);
const IT_TOY_FACTORY: IndustryType = IndustryType::from_base(31);
const IT_PLASTIC_FOUNTAINS: IndustryType = IndustryType::from_base(32);
const IT_FIZZY_DRINK_FACTORY: IndustryType = IndustryType::from_base(33);
const IT_BUBBLE_GENERATOR: IndustryType = IndustryType::from_base(34);
const IT_TOFFEE_QUARRY: IndustryType = IndustryType::from_base(35);
const IT_SUGAR_MINE: IndustryType = IndustryType::from_base(36);
const IT_INVALID: IndustryType = IndustryType::IT_INVALID;

/// A row of `_origin_industry_specs`: the members of [`IndustrySpec`] that the macro `MI` sets
/// from its parameters. Its layouts and sounds are constant tables, which a constant
/// [`IndustrySpec`] cannot own.
pub(crate) struct OriginIndustrySpec {
    pub(crate) layouts: Layouts,
    cost_multiplier: u8,
    prospecting_chance: u32,
    conflicting: [IndustryType; 3],
    check_proc: CheckProc,
    production_rate: [u8; INDUSTRY_ORIGINAL_NUM_OUTPUTS],
    minimal_cargo: u8,
    input_cargo_multiplier: [u16; INDUSTRY_ORIGINAL_NUM_INPUTS],
    life_type: IndustryLifeTypes,
    climate_availability: LandscapeTypes,
    behaviour: IndustryBehaviours,
    map_colour: u8,
    name: StringID,
    new_industry_text: StringID,
    closure_text: StringID,
    production_up_text: StringID,
    production_down_text: StringID,
    appear_ingame: [u8; NUM_LANDSCAPE as usize],
    appear_creation: [u8; NUM_LANDSCAPE as usize],
    random_sounds: &'static [SoundFx],
    produced_cargo_label: [CargoLabelChoice; INDUSTRY_ORIGINAL_NUM_OUTPUTS],
    accepts_cargo_label: [CargoLabelChoice; INDUSTRY_ORIGINAL_NUM_INPUTS],
}

impl OriginIndustrySpec {
    /// The row's `IndustrySpec`, which owns copies of its layouts and sounds.
    pub(crate) fn spec(&self) -> IndustrySpec {
        let mut production_rate = [0; INDUSTRY_NUM_OUTPUTS];
        production_rate[..INDUSTRY_ORIGINAL_NUM_OUTPUTS].copy_from_slice(&self.production_rate);
        let mut input_cargo_multiplier = [[0; INDUSTRY_NUM_OUTPUTS]; INDUSTRY_NUM_INPUTS];
        for (input, first) in input_cargo_multiplier
            .iter_mut()
            .zip(self.input_cargo_multiplier)
        {
            input[0] = first;
        }
        let layouts = self.layouts.iter();
        let sounds = self.random_sounds.iter();
        IndustrySpec {
            layouts: NativeVec::from_vec(
                layouts.map(|l| NativeVec::from_vec(l.to_vec())).collect(),
            ),
            cost_multiplier: self.cost_multiplier,
            prospecting_chance: self.prospecting_chance,
            conflicting: self.conflicting.map(IndustryType::base),
            check_proc: self.check_proc.to_underlying(),
            produced_cargo: [CargoType::INVALID_CARGO.base(); INDUSTRY_NUM_OUTPUTS],
            production_rate,
            minimal_cargo: self.minimal_cargo,
            accepts_cargo: [CargoType::INVALID_CARGO.base(); INDUSTRY_NUM_INPUTS],
            input_cargo_multiplier,
            life_type: self.life_type.base(),
            climate_availability: self.climate_availability.base(),
            behaviour: self.behaviour.base(),
            map_colour: self.map_colour,
            name: self.name.base(),
            new_industry_text: self.new_industry_text.base(),
            closure_text: self.closure_text.base(),
            production_up_text: self.production_up_text.base(),
            production_down_text: self.production_down_text.base(),
            station_name: STR_UNDEFINED.base(),
            appear_ingame: self.appear_ingame,
            appear_creation: self.appear_creation,
            enabled: true,
            grf_prop: SubstituteProps::new(IT_INVALID.base() as u16),
            random_sounds: NativeVec::from_vec(sounds.map(|s| s.to_underlying()).collect()),
            produced_cargo_label: self.produced_cargo_label,
            accepts_cargo_label: self.accepts_cargo_label,
            ..EMPTY_INDUSTRY
        }
    }
}

/// Writes the properties of an industry into the [`OriginIndustrySpec`] struct.
/// `tbl` tile table, `snd` sounds table, `d` cost multiplier, `pc` prospecting chance,
/// `ai1`..`ai4` appear chance ingame - temperate, arctic, tropic, toyland,
/// `ag1`..`ag4` appear chance random creation - temperate, arctic, tropic, toyland,
/// `col` map colour, `c1`..`c3` industry proximity refusal - 1st, 2nd, 3th,
/// `proc` check procedure index, `p1`, `r1` produce cargo 1 and its rate of production,
/// `p2`, `r2` produce cargo 2 and its rate of production, `m` minimum cargo moved to station,
/// `a1`, `im1`..`a3`, `im3` accepted cargoes 1 to 3 and the input multiplier for each,
/// `pr` industry life (actually, the same as extractive, organic, processing in ttdpatch's specs),
/// `clim` climate availability, `bev` industry behaviour, `in` name, `intx` text while building,
/// `s1` text for closure, `s2` text for production up, `s3` text for production down.
macro_rules! MI {
    ($tbl:ident, $snd:expr, $d:literal, $pc:literal,
     $ai1:literal, $ai2:literal, $ai3:literal, $ai4:literal,
     $ag1:literal, $ag2:literal, $ag3:literal, $ag4:literal, $col:literal,
     $c1:ident, $c2:ident, $c3:ident, $proc:ident,
     $p1:ident, $r1:literal, $p2:ident, $r2:literal, $m:literal,
     $a1:ident, $im1:literal, $a2:ident, $im2:literal, $a3:ident, $im3:literal,
     $pr:ident, [$($clim:ident),*], [$($bev:ident),*],
     $in:ident, $intx:ident, $s1:ident, $s2:ident, $s3:ident) => {
        OriginIndustrySpec {
            layouts: $tbl,
            cost_multiplier: $d,
            prospecting_chance: $pc,
            conflicting: [$c1, $c2, $c3],
            check_proc: CheckProc::$proc,
            production_rate: [$r1, $r2],
            minimal_cargo: $m,
            input_cargo_multiplier: [$im1, $im2, $im3],
            life_type: MI!(@life $pr),
            climate_availability: LandscapeTypes::EMPTY
                $(.with(LandscapeTypes::from_element(LandscapeType::$clim)))*,
            behaviour: IndustryBehaviours::EMPTY
                $(.with(IndustryBehaviours::from_element(IndustryBehaviour::$bev)))*,
            map_colour: $col,
            name: $in,
            new_industry_text: $intx,
            closure_text: $s1,
            production_up_text: $s2,
            production_down_text: $s3,
            appear_ingame: [$ai1, $ai2, $ai3, $ai4],
            appear_creation: [$ag1, $ag2, $ag3, $ag4],
            random_sounds: $snd,
            produced_cargo_label: [cargo_label!($p1), cargo_label!($p2)],
            accepts_cargo_label: [cargo_label!($a1), cargo_label!($a2), cargo_label!($a3)],
        }
    };
    (@life INDUSTRYLIFE_BLACK_HOLE) => {
        INDUSTRYLIFE_BLACK_HOLE
    };
    (@life $life:ident) => {
        IndustryLifeTypes::from_element(IndustryLifeType::$life)
    };
}

/// `_origin_industry_specs`.
#[rustfmt::skip]
pub(crate) static ORIGIN_INDUSTRY_SPECS:
    [OriginIndustrySpec; IndustryType::NEW_INDUSTRYOFFSET.base() as usize] = [
    /* Format:
       tile table                              sounds table
       cost multiplier                         appear chances(4ingame, 4random)  map colour
       cannot be close to these industries (3 times)             check proc
       (produced cargo + rate) (twice)         minimum cargo moved to station
       3 accepted cargo and their corresponding input multiplier
       industry life                           climate availability
       industry behaviours
       industry name                           building text
       messages : Closure                      production up                      production down   */
    /* IT_COAL_MINE */
    MI!(TILE_TABLE_COAL_MINE, &[],
        210, 0xB3333333, 2, 3, 0, 0, 8, 8, 0, 0, 1,
        IT_POWER_STATION, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_COAL, 15, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Temperate, Arctic], [CanSubsidence],
        STR_INDUSTRY_NAME_COAL_MINE, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_COAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_POWER_STATION */
    MI!(TILE_TABLE_POWER_STATION, &[],
        240, 0xFFFFFFFF, 2, 2, 0, 0, 5, 5, 0, 0, 184,
        IT_COAL_MINE, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_INVALID, 0, CT_INVALID, 0, 5,
        CT_COAL, 256, CT_INVALID, 256, CT_INVALID, 256,
        INDUSTRYLIFE_BLACK_HOLE, [Temperate, Arctic], [],
        STR_INDUSTRY_NAME_POWER_STATION, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_SAWMILL */
    MI!(TILE_TABLE_SAWMILL, SAWMILL_SOUNDS,
        224, 0xFFFFFFFF, 2, 0, 0, 0, 5, 0, 0, 0, 194,
        IT_FOREST, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_GOODS, 0, CT_INVALID, 0, 5,
        CT_WOOD, 256, CT_INVALID, 256, CT_INVALID, 256,
        Processing, [Temperate], [],
        STR_INDUSTRY_NAME_SAWMILL, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_FOREST */
    MI!(TILE_TABLE_FOREST, &[],
        200, 0xBFFFFFFF, 3, 4, 0, 0, 5, 5, 0, 0, 86,
        IT_SAWMILL, IT_PAPER_MILL, IT_INVALID, CHECK_FOREST,
        CT_WOOD, 13, CT_INVALID, 0, 30,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Organic, [Temperate, Arctic], [],
        STR_INDUSTRY_NAME_FOREST, STR_NEWS_INDUSTRY_PLANTED,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM),
    /* IT_OIL_REFINERY */
    MI!(TILE_TABLE_OIL_REFINERY, &[],
        244, 0xFFFFFFFF, 2, 2, 2, 0, 4, 4, 4, 0, 191,
        IT_OIL_RIG, IT_INVALID, IT_INVALID, CHECK_REFINERY,
        CT_GOODS, 0, CT_INVALID, 0, 5,
        CT_OIL, 256, CT_INVALID, 256, CT_INVALID, 256,
        Processing, [Temperate, Arctic, Tropic], [AirplaneAttacks],
        STR_INDUSTRY_NAME_OIL_REFINERY, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_OIL_RIG */
    MI!(TILE_TABLE_OIL_RIG, &[],
        240, 0x99999999, 6, 0, 0, 0, 0, 0, 0, 0, 152,
        IT_OIL_REFINERY, IT_INVALID, IT_INVALID, CHECK_OIL_RIG,
        CT_OIL, 15, CT_PASSENGERS, 2, 5,
        CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, 0,
        Extractive, [Temperate], [BuiltOnWater, After1960, AIAirShipRoutes],
        STR_INDUSTRY_NAME_OIL_RIG, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_OIL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_FACTORY */
    MI!(TILE_TABLE_FACTORY, FACTORY_SOUNDS,
        208, 0xFFFFFFFF, 2, 0, 0, 0, 5, 0, 0, 0, 174,
        IT_FARM, IT_STEEL_MILL, IT_INVALID, CHECK_NOTHING,
        CT_GOODS, 0, CT_INVALID, 0, 5,
        MCT_LIVESTOCK_FRUIT, 256, MCT_GRAIN_WHEAT_MAIZE, 256, CT_STEEL, 256,
        Processing, [Temperate], [ChopperAttacks],
        STR_INDUSTRY_NAME_FACTORY, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_PRINTING_WORKS */
    MI!(TILE_TABLE_PRINTING_WORKS, FACTORY_SOUNDS,
        208, 0xFFFFFFFF, 0, 2, 0, 0, 0, 5, 0, 0, 174,
        IT_PAPER_MILL, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_GOODS, 0, CT_INVALID, 0, 5,
        CT_PAPER, 256, CT_INVALID, 256, CT_INVALID, 256,
        Processing, [Arctic], [],
        STR_INDUSTRY_NAME_PRINTING_WORKS, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_STEEL_MILL */
    MI!(TILE_TABLE_STEEL_MILL, &[],
        215, 0xFFFFFFFF, 2, 0, 0, 0, 5, 0, 0, 0, 10,
        IT_IRON_MINE, IT_FACTORY, IT_INVALID, CHECK_NOTHING,
        CT_STEEL, 0, CT_INVALID, 0, 5,
        CT_IRON_ORE, 256, CT_INVALID, 256, CT_INVALID, 256,
        Processing, [Temperate], [],
        STR_INDUSTRY_NAME_STEEL_MILL, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_FARM */
    MI!(TILE_TABLE_FARM, FARM_SOUNDS,
        250, 0xD9999999, 2, 4, 0, 0, 9, 9, 0, 0, 48,
        IT_FACTORY, IT_FOOD_PROCESS, IT_INVALID, CHECK_FARM,
        MCT_GRAIN_WHEAT_MAIZE, 10, MCT_LIVESTOCK_FRUIT, 10, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Organic, [Temperate, Arctic], [PlantFields, PlantOnBuild],
        STR_INDUSTRY_NAME_FARM, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM),
    /* IT_COPPER_MINE */
    MI!(TILE_TABLE_COPPER_MINE, &[],
        205, 0xB3333333, 0, 0, 3, 0, 0, 0, 4, 0, 10,
        IT_FACTORY_2, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_COPPER_ORE, 10, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Tropic], [],
        STR_INDUSTRY_NAME_COPPER_ORE_MINE, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_OIL_WELL */
    MI!(TILE_TABLE_OIL_WELL, &[],
        220, 0x99999999, 0, 5, 3, 0, 4, 5, 5, 0, 152,
        IT_OIL_REFINERY, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_OIL, 12, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Temperate, Arctic, Tropic], [DontIncrProd, Before1950],
        STR_INDUSTRY_NAME_OIL_WELLS, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_OIL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_BANK_TEMP */
    MI!(TILE_TABLE_BANK, &[],
        255, 0xA6666666, 7, 0, 0, 0, 0, 0, 0, 0, 15,
        IT_BANK_TEMP, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        MCT_VALUABLES_GOLD_DIAMONDS, 6, CT_INVALID, 0, 5,
        MCT_VALUABLES_GOLD_DIAMONDS, 0, CT_INVALID, 0, CT_INVALID, 0,
        INDUSTRYLIFE_BLACK_HOLE, [Temperate], [Town1200More],
        STR_INDUSTRY_NAME_BANK, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_FOOD_PROCESS */
    MI!(TILE_TABLE_FOOD_PROCESS, &[],
        206, 0xFFFFFFFF, 0, 2, 2, 0, 0, 3, 4, 0, 55,
        IT_FRUIT_PLANTATION, IT_FARM, IT_FARM_2, CHECK_NOTHING,
        CT_FOOD, 0, CT_INVALID, 0, 5,
        MCT_LIVESTOCK_FRUIT, 256, MCT_GRAIN_WHEAT_MAIZE, 256, CT_INVALID, 256,
        Processing, [Arctic, Tropic], [],
        STR_INDUSTRY_NAME_FOOD_PROCESSING_PLANT, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_PAPER_MILL */
    MI!(TILE_TABLE_PAPER_MILL, SAWMILL_SOUNDS,
        227, 0xFFFFFFFF, 0, 2, 0, 0, 0, 5, 0, 0, 10,
        IT_FOREST, IT_PRINTING_WORKS, IT_INVALID, CHECK_NOTHING,
        CT_PAPER, 0, CT_INVALID, 0, 5,
        CT_WOOD, 256, CT_INVALID, 256, CT_INVALID, 256,
        Processing, [Arctic], [],
        STR_INDUSTRY_NAME_PAPER_MILL, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_GOLD_MINE */
    MI!(TILE_TABLE_GOLD_MINE, &[],
        208, 0x99999999, 0, 3, 0, 0, 0, 4, 0, 0, 194,
        IT_BANK_TROPIC_ARCTIC, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        MCT_VALUABLES_GOLD_DIAMONDS, 7, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Arctic], [],
        STR_INDUSTRY_NAME_GOLD_MINE, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_BANK_TROPIC_ARCTIC */
    MI!(TILE_TABLE_BANK2, &[],
        151, 0xA6666666, 0, 3, 3, 0, 0, 6, 5, 0, 15,
        IT_GOLD_MINE, IT_DIAMOND_MINE, IT_INVALID, CHECK_NOTHING,
        CT_INVALID, 0, CT_INVALID, 0, 5,
        MCT_VALUABLES_GOLD_DIAMONDS, 256, CT_INVALID, 256, CT_INVALID, 256,
        INDUSTRYLIFE_BLACK_HOLE, [Arctic, Tropic], [OnlyInTown],
        STR_INDUSTRY_NAME_BANK_TROPIC_ARCTIC, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_DIAMOND_MINE */
    MI!(TILE_TABLE_DIAMOND_MINE, &[],
        213, 0x99999999, 0, 0, 3, 0, 0, 0, 4, 0, 184,
        IT_BANK_TROPIC_ARCTIC, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        MCT_VALUABLES_GOLD_DIAMONDS, 7, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Tropic], [],
        STR_INDUSTRY_NAME_DIAMOND_MINE, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_IRON_MINE */
    MI!(TILE_TABLE_IRON_MINE, &[],
        220, 0xB3333333, 2, 0, 0, 0, 5, 0, 0, 0, 55,
        IT_STEEL_MILL, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_IRON_ORE, 10, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Temperate], [],
        STR_INDUSTRY_NAME_IRON_ORE_MINE, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_FRUIT_PLANTATION */
    MI!(TILE_TABLE_FRUIT_PLANTATION, &[],
        225, 0xBFFFFFFF, 0, 0, 2, 0, 0, 0, 4, 0, 86,
        IT_FOOD_PROCESS, IT_INVALID, IT_INVALID, CHECK_PLANTATION,
        MCT_LIVESTOCK_FRUIT, 10, CT_INVALID, 0, 15,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Organic, [Tropic], [],
        STR_INDUSTRY_NAME_FRUIT_PLANTATION, STR_NEWS_INDUSTRY_PLANTED,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM),
    /* IT_RUBBER_PLANTATION */
    MI!(TILE_TABLE_RUBBER_PLANTATION, &[],
        218, 0xBFFFFFFF, 0, 0, 3, 0, 0, 0, 4, 0, 39,
        IT_FACTORY_2, IT_INVALID, IT_INVALID, CHECK_PLANTATION,
        CT_RUBBER, 10, CT_INVALID, 0, 15,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Organic, [Tropic], [],
        STR_INDUSTRY_NAME_RUBBER_PLANTATION, STR_NEWS_INDUSTRY_PLANTED,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM),
    /* IT_WATER_SUPPLY */
    MI!(TILE_TABLE_WATER_SUPPLY, &[],
        199, 0xB3333333, 0, 0, 3, 0, 0, 0, 4, 0, 37,
        IT_WATER_TOWER, IT_INVALID, IT_INVALID, CHECK_WATER,
        CT_WATER, 12, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Tropic], [],
        STR_INDUSTRY_NAME_WATER_SUPPLY, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_WATER_TOWER */
    MI!(TILE_TABLE_WATER_TOWER, &[],
        115, 0xFFFFFFFF, 0, 0, 4, 0, 0, 0, 8, 0, 208,
        IT_WATER_SUPPLY, IT_INVALID, IT_INVALID, CHECK_WATER,
        CT_INVALID, 0, CT_INVALID, 0, 5,
        CT_WATER, 256, CT_INVALID, 256, CT_INVALID, 256,
        INDUSTRYLIFE_BLACK_HOLE, [Tropic], [OnlyInTown],
        STR_INDUSTRY_NAME_WATER_TOWER, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_FACTORY_2 */
    MI!(TILE_TABLE_FACTORY2, FACTORY_SOUNDS,
        208, 0xFFFFFFFF, 0, 0, 2, 0, 0, 0, 4, 0, 174,
        IT_RUBBER_PLANTATION, IT_COPPER_MINE, IT_LUMBER_MILL, CHECK_PLANTATION,
        CT_GOODS, 0, CT_INVALID, 0, 5,
        CT_RUBBER, 256, CT_COPPER_ORE, 256, CT_WOOD, 256,
        Processing, [Tropic], [],
        STR_INDUSTRY_NAME_FACTORY_2, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_FARM_2 */
    MI!(TILE_TABLE_FARM2, &[],
        250, 0xD9999999, 0, 0, 1, 0, 0, 0, 2, 0, 48,
        IT_FOOD_PROCESS, IT_INVALID, IT_INVALID, CHECK_PLANTATION,
        MCT_GRAIN_WHEAT_MAIZE, 11, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Organic, [Tropic], [PlantFields, PlantOnBuild],
        STR_INDUSTRY_NAME_FARM_2, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM),
    /* IT_LUMBER_MILL */
    MI!(TILE_TABLE_LUMBER_MILL, &[],
        135, 0xFFFFFFFF, 0, 0, 0, 0, 0, 0, 0, 0, 194,
        IT_FACTORY_2, IT_INVALID, IT_INVALID, CHECK_LUMBERMILL,
        CT_WOOD, 0, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Processing, [Tropic], [CutTrees],
        STR_INDUSTRY_NAME_LUMBER_MILL, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_LACK_OF_TREES, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_COTTON_CANDY */
    MI!(TILE_TABLE_COTTON_CANDY, &[],
        195, 0xBFFFFFFF, 0, 0, 0, 3, 0, 0, 0, 5, 48,
        IT_CANDY_FACTORY, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_COTTON_CANDY, 13, CT_INVALID, 0, 30,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Organic, [Toyland], [],
        STR_INDUSTRY_NAME_COTTON_CANDY_FOREST, STR_NEWS_INDUSTRY_PLANTED,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_CANDY_FACTORY */
    MI!(TILE_TABLE_CANDY_FACTORY, &[],
        206, 0xFFFFFFFF, 0, 0, 0, 3, 0, 0, 0, 5, 174,
        IT_COTTON_CANDY, IT_TOFFEE_QUARRY, IT_SUGAR_MINE, CHECK_NOTHING,
        CT_CANDY, 0, CT_INVALID, 0, 5,
        CT_SUGAR, 256, CT_TOFFEE, 256, CT_COTTON_CANDY, 256,
        Processing, [Toyland], [],
        STR_INDUSTRY_NAME_CANDY_FACTORY, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_BATTERY_FARM */
    MI!(TILE_TABLE_BATTERY_FARM, &[],
        187, 0xB3333333, 0, 0, 0, 3, 0, 0, 0, 4, 39,
        IT_TOY_FACTORY, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_BATTERIES, 11, CT_INVALID, 0, 30,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Organic, [Toyland], [],
        STR_INDUSTRY_NAME_BATTERY_FARM, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_FARM,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_FARM),
    /* IT_COLA_WELLS */
    MI!(TILE_TABLE_COLA_WELLS, &[],
        193, 0x99999999, 0, 0, 0, 3, 0, 0, 0, 5, 55,
        IT_FIZZY_DRINK_FACTORY, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_COLA, 12, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Toyland], [],
        STR_INDUSTRY_NAME_COLA_WELLS, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_TOY_SHOP */
    MI!(TILE_TABLE_TOY_SHOP, &[],
        133, 0xFFFFFFFF, 0, 0, 0, 3, 0, 0, 0, 4, 208,
        IT_TOY_FACTORY, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_INVALID, 0, CT_INVALID, 0, 5,
        CT_TOYS, 256, CT_INVALID, 256, CT_INVALID, 256,
        INDUSTRYLIFE_BLACK_HOLE, [Toyland], [OnlyNearTown],
        STR_INDUSTRY_NAME_TOY_SHOP, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_TOY_FACTORY */
    MI!(TILE_TABLE_TOY_FACTORY, &[],
        163, 0xFFFFFFFF, 0, 0, 0, 3, 0, 0, 0, 5, 10,
        IT_PLASTIC_FOUNTAINS, IT_BATTERY_FARM, IT_TOY_SHOP, CHECK_NOTHING,
        CT_TOYS, 0, CT_INVALID, 0, 5,
        CT_PLASTIC, 256, CT_BATTERIES, 256, CT_INVALID, 256,
        Processing, [Toyland], [],
        STR_INDUSTRY_NAME_TOY_FACTORY, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_PLASTIC_FOUNTAINS */
    MI!(TILE_TABLE_PLASTIC_FOUNTAIN, PLASTIC_MINE_SOUNDS,
        192, 0xA6666666, 0, 0, 0, 3, 0, 0, 0, 5, 37,
        IT_TOY_FACTORY, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_PLASTIC, 14, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Toyland], [],
        STR_INDUSTRY_NAME_PLASTIC_FOUNTAINS, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_FIZZY_DRINK_FACTORY */
    MI!(TILE_TABLE_FIZZY_DRINK, &[],
        177, 0xFFFFFFFF, 0, 0, 0, 3, 0, 0, 0, 4, 184,
        IT_COLA_WELLS, IT_BUBBLE_GENERATOR, IT_INVALID, CHECK_NOTHING,
        CT_FIZZY_DRINKS, 0, CT_INVALID, 0, 5,
        CT_COLA, 256, CT_BUBBLES, 256, CT_INVALID, 256,
        Processing, [Toyland], [],
        STR_INDUSTRY_NAME_FIZZY_DRINK_FACTORY, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_SUPPLY_PROBLEMS, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_BUBBLE_GENERATOR */
    MI!(TILE_TABLE_BUBBLE_GENERATOR, &[],
        203, 0xB3333333, 0, 0, 0, 3, 0, 0, 0, 5, 152,
        IT_FIZZY_DRINK_FACTORY, IT_INVALID, IT_INVALID, CHECK_BUBBLEGEN,
        CT_BUBBLES, 13, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Toyland], [],
        STR_INDUSTRY_NAME_BUBBLE_GENERATOR, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_TOFFEE_QUARRY */
    MI!(TILE_TABLE_TOFFEE_QUARRY, &[],
        213, 0xCCCCCCCC, 0, 0, 0, 3, 0, 0, 0, 5, 194,
        IT_CANDY_FACTORY, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_TOFFEE, 10, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Toyland], [],
        STR_INDUSTRY_NAME_TOFFEE_QUARRY, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
    /* IT_SUGAR_MINE */
    MI!(TILE_TABLE_SUGAR_MINE, &[],
        210, 0xBFFFFFFF, 0, 0, 0, 2, 0, 0, 0, 4, 15,
        IT_CANDY_FACTORY, IT_INVALID, IT_INVALID, CHECK_NOTHING,
        CT_SUGAR, 11, CT_INVALID, 0, 5,
        CT_INVALID, 256, CT_INVALID, 256, CT_INVALID, 256,
        Extractive, [Toyland], [],
        STR_INDUSTRY_NAME_SUGAR_MINE, STR_NEWS_INDUSTRY_CONSTRUCTION,
        STR_NEWS_INDUSTRY_CLOSURE_GENERAL, STR_NEWS_INDUSTRY_PRODUCTION_INCREASE_GENERAL,
        STR_NEWS_INDUSTRY_PRODUCTION_DECREASE_GENERAL),
];

/// Writes the properties of an industry tile into the [`IndustryTileSpec`] struct.
/// `ca1`, `c1` acceptance and type of first cargo, `ca2`, `c2` of second cargo, `ca3`, `c3` and of
/// third cargo, those three are in an array, `sl` slope refused upon choosing a place to build,
/// `a1` animation frame on production, `a2` next frame of animation, `a3` chooses between
/// animation or construction stage.
macro_rules! MT {
    ($ca1:literal, $c1:ident, $ca2:literal, $c2:ident, $ca3:literal, $c3:ident, $sl:ident,
     $a1:expr, $a2:expr, $a3:literal) => {
        origin_tile(
            [$ca1, $ca2, $ca3],
            [cargo_label!($c1), cargo_label!($c2), cargo_label!($c3)],
            Slope::$sl,
            [$a1, $a2],
            $a3,
        )
    };
}

/// The original industry tile that a row of [`MT!`] gives.
const fn origin_tile(
    [ca1, ca2, ca3]: [i8; INDUSTRY_ORIGINAL_NUM_INPUTS],
    accepts_cargo_label: [CargoLabelChoice; INDUSTRY_ORIGINAL_NUM_INPUTS],
    slopes_refused: Slope,
    [anim_production, anim_next]: [u8; 2],
    anim_state: bool,
) -> IndustryTileSpec {
    IndustryTileSpec {
        accepts_cargo: [CargoType::INVALID_CARGO.base(); INDUSTRY_NUM_INPUTS],
        acceptance: [ca1, ca2, ca3, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
        slopes_refused: slopes_refused.to_underlying(),
        anim_production,
        anim_next,
        anim_state,
        callback_mask: 0,
        animation: AnimationInfo {
            frames: 0,
            status: AnimationStatus::NoAnimation.to_underlying(),
            speed: 2,
            triggers: 0,
        },
        special_flags: 0,
        enabled: true,
        grf_prop: SubstituteProps::new(IndustryGfx::INVALID_INDUSTRYTILE.base()),
        badges: NativeVec::new(),
        accepts_cargo_label,
    }
}

/// `_origin_industry_tile_specs`.
#[rustfmt::skip]
pub(crate) const fn origin_industry_tile_specs()
    -> [IndustryTileSpec; IndustryGfx::NEW_INDUSTRYTILEOFFSET.base() as usize] {
    /// `INDUSTRYTILE_NOANIM`, stored in a `uint8_t`.
    const NOANIM: u8 = IndustryGfx::INDUSTRYTILE_NOANIM.base() as u8;
    [
        /* Coal Mine */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, true),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Power Station */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 8, CT_COAL, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Sawmill */
        MT!(1, CT_PASSENGERS, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Forest Artic, temperate */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, 17, NOANIM, false), // Chopping forest
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, 16, false), // Growing forest

        /* Oil refinery */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_OIL, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Oil Rig */
        MT!(0, CT_INVALID, 8, CT_PASSENGERS, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_MAIL, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Oil Wells artic, temperate and sub-tropical */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, true),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, true),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, true),

        /* Farm tropic, arctic and temperate */
        MT!(1, CT_PASSENGERS, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Factory temperate */
        MT!(8, MCT_GRAIN_WHEAT_MAIZE, 8, MCT_LIVESTOCK_FRUIT, 8, CT_STEEL, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, MCT_GRAIN_WHEAT_MAIZE, 8, MCT_LIVESTOCK_FRUIT, 8, CT_STEEL, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, MCT_GRAIN_WHEAT_MAIZE, 8, MCT_LIVESTOCK_FRUIT, 8, CT_STEEL, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, MCT_GRAIN_WHEAT_MAIZE, 8, MCT_LIVESTOCK_FRUIT, 8, CT_STEEL, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Printing works */
        MT!(0, CT_INVALID, 8, CT_PAPER, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_PAPER, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_PAPER, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_PAPER, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Copper ore mine */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, true),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Steel mill */
        MT!(1, CT_PASSENGERS, 8, CT_IRON_ORE, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 8, CT_IRON_ORE, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 8, CT_IRON_ORE, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 8, CT_IRON_ORE, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 8, CT_IRON_ORE, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 8, CT_IRON_ORE, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Bank temperate */
        MT!(1, CT_PASSENGERS, 8, MCT_VALUABLES_GOLD_DIAMONDS, 0, CT_INVALID, SLOPE_E, NOANIM, NOANIM, false),
        MT!(1, CT_PASSENGERS, 8, MCT_VALUABLES_GOLD_DIAMONDS, 0, CT_INVALID, SLOPE_S, NOANIM, NOANIM, false),

        /* Food processing plant, tropic and arctic. CT_MAIZE or CT_WHEAT, CT_LIVESTOCK or CT_FRUIT */
        MT!(8, MCT_GRAIN_WHEAT_MAIZE, 8, MCT_LIVESTOCK_FRUIT, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, MCT_GRAIN_WHEAT_MAIZE, 8, MCT_LIVESTOCK_FRUIT, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, MCT_GRAIN_WHEAT_MAIZE, 8, MCT_LIVESTOCK_FRUIT, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, MCT_GRAIN_WHEAT_MAIZE, 8, MCT_LIVESTOCK_FRUIT, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Paper mill */
        MT!(0, CT_INVALID, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_WOOD, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Gold mine */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, true),

        /* Bank Sub Arctic */
        MT!(0, CT_INVALID, 8, MCT_VALUABLES_GOLD_DIAMONDS, 0, CT_INVALID, SLOPE_E, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, MCT_VALUABLES_GOLD_DIAMONDS, 0, CT_INVALID, SLOPE_S, NOANIM, NOANIM, false),

        /* Diamond mine */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Iron ore Mine */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Fruit plantation */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Rubber plantation */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Water supply */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Water tower */
        MT!(0, CT_INVALID, 8, CT_WATER, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Factory (sub-tropical) */
        MT!(8, CT_COPPER_ORE, 8, CT_RUBBER, 8, CT_WOOD, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_COPPER_ORE, 8, CT_RUBBER, 8, CT_WOOD, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_COPPER_ORE, 8, CT_RUBBER, 8, CT_WOOD, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_COPPER_ORE, 8, CT_RUBBER, 8, CT_WOOD, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Lumber mill */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Candyfloss forest */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, 130, NOANIM, false), // Chopping candyfloss
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, 129, false), // Growing candyfloss

        /* Sweet factory */
        MT!(8, CT_COTTON_CANDY, 8, CT_TOFFEE, 8, CT_SUGAR, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_COTTON_CANDY, 8, CT_TOFFEE, 8, CT_SUGAR, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_COTTON_CANDY, 8, CT_TOFFEE, 8, CT_SUGAR, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_COTTON_CANDY, 8, CT_TOFFEE, 8, CT_SUGAR, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Battery farm */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, 136, NOANIM, false), // Reaping batteries
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, 135, false), // Growing batteries

        /* Cola wells */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Toy shop */
        MT!(0, CT_INVALID, 8, CT_TOYS, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_TOYS, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_TOYS, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 8, CT_TOYS, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Toy factory */
        MT!(8, CT_BATTERIES, 8, CT_PLASTIC, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_BATTERIES, 8, CT_PLASTIC, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_BATTERIES, 8, CT_PLASTIC, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_BATTERIES, 8, CT_PLASTIC, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_BATTERIES, 8, CT_PLASTIC, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_BATTERIES, 8, CT_PLASTIC, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Plastic Fountain */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Fizzy drink factory */
        MT!(8, CT_BUBBLES, 8, CT_COLA, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_BUBBLES, 8, CT_COLA, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_BUBBLES, 8, CT_COLA, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(8, CT_BUBBLES, 8, CT_COLA, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Bubble generator */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Toffee quarry */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),

        /* Sugar mine */
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
        MT!(0, CT_INVALID, 0, CT_INVALID, 0, CT_INVALID, SLOPE_STEEP, NOANIM, NOANIM, false),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::house::HouseSpec;
    use crate::industrytype::{get_industry_spec, get_industry_tile_spec};
    use crate::oracle::{self, props, row};

    /// The value and kind of each label.
    fn labels(labels: &[CargoLabelChoice]) -> impl Iterator<Item = i64> {
        labels
            .iter()
            .flat_map(|label| [label.value.into(), label.mixed.into()])
    }
    fn count(len: usize) -> i64 {
        len.try_into().expect("a count")
    }

    /// Every member of an industry but its layouts, with their number. `enabled` is the row's
    /// where `ResetIndustries` set it as the row's climates say for `climate`.
    fn industry(id: u8, is: &IndustrySpec, climate: LandscapeType) -> String {
        let climates = LandscapeTypes::from_base(is.climate_availability);
        let mut values: Vec<i64> = vec![
            id.into(),
            is.cost_multiplier.into(),
            is.removal_cost_multiplier.into(),
            is.prospecting_chance.into(),
        ];
        values.extend(is.conflicting.map(i64::from));
        values.push(is.check_proc.into());
        values.extend(is.produced_cargo.map(i64::from));
        values.extend(is.production_rate.map(i64::from));
        values.push(is.minimal_cargo.into());
        values.extend(is.accepts_cargo.map(i64::from));
        values.extend(
            is.input_cargo_multiplier
                .as_flattened()
                .iter()
                .map(|&m| i64::from(m)),
        );
        values.extend([
            i64::from(is.life_type),
            is.climate_availability.into(),
            is.behaviour.into(),
            is.map_colour.into(),
            is.name.into(),
            is.new_industry_text.into(),
            is.closure_text.into(),
            is.production_up_text.into(),
            is.production_down_text.into(),
            is.station_name.into(),
        ]);
        values.extend(is.appear_ingame.map(i64::from));
        values.extend(is.appear_creation.map(i64::from));
        values.extend([
            i64::from(is.callback_mask),
            (is.enabled == climates.test(climate)).into(),
        ]);
        values.extend(props(&is.grf_prop, is.badges.len()));
        values.extend(labels(&is.produced_cargo_label));
        values.extend(labels(&is.accepts_cargo_label));
        values.push(count(is.random_sounds.len()));
        values.extend(is.random_sounds.iter().map(|&s| i64::from(s)));
        values.push(count(is.layouts.len()));
        row(&values)
    }

    /// The tiles of a layout of industry `id`.
    fn layout(id: u8, tiles: &[LayoutTile]) -> String {
        let mut values = vec![i64::from(id)];
        for tile in tiles {
            values.extend([i64::from(tile.ti.x), tile.ti.y.into(), tile.gfx.into()]);
        }
        row(&values)
    }

    /// Every member of an industry tile.
    fn tile(gfx: u16, its: &IndustryTileSpec) -> String {
        let mut values = vec![i64::from(gfx)];
        values.extend(its.accepts_cargo.map(i64::from));
        values.extend(its.acceptance.map(i64::from));
        values.extend([
            i64::from(its.slopes_refused),
            its.anim_production.into(),
            its.anim_next.into(),
            its.anim_state.into(),
            its.callback_mask.into(),
            its.animation.frames.into(),
            its.animation.status.into(),
            its.animation.speed.into(),
            its.animation.triggers.into(),
            its.special_flags.into(),
            its.enabled.into(),
        ]);
        values.extend(props(&its.grf_prop, its.badges.len()));
        values.extend(labels(&its.accepts_cargo_label));
        row(&values)
    }

    /// Every member of a house.
    fn house(id: u16, hs: &HouseSpec) -> String {
        let mut values = vec![
            i64::from(id),
            hs.min_year.base().into(),
            hs.max_year.base().into(),
            hs.population.into(),
            hs.removal_cost.into(),
            hs.building_name.base().into(),
            hs.remove_rating_decrease.into(),
            hs.mail_generation.into(),
        ];
        values.extend(hs.cargo_acceptance.map(i64::from));
        values.extend(hs.accepts_cargo.map(|c| i64::from(c.base())));
        values.extend([
            i64::from(hs.building_flags.base()),
            hs.building_availability.base().into(),
            hs.enabled.into(),
        ]);
        values.extend(props(&hs.grf_prop, hs.badges.len()));
        values.push(hs.callback_mask.base().into());
        values.extend(hs.random_colour.map(|c| i64::from(c.to_underlying())));
        values.extend([
            i64::from(hs.probability),
            hs.extra_flags.base().into(),
            hs.class_id.into(),
            hs.animation.frames.into(),
            hs.animation.status.to_underlying().into(),
            hs.animation.speed.into(),
            hs.processing_time.into(),
            hs.minimum_life.into(),
            hs.watched_cargoes.base().try_into().expect("a small mask"),
        ]);
        values.extend(hs.accepts_cargo_label.map(|label| i64::from(label.base())));
        row(&values)
    }

    /// What `ResetIndustries` leaves in the slots of the original industries and industry tiles
    /// in each climate, and `ResetHouses` in those of the original houses: every member equals
    /// the original's. The scenarios build only some of them.
    #[test]
    #[expect(unsafe_code, reason = "reads the spec slots")]
    fn default_industries_and_houses_match_original() {
        let _managers = crate::override_manager::fixture::Managers::install();
        let oracle = oracle::parse(include_str!("build_industry-oracle.txt"));
        for climate in (0..NUM_LANDSCAPE).map(LandscapeType::from_underlying) {
            crate::industry::definitions::reset(climate);
            let ids = 0..IndustryType::NEW_INDUSTRYOFFSET.base();
            // SAFETY: The process's slots, which nothing else reaches until the next reset.
            let spec = |id| unsafe { &*get_industry_spec(IndustryType::from_base(id)) };
            let rows = ids
                .clone()
                .map(|id| (format!("industry {id}"), industry(id, spec(id), climate)));
            assert_eq!(oracle::check(&oracle, "industry", rows), 37);
            let rows = ids.flat_map(|id| {
                let layouts = spec(id).layouts.iter().enumerate();
                layouts
                    .map(move |(n, tiles)| (format!("industry {id} layout {n}"), layout(id, tiles)))
            });
            assert_eq!(oracle::check(&oracle, "layout", rows), 60);
            let rows = (0..IndustryGfx::NEW_INDUSTRYTILEOFFSET.base()).map(|gfx| {
                // SAFETY: As above.
                let its = unsafe { &*get_industry_tile_spec(IndustryGfx::from_base(gfx)) };
                (format!("tile {gfx}"), tile(gfx, its))
            });
            assert_eq!(oracle::check(&oracle, "tile", rows), 175);
        }
        crate::house_definition::reset(std::ptr::null());
        let rows = (0..crate::house::NEW_HOUSE_OFFSET).map(|id| {
            // SAFETY: As above.
            (
                format!("house {id}"),
                house(id, unsafe { &*HouseSpec::get(id) }),
            )
        });
        assert_eq!(oracle::check(&oracle, "house", rows), 110);
    }
}
