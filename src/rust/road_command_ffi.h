/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file road_command_ffi.h Whole road command policy boundary (named layout metadata). */
#ifndef RUST_ROAD_COMMAND_FFI_H
#define RUST_ROAD_COMMAND_FFI_H
#include "rail_command_ffi.h"
#include "town_ffi.h"
/* Immutable tables outlive synchronous calls. Costs are native stack storage.
 * Rust holds no world borrow across direct noexcept services, including nested
 * commands, vehicle updates and town policy reentry. No Rust panic or native
 * exception unwinds over FFI; environmental failures abort. Tile/pool shells,
 * packed map and CommandCost stay native. */
struct OpenTTDRoadCommandServices;
struct OpenTTDRoadCommandContext {
	const OpenTTDRoadCommandServices *services;
	OpenTTDCommandCost *cost, *ret;
};
struct OpenTTDRoadTownEdge { uint32_t tile, radius; };
struct OpenTTDGroundPhysicsServices;
struct OpenTTDRoadCommandServices {
	const OpenTTDGroundPhysicsServices *physics;
	const OpenTTDRailCommandServices *rail_commands;
	const OpenTTDTownLeaves *town;
	const OpenTTDTownAuthorityServices *authority;
	bool (*town_valid)(uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(town_valid);
	OpenTTDRoadTownEdge (*town_edge)(const OpenTTDTownHandle *) noexcept OPENTTD_SERVICE_DEFAULT(town_edge);
	void (*set_town)(uint32_t, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(set_town);
	bool (*extra_dynamite)() noexcept OPENTTD_SERVICE_DEFAULT(extra_dynamite);
	void (*make_depot)(uint32_t, uint8_t, uint16_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_depot);
	void (*depot_exit)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(depot_exit);
};
const OpenTTDRoadCommandServices &GetRustRoadCommandServices() noexcept;
extern "C" {
void openttd_rust_road_do_build(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint8_t, uint8_t, uint8_t, uint16_t) noexcept;
void openttd_rust_road_build(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint8_t, uint8_t, uint8_t, uint16_t);
void openttd_rust_road_build_long(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t, uint8_t, uint8_t, uint8_t, bool, bool, bool);
int64_t openttd_rust_road_remove_long(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t, uint8_t, uint8_t, bool, bool);
void openttd_rust_road_build_depot(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint8_t, uint8_t);
void openttd_rust_road_clear(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t);
void openttd_rust_road_nearest_towns(const OpenTTDRoadCommandServices *, bool);
void openttd_rust_road_terraform(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, int32_t, uint8_t);
void openttd_rust_road_convert(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t, uint8_t, bool);
void openttd_rust_road_build_above(const OpenTTDRoadCommandServices *, OpenTTDCommandCost *, uint16_t, uint32_t);
}
#endif /* RUST_ROAD_COMMAND_FFI_H */
