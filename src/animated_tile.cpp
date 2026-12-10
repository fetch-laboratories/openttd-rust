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

#include "rust/animation_ffi.h"
#include "rust/station_resolver_ffi.h"
#include "rust/roadstop_resolver_table.h"
#include "rust/airport_resolver_ffi.h"

static const OpenTTDAnimationServices &GetRustAnimationServices() noexcept
{
	static const OpenTTDAnimationServices services{
		.shared = &GetRustSharedServices(),
		.town = &GetRustTownServices(),
		.industries = &GetIndustryRustServices(),
		.construction = &GetIndustryConstructionServices(),
		.industry_tiles = &GetIndustryTileServices(),
	};
	return services;
}
void AddAnimatedTile(TileIndex tile, bool dirty) { openttd_rust_animation_add(tile.base(), dirty); }
void DeleteAnimatedTile(TileIndex tile, bool immediate) { openttd_rust_animation_delete(tile.base(), immediate); }

/* InitializeGame calls this for generated, intro and loaded worlds before
 * commands, PBS, cargo/visits, animation ticks or purchase/render resolvers run.
 * All direct Rust station entries share this process-wide serialized table. */
void InitializeAnimatedTiles() { openttd_rust_airport_exchange(&GetAirportResolverServices()); openttd_rust_animation_exchange(&GetRustAnimationServices()); openttd_rust_station_resolver_exchange(&GetStationResolverServices()); openttd_rust_roadstop_resolver_exchange(&GetRoadStopResolverServices()); openttd_rust_animation_initialize(); }
#include "rust/service_table_check.hpp"
#include "abi-visit-OpenTTDAnimationServices.hpp"
#include "abi-visit-OpenTTDRoadStopResolverServices.hpp"
bool CheckAbi_animated_tile()
{
	return AbiServicesComplete(GetRustAnimationServices()) && AbiServicesComplete(GetRoadStopResolverServices());
}
