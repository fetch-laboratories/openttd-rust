/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file oldloader_table.h The old loader's table C++ fills for Rust; only oldloader.cpp includes this header. */
#ifndef RUST_OLDLOADER_TABLE_H
#define RUST_OLDLOADER_TABLE_H
#include "oldloader_ffi.h"
#include "service_defaults.hpp"

enum SavegameType : uint8_t;
enum VehicleType : uint8_t;
struct OpenTTDClockServices;
struct OpenTTDSharedServices;
struct OpenTTDVehicle;
struct Town;
/** Map::Allocate, defined with the shared services in services.cpp; false when it threw. */
bool OPENTTD_RUST_CALL RustMapAllocate(uint32_t size_x, uint32_t size_y) noexcept;
/** What the old-savegame reader reaches of C++: two original sequences in their frames, which catch every exception, the map allocation, the vehicle classes and the town an old record names. */
struct OpenTTDOldLoaderServices {
	const OpenTTDClockServices *clock;
	uint8_t (OPENTTD_RUST_CALL *load_ttd_main)(LoadgameState *) noexcept OPENTTD_SERVICE_DEFAULT(load_ttd_main);
	uint8_t (OPENTTD_RUST_CALL *load_tto_main)(LoadgameState *) noexcept OPENTTD_SERVICE_DEFAULT(load_tto_main);
	bool (OPENTTD_RUST_CALL *map_allocate)(uint32_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(map_allocate);
	OpenTTDVehicle *(OPENTTD_RUST_CALL *new_vehicle_at)(VehicleType, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(new_vehicle_at); ///< RustNewVehicleAt.
	Town *(OPENTTD_RUST_CALL *remap_town)(uint32_t, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(remap_town);
	SavegameType *savegame_type; ///< &_savegame_type.
	const OpenTTDSharedServices *shared;
	uint32_t *ttdp_version; ///< &_ttdp_version.
};
#endif /* RUST_OLDLOADER_TABLE_H */
