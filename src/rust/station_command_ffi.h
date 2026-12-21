/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_command_ffi.h Station construction policy boundary (ABI 1060-1119). */
#ifndef RUST_STATION_COMMAND_FFI_H
#define RUST_STATION_COMMAND_FFI_H
#include "services_ffi.h"
#include "command_services_ffi.h"
#include "station_service_ffi.h"
#include "station_ffi.h"
#include "rail_command_ffi.h"
#include "train_ffi.h"
#include "ground_ffi.h"
enum RailType : uint8_t;
#include "town_ffi.h"
#include "byte_span_ffi.h"
#include "vehicle_ffi.h"
#include "road_ffi.h"
#include "aircraft_ffi.h"
#include "ship_control_ffi.h"
enum class WaterClass : uint8_t;
struct Industry;
struct OpenTTDTileOwnerContext;
struct StationSpec;
struct RoadStopSpec;
struct BridgeableTileInfo;
struct OrthogonalTileArea;
struct OpenTTDStationArea { uint32_t tile; uint16_t w, h; };
struct OpenTTDStationBridgeInfo { const BridgeableTileInfo *data; size_t size; };
struct OpenTTDStationAssociationServices;
struct OpenTTDStationLifecycleServices;
struct RoadStop;
struct OpenTTDAirportResolverServices;
struct AirportSpec;
struct AirportTileSpec;
struct AirportFTAClass;
class TileIterator;
struct OpenTTDAirportSize { uint8_t w, h; };
struct OpenTTDAirportLayout { size_t size; uint8_t rotation; };
struct OpenTTDAirportLayoutTile { uint32_t tile; uint8_t gfx; };
struct OpenTTDStationCommandServices;
const OpenTTDStationCommandServices &GetRustStationCommandServices() noexcept;
extern "C" {
void openttd_rust_station_build_above(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, uint32_t, int32_t);
uint8_t openttd_rust_station_airport_noise(const OpenTTDStationCommandServices *, const AirportSpec *, uint32_t);
void openttd_rust_station_rename(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, uint16_t, uint16_t, const uint8_t *, size_t);
uint16_t openttd_rust_station_move_name(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, uint16_t, uint16_t, uint32_t);
void openttd_rust_station_open_close_airport(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, uint16_t, uint16_t);
void openttd_rust_station_build_rail(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint8_t, uint8_t, uint8_t, uint8_t, uint16_t, uint16_t, uint16_t, bool);
void openttd_rust_station_set_rail_flags(const OpenTTDStationCommandServices *, uint32_t, const StationSpec *);
void openttd_rust_station_remove_rail_area(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t, bool, bool);
void openttd_rust_station_build_road(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint8_t, uint8_t, uint8_t, bool, uint8_t, uint8_t, uint16_t, uint16_t, uint16_t, bool);
void openttd_rust_station_remove_road_stop(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint8_t, uint8_t, uint8_t, bool);
void openttd_rust_station_remove_from_road_waypoint(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint32_t);
const OpenTTDTownHandle *openttd_rust_station_airport_nearest(const OpenTTDStationCommandServices *, const AirportSpec *, uint8_t, uint32_t, TileIterator *, uint32_t *);
void openttd_rust_station_update_airport_noise(const OpenTTDStationCommandServices *);
void openttd_rust_station_build_airport(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint8_t, uint8_t, uint16_t, bool);
void openttd_rust_station_build_dock(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint16_t, uint32_t, uint16_t, bool);
void openttd_rust_station_update_docking(const OpenTTDStationCommandServices *, BaseStation *);
void openttd_rust_station_clear_docking_neighbours(const OpenTTDStationCommandServices *, uint32_t);
uint8_t openttd_rust_station_possible_docking_abi(const OpenTTDStationCommandServices *, uint32_t);
extern "C++" inline bool openttd_rust_station_possible_docking(const OpenTTDStationCommandServices *a0, uint32_t a1) { return openttd_rust_station_possible_docking_abi(a0, a1) != 0; }
void openttd_rust_station_check_docking(const OpenTTDStationCommandServices *, uint32_t);
void openttd_rust_station_build_oilrig(const OpenTTDStationCommandServices *, uint32_t);
void openttd_rust_station_delete_oilrig(const OpenTTDStationCommandServices *, uint32_t);
uint8_t openttd_rust_station_in_orders_abi(const OpenTTDStationCommandServices *, uint16_t, bool, uint8_t);
extern "C++" inline bool openttd_rust_station_in_orders(const OpenTTDStationCommandServices *a0, uint16_t a1, bool a2, uint8_t a3) { return openttd_rust_station_in_orders_abi(a0, a1, a2, a3) != 0; }
void openttd_rust_station_clear(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, OpenTTDCommandCost *, OpenTTDCommandCost *, uint32_t, uint16_t);
void openttd_rust_station_terraform(const OpenTTDStationCommandServices *, OpenTTDCommandCost *, uint32_t, uint16_t, int32_t, uint8_t);
}
#endif /* RUST_STATION_COMMAND_FFI_H */
