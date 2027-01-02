/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_airport.cpp NewGRF handling of airports. */

#include "stdafx.h"
#include "debug.h"
#include "timer/timer_game_calendar.h"
#include "newgrf_badge.h"
#include "newgrf_spritegroup.h"
#include "newgrf_text.h"
#include "station_base.h"
#include "newgrf_airporttiles.h"
#include "town.h"
#include "newgrf_town.h"

#include "table/strings.h"

#include "newgrf_class_func.h"

#include "rust/services_station.h"
#include "rust/engine_services.h"
#include "rust/airport_resolver_table.h"

#include "safeguards.h"

const OpenTTDAirportResolverServices &GetAirportResolverServices() noexcept
{
	static const OpenTTDAirportResolverServices services{
		.shared = &GetRustSharedServices(),
		.vehicles = &GetRustVehicleServices(),
	};
	return services;
}


/* Instantiate AirportClass. */
template class NewGRFClass<AirportSpec, AirportClassID, APC_MAX>;



static_assert(NUM_AIRPORTS == 128 && NEW_AIRPORT_OFFSET == 10 && AT_INVALID == 254 && INVALID_AIRPORTTILE == 256 && NEW_AIRPORTTILE_OFFSET == 74);

AirportScopeResolver::AirportScopeResolver(ResolverObject &ro, TileIndex tile, Station *st, const AirportSpec *spec, uint8_t layout)
	: ScopeResolver(ro)
{
	openttd_rust_airport_scope_new(&this->state, tile.base(), StationRecordOrNull(st), spec, layout);
}
