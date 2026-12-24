/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file tunnelbridge_command_ffi.h Whole tunnel/bridge command owner. */
#ifndef RUST_TUNNELBRIDGE_COMMAND_FFI_H
#define RUST_TUNNELBRIDGE_COMMAND_FFI_H
#include "road_command_ffi.h"
#include "water_command_ffi.h"
#include "company_ffi.h"
#include "object_ffi.h"
#include "../bridge_type.h"
enum RailType : uint8_t;
enum TransportType : uint8_t;
/* The game-state mutex serializes calls. Costs are live native stack slots;
 * tables are immutable, map/pool identities remain native. No world reference
 * survives reentry. Direct noexcept leaves terminate on environmental failure;
 * no ordinary-play service throws, and Rust panics abort across this boundary. */
struct BridgeSpec;
struct OpenTTDTunnelBridgeServices {
	const OpenTTDCompanyServices *company;
	const OpenTTDObjectServices *objects;
	const OpenTTDRailCommandServices *rail;
	const OpenTTDRoadCommandServices *road;
	const OpenTTDWaterCommandServices *water;

	void (*make_aqueduct)(uint32_t t, uint8_t o, DiagDirection d) noexcept OPENTTD_SERVICE_DEFAULT(make_aqueduct);
	void (*make_rail_bridge)(uint32_t t, uint8_t o, BridgeType b, DiagDirection d, RailType rt) noexcept OPENTTD_SERVICE_DEFAULT(make_rail_bridge);
	void (*make_rail_tunnel)(uint32_t t, uint8_t o, DiagDirection d, RailType rt) noexcept OPENTTD_SERVICE_DEFAULT(make_rail_tunnel);
	void (*make_road_bridge)(uint32_t t, uint8_t o, uint8_t road, uint8_t tram, BridgeType b, DiagDirection d, RoadType rt, RoadType tt) noexcept OPENTTD_SERVICE_DEFAULT(make_road_bridge);
	void (*make_road_tunnel)(uint32_t t, uint8_t o, DiagDirection d, RoadType rt, RoadType tt) noexcept OPENTTD_SERVICE_DEFAULT(make_road_tunnel);
	void (*set_middle)(uint32_t t, Axis a) noexcept OPENTTD_SERVICE_DEFAULT(set_middle);
};
const OpenTTDTunnelBridgeServices &GetRustTunnelBridgeServices() noexcept;
extern "C" {
BridgeSpec *openttd_rust_bridge_specs();
int32_t openttd_rust_bridge_length_cost(int32_t);
Foundation openttd_rust_bridge_foundation(Slope, Axis);
uint8_t openttd_rust_bridge_flat_ramp_abi(const OpenTTDSharedServices *, Slope, Axis);
extern "C++" inline bool openttd_rust_bridge_flat_ramp(const OpenTTDSharedServices *a0, Slope a1, Axis a2) { return openttd_rust_bridge_flat_ramp_abi(a0, a1, a2) != 0; }
void openttd_rust_bridge_available(const OpenTTDTunnelBridgeServices *, OpenTTDCommandCost *, BridgeType, uint32_t, uint16_t);
void openttd_rust_build_bridge(const OpenTTDTunnelBridgeServices *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t, TransportType, BridgeType, uint8_t);
void openttd_rust_build_tunnel(const OpenTTDTunnelBridgeServices *, OpenTTDCommandCost *, uint16_t, uint32_t, TransportType, uint8_t);
void openttd_rust_tunnelbridge_clear(const OpenTTDTunnelBridgeServices *, OpenTTDCommandCost *, uint32_t, uint16_t);
void openttd_rust_tunnelbridge_terraform(const OpenTTDTunnelBridgeServices *, OpenTTDCommandCost *, uint32_t, uint16_t, int32_t, uint8_t);
void openttd_rust_tunnelbridge_build_above(const OpenTTDTunnelBridgeServices *, OpenTTDCommandCost *, uint32_t, uint16_t, Axis, int32_t);
uint32_t openttd_rust_tunnel_endtile();
int32_t openttd_rust_bridge_height(const OpenTTDSharedServices *, uint32_t);
}
#endif /* RUST_TUNNELBRIDGE_COMMAND_FFI_H */
