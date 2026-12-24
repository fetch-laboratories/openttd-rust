/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_vehicle_table.h The vehicle resolver table C++ fills for Rust. */
#ifndef RUST_NEWGRF_VEHICLE_TABLE_H
#define RUST_NEWGRF_VEHICLE_TABLE_H
#include "newgrf_vehicle_ffi.h"
#include "service_defaults.hpp"
#include "../road_type.h"
struct Livery;
struct OpenTTDAircraftLeaves;
struct OpenTTDCargoStorageServices;
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDSharedServices;
struct OpenTTDVehicleServices;
/* The aircraft and cargo storage tables are filled at first use, since static initialisation order does not give their
 * addresses at this table's. */
struct OpenTTDVehicleResolverServices {
	const OpenTTDAircraftLeaves *(*aircraft)() noexcept OPENTTD_SERVICE_DEFAULT(aircraft);
	const OpenTTDEngineCapabilitiesServices *capabilities;
	const OpenTTDCargoStorageServices *(*cargo_storage)() noexcept OPENTTD_SERVICE_DEFAULT(cargo_storage);
	const OpenTTDSharedServices *shared;
	const OpenTTDVehicleServices *vehicle;
};
#endif /* RUST_NEWGRF_VEHICLE_TABLE_H */
