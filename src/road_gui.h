/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file road_gui.h Functions/types related to the road GUIs. */

#ifndef ROAD_GUI_H
#define ROAD_GUI_H

#include "road.h"
#include "road_type.h"
#include "tile_type.h"
#include "direction_type.h"
#include "rust/call_ffi.h"

extern "C" {
void OPENTTD_RUST_CALL openttd_rust_connect_road_to_structure(uint32_t tile, DiagDirection direction);
}
/**
 * If required, connects a new structure to an existing road or tram by building the missing roadbit (openttd-kernels, road_gui.rs).
 * @param tile Tile containing the structure to connect.
 * @param direction Direction to check.
 */
inline void ConnectRoadToStructure(TileIndex tile, DiagDirection direction) { openttd_rust_connect_road_to_structure(tile.base(), direction); }

#endif /* ROAD_GUI_H */
