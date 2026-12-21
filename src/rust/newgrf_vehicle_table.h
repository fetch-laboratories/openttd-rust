/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file newgrf_vehicle_table.h The vehicle resolver table C++ fills for Rust: the members of the vehicle shell Rust reads. */
#ifndef RUST_NEWGRF_VEHICLE_TABLE_H
#define RUST_NEWGRF_VEHICLE_TABLE_H
#include "newgrf_vehicle_ffi.h"
#include "service_defaults.hpp"
#include "../road_type.h"
struct Livery;
struct OpenTTDAircraftLeaves;
struct OpenTTDCargoList;
struct OpenTTDCargoStorageServices;
struct OpenTTDEngineCapabilitiesServices;
struct OpenTTDSharedServices;
struct OpenTTDVehicleServices;
/* Each member reader is the one binding of a member of the vehicle shell. The aircraft and cargo
 * storage tables are filled at first use, since static initialisation order does not give their
 * addresses at this table's. */
struct OpenTTDVehicleResolverServices {
	const OpenTTDAircraftLeaves *(*aircraft)() noexcept OPENTTD_SERVICE_DEFAULT(aircraft);
	const OpenTTDEngineCapabilitiesServices *capabilities;
	OpenTTDCargoList *(*cargo)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(cargo);
	const OpenTTDCargoStorageServices *(*cargo_storage)() noexcept OPENTTD_SERVICE_DEFAULT(cargo_storage);
	const Livery *(*get_engine_livery)(uint16_t, uint8_t, uint16_t, OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(get_engine_livery);
	uint32_t (*index)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(index);
	const OpenTTDSharedServices *shared;
	const OpenTTDVehicleServices *vehicle;
};
#endif /* RUST_NEWGRF_VEHICLE_TABLE_H */
