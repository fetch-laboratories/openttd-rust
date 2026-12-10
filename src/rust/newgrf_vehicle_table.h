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
struct OpenTTDSpriteGroupServices;
struct OpenTTDVehicleServices;
/* Each member reader is the one binding of a member of the vehicle shell. The aircraft, cargo
 * storage and sprite-group tables are filled at first use, since static initialisation order
 * does not give their addresses at this table's. */
struct OpenTTDVehicleResolverServices {
	int32_t (*age)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(age);
	const OpenTTDAircraftLeaves *(*aircraft)() noexcept OPENTTD_SERVICE_DEFAULT(aircraft);
	uint8_t (*breakdown_chance)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(breakdown_chance);
	uint8_t (*breakdown_delay)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(breakdown_delay);
	uint8_t (*breakdowns_since_last_service)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(breakdowns_since_last_service);
	int32_t (*build_year)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(build_year);
	const SpriteGroup *(*cached_override)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(cached_override);
	const OpenTTDEngineCapabilitiesServices *capabilities;
	OpenTTDCargoList *(*cargo)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(cargo);
	const OpenTTDCargoStorageServices *(*cargo_storage)() noexcept OPENTTD_SERVICE_DEFAULT(cargo_storage);
	uint8_t (*cargo_subtype)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_subtype);
	uint8_t (*cargo_type)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(cargo_type);
	const OpenTTDSpriteGroupServices *(*common)() noexcept OPENTTD_SERVICE_DEFAULT(common);
	int32_t (*date_of_last_service)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(date_of_last_service);
	int32_t (*date_of_last_service_newgrf)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(date_of_last_service_newgrf);
	const Livery *(*get_engine_livery)(uint16_t, uint8_t, uint16_t, OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(get_engine_livery);
	uint16_t (*get_service_interval)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(get_service_interval);
	uint32_t (*index)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(index);
	uint16_t (*load_unload_ticks)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(load_unload_ticks);
	int32_t (*max_age)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(max_age);
	uint16_t (*random_bits)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(random_bits);
	uint16_t (*reliability)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(reliability);
	uint16_t (*reliability_spd_dec)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(reliability_spd_dec);
	RoadType (*roadtype)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(roadtype);
	void (*set_cached_override)(OpenTTDVehicle *, const SpriteGroup *) noexcept OPENTTD_SERVICE_DEFAULT(set_cached_override);
	void (*set_random_bits)(OpenTTDVehicle *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_random_bits);
	void (*set_service_interval)(OpenTTDVehicle *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_service_interval);
	void (*set_waiting_random_triggers)(OpenTTDVehicle *, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_waiting_random_triggers);
	const OpenTTDSharedServices *shared;
	uint8_t (*spritenum)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(spritenum);
	uint16_t (*unitnumber)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(unitnumber);
	int64_t (*value)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(value);
	const OpenTTDVehicleServices *vehicle;
	uint8_t (*waiting_random_triggers)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(waiting_random_triggers);
};
#endif /* RUST_NEWGRF_VEHICLE_TABLE_H */
