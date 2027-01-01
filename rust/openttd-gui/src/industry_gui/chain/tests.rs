/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

use super::cargo_row_vertical_offset;

/// `CargoesField::cargo_border.height + (GetCharacterHeight(FS_NORMAL) - CargoesField::cargo_line.height) / 2`
/// uses C++ `uint` subtraction and unsigned division, so a custom small font with
/// `char_height < cargo_line.height` wraps before halving instead of producing `0`.
#[test]
fn cargo_row_vertical_offset_preserves_unsigned_underflow_before_division() {
    // Normal font: 10px character height, 6px cargo line, 3px border -> 3 + (10 - 6) / 2 = 5.
    assert_eq!(cargo_row_vertical_offset(10, 3, 6), 5);
    // Equal height: 6px character height -> 3 + 0 = 3.
    assert_eq!(cargo_row_vertical_offset(6, 3, 6), 3);

    // Custom small font (e.g. DejaVu Sans medium_size=4 -> 5px height, 6px cargo line):
    // C++ evaluates `(uint(5) - uint(6)) / 2 == 0xFFFF_FFFFu / 2 == 2_147_483_647`,
    // then `3u + 2_147_483_647u == 0x8000_0002u == -2_147_483_646i32`.
    let offset = cargo_row_vertical_offset(5, 3, 6);
    assert_eq!(offset, -2_147_483_646);

    // Wrapping additions for `ypos1`, `ypos`, and `vpos` match C++ two's-complement wrap.
    let vpos = 2i32.wrapping_add(offset);
    assert_eq!(vpos, -2_147_483_644);
    assert_eq!(vpos.wrapping_add(6), -2_147_483_638);
    assert_eq!(20i32.wrapping_add(offset), -2_147_483_626);
}
