/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file water_cmd.cpp Handling of water tiles. */

#include "stdafx.h"
#include "landscape.h"
#include "command_func.h"
#include "town.h"
#include "news_func.h"
#include "depot_base.h"
#include "depot_func.h"
#include "water.h"
#include "industry_map.h"
#include "strings_func.h"
#include "vehicle_func.h"
#include "sound_func.h"
#include "company_func.h"
#include "clear_map.h"
#include "tree_map.h"
#include "aircraft.h"
#include "effectvehicle_func.h"
#include "tunnelbridge_map.h"
#include "station_base.h"
#include "ai/ai.hpp"
#include "game/game.hpp"
#include "core/random_func.hpp"
#include "core/backup_type.hpp"
#include "timer/timer_game_calendar.h"
#include "company_base.h"
#include "company_gui.h"
#include "newgrf_generic.h"
#include "industry.h"
#include "water_cmd.h"
#include "landscape_cmd.h"
#include "pathfinder/water_regions.h"

#include "table/strings.h"

#include "rust/aircraft_ffi.h"
#include "rust/station_command_ffi.h"
#include "rust/ground_ffi.h"
#include "rust/road_ffi.h"
#include "rust/services_landscape.h"
#include "rust/company_adapter.h"
#include "rust/train_ffi.h"
#include "rust/vehicle_services.h"
#include "rail_cmd.h"
#include "rust/water_command_ffi.h"
#include "abi-table-water_ground.h"
#include "rust/rail_command_ffi.h"
#include "rust/command_services.h"
#include "rust/company_services.h"
#include "rust/services_rail.h"

#include "safeguards.h"


bool IsPossibleDockingTile(Tile t)
{
	return openttd_rust_station_possible_docking(&GetRustStationCommandServices(), TileIndex(t).base());
}

/**
 * Mark the supplied tile as a docking tile if it is suitable for docking.
 * Tiles surrounding the tile are tested to be docks with correct orientation.
 * @param t Tile to test.
 */
void CheckForDockingTile(TileIndex t)
{
	openttd_rust_station_check_docking(&GetRustStationCommandServices(), t.base());
}

/* Rust water.rs and water_cmd.rs keep these water.h values and the three-part lock table. */
static_assert(to_underlying(LockPart::End) == 3);
const OpenTTDWaterCommandServices &GetRustWaterCommandServices() noexcept
{
	static const OpenTTDWaterCommandServices services{
		.command = &GetRustCommandServices(),
		.cost = &GetRustCommandCostServices(),
		.rail = &GetRustRailCommandServices(),
		.shared = &GetRustSharedServices(),
		.water = &GetRustWaterGroundServices(),
	};
	return services;
}


static void GetTileDesc_Water(TileIndex tile, TileDesc &td)
{
	switch (GetWaterTileType(tile)) {
		case WaterTileType::Clear:
			switch (GetWaterClass(tile)) {
				case WaterClass::Sea:   td.str = STR_LAI_WATER_DESCRIPTION_WATER; break;
				case WaterClass::Canal: td.str = STR_LAI_WATER_DESCRIPTION_CANAL; break;
				case WaterClass::River: td.str = STR_LAI_WATER_DESCRIPTION_RIVER; break;
				default: NOT_REACHED();
			}
			break;
		case WaterTileType::Coast: td.str = STR_LAI_WATER_DESCRIPTION_COAST_OR_RIVERBANK; break;
		case WaterTileType::Lock : td.str = STR_LAI_WATER_DESCRIPTION_LOCK;               break;
		case WaterTileType::Depot:
			td.str = STR_LAI_WATER_DESCRIPTION_SHIP_DEPOT;
			td.build_date = GetDepotByTile(tile)->build_date;
			break;
		default: NOT_REACHED();
	}

	td.owner[0] = GetTileOwner(tile);
}


/* Only leaves remain native. */
const OpenTTDWaterGroundServices &GetRustWaterGroundServices() noexcept
{
	static const OpenTTDWaterGroundServices services{
		.aircraft = &GetRustAircraftLeaves(),
		.commands = &GetRustCommandServices(),
		.company = &GetRustCompanyServices(),
		.cost = &GetRustCommandCostServices(),
		.rail_commands = &GetRustRailCommandServices(),
		.road = &GetRustRoadLeaves(),
		.train = &GetTrainServices(),
		.water_regions = openttd_rust_water_regions,
	};
	return services;
}


static bool ClickTile_Water(TileIndex tile)
{
	if (GetWaterTileType(tile) == WaterTileType::Depot) {
		ShowDepotWindow(GetShipDepotNorthTile(tile), VEH_SHIP);
		return true;
	}
	return false;
}

extern const TileTypeProcs _tile_type_water_procs = {
	nullptr,                     // draw_tile_proc, which Rust draws
	nullptr,                     // add_accepted_cargo_proc
	GetTileDesc_Water,        // get_tile_desc_proc
	ClickTile_Water,          // click_tile_proc
	nullptr,                     // add_produced_cargo_proc
};
