/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file water_command_ffi.h Water construction, clearing and restoration owner. */
#ifndef RUST_WATER_COMMAND_FFI_H
#define RUST_WATER_COMMAND_FFI_H
#include "ground_ffi.h"
struct OpenTTDRailCommandServices;
enum class DepotPart : uint8_t;
enum Axis : uint8_t;
/* All result slots and map/pool identities remain native. Calls are serialized
 * by the game-state mutex, synchronous and noexcept. No native map/pool borrow
 * survives a callback. Nested landscape commands retain Command::Do lifecycle;
 * ordinary play calls no throwing script VM/save service. Environmental errors
 * terminate, and Rust panics abort. The area is native stack storage, no heap. */
struct OpenTTDWaterCommandServices {
	const OpenTTDCommandServices *command;
	const OpenTTDCommandCostServices *cost;
	void (*make_depot)(uint32_t, uint8_t, uint16_t, DepotPart, Axis, WaterClass) noexcept OPENTTD_SERVICE_DEFAULT(make_depot);
	void (*make_lock)(uint32_t, uint8_t, DiagDirection, WaterClass, WaterClass, WaterClass) noexcept OPENTTD_SERVICE_DEFAULT(make_lock);
	const OpenTTDRailCommandServices *rail;
	OpenTTDWaterRestorationServices restoration;
	const OpenTTDSharedServices *shared;
	const OpenTTDWaterGroundServices *water;
};
const OpenTTDWaterCommandServices &GetRustWaterCommandServices() noexcept;
extern "C" {
void openttd_rust_water_build_depot(const OpenTTDWaterCommandServices *, OpenTTDCommandCost *, uint16_t, uint32_t, Axis);
void openttd_rust_water_build_lock(const OpenTTDWaterCommandServices *, OpenTTDCommandCost *, uint16_t, uint32_t);
void openttd_rust_water_build_canal(const OpenTTDWaterCommandServices *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t, WaterClass, bool);
void openttd_rust_water_make_river(const OpenTTDWaterCommandServices *, uint32_t);
void openttd_rust_water_clear(const OpenTTDWaterCommandServices *, OpenTTDCommandCost *, uint16_t, uint32_t);
void openttd_rust_water_terraform(const OpenTTDWaterCommandServices *, OpenTTDCommandCost *, uint16_t, uint32_t);
void openttd_rust_water_build_above(const OpenTTDWaterCommandServices *, OpenTTDCommandCost *, uint16_t, uint32_t, int32_t);
}
#endif /* RUST_WATER_COMMAND_FFI_H */
