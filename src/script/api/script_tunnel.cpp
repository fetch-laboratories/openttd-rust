/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file script_tunnel.cpp Implementation of ScriptTunnel. */

#include "../../stdafx.h"
#include "script_tunnel.hpp"
#include "script_rail.hpp"
#include "../script_instance.hpp"
#include "../../tunnel_map.h"
#include "../../landscape_cmd.h"
#include "../../road_cmd.h"
#include "../../tunnelbridge_cmd.h"

#include "../../safeguards.h"

/**
 * Helper function to connect a just built tunnel to nearby roads.
 * @param instance The script instance we have to built the road for.
 */
static void _DoCommandReturnBuildTunnel2(class ScriptInstance &instance)
{
	if (!ScriptObject::DoPlanned<CMD_BUILD_ROAD>(nullptr, &openttd_rust_script_tunnel_build_tunnel_road2)) {
		ScriptInstance::DoCommandReturn(instance);
		return;
	}

	/* This can never happen, as in test-mode this callback is never executed,
	 *  and in execute-mode, the other callback is called. */
	NOT_REACHED();
}

/**
 * Helper function to connect a just built tunnel to nearby roads.
 * @param instance The script instance we have to built the road for.
 */
static void _DoCommandReturnBuildTunnel1(class ScriptInstance &instance)
{
	if (!ScriptObject::DoPlanned<CMD_BUILD_ROAD>(&::_DoCommandReturnBuildTunnel2, &openttd_rust_script_tunnel_build_tunnel_road1)) {
		ScriptInstance::DoCommandReturn(instance);
		return;
	}

	/* This can never happen, as in test-mode this callback is never executed,
	 *  and in execute-mode, the other callback is called. */
	NOT_REACHED();
}

/* static */ bool ScriptTunnel::BuildTunnel(ScriptVehicle::VehicleType vehicle_type, TileIndex start)
{
	return ScriptObject::DoPlanned<CMD_BUILD_TUNNEL>(&::_DoCommandReturnBuildTunnel1, &openttd_rust_script_tunnel_build_tunnel, static_cast<uint32_t>(vehicle_type), start.base());
}

/* static */ bool ScriptTunnel::RemoveTunnel(TileIndex tile)
{
	return ScriptObject::DoPlanned<CMD_LANDSCAPE_CLEAR>(nullptr, &openttd_rust_script_tunnel_remove_tunnel, tile.base());
}
