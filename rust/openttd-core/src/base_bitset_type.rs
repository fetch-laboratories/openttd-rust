/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared `BaseBitSet` operations from `core/base_bitset_type.hpp`.

/// `BaseBitSet::GetNthSetBit`, retaining ascending bit order and empty results.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::GetNthSetBit returns the bit index as its Tvalue_type; a nonzero u64 has a first bit in 0..64"
)]
pub fn get_nth_set_bit(mut bits: u64, mut n: u32) -> Option<u8> {
    while bits != 0 {
        let bit = bits.trailing_zeros() as u8;
        if n == 0 {
            return Some(bit);
        }
        n -= 1;
        bits &= bits - 1;
    }
    None
}

/// `BaseBitSet::Test`: `(data & (1ULL << value)) != 0`.
///
/// Shifts at the original 64-bit width so that an element beyond a narrower storage tests false.
/// A count of 64 or more, such as an invalid type's, is left to the processor, which masks it
/// to six bits; the wrapping shift does the same.
#[must_use]
pub const fn test(data: u64, value: u8) -> bool {
    data & 1_u64.wrapping_shl(value as u32) != 0
}

/// `BaseBitSet::Set(Tvalue_type value)`: `data | (1ULL << value)`.
///
/// Shifts at the original 64-bit width as [`test`] does. The caller stores the result to its
/// set's `Tstorage`, which drops an element beyond that width as the original's assignment does.
#[must_use]
pub const fn set(data: u64, value: u8) -> u64 {
    data | 1_u64.wrapping_shl(value as u32)
}

/// [`set`] on a `uint8_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Set stores to a uint8_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn set_u8(data: u8, value: u8) -> u8 {
    set(data as u64, value) as u8
}

/// `BaseBitSet::Reset(Tvalue_type value)`: `data & ~(1ULL << value)`.
///
/// Shifts at the original 64-bit width as [`set`] does. The caller stores the result to its
/// set's `Tstorage`.
#[must_use]
pub const fn reset(data: u64, value: u8) -> u64 {
    data & !1_u64.wrapping_shl(value as u32)
}

/// [`reset`] on a `uint8_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Reset stores to a uint8_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn reset_u8(data: u8, value: u8) -> u8 {
    reset(data as u64, value) as u8
}

/// [`set`] on a `uint16_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Set stores to a uint16_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn set_u16(data: u16, value: u8) -> u16 {
    set(data as u64, value) as u16
}

/// [`reset`] on a `uint16_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Reset stores to a uint16_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn reset_u16(data: u16, value: u8) -> u16 {
    reset(data as u64, value) as u16
}

/// [`set`] on a `uint32_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Set stores to a uint32_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn set_u32(data: u32, value: u8) -> u32 {
    set(data as u64, value) as u32
}

/// [`reset`] on a `uint32_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Reset stores to a uint32_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn reset_u32(data: u32, value: u8) -> u32 {
    reset(data as u64, value) as u32
}

/// `BaseBitSet::Flip(Tvalue_type value)`: `data ^ (1ULL << value)`.
///
/// Shifts at the original 64-bit width as [`set`] does. The caller stores the result to its
/// set's `Tstorage`.
#[must_use]
pub const fn flip(data: u64, value: u8) -> u64 {
    data ^ 1_u64.wrapping_shl(value as u32)
}

/// [`flip`] on a `uint8_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Flip stores to a uint8_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn flip_u8(data: u8, value: u8) -> u8 {
    flip(data as u64, value) as u8
}

/// [`flip`] on a `uint16_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Flip stores to a uint16_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn flip_u16(data: u16, value: u8) -> u16 {
    flip(data as u64, value) as u16
}

/// [`flip`] on a `uint32_t` storage.
#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Flip stores to a uint32_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn flip_u32(data: u32, value: u8) -> u32 {
    flip(data as u64, value) as u32
}

/// The `BaseBitSet` operations used by callers generic over several sets.
///
/// Each concrete set also provides these operations as inherent methods.
pub trait BaseBitSet: Copy {
    /// `Tvalue_type`, the element type.
    type Element: Copy;
    /// `BaseBitSet::Test`: whether the element is set.
    fn test(self, value: Self::Element) -> bool;
}

