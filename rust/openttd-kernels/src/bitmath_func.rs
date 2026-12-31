/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/bitmath_func.hpp`: re-exports canonical bit operations from `openttd-core`.

pub(crate) use openttd_core::bitmath_func::{
    SetBitIterator, ab, assign_bit8, assign_bit16, clr_bit, clr_bit_size, clr_bit8, clr_bit16,
    clr_bit64, find_first_bit, gb, gb_u8, gb_u16, gb_u64, gb_usize, has_at_most_one_bit, has_bit,
    has_bit64, has_exactly_one_bit, kill_first_bit, kill_first_bit_u16, kill_first_bit_u32, sb,
    sb_u8, sb_u16, sb_u64, set_bit, set_bit_size, set_bit8, set_bit16, set_bit64, toggle_bit,
    toggle_bit8, toggle_bit16, toggle_bit64,
};
