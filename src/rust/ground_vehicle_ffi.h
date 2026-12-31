struct OpenTTDEngineCapabilitiesServices;
/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ground_vehicle_ffi.h Typed ground dynamics leaves; owners and borrows stay call scoped. */
#ifndef RUST_GROUND_VEHICLE_FFI_H
#define RUST_GROUND_VEHICLE_FFI_H
#include "vehicle_ffi.h"
#include "train_ffi.h"
#include "../engine_type.h"
struct Vehicle;
struct OpenTTDRoadLeaves;
struct OpenTTDGroundPhysicsServices;
const OpenTTDGroundPhysicsServices &GetRustGroundPhysicsServices() noexcept;
#endif /* RUST_GROUND_VEHICLE_FFI_H */
