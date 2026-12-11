/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared string-validation flags from `string_type.h`.
/// Native `StringValidationSetting`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct StringValidationSetting(pub u8);
crate::enum_type::impl_underlying!(StringValidationSetting, u8);

#[allow(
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
pub struct StringValidationSettings(pub u8);
crate::strong_typedef_type::impl_base!(StringValidationSettings, u8);

impl StringValidationSettings {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Native `EnumBitSet` construction from one element (a bit position).
    #[must_use]
    pub const fn from_element(element: StringValidationSetting) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: StringValidationSetting) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

crate::base_bitset_type::impl_bitset_ops!(StringValidationSettings);

/// Native `CharSetFilter`: valid filter types for `IsValidChar`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CharSetFilter(pub u8);
crate::enum_type::impl_underlying!(CharSetFilter, u8);

impl CharSetFilter {
    /// Both numeric and alphabetic and spaces and stuff
    pub const CS_ALPHANUMERAL: Self = Self(0);
    /// Only numeric ones
    pub const CS_NUMERAL: Self = Self(1);
    /// Only numbers and spaces
    pub const CS_NUMERAL_SPACE: Self = Self(2);
    /// Only numbers and '-' for negative values
    pub const CS_NUMERAL_SIGNED: Self = Self(3);
    /// Only alphabetic values
    pub const CS_ALPHA: Self = Self(4);
    /// Only hexadecimal characters
    pub const CS_HEXADECIMAL: Self = Self(5);
}

/// C++ `std::string`, a member of a C++ record that Rust borrows by address and passes to a
/// leaf taking `const std::string &`. Opaque to Rust.
#[repr(C)]
pub struct StdString {
    _private: [u8; 0],
}
