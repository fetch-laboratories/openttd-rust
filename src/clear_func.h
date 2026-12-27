/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file clear_func.h Functions related to clear (MP_CLEAR) land. */

#ifndef CLEAR_FUNC_H
#define CLEAR_FUNC_H

#include "tile_cmd.h"
#include "rust/call_ffi.h"

extern "C" void OPENTTD_RUST_CALL openttd_rust_draw_clear_land_tile(Slope tileh, uint8_t set);

/** The face of `clear_cmd.rs`. */
inline void DrawClearLandTile(const TileInfo *ti, uint8_t set) { openttd_rust_draw_clear_land_tile(ti->tileh, set); }

#endif /* CLEAR_FUNC_H */
