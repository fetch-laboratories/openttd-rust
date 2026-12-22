/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_service_ffi.h Canonical Rust station service state and direct world leaves. */
#ifndef RUST_STATION_SERVICE_FFI_H
#define RUST_STATION_SERVICE_FFI_H
struct OpenTTDCargoRegistryServices;
#include <cstdint>
#include <cstddef>
#include "services_ffi.h"
#include "vehicle_ffi.h"
#include "cargo_storage_ffi.h"
#include "station_ffi.h"
#include "linkgraph_ffi.h"
#include "orders_ffi.h"
#include "cargo_payment_ffi.h"
struct OpenTTDBaseStation;
extern "C" uint64_t openttd_rust_station_acceptance_mask(OpenTTDBaseStation *);
struct OpenTTDStationCargo {
	uint32_t max_waiting_cargo;
	uint8_t status, time_since_pickup, rating, last_speed, last_age, amount_fract;
};
struct OpenTTDStationFields {
	uint64_t always_accepted;
	uint8_t time_since_load, time_since_unload, last_vehicle_type;
};
/* Each BaseStation shell owns one stable record (`base_station_base.rs`), created for ordinary and
 * indexed allocation and destroyed after its derived shell and cargo storage; facade references,
 * saving and legacy loading alias its scalars. Cargo status is a native EnumBitSet<uint8_t> that Rust reads only as bytes.
 * Queue nodes keep std::list identity and erase semantics; the save facade loads into a call-local
 * std::list. Cargo Stage/Unload can reenter payment, delivery and industry owners.
 * Queue reads require live entries and erase requires an entry from that owner; with_* callbacks
 * run once while native iterator frames live. GRF/engine handles keep their registry lifetime,
 * and native scalar aliases cannot overlap Rust references during world callbacks. */
/* Stable Rust cargo owner and the native cargo type used at this read point.
 * Rust reads remaining counts directly; refresh after refit or reservation. */
struct OpenTTDCargoCapacity {
	const OpenTTDCargoList *owner;
};
struct OpenTTDLoadingWait {
	int32_t lateness;
	uint16_t wait;
};
/* Front order/settings stay unchanged during Reserve, refit and bounded
 * NewGRF/cargo callbacks. Captured after GetNextStoppingStation; StopLoading is
 * written only after the part loop. */
struct OpenTTDLoadingControl {
	uint8_t unload_type, load_type, refit_cargo;
	bool refit, full_load, stop, gradual, improved;
};
struct OpenTTDLoadingPart {
	bool unloading;
};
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
OpenTTDStationFields *openttd_rust_station_service_fields(OpenTTDBaseStation *);
OpenTTDStationCargo *openttd_rust_station_service_cargo(OpenTTDBaseStation *, uint8_t);
size_t openttd_rust_station_queue_size(const OpenTTDBaseStation *);
void openttd_rust_station_queue_push(OpenTTDBaseStation *, void *);
void openttd_rust_station_queue_remove(OpenTTDBaseStation *, void *);
void openttd_rust_station_queue_clear(OpenTTDBaseStation *);
OpenTTDStationQueueEntry *openttd_rust_station_queue_first(const OpenTTDBaseStation *);
OpenTTDStationQueueEntry *openttd_rust_station_queue_next(const OpenTTDBaseStation *, const OpenTTDStationQueueEntry *);
void *openttd_rust_station_queue_value(const OpenTTDStationQueueEntry *);
OpenTTDStationQueueEntry *openttd_rust_station_queue_erase_node(OpenTTDBaseStation *, OpenTTDStationQueueEntry *);
/* An empty queue touches only its Rust owner; service tables may be null then. */
void openttd_rust_station_acceptance(OpenTTDBaseStation *, const OpenTTDStationServices *, uint8_t);

}
#endif
