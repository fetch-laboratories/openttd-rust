/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared `strings_type.h` tab constants used by both runtime crates and `openttd-strgen`.

/// `TAB_SIZE_BITS`: the number of bits for the string index within a string tab.
pub const TAB_SIZE_BITS: u32 = 11;
/// `TAB_SIZE`: the number of strings per string tab.
pub const TAB_SIZE: u32 = 1 << TAB_SIZE_BITS;
/// `StringTab::TEXT_TAB_END`: end of the language files' tabs.
pub const TEXT_TAB_END: u8 = 32;
