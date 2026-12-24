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
struct OpenTTDTownRoadChoice { int32_t introduction_date; uint16_t max_speed; bool town_build; };
struct OpenTTDTownLeaves;
struct OpenTTDTownCommandServices;
/* Services are synchronous noexcept calls. No owner reference spans one. Commands
 * and bounded NewGRF resolution may reenter; ordinary gameplay does not throw.
 * Environmental failures and Rust panics abort. Save/load staging stays native. */

extern "C" {
void openttd_rust_town_rebuild_index(const OpenTTDSharedServices *);
Town *openttd_rust_town_calc_closest(const OpenTTDSharedServices *, uint32_t, uint32_t);
Town *openttd_rust_town_closest(const OpenTTDSharedServices *, uint32_t, uint32_t);
void openttd_rust_town_update_max_pass(const OpenTTDTownLeaves *, Town *);
uint8_t openttd_rust_town_radius_group(const Town *, const OpenTTDSharedServices *, uint32_t);
const CargoSpec *openttd_rust_town_first_cargo(uint8_t);
uint16_t openttd_rust_town_climate_mask(uint8_t);
void openttd_rust_town_authority_station(const OpenTTDSharedServices *, const OpenTTDCommandCostServices *, OpenTTDCommandCost *, uint32_t, bool);
void openttd_rust_town_authority_remove(const OpenTTDSharedServices *, const OpenTTDCommandCostServices *, OpenTTDCommandCost *, const Town *, bool, uint8_t);
void openttd_rust_town_update_radius(Town *);
uint32_t openttd_rust_town_world_population();
OpenTTDTownSlots openttd_rust_town_global_id_counts();
void openttd_rust_town_rating_test(const OpenTTDSharedServices *, bool);
void openttd_rust_town_change_rating(const OpenTTDTownLeaves *, const OpenTTDSharedServices *, Town *, uint8_t, int32_t, int32_t, uint16_t);
RustPoolCore *openttd_rust_town_pool();
OpenTTDByteSpan openttd_rust_town_cached_name(Town *);
void openttd_rust_town_clear_cached_names();
void openttd_rust_town_delete(Town *, const OpenTTDTownCommandServices *);
Town *openttd_rust_town_new_at(uint16_t);
void openttd_rust_town_psa_list_assign(Town *, PersistentStorage *const *, size_t);
TownSuppliedCargo *openttd_rust_town_supplied_emplace_back(Town *, uint8_t);
uint32_t openttd_rust_town_road_type(const OpenTTDTownLeaves *, const OpenTTDSharedServices *);
}
const OpenTTDTownLeaves &GetRustTownServices() noexcept;
#endif /* RUST_TOWN_FFI_H */
