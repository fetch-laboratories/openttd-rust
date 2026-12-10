/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_services_newgrf.h Shared vehicle NewGRF observations and evaluator adapters. */
#ifndef RUST_VEHICLE_SERVICES_NEWGRF_H
#define RUST_VEHICLE_SERVICES_NEWGRF_H
#include "vehicle_services.h"
#include "newgrf_vehicle_table.h"
#include "newgrf_spritegroup_table.h"
#include "engine_services.h"
#include "services_ffi.h"
#include "services_cargo.h"
#include "services_road.h"
#include "../newgrf_engine.h"
#include "../newgrf.h"
#include "../company_base.h"
#include "../aircraft.h"
#include "../ship.h"
#include "../newgrf_badge.h"
#include "../newgrf_railtype.h"
#include "../newgrf_roadtype.h"
#include "../debug.h"
#include "aircraft_ffi.h"
#include "ground_vehicle_ffi.h"
#include "settings_services.h"
#include "cargo_storage_ffi.h"
#include "services_station.h"

/* The members of the vehicle shell Rust reads, each through its one binding. */
const OpenTTDVehicleResolverServices &GetRustVehicleResolverServices() noexcept
{
	static const OpenTTDVehicleResolverServices services{
		.age = RustVehicleRead<int32_t, RustVehicleAgeValue>,
		.aircraft = []() noexcept { return &GetRustAircraftLeaves(); },
		.breakdown_chance = [](OpenTTDVehicle *v) noexcept -> uint8_t { return RustVehicleBreakdownChance(VehicleOf(v)); },
		.breakdown_delay = [](OpenTTDVehicle *v) noexcept -> uint8_t { return RustVehicleBreakdownDelay(VehicleOf(v)); },
		.breakdowns_since_last_service = [](OpenTTDVehicle *v) noexcept -> uint8_t { return RustVehicleBreakdownsSinceService(VehicleOf(v)); },
		.build_year = [](OpenTTDVehicle *v) noexcept -> int32_t { return RustVehicleBuildYear(VehicleOf(v)).base(); },
		.cached_override = [](OpenTTDVehicle *v) noexcept { return Train::From(VehicleOf(v))->tcache.cached_override; },
		.capabilities = &GetRustEngineCapabilitiesServices(),
		.cargo = RustVehicleRead<OpenTTDCargoList *, RustVehicleCargoOwner>,
		.cargo_storage = []() noexcept { return CargoStorageServices(); },
		.cargo_subtype = [](OpenTTDVehicle *v) noexcept -> uint8_t { return RustVehicleCargoSubtype(VehicleOf(v)); },
		.cargo_type = [](OpenTTDVehicle *v) noexcept -> uint8_t { return RustVehicleCargoType(v); },
		.common = []() noexcept { return &GetRustSpriteGroupServices(); },
		.date_of_last_service = RustVehicleLastServiceOf,
		.date_of_last_service_newgrf = [](OpenTTDVehicle *v) noexcept -> int32_t { return RustVehicleCalendarService(VehicleOf(v)).base(); },
		.get_engine_livery = [](uint16_t engine, uint8_t owner, uint16_t first, OpenTTDVehicle *v) noexcept { return GetEngineLivery(EngineID(engine), CompanyID(owner), EngineID(first), VehicleOf(v), LIT_ALL); },
		.get_service_interval = RustVehicleRead<uint16_t, RustVehicleServiceInterval>,
		.index = RustVehicleIndex<OpenTTDVehicle *>,
		.load_unload_ticks = RustVehicleLoadUnloadTicks,
		.max_age = [](OpenTTDVehicle *v) noexcept -> int32_t { return RustVehicleMaxAge(VehicleOf(v)).base(); },
		.random_bits = [](OpenTTDVehicle *v) noexcept { return VehicleOf(v)->random_bits; },
		.reliability = RustVehicleRead<uint16_t, RustVehicleReliability>,
		.reliability_spd_dec = [](OpenTTDVehicle *v) noexcept -> uint16_t { return RustVehicleReliabilityDecay(VehicleOf(v)); },
		.roadtype = [](OpenTTDVehicle *v) noexcept -> RoadType { return RustRoadVehicleType(RoadVehicle::From(VehicleOf(v))); },
		.set_cached_override = [](OpenTTDVehicle *v, const SpriteGroup *group) noexcept { Train::From(VehicleOf(v))->tcache.cached_override = group; },
		.set_random_bits = [](OpenTTDVehicle *v, uint16_t bits) noexcept { RustVehicleSetRandomBits(VehicleOf(v), bits); },
		.set_service_interval = RustVehicleInvoke<RustVehicleSetServiceInterval, uint16_t>,
		.set_waiting_random_triggers = [](OpenTTDVehicle *v, uint8_t triggers) noexcept { VehicleOf(v)->waiting_random_triggers = VehicleRandomTriggers(triggers); },
		.shared = &GetRustSharedServices(),
		.spritenum = RustVehicleRead<uint8_t, RustVehicleSprite>,
		.unitnumber = RustVehicleRead<uint16_t, RustVehicleUnitNumber>,
		.value = RustVehicleRead<int64_t, RustVehicleValue>,
		.vehicle = &GetRustVehicleServices(),
		.waiting_random_triggers = [](OpenTTDVehicle *v) noexcept { return VehicleOf(v)->waiting_random_triggers.base(); },
	};
	return services;
}

#endif /* RUST_VEHICLE_SERVICES_NEWGRF_H */
