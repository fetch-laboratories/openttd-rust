/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file industry_cmd.cpp Handling of industry tiles. */

#include "stdafx.h"
#include "misc/history_type.hpp"
#include "misc/history_func.hpp"
#include "clear_map.h"
#include "industry.h"
#include "station_base.h"
#include "landscape.h"
#include "viewport_func.h"
#include "command_func.h"
#include "town.h"
#include "news_func.h"
#include "cheat_type.h"
#include "company_base.h"
#include "genworld.h"
#include "tree_map.h"
#include "newgrf_cargo.h"
#include "newgrf_debug.h"
#include "newgrf_industrytiles.h"
#include "water.h"
#include "strings_func.h"
#include "window_func.h"
#include "vehicle_func.h"
#include "sound_func.h"
#include "animated_tile_func.h"
#include "effectvehicle_func.h"
#include "effectvehicle_base.h"
#include "ai/ai.hpp"
#include "core/pool_func.hpp"
#include "subsidy_func.h"
#include "core/backup_type.hpp"
#include "object_base.h"
#include "game/game.hpp"
#include "error.h"
#include "string_func.h"
#include "industry_cmd.h"
#include "landscape_cmd.h"
#include "terraform_cmd.h"
#include "map_func.h"
#include "timer/timer.h"
#include "timer/timer_game_calendar.h"
#include "timer/timer_game_economy.h"
#include "timer/timer_game_tick.h"

#include "table/strings.h"

#include "rust/industry_generation_adapter.hpp"
#include "rust/subsidy_ffi.h"
#include "rust/landscape_loop_ffi.h"
#include "rust/ground_ffi.h"
#include "rust/company_services.h"
#include "rust/environment_services.h"
#include "rust/services_newgrf.h"
#include "rust/industry_resolver_ffi.h"
#include "rust/industry_table.h"
#include "rust/orders_ffi.h"
#include "rust/session_ffi.h"
const OpenTTDIndustryGenerationServices &GetIndustryGenerationServices();
const OpenTTDIndustryTilePolicyServices &GetIndustryTilePolicyServices() noexcept;

#include "rust/services_landscape.h"
#include "rust/command_services.h"

#include "rust/services_newgrf.h"
#include "rust/industry_resolver_ffi.h"


#include "rust/clock_ffi.h"

#include "safeguards.h"

/** The industry pool's place in PoolBase::Clean. */
static RustRecordPoolBase _industry_pool_base(PoolType::Normal, openttd_rust_industry_pool());



/**
 * Retrieve the type for this industry.  Although it is accessed by a tile,
 * it will return the general type of industry, and not the sprite index
 * as would do GetIndustryGfx.
 * @param tile that is queried
 * @pre IsTileType(tile, MP_INDUSTRY)
 * @return general type for this industry, as defined in industry.h
 */
IndustryType GetIndustryType(Tile tile)
{
	assert(IsTileType(tile, MP_INDUSTRY));

	const Industry *ind = GetIndustryByTile(tile);
	assert(ind != nullptr);
	return ind->type;
}

/**
 * Accessor for array _industry_specs.
 * This will ensure at once : proper access and
 * not allowing modifications of it.
 * @param thistype of industry (which is the index in _industry_specs)
 * @pre thistype < NUM_INDUSTRYTYPES
 * @return a pointer to the corresponding industry spec
 */
const IndustrySpec *GetIndustrySpec(IndustryType thistype)
{
	assert(thistype < NUM_INDUSTRYTYPES);
	return &openttd_rust_industry_specs()[thistype];
}

/**
 * Accessor for array _industry_tile_specs.
 * This will ensure at once : proper access and
 * not allowing modifications of it.
 * @param gfx of industrytile (which is the index in _industry_tile_specs)
 * @pre gfx < INVALID_INDUSTRYTILE
 * @return a pointer to the corresponding industrytile spec
 */
const IndustryTileSpec *GetIndustryTileSpec(IndustryGfx gfx)
{
	assert(gfx < NUM_INDUSTRYTILES);
	return &openttd_rust_industry_tile_specs()[gfx];
}

const OpenTTDIndustryLoopServices &GetRustIndustryLoopServices() noexcept
{
	static const OpenTTDIndustryLoopServices services{
		.production = &GetIndustryRustServices(),
	};
	return services;
}


/**
 * Check whether the tile is a forest.
 * @param tile the tile to investigate.
 * @return true if and only if the tile is a forest
 */
bool IsTileForestIndustry(TileIndex tile)
{
	return openttd_rust_industry_forest(tile.base(), &GetIndustryRustServices());
}


/**
 * Check the conditions of #CHECK_NOTHING (Always succeeds).
 * @return Succeeded or failed command.
 */


