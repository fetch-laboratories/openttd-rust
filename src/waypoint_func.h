/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file waypoint_func.h Functions related to waypoints. */

#ifndef WAYPOINT_FUNC_H
#define WAYPOINT_FUNC_H

#include "rail_type.h"
#include "command_type.h"
#include "station_type.h"
#include "rust/call_ffi.h"

enum StationClassID : uint16_t;


Axis GetAxisForNewRailWaypoint(TileIndex tile);
Axis GetAxisForNewRoadWaypoint(TileIndex tile);
void ShowWaypointWindow(const Waypoint *wp);

extern "C" void OPENTTD_RUST_CALL openttd_rust_draw_waypoint_sprite(int32_t x, int32_t y, StationClassID station_class, uint16_t station_type, RailType railtype);
/** The face of `newgrf_station/draw.rs`, which describes it. */
inline void DrawWaypointSprite(int x, int y, StationClassID station_class, uint16_t station_type, RailType railtype) { openttd_rust_draw_waypoint_sprite(x, y, station_class, station_type, railtype); }

#endif /* WAYPOINT_FUNC_H */
