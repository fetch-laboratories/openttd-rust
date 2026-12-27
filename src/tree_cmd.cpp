/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file tree_cmd.cpp Handling of tree tiles. */

#include "stdafx.h"
#include "clear_map.h"
#include "landscape.h"
#include "tree_map.h"
#include "command_func.h"
#include "town.h"
#include "genworld.h"
#include "company_func.h"
#include "sound_func.h"
#include "company_base.h"
#include "core/random_func.hpp"
#include "newgrf_generic.h"
#include "timer/timer_game_tick.h"
#include "tree_cmd.h"
#include "landscape_cmd.h"

#include "table/strings.h"

#include "rust/command_cost_services.h"
#include "rust/command_services_ffi.h"
#include "rust/generation_services.hpp"
#include "rust/landscape_loop_ffi.h"
#include "rust/services_ffi.h"
#include "rust/services_landscape.h"
#include "rust/town_ffi.h"
#include "rust/trees_ffi.h"
#include <exception>
#include <utility>

#include "safeguards.h"

static_assert(MP_CLEAR == 0 && MP_TREES == 4 && MP_WATER == 6);
static_assert(TREE_RAINFOREST == 20 && TREE_CACTUS == 27 && TREE_SUB_TROPICAL == 28 && TREE_TOYLAND == 32 && TREE_INVALID == 255);
static_assert(to_underlying(LandscapeType::Temperate) == 0 && to_underlying(LandscapeType::Arctic) == 1 && to_underlying(LandscapeType::Tropic) == 2 && to_underlying(LandscapeType::Toyland) == 3);
static_assert(CLEAR_GRASS == 0 && CLEAR_ROUGH == 1 && CLEAR_ROCKS == 2 && CLEAR_FIELDS == 3 && CLEAR_DESERT == 5);
static_assert(TROPICZONE_NORMAL == 0 && TROPICZONE_DESERT == 1 && TROPICZONE_RAINFOREST == 2);
static_assert(TREE_GROUND_GRASS == 0 && TREE_GROUND_ROUGH == 1 && TREE_GROUND_SNOW_DESERT == 2 && TREE_GROUND_SHORE == 3 && TREE_GROUND_ROUGH_SNOW == 4);
static_assert(to_underlying(TreeGrowthStage::Growing1) == 0 && to_underlying(TreeGrowthStage::Grown) == 3 && to_underlying(TreeGrowthStage::Dead) == 6);
static_assert(SND_42_RAINFOREST_1 == 66 && SND_43_RAINFOREST_2 == 67 && SND_44_RAINFOREST_3 == 68 && SND_48_RAINFOREST_4 == 72 && SND_34_ARCTIC_SNOW_1 == 52 && SND_39_ARCTIC_SNOW_2 == 57);
static_assert(DIR_N == 0 && DIR_NW == 7);

/** The AbortGenerateWorldSignal thrown by a progress update, held until the Rust entry returns. */
static std::exception_ptr _tree_generation_abort;

/** Run one progress update; on world-generation abort keep the exception and return true. */
template <typename Update>
static bool TreeProgress(Update update) noexcept
{
	try {
		update();
	} catch (...) {
		_tree_generation_abort = std::current_exception();
		return true;
	}
	return false;
}

static const OpenTTDTreeServices &TreeServices() noexcept
{
	static const OpenTTDTreeServices services{
		.cos = [](float v) noexcept { return cosf(v); },
		.progress = []() noexcept { return TreeProgress([] { RustIncreaseGeneratingWorldProgress(GWP_TREE); }); },
		.progress_total = [](uint32_t total) noexcept { return TreeProgress([total] { RustSetGeneratingWorldProgress(GWP_TREE, total); }); },
		.sin = [](float v) noexcept { return sinf(v); },
	};
	return services;
}

/** Rethrow a world-generation abort after the Rust entry returned. */
static void RethrowTreeGenerationAbort(bool aborted)
{
	if (aborted) std::rethrow_exception(std::exchange(_tree_generation_abort, nullptr));
}

void PlaceTreesRandomly()
{
	RethrowTreeGenerationAbort(openttd_rust_trees_place_randomly(&TreeServices(), &GetRustSharedServices()));
}

std::exception_ptr TakeTreeGenerationException() noexcept
{
	return std::exchange(_tree_generation_abort, nullptr);
}

const OpenTTDTreeServices &GetRustTreeServices() noexcept { return TreeServices(); }

OpenTTDTreeLoopSettings GetRustTreeLoopSettings() noexcept
{
	return {
		.size_x = Map::SizeX(),
		.ambient_callback = RustAmbientSoundEnabled(),
	};
}

void InitializeTrees() { openttd_rust_trees_initialize(); }

uint PlaceTreeGroupAroundTile(TileIndex tile, TreeType treetype, uint radius, uint count, bool set_zone)
{
	return openttd_rust_trees_place_group(tile.base(), treetype, radius, count, set_zone, &TreeServices(), &GetRustSharedServices());
}

static void GetTileDesc_Trees(TileIndex tile, TileDesc &td)
{
	TreeType tt = GetTreeType(tile);

	if (IsInsideMM(tt, TREE_RAINFOREST, TREE_CACTUS)) {
		td.str = STR_LAI_TREE_NAME_RAINFOREST;
	} else {
		td.str = tt == TREE_CACTUS ? STR_LAI_TREE_NAME_CACTUS_PLANTS : STR_LAI_TREE_NAME_TREES;
	}

	td.owner[0] = GetTileOwner(tile);
}






extern const TileTypeProcs _tile_type_trees_procs = {
	nullptr,                     // draw_tile_proc, which Rust draws
	nullptr,                     // add_accepted_cargo_proc
	GetTileDesc_Trees,        // get_tile_desc_proc
	nullptr,                     // click_tile_proc
	nullptr,                     // add_produced_cargo_proc
};

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDTreeServices.hpp"
bool CheckAbi_tree_cmd() { return AbiServicesComplete(TreeServices()); }