/**
 * Are the tiles of the industry free?
 * @param tile                    Position to check.
 * @param layout                  Industry tiles table.
 * @param type                    Type of the industry.
 * @return Failed or succeeded command.
 */



/**
 * This function will create random industries during game creation.
 * It will scale the amount of industries by mapsize and difficulty level.
 */
void GenerateIndustries()
{
	OpenTTDIndustryGenerationContext context;
	if (!openttd_rust_industry_generate(&context, &GetIndustryRustServices(), &GetIndustryGenerationServices())) std::rethrow_exception(context.cancellation);
}

/**
 * Protects an industry from closure if the appropriate flags and conditions are met
 * CanCloseLastInstance must be set (which, by default, it is not) and the
 * count of industries of this type must one (or lower) in order to be protected
 * against closure.
 * @param type IndustryType been queried
 * @result true if protection is on, false otherwise (except for oil wells)
 */


/**
 * Report news that industry production has changed significantly
 *
 * @param ind Industry with changed production
 * @param cargo Cargo type that has changed
 * @param percent Percentage of change (>0 means increase, <0 means decrease)
 */



/**
 * Is an industry with the spec a raw industry?
 * @return true if it should be handled as a raw industry
 */
bool IsRawIndustry(const IndustrySpec *spec)
{
	return openttd_rust_industry_spec_raw(spec);
}

/**
 * Get the cost for constructing this industry
 * @return the cost (inflation corrected etc)
 */
Money GetConstructionCost(const IndustrySpec *spec)
{
	return openttd_rust_industry_construction_cost(spec);
}

/**
 * Determines whether this industrytype uses standard/newgrf production changes.
 * @return true if original economy is used.
 */
bool UsesOriginalEconomy(const IndustrySpec *spec)
{
	return openttd_rust_industry_original_economy(spec);
}

/** Industry world services with immediate effects. Script event services only enqueue
	* events; construction, landscape clearing and industry destruction can reenter Rust.
	* Their CommandCost failures are handled by the native transactions. */

/** One typed noexcept slot per original operation, in sorted abi-table-industry.h order. */
static const OpenTTDIndustryServices _industry_services = {
	.resolver = &GetIndustryResolverServices(),
	.shared = &GetRustSharedServices(),
};
const OpenTTDIndustryServices &GetIndustryRustServices() { return _industry_services; }

const OpenTTDIndustryGenerationServices &GetIndustryGenerationServices()
{
	static const OpenTTDIndustryGenerationServices services = {
		/* Only AbortGenerateWorldSignal is ordinary here. Retain the native
		 * exception on this stack frame and rethrow after the Rust entry returns. */
		.increase_progress = [](OpenTTDIndustryGenerationContext *context, bool water) noexcept -> bool {
			return RunGenerationProgress(context, [&] { RustIncreaseGeneratingWorldProgress(water ? GWP_WATER_INDUSTRY : GWP_LAND_INDUSTRY); });
		},
		.set_progress = [](OpenTTDIndustryGenerationContext *context, bool water, uint32_t total) noexcept -> bool {
			return RunGenerationProgress(context, [&] { RustSetGeneratingWorldProgress(water ? GWP_WATER_INDUSTRY : GWP_LAND_INDUSTRY, total); });
		},
	};
	return services;
}

const OpenTTDIndustryTileServices &GetIndustryTileServices() noexcept
{
	static const OpenTTDIndustryTileServices services = {
		.resolver = []() noexcept { return &GetIndustryResolverServices(); },
		.shared = &GetRustSharedServices(),
	};
	return services;
}

const OpenTTDIndustryTilePolicyServices &GetIndustryTilePolicyServices() noexcept
{
	static const OpenTTDIndustryTilePolicyServices services = {
		.object_in_way = [](OpenTTDIndustryCost *out, const OpenTTDIndustrySpecHandle *spec) noexcept { *out = CommandCostWithParam(STR_ERROR_GENERIC_OBJECT_IN_THE_WAY, reinterpret_cast<const IndustrySpec *>(spec)->name); },
		.command_checks = &GetRustCommandServices(),
	};
	return services;
}

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDIndustryResolverServices.hpp"
#include "abi-visit-OpenTTDIndustryServices.hpp"
#include "abi-visit-OpenTTDIndustryGenerationServices.hpp"
#include "abi-visit-OpenTTDIndustryTileServices.hpp"
#include "abi-visit-OpenTTDIndustryTilePolicyServices.hpp"
bool CheckAbi_industry_cmd()
{
	return AbiServicesComplete(GetIndustryResolverServices()) &&
		AbiServicesComplete(GetIndustryRustServices()) &&
		AbiServicesComplete(GetIndustryGenerationServices()) &&
		AbiServicesComplete(GetIndustryTileServices()) &&
		AbiServicesComplete(GetIndustryTilePolicyServices());
}
