/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file road_cmd.cpp Commands related to road tiles. */

#include "stdafx.h"
#include "economy_type.h"
#include "road.h"
#include "slope_type.h"
#include "sound_type.h"
#include "tile_type.h"

#include "rust/command_cost_services.h"
#include "rust/company_services.h"
#include "rust/rail_command_table.h"
#include "rust/road_command_ffi.h"
#include "rust/road_command_services.h"
#include "rust/services_road.h"
#include "rust/type_registry_ffi.h"
#include "rust/vehicle_services.h"

#include "safeguards.h"

RoadTypeInfo (&_roadtypes)[ROADTYPE_END] = *reinterpret_cast<RoadTypeInfo (*)[ROADTYPE_END]>(openttd_rust_roadtypes());
static_assert(sizeof(RoadTypes) == sizeof(uint64_t) && alignof(RoadTypes) == alignof(uint64_t));
RustVector<RoadType> &_sorted_roadtypes = *openttd_rust_sorted_roadtypes();
RoadTypes &_roadtypes_hidden_mask = *reinterpret_cast<RoadTypes *>(openttd_rust_road_hidden_mask());
RoadTypes &_roadtypes_road = *reinterpret_cast<RoadTypes *>(openttd_rust_road_mask());
RoadTypes &_roadtypes_tram = *reinterpret_cast<RoadTypes *>(openttd_rust_tram_mask());

static_assert(MP_VOID == 7 && DoCommandFlags{DoCommandFlag::AllTiles}.base() == 256);
static_assert(MAX_COMPANIES == 15);
static_assert(PR_BUILD_DEPOT_ROAD == 6 && PR_CLEAR_DEPOT_ROAD == 31 && PR_BUILD_FOUNDATION == 57);
static_assert(OWNER_TOWN.base() == 15 && OWNER_NONE.base() == 16 && INVALID_OWNER.base() == 255);
static_assert(SND_21_ROAD_WORKS == 31);
static_assert(FOUNDATION_NONE == 0 && FOUNDATION_LEVELED == 1 && FOUNDATION_INCLINED_X == 2 && FOUNDATION_INCLINED_Y == 3);
const OpenTTDRoadCommandServices &GetRustRoadCommandServices() noexcept
{
	static const OpenTTDRoadCommandServices services{
		.physics = &GetRustGroundPhysicsServices(),
		.rail_commands = &GetRustRailCommandServices(),
	};
	return services;
}
static const OpenTTDRoadCommandServices *RoadServices() noexcept { return &GetRustRoadCommandServices(); }

void UpdateNearestTownForRoadTiles(bool invalidate)
{
	openttd_rust_road_nearest_towns(RoadServices(), invalidate);
}

#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDRoadCommandServices.hpp"
bool CheckAbi_road_cmd() { return AbiServicesComplete(GetRustRoadCommandServices()); }
