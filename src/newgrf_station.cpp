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
		.existing_town = [](ResolverObject *r) noexcept -> TownScopeResolver * { auto &town = static_cast<StationResolverObject *>(r)->town_scope; return town.has_value() ? &*town : nullptr; },
		.make_town = [](ResolverObject *r, Town *t, bool readonly) noexcept -> TownScopeResolver * { return &static_cast<StationResolverObject *>(r)->town_scope.emplace(*r, t, readonly); },
		.shared = &GetRustSharedServices(),
	};

	return services;
}


/* Instantiate StationClass. */
template class NewGRFClass<StationSpec, StationClassID, STAT_CLASS_MAX>;


/* Station Resolver Functions */
StationScopeResolver::StationScopeResolver(ResolverObject &ro, const StationSpec *statspec, BaseStation *st, TileIndex tile)
	: ScopeResolver(ro), tile(state.tile), statspec(state.statspec), cargo_type(state.cargo_type), axis(state.axis)
{
	openttd_rust_station_scope_new(&this->state, statspec, StationRecordOrNull(st), tile.base());
}

/**
 * Get the town scope associated with a station, if it exists.
 * On the first call, the town scope is created (if possible).
 * @return Town scope, if available.
 */
TownScopeResolver *StationResolverObject::GetTown()
{
	return openttd_rust_station_town_scope(&this->station_scope.state, this);
}

ScopeResolver *StationResolverObject::GetScope(VarSpriteGroupScope scope, uint8_t)
{
	return openttd_rust_station_scope(&this->station_scope.state, this, &this->station_scope, &this->default_scope, scope);
}

/* virtual */ uint32_t StationScopeResolver::GetVariable(uint8_t variable, [[maybe_unused]] uint32_t parameter, bool &available) const
{
	return openttd_rust_station_variable(&this->state, this->ro.CommonState(), variable, parameter, &available);
}

GrfSpecFeature StationResolverObject::GetFeature() const
{
	return GSF_STATIONS;
}

uint32_t StationResolverObject::GetDebugID() const
{
	return this->station_scope.statspec->grf_prop.local_id;
}

/**
 * Resolver for stations.
 * @param statspec Station (type) specification.
 * @param base_station Instance of the station.
 * @param tile %Tile of the station.
 * @param callback Callback ID.
 * @param callback_param1 First parameter (var 10) of the callback.
 * @param callback_param2 Second parameter (var 18) of the callback.
 */
StationResolverObject::StationResolverObject(const StationSpec *statspec, BaseStation *base_station, TileIndex tile,
		CallbackID callback, uint32_t callback_param1, uint32_t callback_param2)
	: SpecializedResolverObject<StationRandomTriggers>(statspec->grf_prop.grffile, callback, callback_param1, callback_param2),
	station_scope(*this, statspec, base_station, tile)
{
	openttd_rust_station_resolver_object(this->CommonState(), &this->station_scope.state);
}

uint16_t GetStationCallback(CallbackID callback, uint32_t param1, uint32_t param2, const StationSpec *statspec, BaseStation *st, TileIndex tile, std::span<int32_t> regs100)
{
	return openttd_rust_station_callback(callback, param1, param2, statspec, StationRecordOrNull(st), tile.base(), regs100.data(), regs100.size());
}

const StationSpec *GetStationSpec(TileIndex t)
{
	return openttd_rust_station_spec(t.base());
}

/**
 * Trigger station randomisation
 * @param st station being triggered
 * @param trigger_tile specific tile of platform to trigger
 * @param trigger trigger type
 * @param cargo_type cargo type causing trigger
 */
void TriggerStationRandomisation(BaseStation *st, TileIndex trigger_tile, StationRandomTrigger trigger, CargoType cargo_type)
{
	openttd_rust_station_randomisation(st->record, trigger_tile.base(), static_cast<uint8_t>(trigger), cargo_type);
}
