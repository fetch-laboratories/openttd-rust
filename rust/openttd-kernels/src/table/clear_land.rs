/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/clear_land.h`: tables with sprites for clear land and fences.

use crate::gfx_type::SpriteID;
use crate::sprites::{
    SPR_FARMLAND_BARE, SPR_FARMLAND_HAYPACKS, SPR_FARMLAND_STATE_1, SPR_FARMLAND_STATE_2,
    SPR_FARMLAND_STATE_3, SPR_FARMLAND_STATE_4, SPR_FARMLAND_STATE_5, SPR_FARMLAND_STATE_6,
    SPR_FARMLAND_STATE_7, SPR_FLAT_1_QUART_SNOW_DESERT_TILE, SPR_FLAT_2_QUART_SNOW_DESERT_TILE,
    SPR_FLAT_3_QUART_SNOW_DESERT_TILE, SPR_FLAT_ROUGH_LAND, SPR_FLAT_ROUGH_LAND_1,
    SPR_FLAT_ROUGH_LAND_2, SPR_FLAT_ROUGH_LAND_3, SPR_FLAT_ROUGH_LAND_4, SPR_FLAT_SNOW_DESERT_TILE,
    SPR_HEDGE_BLOOMBUSH_RED, SPR_HEDGE_BLOOMBUSH_YELLOW, SPR_HEDGE_BUSHES,
    SPR_HEDGE_BUSHES_WITH_GATE, SPR_HEDGE_FENCE, SPR_HEDGE_STONE,
};

/// `_landscape_clear_sprites_rough`.
pub(crate) static LANDSCAPE_CLEAR_SPRITES_ROUGH: [SpriteID; 8] = [
    SPR_FLAT_ROUGH_LAND,
    SPR_FLAT_ROUGH_LAND_1,
    SPR_FLAT_ROUGH_LAND_2,
    SPR_FLAT_ROUGH_LAND_3,
    SPR_FLAT_ROUGH_LAND_4,
    SPR_FLAT_ROUGH_LAND,
    SPR_FLAT_ROUGH_LAND_1,
    SPR_FLAT_ROUGH_LAND_2,
];

/// `_fence_mod_by_tileh_sw`.
pub(crate) static FENCE_MOD_BY_TILEH_SW: [u8; 32] = [
    0, 2, 4, 0, 0, 2, 4, 0, //
    0, 2, 4, 0, 0, 2, 4, 0, //
    0, 2, 4, 0, 0, 2, 4, 4, //
    0, 2, 4, 2, 0, 2, 4, 0, //
];

/// `_fence_mod_by_tileh_se`.
pub(crate) static FENCE_MOD_BY_TILEH_SE: [u8; 32] = [
    1, 1, 5, 5, 3, 3, 1, 1, //
    1, 1, 5, 5, 3, 3, 1, 1, //
    1, 1, 5, 5, 3, 3, 1, 5, //
    1, 1, 5, 5, 3, 3, 3, 1, //
];

/// `_fence_mod_by_tileh_ne`.
pub(crate) static FENCE_MOD_BY_TILEH_NE: [u8; 32] = [
    0, 0, 0, 0, 4, 4, 4, 4, //
    2, 2, 2, 2, 0, 0, 0, 0, //
    0, 0, 0, 0, 4, 4, 4, 4, //
    2, 2, 2, 2, 0, 2, 4, 0, //
];

/// `_fence_mod_by_tileh_nw`.
pub(crate) static FENCE_MOD_BY_TILEH_NW: [u8; 32] = [
    1, 5, 1, 5, 1, 5, 1, 5, //
    3, 1, 3, 1, 3, 1, 3, 1, //
    1, 5, 1, 5, 1, 5, 1, 5, //
    3, 1, 3, 5, 3, 3, 3, 1, //
];

/// `_clear_land_fence_sprites`: the original names six of its seven entries.
pub(crate) static CLEAR_LAND_FENCE_SPRITES: [SpriteID; 7] = [
    SPR_HEDGE_BUSHES,
    SPR_HEDGE_BUSHES_WITH_GATE,
    SPR_HEDGE_FENCE,
    SPR_HEDGE_BLOOMBUSH_YELLOW,
    SPR_HEDGE_BLOOMBUSH_RED,
    SPR_HEDGE_STONE,
    0,
];

/// `_clear_land_sprites_farmland`: the original names nine of its sixteen entries.
pub(crate) static CLEAR_LAND_SPRITES_FARMLAND: [SpriteID; 16] = [
    SPR_FARMLAND_BARE,
    SPR_FARMLAND_STATE_1,
    SPR_FARMLAND_STATE_2,
    SPR_FARMLAND_STATE_3,
    SPR_FARMLAND_STATE_4,
    SPR_FARMLAND_STATE_5,
    SPR_FARMLAND_STATE_6,
    SPR_FARMLAND_STATE_7,
    SPR_FARMLAND_HAYPACKS,
    0,
    0,
    0,
    0,
    0,
    0,
    0,
];

/// `_clear_land_sprites_snow_desert`: the original names four of its eight entries.
pub(crate) static CLEAR_LAND_SPRITES_SNOW_DESERT: [SpriteID; 8] = [
    SPR_FLAT_1_QUART_SNOW_DESERT_TILE,
    SPR_FLAT_2_QUART_SNOW_DESERT_TILE,
    SPR_FLAT_3_QUART_SNOW_DESERT_TILE,
    SPR_FLAT_SNOW_DESERT_TILE,
    0,
    0,
    0,
    0,
];
