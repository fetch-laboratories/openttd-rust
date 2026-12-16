/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Miscellaneous command definitions (`misc_cmd.h`).

/// `LoanCommand`: how a loan command reads its amount.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoanCommand(u8);
crate::enum_type::impl_underlying!(LoanCommand, u8; from_underlying);
#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class LoanCommand` (misc_cmd.h)"
)]
impl LoanCommand {
    /// One `LOAN_INTERVAL`.
    pub const Interval: Self = Self(0);
    /// As much as possible.
    pub const Max: Self = Self(1);
    /// The amount the command gives.
    pub const Amount: Self = Self(2);
}
