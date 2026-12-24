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
#include "rust/settings_services.h"
#include "rust/engine_services.h"
#include "rust/airport_resolver_ffi.h"

#include "safeguards.h"

const OpenTTDAirportResolverServices &GetAirportResolverServices() noexcept
{
	static const OpenTTDAirportResolverServices services{
		.airport_psa = RustStationAirportPSA,
		.dummy_fta = RustDummyAirportFTA(),
		.dummy_spec = &_dummy_airport_spec,
		.existing_town = [](ResolverObject *r) noexcept -> TownScopeResolver * { auto &town = static_cast<AirportResolverObject *>(r)->town_scope; return town.has_value() ? &*town : nullptr; },
		.fta_heading = RustAirportLayoutHeading,
		.fta_position = [](const AirportFTAClass *fta, uint32_t index) noexcept { return fta->layout[index].position; },
		.layout = RustStationAirportLayout,
		.make_town = [](ResolverObject *r, Town *t, bool readonly) noexcept -> TownScopeResolver * { return &static_cast<AirportResolverObject *>(r)->town_scope.emplace(*r, t, readonly); },
		.set_airport_psa = RustStationSetAirportPSA,
		.shared = &GetRustSharedServices(),
		.storage = &GetRustStorageServices(),
		.vehicles = &GetRustVehicleServices(),
	};
	return services;
}


/* Instantiate AirportClass. */
template class NewGRFClass<AirportSpec, AirportClassID, APC_MAX>;



static_assert(NUM_AIRPORTS == 128 && NEW_AIRPORT_OFFSET == 10 && AT_INVALID == 254 && INVALID_AIRPORTTILE == 256 && NEW_AIRPORTTILE_OFFSET == 74);

/* virtual */ uint32_t AirportScopeResolver::GetVariable(uint8_t variable, [[maybe_unused]] uint32_t parameter, bool &available) const
{
	return openttd_rust_airport_variable(&this->state, this->ro.CommonState(), variable, parameter, &available);
}

GrfSpecFeature AirportResolverObject::GetFeature() const
{
	return GSF_AIRPORTS;
}

uint32_t AirportResolverObject::GetDebugID() const
{
	return this->airport_scope.state.spec->grf_prop.local_id;
}

AirportScopeResolver::AirportScopeResolver(ResolverObject &ro, TileIndex tile, Station *st, const AirportSpec *spec, uint8_t layout)
	: ScopeResolver(ro)
{
	openttd_rust_airport_scope_new(&this->state, tile.base(), StationRecordOrNull(st), spec, layout);
}

/* virtual */ uint32_t AirportScopeResolver::GetRandomBits() const
{
	return openttd_rust_airport_random_bits(&this->state);
}

/**
 * Store a value into the object's persistent storage.
 * @param pos Position in the persistent storage to use.
 * @param value Value to store.
 */
/* virtual */ void AirportScopeResolver::StorePSA(uint pos, int32_t value)
{
	openttd_rust_storage_airport(&this->state, this->ro.CommonState(), pos, value);
}

/**
 * Get the town scope associated with a station, if it exists.
 * On the first call, the town scope is created (if possible).
 * @return Town scope, if available.
 */
TownScopeResolver *AirportResolverObject::GetTown()
{
	return openttd_rust_airport_town(&this->airport_scope.state, this);
}

ScopeResolver *AirportResolverObject::GetScope(VarSpriteGroupScope scope, uint8_t)
{
	return openttd_rust_airport_scope(&this->airport_scope.state, this, &this->airport_scope, &this->default_scope, scope);
}

/**
 * Constructor of the airport resolver.
 * @param tile %Tile for the callback, only valid for airporttile callbacks.
 * @param st %Station of the airport for which the callback is run, or \c nullptr for build gui.
 * @param spec AirportSpec for which the callback is run.
 * @param layout Layout of the airport to build.
 * @param callback Callback ID.
 * @param param1 First parameter (var 10) of the callback.
 * @param param2 Second parameter (var 18) of the callback.
 */
AirportResolverObject::AirportResolverObject(TileIndex tile, Station *st, const AirportSpec *spec, uint8_t layout,
		CallbackID callback, uint32_t param1, uint32_t param2)
	: ResolverObject(spec->grf_prop.grffile, callback, param1, param2), airport_scope(*this, tile, st, spec, layout)
{
	openttd_rust_airport_resolver_object(this->CommonState(), &this->airport_scope.state);
}

SpriteID GetCustomAirportSprite(const AirportSpec *as, uint8_t layout)
{
	AirportResolverObject object(INVALID_TILE, nullptr, as, layout);
	const auto *group = object.Resolve<ResultSpriteGroup>();
	if (group == nullptr || group->num_sprites == 0) return as->preview_sprite;

	return group->sprite;
}


/**
 * Get a custom text for the airport.
 * @param as The airport type's specification.
 * @param layout The layout index.
 * @param callback The callback to call.
 * @return The custom text.
 */
StringID GetAirportTextCallback(const AirportSpec *as, uint8_t layout, uint16_t callback)
{
	AirportResolverObject object(INVALID_TILE, nullptr, as, layout, (CallbackID)callback);
	std::array<int32_t, 1> regs100;
	uint16_t cb_res = object.ResolveCallback(regs100);
	if (cb_res == CALLBACK_FAILED || cb_res == 0x400) return STR_UNDEFINED;
	if (cb_res == 0x40F) {
		return GetGRFStringID(as->grf_prop.grfid, static_cast<GRFStringID>(regs100[0]));
	}
	if (cb_res > 0x400) {
		ErrorUnknownCallbackResult(as->grf_prop.grfid, callback, cb_res);
		return STR_UNDEFINED;
	}

	return GetGRFStringID(as->grf_prop.grfid, GRFSTR_MISC_GRF_TEXT + cb_res);
}