/// Defines bitwise operator traits on native bit-mask enums and unmasked `EnumBitSet`s.
///
/// Each wrapper keeps its original storage width, including unnamed high bits. A set whose
/// operators a constant expression uses, where the operator traits are not usable, names their
/// `const fn` forms after `;` (`impl_bitset_ops!(X; union, complement)`).
#[macro_export]
macro_rules! impl_bitset_ops {
    ($name:ty) => {
        impl std::ops::BitOr for $name {
            type Output = Self;
            fn bitor(self, rhs: Self) -> Self {
                Self(self.0 | rhs.0)
            }
        }
        impl std::ops::BitAnd for $name {
            type Output = Self;
            fn bitand(self, rhs: Self) -> Self {
                Self(self.0 & rhs.0)
            }
        }
        impl std::ops::BitXor for $name {
            type Output = Self;
            fn bitxor(self, rhs: Self) -> Self {
                Self(self.0 ^ rhs.0)
            }
        }
        impl std::ops::Not for $name {
            type Output = Self;
            fn not(self) -> Self {
                Self(!self.0)
            }
        }
        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, rhs: Self) {
                self.0 |= rhs.0;
            }
        }
        impl std::ops::BitAndAssign for $name {
            fn bitand_assign(&mut self, rhs: Self) {
                self.0 &= rhs.0;
            }
        }
        impl std::ops::BitXorAssign for $name {
            fn bitxor_assign(&mut self, rhs: Self) {
                self.0 ^= rhs.0;
            }
        }
    };
    ($name:ty; $($function:ident),+) => {
        $crate::impl_bitset_ops!($name);
        impl $name {
            $($crate::impl_bitset_ops!(@$function);)+
        }
    };
    (@union) => {
        /// `operator |` in a constant expression, where the operator traits are not usable.
        #[must_use]
        pub const fn union(self, other: Self) -> Self {
            Self(self.0 | other.0)
        }
    };
    (@intersection) => {
        /// `operator &` in a constant expression, where the operator traits are not usable.
        #[must_use]
        pub const fn intersection(self, other: Self) -> Self {
            Self(self.0 & other.0)
        }
    };
    (@complement) => {
        /// `operator ~` in a constant expression, where the operator traits are not usable.
        #[must_use]
        pub const fn complement(self) -> Self {
            Self(!self.0)
        }
    };
}

