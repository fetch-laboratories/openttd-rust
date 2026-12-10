/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Operations from `core/overflowsafe_type.hpp` needed by simulation owners.

/// `OverflowSafeInt32::operator+=`: conversion to its signed backend precedes addition.
#[allow(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt32::operator+= converts its addend to the int32_t backend (core/overflowsafe_type.hpp)"
)]
pub fn add_u32(value: &mut i32, amount: u32) {
    *value = value.saturating_add(amount as i32);
}

/// `OverflowSafeInt64::operator+=`, which saturates toward the addend's sign.
pub fn add_i64(value: &mut i64, amount: i64) {
    *value = value.saturating_add(amount);
}

/// `OverflowSafeInt64::operator*=(int factor)`, as the compiler-builtin path computes it: a
/// product past the range becomes `T_MAX` where the result is positive, `T_MIN` otherwise.
pub fn mul_i64(value: &mut i64, factor: i32) {
    *value = value.saturating_mul(i64::from(factor));
}
