/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file road_stop_ffi.h Road stops, their pool, bays, entrance status and drive-through entries, owned by Rust. */
#ifndef RUST_ROAD_STOP_FFI_H
#define RUST_ROAD_STOP_FFI_H
#include "service_defaults.hpp"
#include <cstdint>
#include "services_ffi.h"
#include "vehicle_ffi.h"

struct RoadStop;
struct OpenTTDBaseStation;
enum class RoadStopType : uint8_t;
struct OpenTTDRoadState;
/* Typed noexcept services; none reenters a road stop, runs scripts or throws. */
struct OpenTTDRoadStopServices {
	RoadStop *(*primary)(uint32_t, RoadStopType) noexcept OPENTTD_SERVICE_DEFAULT(primary);
	RoadStop *(*head)(OpenTTDBaseStation *, bool) noexcept OPENTTD_SERVICE_DEFAULT(head);
	bool (*is_bus)(OpenTTDVehicle *) noexcept OPENTTD_SERVICE_DEFAULT(is_bus);
};
const OpenTTDRoadStopServices &GetRustRoadStopServices() noexcept;
extern "C" {
struct RustPoolCore *openttd_rust_road_stop_pool();
RoadStop *openttd_rust_road_stop_new(const OpenTTDSharedServices *, uint32_t);
void openttd_rust_road_stop_leave(const OpenTTDSharedServices *, OpenTTDVehicle *, OpenTTDRoadState *);
void openttd_rust_road_stop_check_caches(const OpenTTDSharedServices *);
void openttd_rust_road_stop_after_load(const OpenTTDSharedServices *);
}
#endif /* RUST_ROAD_STOP_FFI_H */
