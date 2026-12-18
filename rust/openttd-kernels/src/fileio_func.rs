/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions for standard in/out file operations (`fileio_func.h`): the tar scanner's modes.

/// The mode of tar scanning (`TarScanner::Mode`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TarScannerMode(u8);
crate::enum_type::impl_underlying!(TarScannerMode, u8; to_underlying);
#[expect(non_upper_case_globals, reason = "the original's enumerator names")]
impl TarScannerMode {
    /// Scan for AIs and its libraries.
    pub const AI: Self = Self(2);
    /// Scan for game scripts.
    pub const Game: Self = Self(4);
}

/// `TarScanner::Modes`; elements are `TarScanner::Mode` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TarScannerModes(u8);
crate::strong_typedef_type::impl_base!(TarScannerModes, u8; base);
crate::base_bitset_type::impl_enum_bitset!(
    TarScannerModes, TarScannerMode, u8;
    from_element
);
