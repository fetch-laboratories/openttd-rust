/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ship_control_ffi.h Canonical ship controller and private state. */
#ifndef OPENTTD_SHIP_CONTROL_FFI_H
#define OPENTTD_SHIP_CONTROL_FFI_H
#include "service_defaults.hpp"
#include "services_ffi.h"
struct OpenTTDVehicle;
struct OpenTTDVehicleServices;
#include <cstdint>
#include "abi-record-ship_state.h"
struct OpenTTDShipLeaves {
	void (*update_viewport)(OpenTTDVehicle *, bool, bool) noexcept OPENTTD_SERVICE_DEFAULT(update_viewport);
	const OpenTTDVehicleServices *vehicle; ///< Base vehicle table, immutable for the process.
};
const OpenTTDShipLeaves &GetRustShipServices() noexcept;
extern "C" {
void openttd_rust_ship_control_reload_rotation();
/* Plain synchronous calls over a live ship record. No entry task allocation or retained
 * world/owner borrow. Every service is noexcept; unexpected environmental exceptions terminate.
 * The selected services do not unwind through script VMs or save/load during play. */
void openttd_rust_ship_cache(OpenTTDVehicle *, const OpenTTDShipLeaves *, const OpenTTDSharedServices *);
int64_t openttd_rust_ship_running_cost(const OpenTTDVehicleServices *, OpenTTDVehicle *);
void openttd_rust_ship_destination(OpenTTDVehicle *, uint32_t);
}
#endif
