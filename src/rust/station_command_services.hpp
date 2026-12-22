/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file station_command_services.hpp Native leaves for station construction. */
#ifndef RUST_STATION_COMMAND_SERVICES_HPP
#define RUST_STATION_COMMAND_SERVICES_HPP
#include "services_map.h"
#include "services_industry.h"
#include "services_rail.h"
#include "company_services.h"
#include "station_command_table.h"

const OpenTTDStationCommandServices &GetRustStationCommandServices() noexcept
{
	static const OpenTTDStationCommandServices services{
		.shared = &GetRustSharedServices(),
		.station = &GetRustStationServices(),
		.rail = &GetRustRailCommandServices(),
		.cost = &GetRustCommandCostServices(),
		.command = &GetRustCommandServices(),
		.authority = &GetRustTownAuthorityServices(),
		.spread = RustStationSpread,
		.default_bridge_info = [](uint8_t type) noexcept -> OpenTTDStationBridgeInfo { auto info = GetStationBridgeableTileInfo(static_cast<StationType>(type)); return {info.data(), info.size()}; },
		.rail_spec = RustAnimationRailSpec,
		.links = &_rust_station_links,
		.virtual_coord = [](OpenTTDBaseStation *st) noexcept { st->shell->UpdateVirtCoord(); },
		.catchment_dirty = []() noexcept { MarkCatchmentTilesDirty(); },
		.new_station = [](uint32_t tile) noexcept -> OpenTTDBaseStation * { return (new Station(TileIndex{tile}))->record; },
		.lifecycle = &GetRustStationLifecycleServices(),
		.road_waypoint = RustStationRoadWaypoint,
		.name_equals = [](OpenTTDBaseStation *st, const uint8_t *text, size_t length) noexcept { const BaseStation *shell = st->shell; return !shell->name.empty() && shell->name == std::string_view(reinterpret_cast<const char *>(text), length); },
		.set_name = RustStationSetName,
		.flip_airport_closed = [](OpenTTDBaseStation *st) noexcept { Station::From(st->shell)->airport.blocks.Flip(AirportBlock::AirportClosed); },
		.distant_join = RustStationDistantJoin,
		.rail_association = &GetStationAssociationServices(),
		.last_train = RustVehicleLast<Train>,
		.train = &GetTrainServices(),

		.custom_rail_index = RustCustomStationIndex,
		.make_rail_station = [](uint32_t tile, uint8_t owner, uint16_t id, uint8_t axis, uint8_t gfx, uint8_t rt) noexcept { MakeRailStation(TileIndex{tile}, Owner(owner), StationID(id), static_cast<Axis>(axis), gfx, static_cast<RailType>(rt)); },
		.close_station_inspect = RustStationCloseInspect,
		.set_custom_rail_index = [](uint32_t tile, uint8_t index) noexcept { SetCustomStationSpecIndex(TileIndex{tile}, index); },
		.set_random_bits = [](uint32_t tile, uint8_t bits) noexcept { SetStationTileRandomBits(TileIndex{tile}, bits); },
		.set_tile_flags = [](uint32_t tile, bool blocked, bool pylons, bool wires) noexcept { SetStationTileBlocked(TileIndex{tile}, blocked); SetStationTileHavePylons(TileIndex{tile}, pylons); SetStationTileHaveWires(TileIndex{tile}, wires); },
		.orders_dirty = []() noexcept { SetWindowClassesDirty(WC_VEHICLE_ORDERS); },
		.vehicle = &GetRustVehicleServices(),
				.stop_on_town_road = RustStationStopOnTownRoad,
		.stop_on_competitor_road = RustStationStopOnCompetitorRoad,
		.set_stop_head = [](OpenTTDBaseStation *st, bool truck, RoadStop *head) noexcept { (truck ? Station::From(st->shell)->truck_stops : Station::From(st->shell)->bus_stops) = head; },
		.stop_area = RustStationStopArea,
		.clear_stop_area = [](OpenTTDBaseStation *st, bool truck) noexcept { (truck ? Station::From(st->shell)->truck_station : Station::From(st->shell)->bus_station).Clear(); },
		.make_drive_stop = [](uint32_t tile, uint8_t owner, uint8_t road, uint8_t tram, uint16_t id, uint8_t type, uint8_t road_rt, uint8_t tram_rt, uint8_t axis) noexcept { MakeDriveThroughRoadStop(TileIndex{tile}, Owner(owner), Owner(road), Owner(tram), StationID(id), static_cast<StationType>(type), static_cast<RoadType>(road_rt), static_cast<RoadType>(tram_rt), static_cast<Axis>(axis)); },
		.make_bay_stop = [](uint32_t tile, uint8_t owner, uint16_t id, uint8_t type, uint8_t road_rt, uint8_t tram_rt, uint8_t dir) noexcept { MakeRoadStop(TileIndex{tile}, Owner(owner), StationID(id), static_cast<RoadStopType>(type), static_cast<RoadType>(road_rt), static_cast<RoadType>(tram_rt), static_cast<DiagDirection>(dir)); },
		.set_custom_road_index = [](uint32_t tile, uint8_t index) noexcept { SetCustomRoadStopSpecIndex(TileIndex{tile}, index); },
		.custom_road_index = RustCustomRoadStopIndex,
		.remove_stop_tile_data = [](OpenTTDBaseStation *st, uint32_t tile) noexcept { st->shell->RemoveRoadStopTileData(TileIndex{tile}); },
		.close_stop_inspect = RustRoadStopCloseInspect,
		.set_road_waypoint_area = [](OpenTTDBaseStation *st, OpenTTDStationArea area) noexcept { Waypoint::From(st->shell)->road_waypoint_area = TileArea(TileIndex{area.tile}, area.w, area.h); },
		.road_vehicle_owner = [](OpenTTDVehicle *v) noexcept { return RoadStateOf(RoadVehicle::From(VehicleOf(v))); },
		.order_station_location = RustVehicleOrderStationLocation,
		.aircraft = &GetRustAircraftLeaves(),
		.airport_runtime = &GetAirportResolverServices(),
		.iterator_tile = [](TileIterator *it) noexcept { return (**it).base(); },
		.iterator_next = [](TileIterator *it) noexcept { ++(*it); },
		.town_max_noise = [](const OpenTTDTownHandle *town) noexcept { return reinterpret_cast<const Town *>(town)->MaxTownNoise(); },
		.airport_tile = RustStationAirportTile,
		.airport_type = RustStationAirportType,
		.airport_rotation = RustStationAirportRotation,
		.airport_airplanes = [](const AirportFTAClass *fta) noexcept { return fta->flags.Test(AirportFTAClass::Flag::Airplanes); },
		.set_airport_details = [](OpenTTDBaseStation *base, uint8_t type, uint8_t layout, uint8_t rotation) noexcept { auto &a = Station::From(base->shell)->airport; a.type = type; a.layout = layout; a.blocks = {}; a.rotation = static_cast<Direction>(rotation); },
		.make_airport = [](uint32_t tile, uint8_t owner, uint16_t id, uint8_t gfx, uint8_t water) noexcept { MakeAirport(Tile{TileIndex{tile}}, Owner(owner), StationID(id), gfx, static_cast<WaterClass>(water)); },
		.airport_area = RustStationAirport,
		.town_view_dirty = [](const OpenTTDTownHandle *town) noexcept { SetWindowDirty(WC_TOWN_VIEW, reinterpret_cast<const Town *>(town)->index); },
		.aircraft_vehicle = GetRustAircraftVehicle,
		.delete_airport_storage = RustStationDeleteAirportStorage,
		.clear_airport = RustStationClearAirport,
		.clear = &GetRustClearServices(),
		.restoration = &GetRustWaterRestorationServices(),

		.set_ship_area = [](OpenTTDBaseStation *st, OpenTTDStationArea area) noexcept { Station::From(st->shell)->ship_station = TileArea(TileIndex{area.tile}, area.w, area.h); },
		.ship_station_area = RustStationShipArea,
		.docking_clear = [](OpenTTDBaseStation *st) noexcept { Station::From(st->shell)->docking_station.Clear(); },
		.docking_area = RustStationDockingArea,
		.make_dock = [](uint32_t tile, uint8_t owner, uint16_t id, uint8_t dir, uint8_t water) noexcept { MakeDock(TileIndex{tile}, Owner(owner), StationID(id), static_cast<DiagDirection>(dir), static_cast<WaterClass>(water)); },
		.associate_industry = [](OpenTTDBaseStation *st, uint32_t tile) noexcept { auto *s = Station::From(st->shell); s->industry = RustIndustryByTile(tile); s->industry->neutral_station = st; },
		.make_oilrig = [](uint32_t tile, uint16_t id, uint8_t water) noexcept { MakeOilrig(TileIndex{tile}, StationID(id), static_cast<WaterClass>(water)); },
		.set_airport_kind_rotation = [](OpenTTDBaseStation *st, uint8_t type, uint8_t rotation) noexcept { auto &a = Station::From(st->shell)->airport; a.type = type; a.rotation = static_cast<Direction>(rotation); },
		.associated_industry = RustStationAssociatedIndustry,
		.autoslope_axis = [](uint32_t tile, int32_t z, uint8_t slope, uint8_t axis) noexcept { return AutoslopeCheckForAxis(TileIndex{tile}, z, static_cast<Slope>(slope), static_cast<Axis>(axis)); },
			.station_list_classes_invalidate = RustStationListClassesInvalidate,
		.clear_cached_name = RustStationClearCachedName,
		.clear_name = RustStationClearName,
		.make_buoy = RustMakeBuoy,
		.make_rail_waypoint = RustMakeRailWaypoint,
		.new_waypoint = [](uint32_t tile) noexcept -> OpenTTDBaseStation * { return (new Waypoint(TileIndex{tile}))->record; },
		.road_waypoint_tile_area = RustWaypointRoadArea,
		.set_road_waypoint = RustWaypointSetRoad,
		.waypoint_default_name = RustWaypointDefaultName,
	};
	return services;
}
#endif /* RUST_STATION_COMMAND_SERVICES_HPP */
