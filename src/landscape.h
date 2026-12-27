/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file landscape.h Functions related to OTTD's landscape. */

#ifndef LANDSCAPE_H
#define LANDSCAPE_H

#include "core/geometry_type.hpp"
#include "tile_cmd.h"
#include "rust/call_ffi.h"

static const uint SNOW_LINE_MONTHS = 12; ///< Number of months in the snow line table.
static const uint SNOW_LINE_DAYS   = 32; ///< Number of days in each month in the snow line table.

/**
 * Structure describing the height of the snow line each day of the year
 * @ingroup SnowLineGroup
 */
struct SnowLine {
	uint8_t table[SNOW_LINE_MONTHS][SNOW_LINE_DAYS]; ///< Height of the snow line each day of the year
	uint8_t highest_value = 0; ///< Highest snow line of the year
	uint8_t lowest_value = UINT8_MAX; ///< Lowest snow line of the year
};

bool IsSnowLineSet();
uint8_t GetSnowLine();
uint8_t LowestSnowLine();
void ClearSnowLine();


int GetSlopeZInCorner(Slope tileh, Corner corner);
std::tuple<Slope, int> GetFoundationSlope(TileIndex tile);

uint GetPartialPixelZ(int x, int y, Slope corners);
int GetSlopePixelZ(int x, int y, bool ground_vehicle = false);

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_draw_foundation(TileInfo *ti, Foundation f);
void OPENTTD_RUST_CALL openttd_rust_get_slope_pixel_z_on_edge(Slope tileh, DiagDirection edge, int32_t *z1, int32_t *z2);
uint8_t OPENTTD_RUST_CALL openttd_rust_has_foundation_ne(uint32_t tile, Slope slope_here, uint32_t z_here);
uint8_t OPENTTD_RUST_CALL openttd_rust_has_foundation_nw(uint32_t tile, Slope slope_here, uint32_t z_here);
}

/* The faces of `landscape/foundation.rs`, which describes them. */

inline void GetSlopePixelZOnEdge(Slope tileh, DiagDirection edge, int &z1, int &z2) { openttd_rust_get_slope_pixel_z_on_edge(tileh, edge, &z1, &z2); }
inline bool HasFoundationNW(TileIndex tile, Slope slope_here, uint z_here) { return openttd_rust_has_foundation_nw(tile.base(), slope_here, z_here) != 0; }
inline bool HasFoundationNE(TileIndex tile, Slope slope_here, uint z_here) { return openttd_rust_has_foundation_ne(tile.base(), slope_here, z_here) != 0; }
inline void DrawFoundation(TileInfo *ti, Foundation f) { openttd_rust_draw_foundation(ti, f); }

/**
 * Determine the Z height of a corner relative to TileZ.
 *
 * @pre The slope must not be a halftile slope.
 *
 * @param tileh The slope.
 * @param corner The corner.
 * @return Z position of corner relative to TileZ.
 */
inline int GetSlopePixelZInCorner(Slope tileh, Corner corner)
{
	return GetSlopeZInCorner(tileh, corner) * TILE_HEIGHT;
}

/**
 * Get slope of a tile on top of a (possible) foundation
 * If a tile does not have a foundation, the function returns the same as GetTilePixelSlope.
 *
 * @param tile The tile of interest.
 * @return The slope on top of the foundation and the z of the foundation.
 */
inline std::tuple<Slope, int> GetFoundationPixelSlope(TileIndex tile)
{
	auto [s, z] = GetFoundationSlope(tile);
	return {s, z * TILE_HEIGHT};
}

/**
 * Map 3D world or tile coordinate to equivalent 2D coordinate as used in the viewports and smallmap.
 * @param x X world or tile coordinate (runs in SW direction in the 2D view).
 * @param y Y world or tile coordinate (runs in SE direction in the 2D view).
 * @param z Z world or tile coordinate (runs in N direction in the 2D view).
 * @return Equivalent coordinate in the 2D view.
 * @see RemapCoords2
 */
inline Point RemapCoords(int x, int y, int z)
{
	Point pt;
	pt.x = (y - x) * 2 * ZOOM_BASE;
	pt.y = (y + x - z) * ZOOM_BASE;
	return pt;
}

/**
 * Map 2D viewport or smallmap coordinate to 3D world or tile coordinate.
 * Function assumes <tt>z == 0</tt>. For other values of \p z, add \p z to \a y before the call.
 * @param x X coordinate of the 2D coordinate.
 * @param y Y coordinate of the 2D coordinate.
 * @return X and Y components of equivalent world or tile coordinate.
 * @note Inverse of #RemapCoords function. Smaller values may get rounded.
 * @see InverseRemapCoords2
 */
inline Point InverseRemapCoords(int x, int y)
{
	Point pt = {(y * 2 - x) >> (2 + ZOOM_BASE_SHIFT), (y * 2 + x) >> (2 + ZOOM_BASE_SHIFT)};
	return pt;
}

extern "C" void OPENTTD_RUST_CALL openttd_rust_inverse_remap_coords2(int32_t x, int32_t y, Point *pt);

/**
 * Map 2D viewport or smallmap coordinate to 3D world or tile coordinate.
 * Function takes into account height of tiles and foundations.
 * @param x X viewport 2D coordinate.
 * @param y Y viewport 2D coordinate.
 * @return 3D world coordinate of point visible at the given screen coordinate (3D perspective).
 */
inline Point InverseRemapCoords2(int x, int y)
{
	Point pt;
	openttd_rust_inverse_remap_coords2(x, y, &pt);
	return pt;
}

uint ApplyFoundationToSlope(Foundation f, Slope &s);
/**
 * Applies a foundation to a slope.
 *
 * @pre      Foundation and slope must be valid combined.
 * @param f  The #Foundation.
 * @param s  The #Slope to modify.
 * @return   Increment to the tile Z coordinate.
 */
inline uint ApplyPixelFoundationToSlope(Foundation f, Slope &s)
{
	return ApplyFoundationToSlope(f, s) * TILE_HEIGHT;
}

void InitializeLandscape();

#endif /* LANDSCAPE_H */
