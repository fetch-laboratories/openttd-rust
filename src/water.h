/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file water.h Functions related to water (management) */

#ifndef WATER_H
#define WATER_H

#include "water_map.h"
#include "economy_func.h"
#include "tile_cmd.h"
#include "rust/call_ffi.h"

/**
 * Describes the behaviour of a tile during flooding.
 */
enum FloodingBehaviour : uint8_t {
	FLOOD_NONE,    ///< The tile does not flood neighboured tiles.
	FLOOD_ACTIVE,  ///< The tile floods neighboured tiles.
	FLOOD_PASSIVE, ///< The tile does not actively flood neighboured tiles, but it prevents them from drying up.
	FLOOD_DRYUP,   ///< The tile drys up if it is not constantly flooded from neighboured tiles.
};

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_draw_ship_depot_sprite(int32_t x, int32_t y, Axis axis, uint8_t part);
void OPENTTD_RUST_CALL openttd_rust_draw_shore_tile(Slope tileh);
void OPENTTD_RUST_CALL openttd_rust_draw_water_class_ground(uint32_t tile, Slope tileh);
}

/* The faces of `water_cmd/draw.rs`, which describes them. */

inline void DrawShipDepotSprite(int x, int y, Axis axis, DepotPart part) { openttd_rust_draw_ship_depot_sprite(x, y, axis, to_underlying(part)); }
inline void DrawWaterClassGround(const TileInfo *ti) { openttd_rust_draw_water_class_ground(ti->tile.base(), ti->tileh); }
inline void DrawShoreTile(Slope tileh) { openttd_rust_draw_shore_tile(tileh); }

void CheckForDockingTile(TileIndex t);

/**
 * Calculates the maintenance cost of a number of canal tiles.
 * @param num Number of canal tiles.
 * @return Total cost.
 */
inline Money CanalMaintenanceCost(uint32_t num)
{
	return (_price[PR_INFRASTRUCTURE_WATER] * num * (1 + IntSqrt(num))) >> 6; // 6 bits scaling.
}

#endif /* WATER_H */
