/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file cargo_storage_ffi.h Canonical packets, cargo lists and movement. */
#ifndef RUST_CARGO_STORAGE_FFI_H
#define RUST_CARGO_STORAGE_FFI_H
#include "service_defaults.hpp"
#include <cstdint>
#include <cstddef>
struct OpenTTDCargoList;
struct OpenTTDCargoFlow;
struct OpenTTDCargoFlowMap;
enum class SourceType : uint8_t;
/* Typed, call-local cargo Source value; the ID and source kind are never packed. */
struct OpenTTDCargoSource {
	uint16_t id;
	SourceType type;
};
struct OpenTTDCargoListFields {
	uint64_t cargo_periods_in_transit;
	int64_t feeder_share;
	uint32_t count, reserved_count, action_counts[4];
};
/* List handles are opaque owners. A list node holds a packet of Rust's pool, or while a save loads the
 * reference number that pointer fixing resolves. Payments run in Rust and may reenter list getters; raw
 * owner accesses end before them, and metadata writes keep their source order. Next-hop buffers borrow the
 * caller's StationID span for one call. Handles are live and serially accessed, and create/destroy match
 * once. */
struct CargoPacket;
struct GoodsEntry;
struct OpenTTDCargoServices;
struct OpenTTDSharedServices;
struct OpenTTDCargoStorageServices {
	OpenTTDCargoFlowMap *(*flow_map)(const GoodsEntry *) noexcept OPENTTD_SERVICE_DEFAULT(flow_map);
	const OpenTTDCargoServices *payment;
	const OpenTTDSharedServices *shared;
};
extern "C" {
struct RustPoolCore *openttd_rust_cargo_packet_pool();
CargoPacket *openttd_rust_cargo_packet_new(const OpenTTDSharedServices *, uint16_t count, uint16_t periods_in_transit, uint16_t first_station, uint32_t source_xy, int64_t feeder_share);
void openttd_rust_cargo_packet_after_load(const OpenTTDSharedServices *);
void openttd_rust_cargo_packet_update_loading_tile(CargoPacket *, const OpenTTDCargoStorageServices *, uint32_t);
uint32_t openttd_rust_cargo_packet_distance(const CargoPacket *, const OpenTTDCargoStorageServices *, uint32_t);
OpenTTDCargoList *openttd_rust_cargo_list_new(uint8_t);
void openttd_rust_cargo_list_destroy(OpenTTDCargoList *);
void openttd_rust_cargo_list_clear(OpenTTDCargoList *);
void openttd_rust_cargo_list_export(const OpenTTDCargoList *, OpenTTDCargoListFields *);
void openttd_rust_cargo_list_import(OpenTTDCargoList *, const OpenTTDCargoListFields *);
uint32_t openttd_rust_cargo_list_count(const OpenTTDCargoList *);
uint32_t openttd_rust_cargo_list_reserved(const OpenTTDCargoList *);
void openttd_rust_cargo_list_set_reserved(OpenTTDCargoList *, uint32_t);
uint32_t openttd_rust_cargo_list_station_total(const OpenTTDCargoList *);
uint32_t openttd_rust_cargo_list_periods(const OpenTTDCargoList *);
int64_t openttd_rust_cargo_list_feeder(const OpenTTDCargoList *);
uint32_t openttd_rust_cargo_list_action_count(const OpenTTDCargoList *, uint8_t);
uint32_t openttd_rust_cargo_list_stored(const OpenTTDCargoList *);
size_t openttd_rust_cargo_list_key_count(const OpenTTDCargoList *);
void openttd_rust_cargo_list_snapshot(const OpenTTDCargoList *, void *, void (*)(void *, uint16_t, CargoPacket *) noexcept);
void openttd_rust_cargo_list_insert(OpenTTDCargoList *, uint16_t, CargoPacket *);
void openttd_rust_cargo_list_rebuild(OpenTTDCargoList *);
uint16_t openttd_rust_cargo_list_first(const OpenTTDCargoList *);
void openttd_rust_vehicle_cargo_list_append(OpenTTDCargoList *, CargoPacket *, uint8_t);
void openttd_rust_station_cargo_list_append(OpenTTDCargoList *, CargoPacket *, uint16_t);
uint32_t openttd_rust_vehicle_cargo_list_truncate(OpenTTDCargoList *, uint32_t);
uint32_t openttd_rust_station_cargo_list_truncate(OpenTTDCargoList *, const OpenTTDCargoStorageServices *, uint32_t);
/* For the orders console only: StationCargoList::Reserve over `length` station IDs. */
uint32_t openttd_rust_station_cargo_list_reserve(OpenTTDCargoList *, const OpenTTDCargoStorageServices *, uint32_t, OpenTTDCargoList *, const uint16_t *, size_t, uint32_t);
}
#endif /* RUST_CARGO_STORAGE_FFI_H */
