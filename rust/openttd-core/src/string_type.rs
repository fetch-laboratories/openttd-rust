/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! String-validation flags and special characters from `string_type.h`.

/// A non-breaking space.
pub const NBSP: &[u8] = b"\xC2\xA0";

/// The next character acts like a left-to-right character.
pub const CHAR_TD_LRM: u32 = 0x200E;
/// The next character acts like a right-to-left character.
pub const CHAR_TD_RLM: u32 = 0x200F;
/// The following text is embedded left-to-right.
pub const CHAR_TD_LRE: u32 = 0x202A;
/// The following text is embedded right-to-left.
pub const CHAR_TD_RLE: u32 = 0x202B;
/// Force the following characters to be treated as left-to-right characters.
pub const CHAR_TD_LRO: u32 = 0x202D;
/// Force the following characters to be treated as right-to-left characters.
pub const CHAR_TD_RLO: u32 = 0x202E;
/// Restore the text-direction state to before the last LRE, RLE, LRO or RLO.
pub const CHAR_TD_PDF: u32 = 0x202C;

/// Native `StringValidationSetting`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StringValidationSetting(u8);
crate::impl_underlying!(StringValidationSetting, u8; to_underlying);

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
