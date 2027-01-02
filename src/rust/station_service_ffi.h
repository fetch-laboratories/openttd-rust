/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_service_ffi.h Canonical Rust station service state and direct world leaves. */
#ifndef RUST_STATION_SERVICE_FFI_H
#define RUST_STATION_SERVICE_FFI_H
#include <cstdint>
#include <cstddef>
#include "byte_span_ffi.h"
#include "services_ffi.h"
#include "vehicle_ffi.h"
#include "cargo_storage_ffi.h"
#include "station_ffi.h"
#include "linkgraph_ffi.h"
#include "cargo_payment_ffi.h"
struct OpenTTDBaseStation;
struct RustPoolCore;
/* BaseStation/Station/Waypoint records live directly in Rust's `base_station_base::STATION_POOL`.
 * Each record owns its strings, vectors, catchment and cargo data. */
struct OpenTTDStationLinks;
struct OpenTTDStationLoading;

const OpenTTDStationLoading &GetRustStationLoading() noexcept;
const OpenTTDStationLinks &GetRustStationLinks() noexcept;
extern "C" {
RustPoolCore *openttd_rust_station_pool();
void openttd_rust_station_clear_cached_names();
}
#endif
