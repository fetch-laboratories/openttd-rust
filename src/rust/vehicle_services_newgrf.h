/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file vehicle_services_newgrf.h Shared vehicle NewGRF observations and evaluator adapters. */
#ifndef RUST_VEHICLE_SERVICES_NEWGRF_H
#define RUST_VEHICLE_SERVICES_NEWGRF_H
#include "vehicle_services.h"
#include "newgrf_vehicle_table.h"
#include "newgrf_spritegroup_table.h"
#include "engine_services.h"
#include "services_ffi.h"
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
#include "cargo_storage_ffi.h"
#include "services_station.h"

const OpenTTDVehicleResolverServices _rust_vehicle_resolver_services{
	.aircraft = []() noexcept { return &GetRustAircraftLeaves(); },
	.capabilities = &GetRustEngineCapabilitiesServices(),
	.cargo_storage = []() noexcept { return CargoStorageServices(); },
	.shared = &GetRustSharedServices(),
	.vehicle = &GetRustVehicleServices(),
};

const OpenTTDVehicleResolverServices &GetRustVehicleResolverServices() noexcept
{
	return _rust_vehicle_resolver_services;
}

#endif /* RUST_VEHICLE_SERVICES_NEWGRF_H */
