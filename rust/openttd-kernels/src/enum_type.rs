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
/// original writes `static_cast<E>(raw)`. A wrapper names after `;` the functions it has callers
/// for, each with the configuration that calls it where that is not every build
/// (`impl_underlying!(X, u8; #[cfg(test)] from_underlying, to_underlying)`); with no list it
/// has both.
macro_rules! impl_underlying {
    ($name:ident, $underlying:ty) => {
        $crate::enum_type::impl_underlying!($name, $underlying; to_underlying, from_underlying);
    };
    ($name:ident, $underlying:ty; $($(#[$meta:meta])* $function:ident),+) => {
        impl $name {
            $($crate::enum_type::impl_underlying!(@$function $(#[$meta])* $underlying);)+
        }
    };
    (@to_underlying $(#[$meta:meta])* $underlying:ty) => {
        /// `to_underlying(e)`: the underlying integer.
        $(#[$meta])*
        #[must_use]
        pub const fn to_underlying(self) -> $underlying {
            self.0
        }
    };
    (@from_underlying $(#[$meta:meta])* $underlying:ty) => {
        /// `static_cast<E>(raw)`: the value whose underlying integer is `raw`.
        $(#[$meta])*
        #[must_use]
        pub const fn from_underlying(raw: $underlying) -> Self {
            Self(raw)
        }
    };
}
pub(crate) use impl_underlying;

/// `DECLARE_INCREMENT_DECREMENT_OPERATORS`' `++e` (and `PoolID::operator++`), and the loop
/// `for (E e = begin; e < end; e++)` it serves. A wrapper names after `;` the functions it has
/// callers for; with no list it has both.
macro_rules! impl_increment {
    ($name:ident, $underlying:ty) => {
        $crate::enum_type::impl_increment!($name, $underlying; increment, range);
    };
    ($name:ident, $underlying:ty; $($function:ident),+) => {
        impl $name {
            $($crate::enum_type::impl_increment!(@$function $underlying);)+
        }
    };
    (@increment $underlying:ty) => {
        /// `++e`: `e = static_cast<E>(to_underlying(e) + 1)`.
        pub const fn increment(&mut self) {
            self.0 = self.0.wrapping_add(1);
        }
    };
    (@range $underlying:ty) => {
        /// `for (E e = begin; e < end; e++)`.
        pub fn range(
            begin: Self,
            end: Self,
        ) -> std::iter::Map<std::ops::Range<$underlying>, fn($underlying) -> Self> {
            (begin.0..end.0).map(Self as fn($underlying) -> Self)
        }
    };
}
pub(crate) use impl_increment;
