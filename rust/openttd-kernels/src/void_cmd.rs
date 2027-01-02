/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of void tiles (`void_cmd.cpp`): drawing and describing them, and the clear and terraform procs,
//! which the landscape dispatch calls.
use crate::command_type::{CommandCost, DoCommandFlags};
use crate::company_type::Owner;
use crate::settings_type::settings_game;
use crate::slope_func::slope_to_sprite_offset;
use crate::slope_type::Slope;
use crate::sprites::{PAL_NONE, PALETTE_ALL_BLACK, SPR_FLAT_BARE_LAND, SPR_FLAT_WATER_TILE};
use crate::table::strings::{STR_EMPTY, STR_ERROR_OFF_EDGE_OF_MAP};
use crate::tile_cmd::{TileDesc, TileInfo};
use crate::tile_type::TileIndex;
use crate::viewport::sprites::draw_tile_ground;

/// `DrawTile_Void`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_void(ti: &TileInfo) {
    let slope_offset = slope_to_sprite_offset(ti.tileh);
    // If freeform edges are off, draw infinite water off the edges of the map.
    if settings_game().construction.freeform_edges.get() {
        draw_tile_ground(SPR_FLAT_BARE_LAND + slope_offset, PALETTE_ALL_BLACK);
    } else {
        draw_tile_ground(SPR_FLAT_WATER_TILE + slope_offset, PAL_NONE);
    }
}

/// `ClearTile_Void`.
pub(crate) fn clear_tile_void(cost: &mut CommandCost, _: TileIndex, _: DoCommandFlags) {
    cost.error(STR_ERROR_OFF_EDGE_OF_MAP);
}

/// `TerraformTile_Void`.
pub(crate) fn terraform_tile_void(
    cost: &mut CommandCost,
    _: TileIndex,
    _: DoCommandFlags,
    _: i32,
    _: Slope,
) {
    cost.error(STR_ERROR_OFF_EDGE_OF_MAP);
}

/// `GetTileDesc_Void`.
pub(crate) const fn get_tile_desc_void(td: &mut TileDesc) {
    td.str = STR_EMPTY;
    td.owner[0] = Owner::OWNER_NONE;
}
