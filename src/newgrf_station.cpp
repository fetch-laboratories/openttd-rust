/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file newgrf_station.cpp Functions for dealing with station classes and custom stations. */

#include "stdafx.h"
#include "debug.h"
#include "station_base.h"
#include "waypoint_base.h"
#include "roadstop_base.h"
#include "newgrf_badge.h"
#include "newgrf_cargo.h"
#include "newgrf_station.h"
#include "newgrf_airport.h"
#include "newgrf_spritegroup.h"
#include "town.h"
#include "newgrf_town.h"
#include "company_func.h"
#include "tunnelbridge_map.h"
#include "rust/services_station.h"
#include "rust/station_resolver_ffi.h"
#include "rust/station_resolver_table.h"
#include "rust/services_rail.h"
#include "timer/timer_game_calendar.h"

#include "table/strings.h"

#include "newgrf_class_func.h"

#include "safeguards.h"


static_assert(HVOT_WAYPOINT == (1 << 6));
static_assert(ATP_TTDP_LARGE == 1 && CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base() == 701265);
static_assert(VSG_SCOPE_SELF == 0 && VSG_SCOPE_PARENT == 1);
static_assert(to_underlying(GoodsEntry::State::Acceptance) == 0 && to_underlying(GoodsEntry::State::Rating) == 1);
static_assert(to_underlying(GoodsEntry::State::EverAccepted) == 2 && to_underlying(GoodsEntry::State::LastMonth) == 3);
static_assert(to_underlying(GoodsEntry::State::CurrentMonth) == 4 && to_underlying(GoodsEntry::State::AcceptedBigtick) == 5);

const OpenTTDCargoStorageServices *CargoStorageServices();
const OpenTTDStationResolverServices &GetStationResolverServices() noexcept
{
	static const OpenTTDStationResolverServices services{
		.cargo = CargoStorageServices(),
		.shared = &GetRustSharedServices(),
	};

	return services;
}


/* Instantiate StationClass. */
template class NewGRFClass<StationSpec, StationClassID, STAT_CLASS_MAX>;

uint16_t GetStationCallback(CallbackID callback, uint32_t param1, uint32_t param2, const StationSpec *statspec, BaseStation *st, TileIndex tile, std::span<int32_t> regs100)
{
	return openttd_rust_station_callback(callback, param1, param2, statspec, StationRecordOrNull(st), tile.base(), regs100.data(), regs100.size());
}
