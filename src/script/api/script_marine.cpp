/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_marine.cpp Implementation of ScriptMarine. */

#include "../../stdafx.h"
#include "script_marine.hpp"
#include "../../dock_cmd.h"
#include "../../landscape_cmd.h"
#include "../../station_cmd.h"
#include "../../tile_cmd.h"
#include "../../water_cmd.h"
#include "../../waypoint_cmd.h"

#include "../../safeguards.h"


/* static */ bool ScriptMarine::BuildWaterDepot(TileIndex tile, TileIndex front)
{
	return ScriptObject::DoPlanned<CMD_BUILD_SHIP_DEPOT>(nullptr, &openttd_rust_script_marine_build_water_depot, tile.base(), front.base());
}

/* static */ bool ScriptMarine::BuildDock(TileIndex tile, StationID station_id)
{
	return ScriptObject::DoPlanned<CMD_BUILD_DOCK>(nullptr, &openttd_rust_script_marine_build_dock, tile.base(), station_id.base());
}

/* static */ bool ScriptMarine::BuildBuoy(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_BUILD_BUOY>(nullptr, &openttd_rust_script_marine_build_buoy, tile.base());
}

/* static */ bool ScriptMarine::BuildLock(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_BUILD_LOCK>(nullptr, &openttd_rust_script_marine_build_lock, tile.base());
}

/* static */ bool ScriptMarine::BuildCanal(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_BUILD_CANAL>(nullptr, &openttd_rust_script_marine_build_canal, tile.base());
}

/* static */ bool ScriptMarine::RemoveWaterDepot(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_LANDSCAPE_CLEAR>(nullptr, &openttd_rust_script_marine_remove_water_depot, tile.base());
}

/* static */ bool ScriptMarine::RemoveDock(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_LANDSCAPE_CLEAR>(nullptr, &openttd_rust_script_marine_remove_dock, tile.base());
}

/* static */ bool ScriptMarine::RemoveBuoy(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_LANDSCAPE_CLEAR>(nullptr, &openttd_rust_script_marine_remove_buoy, tile.base());
}

/* static */ bool ScriptMarine::RemoveLock(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_LANDSCAPE_CLEAR>(nullptr, &openttd_rust_script_marine_remove_lock, tile.base());
}

/* static */ bool ScriptMarine::RemoveCanal(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_LANDSCAPE_CLEAR>(nullptr, &openttd_rust_script_marine_remove_canal, tile.base());
}
