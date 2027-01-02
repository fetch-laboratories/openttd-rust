/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file rail_map.h Hides the direct accesses to the map array with map accessors */

#ifndef RAIL_MAP_H
#define RAIL_MAP_H

#include "rail_type.h"
#include "depot_type.h"
#include "signal_func.h"
#include "tile_map.h"
#include "water_map.h"
#include "signal_type.h"


/** Different types of Rail-related tiles */
enum class RailTileType : uint8_t {
	Normal = 0, ///< Normal rail tile without signals
	Signals = 1, ///< Normal rail tile with signals
	Depot = 3, ///< Depot (one entrance)
};

/**
 * Returns the RailTileType (normal with or without signals,
 * waypoint or depot).
 * @param t the tile to get the information from
 * @pre IsTileType(t, MP_RAILWAY)
 * @return the RailTileType
 */
[[debug_inline]] inline static RailTileType GetRailTileType(Tile t)
{
	assert(IsTileType(t, MP_RAILWAY));
	return static_cast<RailTileType>(GB(t.m5(), 6, 2));
}

/**
 * Is this rail tile a rail depot?
 * @param t the tile to get the information from
 * @pre IsTileType(t, MP_RAILWAY)
 * @return true if and only if the tile is a rail depot
 */
[[debug_inline]] inline static bool IsRailDepot(Tile t)
{
	return GetRailTileType(t) == RailTileType::Depot;
}

/**
 * Is this tile rail tile and a rail depot?
 * @param t the tile to get the information from
 * @return true if and only if the tile is a rail depot
 */
[[debug_inline]] inline static bool IsRailDepotTile(Tile t)
{
	return IsTileType(t, MP_RAILWAY) && IsRailDepot(t);
}

/**
 * Gets the rail type of the given tile
 * @param t the tile to get the rail type from
 * @return the rail type of the tile
 */
inline RailType GetRailType(Tile t)
{
	return (RailType)GB(t.m8(), 0, 6);
}

/**
 * Sets the rail type of the given tile
 * @param t the tile to set the rail type of
 * @param r the new rail type for the tile
 */
inline void SetRailType(Tile t, RailType r)
{
	SB(t.m8(), 0, 6, r);
}

RailType GetTileRailType(Tile tile);

/** The ground 'under' the rail */
enum class RailGroundType : uint8_t {
	Barren = 0, ///< Nothing (dirt)
	Grass = 1, ///< Grassy
	FenceNW = 2, ///< Grass with a fence at the NW edge
	FenceSE = 3, ///< Grass with a fence at the SE edge
	FenceSENW = 4, ///< Grass with a fence at the NW and SE edges
	FenceNE = 5, ///< Grass with a fence at the NE edge
	FenceSW = 6, ///< Grass with a fence at the SW edge
	FenceNESW = 7, ///< Grass with a fence at the NE and SW edges
	FenceVert1 = 8, ///< Grass with a fence at the eastern side
	FenceVert2 = 9, ///< Grass with a fence at the western side
	FenceHoriz1 = 10, ///< Grass with a fence at the southern side
	FenceHoriz2 = 11, ///< Grass with a fence at the northern side
	SnowOrDesert = 12, ///< Icy or sandy
	HalfTileWater = 13, ///< Grass with a fence and shore or water on the free halftile
	HalfTileSnow = 14, ///< Snow only on higher part of slope (steep or one corner raised)
};


#endif /* RAIL_MAP_H */
