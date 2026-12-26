/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_railtype.h NewGRF handling of rail types. */

#ifndef NEWGRF_RAILTYPE_H
#define NEWGRF_RAILTYPE_H

#include "rail.h"
#include "newgrf_commons.h"

extern "C" {
SpriteID openttd_rust_custom_rail_sprite(const OpenTTDRailTypeInfo *, uint32_t, RailTypeSpriteGroup, TileContext, uint32_t *);
SpriteID openttd_rust_custom_signal_sprite(const OpenTTDRailTypeInfo *, uint32_t, SignalType, SignalVariant, SignalState);
uint32_t openttd_rust_inspect_rail_type(uint32_t, uint8_t, bool *);
}

/**
 * Get the sprite to draw for the given tile.
 * @param rti The rail type data (spec).
 * @param tile The tile to get the sprite for.
 * @param rtsg The type of sprite to draw.
 * @param context Where are we drawing the tile?
 * @param[out] num_results If not nullptr, return the number of sprites in the spriteset.
 * @return The sprite to draw.
 */
inline SpriteID GetCustomRailSprite(const RailTypeInfo *rti, TileIndex tile, RailTypeSpriteGroup rtsg, TileContext context = TCX_NORMAL, uint *num_results = nullptr)
{
	return openttd_rust_custom_rail_sprite(rti, tile.base(), rtsg, context, num_results);
}

/**
 * Get the sprite to draw for a given signal on the map.
 * @param rti The rail type data (spec).
 * @param tile The tile to get the sprite for.
 * @param type Signal type.
 * @param var Signal variant.
 * @param state Signal state.
 * @return The sprite to draw.
 */
inline SpriteID GetCustomSignalSprite(const RailTypeInfo *rti, TileIndex tile, SignalType type, SignalVariant var, SignalState state)
{
	return openttd_rust_custom_signal_sprite(rti, tile.base(), type, var, state);
}

RailType GetRailTypeTranslation(uint8_t railtype, const GRFFile *grffile);
uint8_t GetReverseRailTypeTranslation(RailType railtype, const GRFFile *grffile);

void ClearRailTypeLabelList();

#endif /* NEWGRF_RAILTYPE_H */
