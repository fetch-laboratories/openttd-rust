/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! String-validation flags from `string_type.h`.

/// Native `StringValidationSetting`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StringValidationSetting(u8);
crate::impl_underlying!(StringValidationSetting, u8; to_underlying);

#[expect(
    non_upper_case_globals,
    reason = "Preserves StringValidationSetting enumerator spelling from string_type.h"
)]
impl StringValidationSetting {
    /// Replace the unknown/bad bits with question marks.
    pub const ReplaceWithQuestionMark: Self = Self(0);
    /// Allow newlines; replaces '\r\n' with '\n' during processing.
    pub const AllowNewline: Self = Self(1);
    /// Allow the special control codes.
    pub const AllowControlCode: Self = Self(2);
    /// Native `ReplaceTabCrNlWithSpace`.
    pub const ReplaceTabCrNlWithSpace: Self = Self(3);
}

/// Native `StringValidationSettings`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StringValidationSettings(u8);
crate::impl_base!(StringValidationSettings, u8);
crate::impl_enum_bitset!(
    StringValidationSettings, StringValidationSetting, u8;
    EMPTY, from_element, test, with;
    bitset_ops
);
