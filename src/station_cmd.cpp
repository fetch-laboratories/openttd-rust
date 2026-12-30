/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_cmd.cpp Handling of station tiles. */

#include "stdafx.h"
#include "rust/animation_ffi.h"
#include "core/flatset_type.hpp"
#include "aircraft.h"
#include "viewport_func.h"
#include "command_func.h"
#include "depot_func.h"
#include "town.h"
#include "news_func.h"
#include "train.h"
#include "ship.h"
#include "roadveh.h"
#include "industry.h"
#include "newgrf_cargo.h"
#include "newgrf_debug.h"
#include "newgrf_station.h"
#include "water.h"
#include "tilehighlight_func.h"
#include "strings_func.h"
#include "clear_func.h"
#include "timer/timer_game_calendar.h"
#include "vehicle_func.h"
#include "string_func.h"
#include "animated_tile_func.h"
#include "station_base.h"
#include "station_func.h"
#include "station_kdtree.h"
#include "roadstop_base.h"
#include "waypoint_base.h"
#include "waypoint_func.h"
#include "debug.h"
#include "core/random_func.hpp"
#include "core/container_func.hpp"
#include "company_base.h"
#include "newgrf_airporttiles.h"
#include "order_backup.h"
#include "newgrf_house.h"
#include "company_gui.h"
#include "linkgraph/linkgraph_base.h"
#include "tunnelbridge_map.h"
#include "station_cmd.h"
#include "waypoint_cmd.h"
#include "landscape_cmd.h"
#include "rail_cmd.h"
#include "newgrf_roadstop.h"
#include "timer/timer.h"
#include "timer/timer_game_calendar.h"
#include "timer/timer_game_economy.h"
#include "timer/timer_game_tick.h"
#include "road_func.h"

#include "widgets/station_widget.h"
#include "widgets/misc_widget.h"

#include "table/strings.h"

#include <bitset>

#include "rust/vehicle_services.h"
#include "rust/services_station.h"
#include "rust/station_command_ffi.h"
#include "rust/station_command_table.h"
#include "rust/station_catchment_table.h"
#include "rust/station_service_table.h"
#include "rust/tile_owner_services.h"
#include "rust/command_services.h"
#include "rust/presentation_services.h"
#include "rust/environment_services.h"
#include "rust/company_services.h"
#include "rust/services_road.h"
#include "rust/vehicle_visits_ffi.h"
#include "rust/services_linkgraph.h"
#include "rust/station_lifecycle_ffi.h"
#include "rust/station_resolver_ffi.h"
#include "rust/newgrf_vehicle_ffi.h"

#include "rust/clock_ffi.h"

#include "safeguards.h"

/**
 * Check whether the given tile is a hangar.
 * @param t the tile to of whether it is a hangar.
 * @pre IsTileType(t, MP_STATION)
 * @return true if and only if the tile is a hangar.
 */
bool IsHangar(Tile t)
{
	return openttd_rust_is_hangar(TileIndex(t).base(), &GetAirportResolverServices());
}

/**
 * Look for a station owned by the given company around the given tile area.
 * @param ta the area to search over
 * @param closest_station the closest owned station found so far
 * @param company the company whose stations to look for
 * @param st to 'return' the found station
 * @param filter Filter function
 * @return Succeeded command (if zero or one station found) or failed command (for two or more stations found).
 */


/**
 * Find the closest deleted station of the current company
 * @param tile the tile to search from.
 * @return the closest station or nullptr if too far.
 */

void ClearAllStationCachedNames()
{
	openttd_rust_station_clear_cached_names(&GetRustSharedServices());
}

/**
 * Get a mask of the cargo types that the station accepts.
 * @param st Station to query
 * @return the expected mask
 */
CargoTypes GetAcceptanceMask(const Station *st)
{
	return openttd_rust_station_acceptance_mask(st->record);
}

/**
 * Get the cargo types being produced around the tile (in a rectangle).
 * @param north_tile Northern most tile of area
 * @param w X extent of the area
 * @param h Y extent of the area
 * @param rad Search radius in addition to the given area
 */
CargoArray GetProductionAroundTiles(TileIndex north_tile, int w, int h, int rad)
{
	CargoArray produced{};
	openttd_rust_station_production_around(north_tile.base(), w, h, rad, produced.data(), &GetRustStationCatchmentServices());
	return produced;
}

/**
 * Get the acceptance of cargoes around the tile in 1/8.
 * @param center_tile Center of the search area
 * @param w X extent of area
 * @param h Y extent of area
 * @param rad Search radius in addition to given area
 * @param always_accepted bitmask of cargo accepted by houses and headquarters; can be nullptr
 * @param ind Industry associated with neutral station (e.g. oil rig) or nullptr
 */
CargoArray GetAcceptanceAroundTiles(TileIndex center_tile, int w, int h, int rad, CargoTypes *always_accepted)
{
	CargoArray acceptance{};
	openttd_rust_station_acceptance_around(center_tile.base(), w, h, rad, acceptance.data(), always_accepted, &GetRustStationCatchmentServices());
	return acceptance;
}

