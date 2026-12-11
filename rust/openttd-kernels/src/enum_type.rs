/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/enum_type.hpp`: the underlying-integer accessor of an original `enum`.
//!
//! [`impl_underlying!`] serves each `enum` and `enum class`, the bit-mask enums of
//! `DECLARE_ENUM_AS_BIT_SET` and the script API's enums included.

/// `to_underlying` and its constructor, for a `#[repr(transparent)]` wrapper over the
/// enum's underlying type `$underlying`.
///
/// `to_underlying` is the original's `to_underlying(e)`; `from_underlying` stands where the
/// original writes `static_cast<E>(raw)`. The anonymous constants name both functions, so each
/// has a use from the start.
macro_rules! impl_underlying {
    ($name:ident, $underlying:ty) => {
        impl $name {
            /// `to_underlying(e)`: the underlying integer.
            #[must_use]
            pub const fn to_underlying(self) -> $underlying {
                self.0
            }
            /// `static_cast<E>(raw)`: the value whose underlying integer is `raw`.
            #[must_use]
            pub const fn from_underlying(raw: $underlying) -> Self {
                Self(raw)
            }
        }
        const _: fn($name) -> $underlying = $name::to_underlying;
        const _: fn($underlying) -> $name = $name::from_underlying;
    };
}
pub(crate) use impl_underlying;
