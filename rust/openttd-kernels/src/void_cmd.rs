/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of void tiles: the clear and terraform procs of `void_cmd.cpp`, which the
//! landscape dispatch calls.
use crate::command_type::DoCommandFlags;
use crate::services::Cost;
use crate::slope_type::Slope;
use crate::table::strings::STR_ERROR_OFF_EDGE_OF_MAP;
use crate::tile_type::TileIndex;

/// `ClearTile_Void`.
pub(crate) fn clear_tile_void(cost: Cost<'_>, _: TileIndex, _: DoCommandFlags) {
    cost.error(STR_ERROR_OFF_EDGE_OF_MAP.0);
}

/// `TerraformTile_Void`.
pub(crate) fn terraform_tile_void(
    cost: Cost<'_>,
    _: TileIndex,
    _: DoCommandFlags,
    _: i32,
    _: Slope,
) {
    cost.error(STR_ERROR_OFF_EDGE_OF_MAP.0);
}
