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
extern "C" uint64_t openttd_rust_station_acceptance_mask(OpenTTDBaseStation *);
/* Each BaseStation shell owns one stable record (`base_station_base.rs`), created for ordinary and
 * indexed allocation and destroyed after its derived shell; it owns its strings, vectors and cargo data.
 * Queue nodes keep std::list identity and erase semantics; the save facade loads into a call-local
 * std::list. Cargo Stage/Unload can reenter payment, delivery and industry owners.
 * Queue reads require live entries and erase requires an entry from that owner; with_* callbacks
 * run once while native iterator frames live. GRF/engine handles keep their registry lifetime. */
struct OpenTTDStationServices;
struct OpenTTDStationLinks;
struct OpenTTDStationLoading;

const OpenTTDStationServices &GetRustStationServices() noexcept;
const OpenTTDStationLoading &GetRustStationLoading() noexcept;
const OpenTTDStationLinks &GetRustStationLinks() noexcept;
extern "C" {
uint8_t openttd_rust_goods_convert_state(uint8_t status);
OpenTTDBaseStation *openttd_rust_base_station_new();
void openttd_rust_base_station_delete(OpenTTDBaseStation *);
OpenTTDByteSpan openttd_rust_station_cached_name(OpenTTDBaseStation *);
void openttd_rust_station_clear_cached_names(const struct OpenTTDSharedServices *);
size_t openttd_rust_station_queue_size(const OpenTTDBaseStation *);
void openttd_rust_station_queue_push(OpenTTDBaseStation *, OpenTTDVehicle *);
void openttd_rust_station_queue_remove(OpenTTDBaseStation *, OpenTTDVehicle *);
void openttd_rust_station_queue_clear(OpenTTDBaseStation *);
OpenTTDStationQueueEntry *openttd_rust_station_queue_first(const OpenTTDBaseStation *);
OpenTTDStationQueueEntry *openttd_rust_station_queue_next(const OpenTTDBaseStation *, const OpenTTDStationQueueEntry *);
OpenTTDVehicle *openttd_rust_station_queue_value(const OpenTTDStationQueueEntry *);
OpenTTDStationQueueEntry *openttd_rust_station_queue_erase_node(OpenTTDBaseStation *, OpenTTDStationQueueEntry *);
/* An empty queue touches only its Rust owner; service tables may be null then. */
void openttd_rust_station_acceptance(OpenTTDBaseStation *, const OpenTTDStationServices *, uint8_t);

}
#endif
