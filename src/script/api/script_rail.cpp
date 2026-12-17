/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_rail.cpp Implementation of ScriptRail. */

#include "../../stdafx.h"
#include "script_rail.hpp"
#include "../../rail.h"
#include "../../strings_func.h"
#include "../../rail_cmd.h"
#include "../../station_cmd.h"
#include "../../waypoint_cmd.h"

#include "../../safeguards.h"

/* static */ std::optional<std::string> ScriptRail::GetName(RailType rail_type)
{
	if (!IsRailTypeAvailable(rail_type)) return std::nullopt;

	return ::StrMakeValid(::GetString(GetRailTypeInfo((::RailType)rail_type)->strings.menu_text), {});
}

/* static */ bool ScriptRail::ConvertRailType(TileIndex start_tile, TileIndex end_tile, ScriptRail::RailType convert_to)
{
	return ScriptObject::DoPlanned<CMD_CONVERT_RAIL>(nullptr, &openttd_rust_script_rail_convert_rail_type, start_tile.base(), end_tile.base(), static_cast<int32_t>(convert_to));
}

/* static */ bool ScriptRail::BuildRailDepot(TileIndex tile, TileIndex front)
{
	return ScriptObject::DoPlanned<CMD_BUILD_TRAIN_DEPOT>(nullptr, &openttd_rust_script_rail_build_rail_depot, tile.base(), front.base());
}

/* static */ bool ScriptRail::BuildRailStation(TileIndex tile, RailTrack direction, SQInteger num_platforms, SQInteger platform_length, StationID station_id)
{
	return ScriptObject::DoPlanned<CMD_BUILD_RAIL_STATION>(nullptr, &openttd_rust_script_rail_build_rail_station, tile.base(), static_cast<uint32_t>(direction), num_platforms, platform_length, station_id.base());
}

/* static */ bool ScriptRail::BuildNewGRFRailStation(TileIndex tile, RailTrack direction, SQInteger num_platforms, SQInteger platform_length, StationID station_id, CargoType cargo_type, IndustryType source_industry, IndustryType goal_industry, SQInteger distance, bool source_station)
{
	OpenTTDScriptCommandPlan spec_plan{};
	OpenTTDScriptCommandPlan default_plan{};
	uint8_t plans = openttd_rust_script_rail_build_new_grf_rail_station(&spec_plan, &default_plan, &GetRustScriptHostServices(), tile.base(), static_cast<uint32_t>(direction), num_platforms, platform_length, station_id.base(), cargo_type, source_industry, goal_industry, distance, source_station);
	if (plans == 0) return false;
	/* We might have gotten an usable station spec. Try to build it, but if it fails we'll fall back to the original station. */
	if (plans == 2 && ScriptObject::DoPlanned<CMD_BUILD_RAIL_STATION>(nullptr, spec_plan)) return true;

	return ScriptObject::DoPlanned<CMD_BUILD_RAIL_STATION>(nullptr, default_plan);
}

/* static */ bool ScriptRail::BuildRailWaypoint(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_BUILD_RAIL_WAYPOINT>(nullptr, &openttd_rust_script_rail_build_rail_waypoint, tile.base());
}

/* static */ bool ScriptRail::RemoveRailWaypointTileRectangle(TileIndex tile, TileIndex tile2, bool keep_rail)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_FROM_RAIL_WAYPOINT>(nullptr, &openttd_rust_script_rail_remove_rail_waypoint_tile_rectangle, tile.base(), tile2.base(), keep_rail);
}

/* static */ bool ScriptRail::RemoveRailStationTileRectangle(TileIndex tile, TileIndex tile2, bool keep_rail)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_FROM_RAIL_STATION>(nullptr, &openttd_rust_script_rail_remove_rail_station_tile_rectangle, tile.base(), tile2.base(), keep_rail);
}

/* static */ bool ScriptRail::BuildRailTrack(TileIndex tile, RailTrack rail_track)
{
	return ScriptObject::DoPlanned<CMD_BUILD_RAILROAD_TRACK>(nullptr, &openttd_rust_script_rail_build_rail_track, tile.base(), static_cast<uint32_t>(rail_track));
}

/* static */ bool ScriptRail::RemoveRailTrack(TileIndex tile, RailTrack rail_track)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_RAILROAD_TRACK>(nullptr, &openttd_rust_script_rail_remove_rail_track, tile.base(), static_cast<uint32_t>(rail_track));
}

/* static */ bool ScriptRail::BuildRail(TileIndex from, TileIndex tile, TileIndex to)
{
	return ScriptObject::DoPlanned<CMD_BUILD_RAILROAD_TRACK>(nullptr, &openttd_rust_script_rail_build_rail, from.base(), tile.base(), to.base());
}

/* static */ bool ScriptRail::RemoveRail(TileIndex from, TileIndex tile, TileIndex to)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_RAILROAD_TRACK>(nullptr, &openttd_rust_script_rail_remove_rail, from.base(), tile.base(), to.base());
}

/* static */ bool ScriptRail::BuildSignal(TileIndex tile, TileIndex front, SignalType signal)
{
	return ScriptObject::DoPlanned<CMD_BUILD_SINGLE_SIGNAL>(nullptr, &openttd_rust_script_rail_build_signal, tile.base(), front.base(), static_cast<uint32_t>(signal));
}

/* static */ bool ScriptRail::RemoveSignal(TileIndex tile, TileIndex front)
{
	return ScriptObject::DoPlanned<CMD_REMOVE_SINGLE_SIGNAL>(nullptr, &openttd_rust_script_rail_remove_signal, tile.base(), front.base());
}

/* static */ SQInteger ScriptRail::GetMaintenanceCostFactor(RailType railtype)
{
	if (!ScriptRail::IsRailTypeAvailable(railtype)) return 0;

	return ::GetRailTypeInfo((::RailType)railtype)->maintenance_multiplier;
}
