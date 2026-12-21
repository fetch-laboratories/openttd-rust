/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Command argument packing tests for tree commands (`tree_cmd.cpp`).
#![deny(unsafe_code)]

use super::*;
use crate::script_object::packed;

/// Each argument struct with distinct field values packs to the little-endian bytes of
/// its command's parameters in their order and native widths (`misc/endian_buffer.hpp`),
/// as the network and `ScriptObject::DoPlanned` read them.
#[test]
fn arguments_pack_as_the_native_parameter_tuple() {
    // CmdPlantTree(flags, TileIndex tile, TileIndex start_tile, uint8_t tree_to_plant, bool diagonal)
    assert_eq!(
        packed(&PlantTreeArgs {
            tile: 0x1413_1211,
            start_tile: 0x1817_1615,
            tree_to_plant: 0x19,
            diagonal: true,
        }),
        [0x11, 0x12, 0x13, 0x14, 0x15, 0x16, 0x17, 0x18, 0x19, 0x01]
    );
}
