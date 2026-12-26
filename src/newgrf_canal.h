/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_canal.h Handling of NewGRF canals. */

#ifndef NEWGRF_CANAL_H
#define NEWGRF_CANAL_H

#include "newgrf.h"
#include "newgrf_callbacks.h"
#include "tile_type.h"

/** Flags controlling the display of canals. */
enum CanalFeatureFlag : uint8_t {
	CFF_HAS_FLAT_SPRITE = 0, ///< Additional flat ground sprite in the beginning.
};

/* WaterFeature, the information about a water feature, is defined in Rust (newgrf_canal.rs). */
struct SpriteGroup;
#include "abi-record-newgrf_canal.h"

extern "C" {
WaterFeature *openttd_rust_water_feature();
SpriteID openttd_rust_canal_sprite(CanalFeature, uint32_t);
uint32_t openttd_rust_canal_sprite_offset(CanalFeature, uint32_t, uint32_t);
}

/** Table of canal 'feature' sprite groups, the first of CF_END water features. */
inline std::array<WaterFeature, CF_END> &_water_feature = *reinterpret_cast<std::array<WaterFeature, CF_END> *>(openttd_rust_water_feature());

/**
 * Lookup the base sprite to use for a canal.
 * @param feature Which canal feature we want.
 * @param tile Tile index of canal, if appropriate.
 * @return Base sprite returned by GRF, or \c 0 if none.
 */
inline SpriteID GetCanalSprite(CanalFeature feature, TileIndex tile)
{
	return openttd_rust_canal_sprite(feature, tile.base());
}

/**
 * Get the new sprite offset for a water tile.
 * @param feature    For which feature to get the new sprite offset.
 * @param tile       Tile index of the canal/water tile.
 * @param cur_offset Current sprite offset.
 * @return New sprite offset.
 */
inline uint GetCanalSpriteOffset(CanalFeature feature, TileIndex tile, uint cur_offset)
{
	return openttd_rust_canal_sprite_offset(feature, tile.base(), cur_offset);
}

#endif /* NEWGRF_CANAL_H */
