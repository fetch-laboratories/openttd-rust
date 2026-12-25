/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_command_services.hpp Native leaves for station construction. */
#ifndef RUST_STATION_COMMAND_SERVICES_HPP
#define RUST_STATION_COMMAND_SERVICES_HPP
#include "services_rail.h"
#include "company_services.h"
#include "station_command_table.h"

const OpenTTDStationCommandServices &GetRustStationCommandServices() noexcept
{
	static const OpenTTDStationCommandServices services{
		.aircraft = &GetRustAircraftLeaves(),
		.airport_runtime = &GetAirportResolverServices(),
		.catchment_dirty = []() noexcept { MarkCatchmentTilesDirty(); },
		.close_station_inspect = RustStationCloseInspect,
		.close_stop_inspect = RustRoadStopCloseInspect,
		.command = &GetRustCommandServices(),
		.cost = &GetRustCommandCostServices(),
		.default_bridge_info = [](uint8_t type) noexcept -> OpenTTDStationBridgeInfo { auto info = GetStationBridgeableTileInfo(static_cast<StationType>(type)); return {info.data(), info.size()}; },
		.distant_join = RustStationDistantJoin,
		.lifecycle = &GetRustStationLifecycleServices(),
		.links = &_rust_station_links,
		.new_station = [](uint32_t tile) noexcept -> OpenTTDBaseStation * { return (new Station(TileIndex{tile}))->record; },
		.new_station_at = [](uint16_t index, uint32_t tile) noexcept -> OpenTTDBaseStation * { return (new (StationID(index)) Station(TileIndex{tile}))->record; },
		.new_waypoint = [](uint32_t tile) noexcept -> OpenTTDBaseStation * { return (new Waypoint(TileIndex{tile}))->record; },
		.new_waypoint_at = [](uint16_t index, uint32_t tile) noexcept -> OpenTTDBaseStation * { return (new (StationID(index)) Waypoint(TileIndex{tile}))->record; },
		.orders_dirty = []() noexcept { SetWindowClassesDirty(WC_VEHICLE_ORDERS); },
		.rail = &GetRustRailCommandServices(),
		.shared = &GetRustSharedServices(),
		.spread = RustStationSpread,
		.station = &GetRustStationServices(),
		.station_list_classes_invalidate = RustStationListClassesInvalidate,
		.stop_on_competitor_road = RustStationStopOnCompetitorRoad,
		.stop_on_town_road = RustStationStopOnTownRoad,
		.town_view_dirty = [](const Town *town) noexcept { SetWindowDirty(WC_TOWN_VIEW, town->index); },
		.train = &GetTrainServices(),
		.vehicle = &GetRustVehicleServices(),
		.virtual_coord = [](OpenTTDBaseStation *st) noexcept { st->shell->UpdateVirtCoord(); },
	};
	return services;
}
#endif /* RUST_STATION_COMMAND_SERVICES_HPP */
