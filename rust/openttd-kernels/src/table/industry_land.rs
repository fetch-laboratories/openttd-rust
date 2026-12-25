/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/industry_land.h`: the animation frames of the toffee quarry's shovel. The drawing tables
//! of `industry_land.h` stay with the C++ drawing.

/// `_industry_anim_offs_toffee`: the height of the toffee quarry's shovel in each animation frame.
#[rustfmt::skip]
pub(crate) static INDUSTRY_ANIM_OFFS_TOFFEE: [u8; 70] = [
    255,   0,   0,   0,   2,   4,   6,   8,  10,   9,
      7,   5,   3,   1, 255,   0,   0,   0,   2,   4,
      6,   8,  10,   9,   7,   5,   3,   1, 255,   0,
      0,   0,   2,   4,   6,   8,  10,   9,   7,   5,
      3,   1, 255,   0,   0,   0,   2,   4,   6,   8,
     10,   9,   7,   5,   3,   1, 255,   0,   0,   0,
      2,   4,   6,   8,  10,   9,   7,   5,   3,   1,
];
