/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file animated_tile.cpp Everything related to animated tiles. */

#include "stdafx.h"
#include "animated_tile_func.h"
#include "animated_tile_map.h"
#include "tile_cmd.h"
#include "viewport_func.h"
#include "framerate_type.h"

#include "safeguards.h"

#include "industry.h"
#include "rust/animation_table.h"
#include "rust/station_resolver_ffi.h"
#include "rust/roadstop_resolver_table.h"
#include "rust/airport_resolver_ffi.h"

static const OpenTTDAnimationServices &GetRustAnimationServices() noexcept
{
	static const OpenTTDAnimationServices services{
		.industries = &GetIndustryRustServices(),
		.shared = &GetRustSharedServices(),
		.town = &GetRustTownServices(),
	};
	return services;
}
void AddAnimatedTile(TileIndex tile, bool dirty) { openttd_rust_animation_add(tile.base(), dirty); }
void DeleteAnimatedTile(TileIndex tile, bool immediate) { openttd_rust_animation_delete(tile.base(), immediate); }

/* Bound before main() for the process: commands, PBS, cargo, visits, animation ticks and the resolvers
 * of purchase lists and drawing all read these tables. */
[[maybe_unused]] static const bool _rust_airport_resolver_bound = (openttd_rust_airport_exchange(&GetAirportResolverServices()), true);
[[maybe_unused]] static const bool _rust_animation_bound = (openttd_rust_animation_exchange(&GetRustAnimationServices()), true);
[[maybe_unused]] static const bool _rust_station_resolver_bound = (openttd_rust_station_resolver_exchange(&GetStationResolverServices()), true);
[[maybe_unused]] static const bool _rust_roadstop_resolver_bound = (openttd_rust_roadstop_resolver_exchange(&GetRoadStopResolverServices()), true);
#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDRoadStopResolverServices.hpp"
bool CheckAbi_animated_tile()
{
	return AbiServicesComplete(GetRoadStopResolverServices());
}
