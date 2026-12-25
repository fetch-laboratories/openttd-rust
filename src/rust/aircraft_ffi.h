/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */
/** @file aircraft_ffi.h Aircraft-private ownership and copied shared services. */
#ifndef OPENTTD_RUST_AIRCRAFT_FFI_H
#define OPENTTD_RUST_AIRCRAFT_FFI_H
#include "service_defaults.hpp"
#include "services_ffi.h"
#include "vehicle_ffi.h"
#include "call_ffi.h"
#include "abi-record-aircraft_state.h"
struct OpenTTDAircraftLeaves;
struct OpenTTDAircraftVehicle;
const OpenTTDAircraftLeaves &GetRustAircraftLeaves() noexcept;
struct Vehicle;
OpenTTDAircraftVehicle RustAircraftVehicle(Vehicle *) noexcept;

extern "C" {
struct OpenTTDAircraftVehicle { OpenTTDVehicle *handle; OpenTTDAircraftState *state; };
struct OpenTTDVehicleMassServices;
void OPENTTD_RUST_CALL openttd_rust_aircraft_cache(const OpenTTDAircraftLeaves *, OpenTTDAircraftVehicle, bool);
}
#endif /* OPENTTD_RUST_AIRCRAFT_FFI_H */