/// Implements `EnumBitSet<Element, Storage>` methods on an existing `#[repr(transparent)]` tuple struct.
///
/// Supports `u8`, `u16`, `u32`, and `u64` storage and routes every bit shift through
/// [`crate::base_bitset_type`]'s 64-bit wrapping shifts so out-of-width enum values never
/// trigger release-mode shift-overflow aborts.
///
/// The struct declaration stays outside the macro so ABI scanners and readers see its
/// `#[repr(transparent)]` layout directly. List only the methods callers use after `;`,
/// plus optional trait impls (`BaseBitSet`, `bitset_ops`) after a second `;`:
///
/// ```ignore
/// impl_enum_bitset!(MyFlags, MyFlag, u16; EMPTY, from_element, test, with; BaseBitSet, bitset_ops);
/// ```
#[macro_export]
macro_rules! impl_enum_bitset {
    (
        $set:ty, $element:ty, $storage:ident;
        $($method:ident),+ $(,)?
        $(; $($trait_impl:ident),+ $(,)?)?
    ) => {
        impl $set {
            $($crate::impl_enum_bitset!(@method $method, $element, $storage);)+
        }
        $($($crate::impl_enum_bitset!(@trait $trait_impl, $set, $element);)+)?
    };
    (@to_u64 u8, $data:expr) => { $data as u64 };
    (@to_u64 u16, $data:expr) => { $data as u64 };
    (@to_u64 u32, $data:expr) => { $data as u64 };
    (@to_u64 u64, $data:expr) => { $data };
    (@set u8, $data:expr, $bit:expr) => { $crate::base_bitset_type::set_u8($data, $bit) };
    (@set u16, $data:expr, $bit:expr) => { $crate::base_bitset_type::set_u16($data, $bit) };
    (@set u32, $data:expr, $bit:expr) => { $crate::base_bitset_type::set_u32($data, $bit) };
    (@set u64, $data:expr, $bit:expr) => { $crate::base_bitset_type::set($data, $bit) };
    (@reset u8, $data:expr, $bit:expr) => { $crate::base_bitset_type::reset_u8($data, $bit) };
    (@reset u16, $data:expr, $bit:expr) => { $crate::base_bitset_type::reset_u16($data, $bit) };
    (@reset u32, $data:expr, $bit:expr) => { $crate::base_bitset_type::reset_u32($data, $bit) };
    (@reset u64, $data:expr, $bit:expr) => { $crate::base_bitset_type::reset($data, $bit) };
    (@flip u8, $data:expr, $bit:expr) => { $crate::base_bitset_type::flip_u8($data, $bit) };
    (@flip u16, $data:expr, $bit:expr) => { $crate::base_bitset_type::flip_u16($data, $bit) };
    (@flip u32, $data:expr, $bit:expr) => { $crate::base_bitset_type::flip_u32($data, $bit) };
    (@flip u64, $data:expr, $bit:expr) => { $crate::base_bitset_type::flip($data, $bit) };
    (@method EMPTY, $element:ty, $storage:ident) => {
        /// Empty native bit set.
        pub const EMPTY: Self = Self(0);
    };
    (@method from_element, $element:ty, $storage:ident) => {
        /// `EnumBitSet(Tenum value)`: the set holding one element, through `BaseBitSet::Set`.
        #[must_use]
        pub const fn from_element(element: $element) -> Self {
            Self($crate::impl_enum_bitset!(@set $storage, 0, element.0))
        }
    };
    (@method test, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Test`: whether `element` is set.
        #[must_use]
        pub const fn test(self, element: $element) -> bool {
            $crate::base_bitset_type::test(
                $crate::impl_enum_bitset!(@to_u64 $storage, self.0),
                element.0,
            )
        }
    };
    (@method set, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Set`: this set with `element` added.
        #[must_use]
        pub const fn set(self, element: $element) -> Self {
            Self($crate::impl_enum_bitset!(@set $storage, self.0, element.0))
        }
    };
    (@method reset, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Reset`: this set with `element` removed.
        #[must_use]
        pub const fn reset(self, element: $element) -> Self {
            Self($crate::impl_enum_bitset!(@reset $storage, self.0, element.0))
        }
    };
    (@method flip, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Flip`: this set with `element` toggled.
        #[must_use]
        pub const fn flip(self, element: $element) -> Self {
            Self($crate::impl_enum_bitset!(@flip $storage, self.0, element.0))
        }
    };
    (@method set_mut, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Set`: set `element` in place.
        pub const fn set(&mut self, element: $element) {
            self.0 = $crate::impl_enum_bitset!(@set $storage, self.0, element.0);
        }
    };
    (@method reset_mut, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Reset`: clear `element` in place.
        pub const fn reset(&mut self, element: $element) {
            self.0 = $crate::impl_enum_bitset!(@reset $storage, self.0, element.0);
        }
    };
    (@method set_to_mut, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Set(value, set)`: set or clear `element` in place.
        pub const fn set_to(&mut self, element: $element, value: bool) {
            if value {
                self.0 = $crate::impl_enum_bitset!(@set $storage, self.0, element.0);
            } else {
                self.0 = $crate::impl_enum_bitset!(@reset $storage, self.0, element.0);
            }
        }
    };
    (@method with, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Set(const Timpl &other)`: bit-set union.
        #[must_use]
        pub const fn with(self, other: Self) -> Self {
            Self(self.0 | other.0)
        }
    };
    (@method without, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Reset(const Timpl &other)`: bit-set difference.
        #[must_use]
        pub const fn without(self, other: Self) -> Self {
            Self(self.0 & !other.0)
        }
    };
    (@method any, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Any(const Timpl &other)`: whether any bit of `other` is set.
        #[must_use]
        pub const fn any(self, other: Self) -> bool {
            self.0 & other.0 != 0
        }
    };
    (@method all, $element:ty, $storage:ident) => {
        /// `BaseBitSet::All(const Timpl &other)`: whether every bit of `other` is set.
        #[must_use]
        pub const fn all(self, other: Self) -> bool {
            self.0 & other.0 == other.0
        }
    };
    (@method is_empty, $element:ty, $storage:ident) => {
        /// `BaseBitSet::None()`: whether no bit is set.
        #[must_use]
        pub const fn is_empty(self) -> bool {
            self.0 == 0
        }
    };
    (@method is_any, $element:ty, $storage:ident) => {
        /// `BaseBitSet::Any()`: whether any bit is set.
        #[must_use]
        pub const fn is_any(self) -> bool {
            self.0 != 0
        }
    };
    (@trait BaseBitSet, $set:ty, $element:ty) => {
        impl $crate::base_bitset_type::BaseBitSet for $set {
            type Element = $element;
            fn test(self, value: $element) -> bool {
                <$set>::test(self, value)
            }
        }
    };
    (@trait bitset_ops, $set:ty, $element:ty) => {
        $crate::impl_bitset_ops!($set);
    };
}

