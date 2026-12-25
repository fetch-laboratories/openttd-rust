/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared `strings_type.h` types used by both runtime crates and `openttd-strgen`.

/// `TAB_SIZE_BITS`: the number of bits for the string index within a string tab.
pub const TAB_SIZE_BITS: u32 = 11;
/// `TAB_SIZE`: the number of strings per string tab.
pub const TAB_SIZE: u32 = 1 << TAB_SIZE_BITS;
/// `StringTab::TEXT_TAB_END`: end of the language files' tabs.
pub const TEXT_TAB_END: u8 = 32;

/// Native `TextDirection`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TextDirection(u8);
crate::impl_underlying!(TextDirection, u8; from_underlying, to_underlying);

impl TextDirection {
    /// Text is written left-to-right by default
    pub const TD_LTR: Self = Self(0);
    /// Text is written right-to-left by default
    pub const TD_RTL: Self = Self(1);
}
