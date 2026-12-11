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

/// `DECLARE_INCREMENT_DECREMENT_OPERATORS`' `++e`, and the loop
/// `for (E e = begin; e < end; e++)` it serves.
macro_rules! impl_increment {
    ($name:ident, $underlying:ty) => {
        impl $name {
            /// `++e`: `e = static_cast<E>(to_underlying(e) + 1)`.
            pub const fn increment(&mut self) {
                self.0 = self.0.wrapping_add(1);
            }
            /// `for (E e = begin; e < end; e++)`.
            pub fn range(
                begin: Self,
                end: Self,
            ) -> std::iter::Map<std::ops::Range<$underlying>, fn($underlying) -> Self> {
                (begin.0..end.0).map(Self as fn($underlying) -> Self)
            }
        }
        const _: fn(&mut $name) = $name::increment;
        const _: fn(
            $name,
            $name,
        ) -> std::iter::Map<std::ops::Range<$underlying>, fn($underlying) -> $name> = $name::range;
    };
}
pub(crate) use impl_increment;

/// `DECLARE_ENUM_AS_ADDABLE`'s `e + int`: `static_cast<E>(to_underlying(e) + m2)`.
macro_rules! impl_addable {
    ($name:ident, $underlying:ty) => {
        impl std::ops::Add<$underlying> for $name {
            type Output = Self;
            fn add(self, m2: $underlying) -> Self {
                Self(self.0.wrapping_add(m2))
            }
        }
    };
}
pub(crate) use impl_addable;
