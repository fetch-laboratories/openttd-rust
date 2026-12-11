/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `core/strong_typedef_type.hpp`: the base-integer accessor of a type whose original has
//! `base()`.
//!
//! [`impl_base!`] serves `StrongType::Typedef`, `PoolID`, `EnumBitSet` and `BaseBitSet`, the
//! other original types with a `base()` member, and the plain integer typedefs (`CargoType`,
//! `StringID` and the like), whose reads are the original's integer.

/// `base()` and its constructor, for a `#[repr(transparent)]` wrapper over the integer `$base`.
///
/// `base()` is the original's "only allow conversion to `BaseType` via method"; `from_base` stands
/// where the original constructs the type from its base integer. A wrapper names after `;` the
/// functions it has callers for, each with the configuration that calls it where that is not
/// every build (`impl_base!(X, u8; base, #[cfg(test)] from_base)`); with no list it has both.
macro_rules! impl_base {
    ($name:ident, $base:ty) => {
        $crate::strong_typedef_type::impl_base!($name, $base; base, from_base);
    };
    ($name:ident, $base:ty; $($(#[$meta:meta])* $function:ident),+) => {
        impl $name {
            $($crate::strong_typedef_type::impl_base!(@$function $(#[$meta])* $base);)+
        }
    };
    (@base $(#[$meta:meta])* $base:ty) => {
        /// `base()`: the base integer.
        $(#[$meta])*
        #[must_use]
        pub const fn base(self) -> $base {
            self.0
        }
    };
    (@from_base $(#[$meta:meta])* $base:ty) => {
        /// The value whose base integer is `raw`.
        $(#[$meta])*
        #[must_use]
        pub const fn from_base(raw: $base) -> Self {
            Self(raw)
        }
    };
}
pub(crate) use impl_base;

/// `StrongType::Compare`'s comparisons with the base integer (`tile < Map::Size()`), and
/// `PoolID`'s with an integer (`c < MAX_COMPANIES`).
macro_rules! impl_base_compare {
    ($name:ident, $base:ty) => {
        impl PartialEq<$base> for $name {
            fn eq(&self, other: &$base) -> bool {
                self.0 == *other
            }
        }
        impl PartialOrd<$base> for $name {
            fn partial_cmp(&self, other: &$base) -> Option<std::cmp::Ordering> {
                Some(self.0.cmp(other))
            }
        }
    };
}
pub(crate) use impl_base_compare;
