/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_road.cpp Implementation of ScriptRoad. */

#include "../../stdafx.h"
#include "script_road.hpp"
#include "script_cargo.hpp"
#include "../../landscape_cmd.h"
#include "../../road_cmd.h"
#include "../../station_cmd.h"
#include "../../strings_func.h"
#include "../../newgrf_roadstop.h"
#include "../../script/squirrel_helper_type.hpp"

#include "../../safeguards.h"

/* static */ ScriptRoad::RoadVehicleType ScriptRoad::GetRoadVehicleTypeForCargo(CargoType cargo_type)
{
	return ScriptCargo::HasCargoClass(cargo_type, ScriptCargo::CC_PASSENGERS) ? ROADVEHTYPE_BUS : ROADVEHTYPE_TRUCK;
}

/* static */ std::optional<std::string> ScriptRoad::GetName(RoadType road_type)
{
	if (!IsRoadTypeAvailable(road_type)) return std::nullopt;

	return ::StrMakeValid(::GetString(GetRoadTypeInfo((::RoadType)road_type)->strings.name), {});
}

/* static */ bool ScriptRoad::ConvertRoadType(TileIndex start_tile, TileIndex end_tile, RoadType road_type)
{
	return ScriptObject::DoPlanned<CMD_CONVERT_ROAD>(nullptr, &openttd_rust_script_road_convert_road_type, start_tile.base(), end_tile.base(), static_cast<int32_t>(road_type));
}

/* static */ bool ScriptRoad::BuildRoad(TileIndex start, TileIndex end)
{
	return ScriptObject::DoPlanned<CMD_BUILD_LONG_ROAD>(nullptr, &openttd_rust_script_road_build_road, start.base(), end.base());
}

/* static */ bool ScriptRoad::BuildOneWayRoad(TileIndex start, TileIndex end)
{
	return ScriptObject::DoPlanned<CMD_BUILD_LONG_ROAD>(nullptr, &openttd_rust_script_road_build_one_way_road, start.base(), end.base());
}

/* static */ bool ScriptRoad::BuildRoadFull(TileIndex start, TileIndex end)
{
	return ScriptObject::DoPlanned<CMD_BUILD_LONG_ROAD>(nullptr, &openttd_rust_script_road_build_road_full, start.base(), end.base());
}

/* static */ bool ScriptRoad::BuildOneWayRoadFull(TileIndex start, TileIndex end)
{
	return ScriptObject::DoPlanned<CMD_BUILD_LONG_ROAD>(nullptr, &openttd_rust_script_road_build_one_way_road_full, start.base(), end.base());
}

/* static */ bool ScriptRoad::BuildRoadDepot(TileIndex tile, TileIndex front)
{
	return ScriptObject::DoPlanned<CMD_BUILD_ROAD_DEPOT>(nullptr, &openttd_rust_script_road_build_road_depot, tile.base(), front.base());
}

/* static */ bool ScriptRoad::BuildRoadStation(TileIndex tile, TileIndex front, RoadVehicleType road_veh_type, StationID station_id)
{
	return ScriptObject::DoPlanned<CMD_BUILD_ROAD_STOP>(nullptr, &openttd_rust_script_road_build_road_station, tile.base(), front.base(), static_cast<uint32_t>(road_veh_type), station_id.base());
}

/* static */ bool ScriptRoad::BuildDriveThroughRoadStation(TileIndex tile, TileIndex front, RoadVehicleType road_veh_type, StationID station_id)
{
	return ScriptObject::DoPlanned<CMD_BUILD_ROAD_STOP>(nullptr, &openttd_rust_script_road_build_drive_through_road_station, tile.base(), front.base(), static_cast<uint32_t>(road_veh_type), station_id.base());
}

/* static */ bool ScriptRoad::RemoveRoad(TileIndex start, TileIndex end)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_LONG_ROAD>(nullptr, &openttd_rust_script_road_remove_road, start.base(), end.base());
}

/* static */ bool ScriptRoad::RemoveRoadFull(TileIndex start, TileIndex end)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_LONG_ROAD>(nullptr, &openttd_rust_script_road_remove_road_full, start.base(), end.base());
}

/* static */ bool ScriptRoad::RemoveRoadDepot(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_LANDSCAPE_CLEAR>(nullptr, &openttd_rust_script_road_remove_road_depot, tile.base());
}

/* static */ bool ScriptRoad::RemoveRoadStation(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_ROAD_STOP>(nullptr, &openttd_rust_script_road_remove_road_station, tile.base());
}

/* static */ ScriptRoad::RoadTramTypes ScriptRoad::GetRoadTramType(RoadType roadtype)
{
	return static_cast<RoadTramTypes>(openttd_rust_script_road_road_tram_type(roadtype));
}

/* static */ SQInteger ScriptRoad::GetMaintenanceCostFactor(RoadType roadtype)
{
	return openttd_rust_script_road_maintenance_cost_factor(&GetRustScriptHostServices(), roadtype);
}
