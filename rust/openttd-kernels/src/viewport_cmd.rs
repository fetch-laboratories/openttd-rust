/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The arguments of the viewport commands (`viewport_cmd.h`).

use crate::endian_buffer::{Destination, EndianBufferWriter};
use crate::script_object::PackCommand;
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

impl PackCommand for CmdScrollViewport {
    const PACKED_SIZE: usize = 9;
    fn pack<D: Destination>(&self, w: &mut EndianBufferWriter<D>) {
        w.write_u32(self.tile.base())
            .write_u8(self.target.to_underlying())
            .write_u32(self.r#ref);
    }
}

#[cfg(test)]
mod packing_tests {
    use super::*;
    use crate::script_object::packed;

    /// `CmdScrollViewport(flags, TileIndex tile, ViewportScrollTarget target, uint32_t ref)`
    /// packs to the little-endian bytes of its parameters in their order and widths.
    #[test]
    fn arguments_pack_as_the_native_parameter_tuple() {
        assert_eq!(
            packed(&CmdScrollViewport {
                tile: TileIndex::from_base(0x1413_1211),
                target: ViewportScrollTarget::VST_CLIENT,
                r#ref: 0x2423_2221,
            }),
            [0x11, 0x12, 0x13, 0x14, 2, 0x21, 0x22, 0x23, 0x24]
        );
    }
}
