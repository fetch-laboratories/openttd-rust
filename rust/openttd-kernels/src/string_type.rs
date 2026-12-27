/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared string-validation flags from `string_type.h`.
pub use openttd_core::string_type::{StringValidationSetting, StringValidationSettings};

/// `MAX_CHAR_LENGTH`: max. length of UTF-8 encoded unicode character.
pub const MAX_CHAR_LENGTH: usize = 4;

/// Native `CharSetFilter`: valid filter types for `IsValidChar`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CharSetFilter(u8);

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
