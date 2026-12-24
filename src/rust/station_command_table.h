/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file station_command_table.h The station command service table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_STATION_COMMAND_TABLE_H
#define RUST_STATION_COMMAND_TABLE_H
#include "service_defaults.hpp"
#include "station_command_ffi.h"
/* Each pointer is borrowed synchronously under the game-state mutex. Specs and
 * bridge tables remain native and immutable during the entry. No reference to
 * station/map storage survives a callback. All leaves are direct noexcept calls;
 * nested commands may reenter Rust. Ordinary play cannot unwind these services. */
struct OpenTTDStationCommandServices {
	const OpenTTDSharedServices *shared;
	const OpenTTDStationServices *station;
	const OpenTTDRailCommandServices *rail;
	const OpenTTDCommandCostServices *cost;
	const OpenTTDCommandServices *command;
	uint8_t (*spread)() noexcept OPENTTD_SERVICE_DEFAULT(spread);
	OpenTTDStationBridgeInfo (*default_bridge_info)(uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(default_bridge_info);
	const StationSpec *(*rail_spec)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(rail_spec);
	const OpenTTDStationLinks *links;
	void (*virtual_coord)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(virtual_coord);
	void (*catchment_dirty)() noexcept OPENTTD_SERVICE_DEFAULT(catchment_dirty);
	bool (*is_name_empty)(const OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(is_name_empty);
	OpenTTDBaseStation *(*new_station)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(new_station);
	const OpenTTDStationLifecycleServices *lifecycle;
	bool (*name_equals)(OpenTTDBaseStation *, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(name_equals);
	void (*set_name)(OpenTTDBaseStation *, const uint8_t *, size_t) noexcept OPENTTD_SERVICE_DEFAULT(set_name);
	bool (*distant_join)() noexcept OPENTTD_SERVICE_DEFAULT(distant_join);
	const OpenTTDStationAssociationServices *rail_association;
	const OpenTTDTrainServices *train;
	uint32_t (*custom_rail_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(custom_rail_index);
	void (*make_rail_station)(uint32_t, uint8_t, uint16_t, uint8_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_rail_station);
	void (*close_station_inspect)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(close_station_inspect);
	void (*set_custom_rail_index)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_custom_rail_index);
	void (*set_random_bits)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_random_bits);

	void (*set_tile_flags)(uint32_t, bool, bool, bool) noexcept OPENTTD_SERVICE_DEFAULT(set_tile_flags);
	void (*orders_dirty)() noexcept OPENTTD_SERVICE_DEFAULT(orders_dirty);
	const OpenTTDVehicleServices *vehicle;
	bool (*stop_on_town_road)() noexcept OPENTTD_SERVICE_DEFAULT(stop_on_town_road);
	bool (*stop_on_competitor_road)() noexcept OPENTTD_SERVICE_DEFAULT(stop_on_competitor_road);
	void (*make_drive_stop)(uint32_t, uint8_t, uint8_t, uint8_t, uint16_t, uint8_t, uint8_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_drive_stop);
	void (*make_bay_stop)(uint32_t, uint8_t, uint16_t, uint8_t, uint8_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_bay_stop);
	void (*set_custom_road_index)(uint32_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(set_custom_road_index);
	uint32_t (*custom_road_index)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(custom_road_index);

	void (*remove_stop_tile_data)(OpenTTDBaseStation *, uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(remove_stop_tile_data);
	void (*close_stop_inspect)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(close_stop_inspect);
	uint32_t (*order_station_location)(OpenTTDVehicle *, uint16_t) noexcept OPENTTD_SERVICE_DEFAULT(order_station_location);
	const OpenTTDAircraftLeaves *aircraft;
	const OpenTTDAirportResolverServices *airport_runtime;
	uint32_t (*iterator_tile)(TileIterator *) noexcept OPENTTD_SERVICE_DEFAULT(iterator_tile);
	void (*iterator_next)(TileIterator *) noexcept OPENTTD_SERVICE_DEFAULT(iterator_next);
	bool (*airport_airplanes)(const AirportFTAClass *) noexcept OPENTTD_SERVICE_DEFAULT(airport_airplanes);
	void (*make_airport)(uint32_t, uint8_t, uint16_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_airport);

	void (*town_view_dirty)(const Town *) noexcept OPENTTD_SERVICE_DEFAULT(town_view_dirty);
	const OpenTTDClearServices *clear;
	const OpenTTDWaterRestorationServices *restoration;
	void (*make_dock)(uint32_t, uint8_t, uint16_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_dock);
	void (*make_oilrig)(uint32_t, uint16_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(make_oilrig);
	bool (*autoslope_axis)(uint32_t, int32_t, uint8_t, uint8_t) noexcept OPENTTD_SERVICE_DEFAULT(autoslope_axis);
	void (*station_list_classes_invalidate)() noexcept OPENTTD_SERVICE_DEFAULT(station_list_classes_invalidate);
	void (*clear_cached_name)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(clear_cached_name);
	void (*clear_name)(OpenTTDBaseStation *) noexcept OPENTTD_SERVICE_DEFAULT(clear_name);
	void (*make_buoy)(uint32_t, uint16_t, WaterClass) noexcept OPENTTD_SERVICE_DEFAULT(make_buoy);
	void (*make_rail_waypoint)(uint32_t, uint8_t, uint16_t, uint8_t, uint8_t, RailType) noexcept OPENTTD_SERVICE_DEFAULT(make_rail_waypoint);
	OpenTTDBaseStation *(*new_waypoint)(uint32_t) noexcept OPENTTD_SERVICE_DEFAULT(new_waypoint);

};
#endif /* RUST_STATION_COMMAND_TABLE_H */
