/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The arguments of the viewport commands (`viewport_cmd.h`).

use crate::endian_buffer::command_args;
use crate::tile_type::TileIndex;
use crate::viewport_type::ViewportScrollTarget;

/// The arguments of `CmdScrollViewport`: scroll players main viewport.
#[derive(Clone, Copy)]
pub(crate) struct CmdScrollViewport {
    /// Tile to center viewport on.
    pub(crate) tile: TileIndex,
    /// Who will be affected by the request.
    pub(crate) target: ViewportScrollTarget,
    /// Index of the company or client, depending on the scroll target.
    pub(crate) r#ref: u32,
}

command_args!(CMD_SCROLL_VIEWPORT: CmdScrollViewport { tile, target, r#ref });
