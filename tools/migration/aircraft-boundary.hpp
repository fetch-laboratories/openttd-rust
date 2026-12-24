/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file aircraft-boundary.hpp Strict native fixture defaults for the direct aircraft ABI. */
#ifndef OPENTTD_AIRCRAFT_BOUNDARY_HPP
#define OPENTTD_AIRCRAFT_BOUNDARY_HPP
#include "rust/aircraft_ffi.h"
#include "rust/airport_resolver_ffi.h"
#include "rust/engine_capabilities_ffi.h"
#include "engine-pool.hpp"
#include "rust/station_command_ffi.h"
#include "rust/station_command_table.h"
#include "rust/station_service_ffi.h"
#include "rust/station_service_table.h"
#include "rust/services_assert.h"
#include "rust/shared_services_table.h"
#include "rust/vehicle_services_table.h"
#include <cstdlib>
#include <cstdio>
#include <memory>
/* Every function pointer is valid. A fixture explicitly supplies every service
 * it expects to use, so an unexpected crossing fails instead of silently passing. */
static OpenTTDAirportResolverServices &AircraftTestAirportServices() { static OpenTTDAirportResolverServices services; return services; }
static OpenTTDStationCommandServices &AircraftTestAirportCommands() { static OpenTTDStationCommandServices commands; return commands; }
static OpenTTDStationServices &AircraftTestAirportWorld() { static OpenTTDStationServices world; return world; }
extern "C" const AirportSpec *openttd_test_airport_spec_fsm(const void *);
/**
 * Give the airport the fixture's stations name, type 0, and the dummy airport `fsm` as their
 * state machine, in the members Rust reads; the airport table's dummy spec is the one the
 * export returns.
 */
static void AircraftTestAirportFsm(const void *fsm)
{
	AircraftTestAirportServices().dummy_spec = openttd_test_airport_spec_fsm(fsm);
}
/* The engine every fixture aircraft has, through the engine capabilities its vehicle resolver
 * table names, linked to the fixture's vehicle and shared tables; the other capabilities keep
 * their abort defaults. */
static OpenTTDEngineCapabilitiesServices &AircraftTestCapabilities(const OpenTTDVehicleServices &vehicle, const OpenTTDSharedServices &shared)
{
	static std::unique_ptr<OpenTTDEngine, decltype(&openttd_rust_engine_destroy)> engine{
		[] {
			auto *record = openttd_rust_engine_new();
			openttd_rust_engine_construct(record, VEH_AIRCRAFT, UINT16_MAX);
			record->vehicle_info.aircraft.subtype = 1;
			return record;
		}(), openttd_rust_engine_destroy};
	static OpenTTDEngineCapabilitiesServices capabilities{};
	static FixtureEnginePool engines;
	engines.Put(0, engine.get());
	capabilities.pool = &engines.address;
	capabilities.shared = &shared;
	capabilities.vehicles = &vehicle;
	return capabilities;
}
static OpenTTDAircraftLeaves AircraftTestLeaves(OpenTTDVehicleServices &vehicle, OpenTTDSharedServices &shared)
{
	OpenTTDAircraftLeaves leaves{};
	leaves.vehicle = &vehicle;
	leaves.shared = &shared;
	shared.context = nullptr;
	/* Pure airport selection runs in Rust over the spec slots; the fixture's airport is slot 0,
	 * whose state machine is a tag. Unexpected services retain abort defaults. */
	static int airport_tag;
	/* This fixture links no src/rust/services.cpp, which binds the game's assertion: a failed
	 * native assertion ends it. */
	openttd_rust_assert_bind([](const char *, size_t, const char *, size_t, uint32_t) noexcept { std::abort(); }, nullptr);
	auto &runtime = AircraftTestAirportServices(); runtime = OpenTTDAirportResolverServices{};
	runtime.dummy_fta = reinterpret_cast<const AirportFTAClass *>(&airport_tag);
	AircraftTestAirportFsm(&airport_tag);
	runtime.shared = &shared;
	runtime.vehicles = &vehicle;
	auto &commands = AircraftTestAirportCommands(); commands = OpenTTDStationCommandServices{};
	auto &world = AircraftTestAirportWorld(); world = OpenTTDStationServices{};
	/* No station until the fixture puts one in the pool, with an airport among its facilities. */
	static FixtureStationPool no_stations;
	shared.station_pool = &no_stations.address;
	static OpenTTDAircraftLeaves airport_flags{};
	airport_flags.airport_flags = [](const void *) noexcept { return uint8_t{3}; };
	commands.aircraft = &airport_flags;
	commands.station = &world;
	commands.airport_tile = [](const OpenTTDBaseStation *) noexcept { return uint32_t{7}; };
	commands.airport_type = [](const OpenTTDBaseStation *) noexcept { return uint8_t{0}; };
	shared.station_commands = []() noexcept -> const OpenTTDStationCommandServices * { return &AircraftTestAirportCommands(); };

	leaves.airport_tile = [](const OpenTTDBaseStation *) noexcept { return uint32_t{7}; };
	leaves.airport_type = [](const OpenTTDBaseStation *) noexcept { return uint8_t{0}; };
	openttd_rust_airport_exchange(&runtime);
	return leaves;
}
#endif /* OPENTTD_AIRCRAFT_BOUNDARY_HPP */
