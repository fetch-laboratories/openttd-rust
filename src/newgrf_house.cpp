/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_house.cpp Implementation of NewGRF houses. */

#include "stdafx.h"
#include "debug.h"
#include "landscape.h"
#include "newgrf_badge.h"
#include "newgrf_house.h"
#include "newgrf_spritegroup.h"
#include "newgrf_town.h"
#include "company_func.h"
#include "company_base.h"
#include "town.h"
#include "genworld.h"
#include "newgrf_cargo.h"
#include "station_base.h"
#include "viewport_func.h"
#include "rust/house_ffi.h"
#include "rust/house_resolver_table.h"
#include "rust/services_newgrf.h"
#include "rust/town_command_ffi.h"
#include "rust/environment_services.h"

#include "safeguards.h"

const OpenTTDHouseResolverServices &GetHouseResolverServices() noexcept
{
	static const OpenTTDHouseResolverServices services{
		.shared = &GetRustSharedServices(),
		.towns = &GetRustTownServices(),
	};
	return services;
}

/**
 * Construct a resolver for a house.
 * @param house_id House to query.
 * @param tile %Tile containing the house.
 * @param town %Town containing the house.
 * @param callback Callback ID.
 * @param param1 First parameter (var 10) of the callback.
 * @param param2 Second parameter (var 18) of the callback.
 * @param not_yet_constructed House is still under construction.
 * @param initial_random_bits Random bits during construction checks.
 * @param watched_cargo_triggers Cargo types that triggered the watched cargo callback.
 */
HouseScopeResolver::HouseScopeResolver(ResolverObject &ro, HouseID house_id, TileIndex tile, Town *town,
		bool not_yet_constructed, uint8_t initial_random_bits, CargoTypes watched_cargo_triggers, int view)
	: ScopeResolver(ro), context(openttd_rust_house_scope_new(house_id, tile.base(), town, not_yet_constructed, initial_random_bits, watched_cargo_triggers, view))
{
}

HouseResolverObject::HouseResolverObject(HouseID house_id, TileIndex tile, Town *town,
		CallbackID callback, uint32_t param1, uint32_t param2,
		bool not_yet_constructed, uint8_t initial_random_bits, CargoTypes watched_cargo_triggers, int view)
	: SpecializedResolverObject<HouseRandomTriggers>(GetHouseSpec(house_id)->grf_prop.grffile, callback, param1, param2),
	house_scope(*this, house_id, tile, town, not_yet_constructed, initial_random_bits, watched_cargo_triggers, view),
	town_scope(*this, town, not_yet_constructed) // Don't access StorePSA if house is not yet constructed.
{
	openttd_rust_house_resolver_object(this->CommonState(), house_id, tile.base(), not_yet_constructed);
}

GrfSpecFeature HouseResolverObject::GetFeature() const
{
	return GSF_HOUSES;
}

uint32_t HouseResolverObject::GetDebugID() const
{
	return openttd_rust_house_debug_id(&this->house_scope.context);
}


/**
 * Get read-only span of total HouseID building counts.
 * @return span of HouseID building counts.
 */
std::span<const uint> GetBuildingHouseIDCounts()
{
	const auto counts = openttd_rust_town_global_id_counts();
	return {static_cast<const uint *>(counts.data), counts.size};
}


uint32_t HouseScopeResolver::GetVariable(uint8_t variable, uint32_t parameter, bool &available) const
{
	return openttd_rust_house_variable(&GetHouseResolverServices(), &this->context, this->ro.CommonState(), variable, parameter, &available);
}

uint16_t GetHouseCallback(CallbackID callback, uint32_t param1, uint32_t param2, HouseID house_id, Town *town, TileIndex tile, std::span<int32_t> regs100,
		bool not_yet_constructed, uint8_t initial_random_bits, CargoTypes watched_cargo_triggers, int view)
{
	const OpenTTDHouseCallbackArgs args{town, watched_cargo_triggers, param1, param2, tile.base(), view, house_id, callback, initial_random_bits, not_yet_constructed};
	return openttd_rust_house_callback(&args, regs100.data(), regs100.size());
}
