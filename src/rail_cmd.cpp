/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file rail_cmd.cpp Handling of rail tiles. */

#include "stdafx.h"
#include "economy_type.h"
#include "order_type.h"
#include "rail_map.h"
#include "slope_type.h"

#include "rust/type_registry_ffi.h"
#include "rust/services_rail.h"

#include "safeguards.h"

RailTypeInfo (&_railtypes)[RAILTYPE_END] = *reinterpret_cast<RailTypeInfo (*)[RAILTYPE_END]>(openttd_rust_railtypes());
static_assert(sizeof(RailTypes) == sizeof(uint64_t) && alignof(RailTypes) == alignof(uint64_t));
RustVector<RailType> &_sorted_railtypes = *openttd_rust_sorted_railtypes();
RailTypes &_railtypes_hidden_mask = *reinterpret_cast<RailTypes *>(openttd_rust_rail_hidden_mask());

/* Rust owns the rail track, depot and signal commands and the rail clear,
 * owner, terraform and build-above tile procs (rail_cmd.rs). Map, pools, company
 * counters and command results use typed native services. */
#include "rust/rail_command_table.h"
#include "rust/train_ffi.h"
#include "rust/command_cost_services.h"
#include "rust/company_services.h"
#include "rust/vehicle_services.h"

static_assert(PR_BUILD_SIGNALS == 3 && PR_BUILD_DEPOT_TRAIN == 5 && PR_CLEAR_ROUGH == 23 && PR_CLEAR_SIGNALS == 28);
static_assert(PR_CLEAR_DEPOT_TRAIN == 30 && PR_CLEAR_WATER == 34 && PR_BUILD_FOUNDATION == 57);
static_assert(INVALID_ROADTYPE == 63 && ROAD_X == 10 && ROAD_Y == 5);
static_assert(to_underlying(RailGroundType::Barren) == 0 && to_underlying(RailGroundType::HalfTileWater) == 13);
static_assert(to_underlying(RailTileType::Normal) == 0 && to_underlying(RailTileType::Signals) == 1 && to_underlying(RailTileType::Depot) == 3);
static_assert(OWNER_WATER.base() == 0x11 && OWNER_DEITY.base() == 0x12 && OT_LOADING == 3 && SIGTYPE_LAST == 5);
static_assert(FOUNDATION_RAIL_W == 10 && FOUNDATION_RAIL_N == 13 && FOUNDATION_INVALID == 0xFF);

const OpenTTDRailCommandServices &GetRustRailCommandServices() noexcept
{
	static const OpenTTDRailCommandServices services{
		.command = &GetRustCommandServices(),
		.cost = &GetRustCommandCostServices(),
		.shared = &GetRustSharedServices(),
		.train = &GetTrainServices(),
	};
	return services;
}
