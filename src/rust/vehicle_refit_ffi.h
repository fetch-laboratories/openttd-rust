struct OpenTTDEngineCapabilitiesServices;
/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file vehicle_refit_ffi.h Deferred common refit transaction services. */
#ifndef RUST_VEHICLE_REFIT_FFI_H
#define RUST_VEHICLE_REFIT_FFI_H
#include "vehicle_transaction_ffi.h"
#include "vehicle_ffi.h"
#include "train_ffi.h"
#include "road_ffi.h"
#include "aircraft_ffi.h"
struct OpenTTDEngine;
enum RoadType : uint8_t;
#include "ship_control_ffi.h"
#include "cargo_storage_ffi.h"
struct OpenTTDVehicleRefitCapacity { uint32_t total; uint16_t mail; uint32_t cargo[64]; };
#include "abi-table-vehicle_refit.h"
struct OpenTTDVehicleArticulatedServices {
	const OpenTTDVehicleRefitServices *refit;
	OpenTTDVehicle *(*new_train)() noexcept OPENTTD_SERVICE_DEFAULT(new_train);
	OpenTTDVehicle *(*new_road)() noexcept OPENTTD_SERVICE_DEFAULT(new_road);
};
const OpenTTDVehicleArticulatedServices &GetRustVehicleArticulatedServices() noexcept;
struct OpenTTDVehicleBuildResult { uint32_t id; OpenTTDVehicleRefitCapacity capacity; };
struct OpenTTDVehicleConstructServices {
	const OpenTTDVehicleArticulatedServices *articulated;
	OpenTTDVehicle *(*new_road)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(new_road);
	OpenTTDVehicle *(*new_aircraft)() noexcept OPENTTD_SERVICE_DEFAULT(new_aircraft);
};
struct OpenTTDRailConstructionServices {
	OpenTTDVehicle *(*new_wagon)(uint32_t, const OpenTTDEngine *) noexcept OPENTTD_SERVICE_DEFAULT(new_wagon);
	OpenTTDVehicle *(*new_engine)(uint32_t, const OpenTTDEngine *) noexcept OPENTTD_SERVICE_DEFAULT(new_engine);
	OpenTTDVehicle *(*new_rear)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(new_rear);
	void (*company_dirty)() noexcept OPENTTD_SERVICE_DEFAULT(company_dirty);
	void (*depot_changed)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(depot_changed);
};
const OpenTTDRailConstructionServices &GetRustRailConstructionServices() noexcept;
struct OpenTTDVehicleBuildServices {
	const OpenTTDVehicleRefitServices *refit;
	const OpenTTDVehicleMassServices *mass;
	const OpenTTDRandomServices *random;
	const OpenTTDVehicleConstructServices *construct;
	const OpenTTDRailConstructionServices *rail;
	OpenTTDVehicle *(*new_ship)() noexcept OPENTTD_SERVICE_DEFAULT(new_ship);
	void (*presentation)(OpenTTDVehicle *, VehicleType) noexcept OPENTTD_SERVICE_DEFAULT(presentation);
};
struct OpenTTDVehicleCloneServices {
	const OpenTTDVehicleBuildServices *build;
	long (*parse_suffix)(OpenTTDByteSpan) noexcept OPENTTD_SERVICE_DEFAULT(parse_suffix);
};
const OpenTTDVehicleCloneServices &GetRustVehicleCloneServices() noexcept;
const OpenTTDVehicleBuildServices &GetRustVehicleBuildServices() noexcept;
const OpenTTDVehicleRefitServices &GetRustVehicleRefitServices() noexcept;
extern "C" {
uint32_t openttd_rust_vehicle_clone(const OpenTTDVehicleCloneServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t, bool);
OpenTTDVehicleBuildResult openttd_rust_vehicle_build(const OpenTTDVehicleBuildServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint16_t, bool, uint8_t, uint32_t);
void openttd_rust_train_move(const OpenTTDVehicleBuildServices *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t, bool);
OpenTTDVehicleRefitCapacity openttd_rust_vehicle_refit(const OpenTTDVehicleRefitServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint8_t, uint8_t, bool, bool, uint8_t);
}
#endif
