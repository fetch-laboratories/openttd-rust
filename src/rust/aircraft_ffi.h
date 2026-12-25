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
/* Immutable callback table, borrowed for synchronous entries. Handles retain the
 * original pool identity; only raw field-sized State access occurs in Rust.
 * No borrow survives a callback, including reentry and PreDestructor deletion.
 * All native services are noexcept; environmental failures and Rust panics abort.
 * Flight helpers accept actual Vehicle identity, with null state for disasters. */
struct OpenTTDAircraftLeaves {
	const OpenTTDVehicleMassServices *mass;
	void (OPENTTD_RUST_CALL *rotor_image)(OpenTTDAircraftVehicle) noexcept OPENTTD_SERVICE_DEFAULT(rotor_image);
	bool (OPENTTD_RUST_CALL *rotor_image_if_changed)(OpenTTDAircraftVehicle) noexcept OPENTTD_SERVICE_DEFAULT(rotor_image_if_changed);
	const OpenTTDSharedServices *shared;
	void (OPENTTD_RUST_CALL *update_rotor_image)(OpenTTDAircraftVehicle) noexcept OPENTTD_SERVICE_DEFAULT(update_rotor_image);
	const OpenTTDVehicleServices *vehicle;
	void (OPENTTD_RUST_CALL *viewport)(OpenTTDAircraftVehicle) noexcept OPENTTD_SERVICE_DEFAULT(viewport);
};
void OPENTTD_RUST_CALL openttd_rust_aircraft_cache(const OpenTTDAircraftLeaves *, OpenTTDAircraftVehicle, bool);
}
#endif /* OPENTTD_RUST_AIRCRAFT_FFI_H */