#[cfg(test)]
mod tests {
    use super::{flip_u8, get_nth_set_bit, reset_u8, set_u8, test};

    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Bit(u8);

    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Bits8(u8);
    impl_enum_bitset!(
        Bits8, Bit, u8;
        EMPTY, from_element, test, set, reset, flip, with, without, any, all, is_empty, is_any;
        BaseBitSet, bitset_ops
    );

    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Bits16(u16);
    impl_enum_bitset!(Bits16, Bit, u16; EMPTY, from_element, test, set_mut, reset_mut, set_to_mut);

    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Bits32(u32);
    impl_enum_bitset!(Bits32, Bit, u32; EMPTY, from_element, test);

    #[repr(transparent)]
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    struct Bits64(u64);
    impl_enum_bitset!(Bits64, Bit, u64; EMPTY, from_element, test);

    #[test]
    fn bit_helpers_wrap_shift_counts_on_u64() {
        assert!(!test(0x01, 63));
        assert!(test(0x01, 0));
        assert_eq!(set_u8(0, 3), 0x08);
        assert_eq!(reset_u8(0xFF, 3), 0xF7);
        assert_eq!(flip_u8(0x08, 3), 0x00);
        assert_eq!(get_nth_set_bit(0b10110, 0), Some(1));
        assert_eq!(get_nth_set_bit(0b10110, 2), Some(4));
        assert_eq!(get_nth_set_bit(0b10110, 3), None);
    }

    #[test]
    fn impl_enum_bitset_handles_out_of_width_sentinels_without_overflow() {
        // Out-of-width bit positions (8..63) truncate to 0 in u8/u16/u32 and never abort,
        // while >=64 wraps mod 64 just like C++'s `1ULL << value` on 64-bit CPUs.
        assert_eq!(Bits8::from_element(Bit(8)), Bits8::EMPTY);
        assert_eq!(Bits8::from_element(Bit(63)), Bits8::EMPTY);
        assert!(!Bits8(0xFF).test(Bit(8)));
        assert!(!Bits8(0xFF).test(Bit(0xFE)));
        assert_eq!(Bits8::EMPTY.set(Bit(3)).flip(Bit(3)), Bits8::EMPTY);
        assert_eq!(Bits8::EMPTY.set(Bit(3)).reset(Bit(3)), Bits8::EMPTY);
        assert_eq!(Bits8::EMPTY.set(Bit(0xFF)), Bits8::EMPTY);
        let pair = Bits8::from_element(Bit(1)).with(Bits8::from_element(Bit(4)));
        assert!(pair.is_any() && !pair.is_empty());
        assert!(pair.any(Bits8::from_element(Bit(4))));
        assert!(pair.all(pair));
        assert!(pair.without(Bits8::from_element(Bit(1))).test(Bit(4)));
        assert!(super::BaseBitSet::test(pair, Bit(1)));

        let mut b16 = Bits16::from_element(Bit(15));
        assert!(b16.test(Bit(15)));
        assert!(!b16.test(Bit(16)));
        assert_eq!(Bits16::from_element(Bit(16)), Bits16::EMPTY);
        b16.set(Bit(2));
        assert!(b16.test(Bit(2)));
        b16.set_to(Bit(0xFF), true);
        assert_eq!(b16, Bits16((1 << 15) | (1 << 2)));
        b16.reset(Bit(2));
        b16.reset(Bit(15));
        assert_eq!(b16, Bits16::EMPTY);

        assert_eq!(Bits32::from_element(Bit(32)), Bits32::EMPTY);
        assert!(!Bits32(u32::MAX).test(Bit(32)));

        assert_eq!(Bits64::EMPTY, Bits64(0));
        assert!(Bits64::from_element(Bit(63)).test(Bit(63)));
        assert!(Bits64::from_element(Bit(64)).test(Bit(0)));
    }
}
