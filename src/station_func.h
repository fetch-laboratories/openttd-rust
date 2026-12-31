/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_func.h Functions related to stations. */

#ifndef STATION_FUNC_H
#define STATION_FUNC_H

#include "rust/call_ffi.h"
#include "rail_type.h"
#include "road_type.h"
#include "vehicle_type.h"
#include "economy_func.h"
#include "rail.h"
#include "road.h"
#include "linkgraph/linkgraph_type.h"
#include "industry_type.h"


void ShowStationViewWindow(StationID station);
void ClearAllStationCachedNames();

CargoArray GetProductionAroundTiles(TileIndex tile, int w, int h, int rad);
CargoArray GetAcceptanceAroundTiles(TileIndex tile, int w, int h, int rad, CargoTypes *always_accepted = nullptr);

CargoTypes GetAcceptanceMask(const Station *st);

extern "C" void OPENTTD_RUST_CALL openttd_rust_station_picker_draw_sprite(int32_t x, int32_t y, uint8_t st, RailType railtype, RoadType roadtype, uint8_t image);
/** The face of `station_cmd/draw.rs`, which describes it. */
inline void StationPickerDrawSprite(int x, int y, StationType st, RailType railtype, RoadType roadtype, int image) { openttd_rust_station_picker_draw_sprite(x, y, to_underlying(st), railtype, roadtype, image); }

bool HasStationInUse(StationID station, bool include_company, CompanyID company);

void UpdateStationDockingTiles(Station *st);

void UpdateAirportsNoise();

/**
 * Calculates the maintenance cost of a number of station tiles.
 * @param num Number of station tiles.
 * @return Total cost.
 */
inline Money StationMaintenanceCost(uint32_t num)
{
	return (_price[PR_INFRASTRUCTURE_STATION] * num * (1 + IntSqrt(num))) >> 7; // 7 bits scaling.
}

Money AirportMaintenanceCost(Owner owner);

#endif /* STATION_FUNC_H */
