/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file town_ffi.h Canonical town state and synchronous typed services. */
#ifndef RUST_TOWN_FFI_H
#define RUST_TOWN_FFI_H
#include "services_ffi.h"
#include "byte_span_ffi.h"
#include "station_activity_ffi.h"
#include <cstdint>
#include "command_cost_ffi.h"
#include <cstddef>
struct Town;
struct TownSuppliedCargo;
struct PersistentStorage;
struct RustPoolCore;
struct CargoSpec;
struct OpenTTDHouseServices;
struct OpenTTDTownSlots { void *data; size_t size; };
using OpenTTDTownStationActivity = OpenTTDStationActivity;
struct OpenTTDTownLeaves;
struct OpenTTDTownCommandServices;
/* Services are synchronous noexcept calls. No owner reference spans one. Commands
 * and bounded NewGRF resolution may reenter; ordinary gameplay does not throw.
 * Environmental failures and Rust panics abort. Save/load staging stays native. */

extern "C" {
void openttd_rust_town_rebuild_index(const OpenTTDSharedServices *);
Town *openttd_rust_town_closest(const OpenTTDSharedServices *, uint32_t, uint32_t);
uint8_t openttd_rust_town_radius_group(const Town *, const OpenTTDSharedServices *, uint32_t);
const CargoSpec *openttd_rust_town_first_cargo(uint8_t);
uint16_t openttd_rust_town_climate_mask(uint8_t);
uint32_t openttd_rust_town_world_population();
OpenTTDTownSlots openttd_rust_town_global_id_counts();
RustPoolCore *openttd_rust_town_pool();
/** Show the zone of a town's local authority, or hide it. */
void openttd_rust_town_show_local_authority(uint16_t index, bool shown);
void openttd_rust_town_hide_local_authorities();
OpenTTDByteSpan openttd_rust_town_cached_name(Town *);
void openttd_rust_town_clear_cached_names();
void openttd_rust_update_all_town_virt_coords();
}
const OpenTTDTownLeaves &GetRustTownServices() noexcept;
#endif /* RUST_TOWN_FFI_H */
