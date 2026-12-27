/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file void_cmd.cpp Handling of void tiles. */

#include "stdafx.h"
#include "tile_cmd.h"

#include "table/strings.h"

#include "safeguards.h"

static void GetTileDesc_Void(TileIndex, TileDesc &td)
{
	td.str = STR_EMPTY;
	td.owner[0] = OWNER_NONE;
}



extern const TileTypeProcs _tile_type_void_procs = {
	nullptr,                     // draw_tile_proc, which Rust draws
	nullptr,                     // add_accepted_cargo_proc
	GetTileDesc_Void,         // get_tile_desc_proc
	nullptr,                     // click_tile_proc
	nullptr,                     // add_produced_cargo_proc
};