static const OpenTTDStationServices _rust_station_services = {
	.delete_station = [](OpenTTDBaseStation *handle) noexcept -> void {
		delete handle->shell;
	},
	.graphs = &GetRustLiveGraphServices(),
	.shared = &GetRustSharedServices(),
};
static const OpenTTDStationLinks _rust_station_links = {
	.graphs = &GetRustLiveGraphServices(),
	.station_resolver = &GetStationResolverServices(),
	.vehicle_resolver = &GetRustVehicleResolverServices(),
};
const OpenTTDStationServices &GetRustStationServices() noexcept { return _rust_station_services; }
const OpenTTDStationLinks &GetRustStationLinks() noexcept { return _rust_station_links; }


/**
 * Check whether we can expand the rail part of the given station.
 * @param st the station to expand
 * @param new_ta the current (and if all is fine new) tile area of the rail part of the station
 * @return Succeeded or failed command.
 */

/**
 * Find a nearby station that joins this station.
 * @tparam T the class to find a station for
 * @tparam error_message the error message when building a station on top of others
 * @tparam F the filter functor type
 * @param existing_station an existing station we build over
 * @param station_to_join the station to join to
 * @param adjacent whether adjacent stations are allowed
 * @param ta the area of the newly build station
 * @param st 'return' pointer for the found station
 * @return command cost with the error or 'okay'
 */


/**
 * Remove a number of tiles from any rail station within the area.
 * @param ta the area to clear station tile from.
 * @param affected_stations the stations affected.
 * @param flags the command flags.
 * @param removal_cost the cost for removing the tile, including the rail.
 * @param keep_rail whether to keep the rail of the station.
 * @tparam T the type of station to remove.
 * @return the number of cleared tiles or an error.
 */

/**
 * Remove a rail station/waypoint
 * @param st The station/waypoint to remove the rail part from
 * @param flags operation to perform
 * @param removal_cost the cost for removing a tile
 * @tparam T the type of station to remove
 * @return cost or failure of operation
 */


/** Recalculate the noise generated by the airports of each town */
void UpdateAirportsNoise()
{
	openttd_rust_station_update_airport_noise(&GetRustStationCommandServices());
}

/**
 * Tests whether the company's vehicles have this station in orders
 * @param station station ID
 * @param include_company If true only check vehicles of \a company, if false only check vehicles of other companies
 * @param company company ID
 */
bool HasStationInUse(StationID station, bool include_company, CompanyID company)
{
	return openttd_rust_station_in_orders(&GetRustStationCommandServices(), station.base(), include_company, company.base());
}


/**
* Callback function that is called after a name is moved
* @param result of the operation
* @param station_id ID of the changed station
*/
void CcMoveStationName(Commands, const CommandCost &result, StationID station_id)
	{
		if (result.Failed()) return;

		ResetObjectToPlace();
		Station *st = Station::Get(station_id);
		SetViewportStationRect(st, false);
	}


void UpdateStationDockingTiles(Station *st)
{
	openttd_rust_station_update_docking(&GetRustStationCommandServices(), st->record);
}

void BuildOilRig(TileIndex tile)
{
	openttd_rust_station_build_oilrig(&GetRustStationCommandServices(), tile.base());
}


/**
 * Clear a single tile of a station.
 * @param tile The tile to clear.
 * @param flags The DoCommand flags related to the "command".
 * @return The cost, or error of clearing.
 */
[[maybe_unused]] static CommandCost ClearTile_Station(TileIndex tile, DoCommandFlags flags)
{
	CommandCost cost, ret, error;
	openttd_rust_station_clear(&GetRustStationCommandServices(), RustCommandCost(&cost), RustCommandCost(&ret), RustCommandCost(&error), tile.base(), flags.base());
	return cost;
}

[[maybe_unused]] static CommandCost TerraformTile_Station(TileIndex tile, DoCommandFlags flags, int z_new, Slope tileh_new)
{
	CommandCost cost;
	openttd_rust_station_terraform(&GetRustStationCommandServices(), RustCommandCost(&cost), tile.base(), flags.base(), z_new, tileh_new);
	return cost;
}


[[maybe_unused]] static CommandCost CheckBuildAbove_Station(TileIndex tile, DoCommandFlags, Axis, int height)
{
	CommandCost cost;
	openttd_rust_station_build_above(&GetRustStationCommandServices(), RustCommandCost(&cost), tile.base(), height);
	return cost;
}

#include "rust/station_command_services.hpp"

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDStationServices.hpp"
#include "abi-visit-OpenTTDStationCommandServices.hpp"
#include "abi-visit-OpenTTDStationCatchmentServices.hpp"
#include "abi-visit-OpenTTDStationLifecycleServices.hpp"
bool CheckAbi_station_cmd()
{
	return AbiServicesComplete(GetRustStationLifecycleServices()) &&
		AbiServicesComplete(GetRustStationCatchmentServices()) &&
		AbiServicesComplete(_rust_station_services) &&
		AbiServicesComplete(GetRustStationCommandServices());
}
