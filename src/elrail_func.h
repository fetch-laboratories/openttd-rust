/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file elrail_func.h header file for electrified rail specific functions */

#ifndef ELRAIL_FUNC_H
#define ELRAIL_FUNC_H

#include "rail.h"
#include "tile_cmd.h"
#include "transparency.h"
#include "rust/call_ffi.h"

/**
 * Test if a rail type has catenary
 * @param rt Rail type to test
 */
inline bool HasRailCatenary(RailType rt)
{
	return GetRailTypeInfo(rt)->flags.Test(RailTypeFlag::Catenary);
}

/**
 * Test if we should draw rail catenary
 * @param rt Rail type to test
 */
inline bool HasRailCatenaryDrawn(RailType rt)
{
	return HasRailCatenary(rt) && !IsInvisibilitySet(TO_CATENARY) && !_settings_game.vehicle.disable_elrails;
}

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_draw_rail_catenary(const TileInfo *ti);
void OPENTTD_RUST_CALL openttd_rust_draw_rail_catenary_on_bridge(const TileInfo *ti);
void OPENTTD_RUST_CALL openttd_rust_draw_rail_catenary_on_tunnel(const TileInfo *ti);
}

/* The faces of `elrail/draw.rs`, which describes them. */

inline void DrawRailCatenary(const TileInfo *ti) { openttd_rust_draw_rail_catenary(ti); }
inline void DrawRailCatenaryOnTunnel(const TileInfo *ti) { openttd_rust_draw_rail_catenary_on_tunnel(ti); }
inline void DrawRailCatenaryOnBridge(const TileInfo *ti) { openttd_rust_draw_rail_catenary_on_bridge(ti); }

#endif /* ELRAIL_FUNC_H */
