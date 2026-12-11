/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `nlohmann::json::value_t` from `3rdparty/nlohmann/json.hpp`, as its underlying byte.

/// The JSON value types, pinned by `admin_conversion.cpp`'s static assertions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ValueT(pub u8);
crate::enum_type::impl_underlying!(ValueT, u8);

impl ValueT {
    /// Null value.
    pub const NULL: Self = Self(0);
    /// Object (unordered set of name/value pairs).
    pub const OBJECT: Self = Self(1);
    /// Array (ordered collection of values).
    pub const ARRAY: Self = Self(2);
    /// String value.
    pub const STRING: Self = Self(3);
    /// Boolean value.
    pub const BOOLEAN: Self = Self(4);
    /// Number value (signed integer).
    pub const NUMBER_INTEGER: Self = Self(5);
    /// Number value (unsigned integer).
    pub const NUMBER_UNSIGNED: Self = Self(6);
}
