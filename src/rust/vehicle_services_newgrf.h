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
		.aircraft = []() noexcept { return &GetRustAircraftLeaves(); },
		.capabilities = &GetRustEngineCapabilitiesServices(),
		.cargo = RustVehicleRead<OpenTTDCargoList *, RustVehicleCargoOwner>,
		.cargo_storage = []() noexcept { return CargoStorageServices(); },
		.get_engine_livery = [](uint16_t engine, uint8_t owner, uint16_t first, OpenTTDVehicle *v) noexcept { return GetEngineLivery(EngineID(engine), CompanyID(owner), EngineID(first), VehicleOf(v), LIT_ALL); },
		.index = RustVehicleIndex<OpenTTDVehicle *>,
		.shared = &GetRustSharedServices(),
		.vehicle = &GetRustVehicleServices(),
	};
	return services;
}

#endif /* RUST_VEHICLE_SERVICES_NEWGRF_H */
