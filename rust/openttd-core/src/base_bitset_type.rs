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

#[cfg(test)]
mod tests {
    use super::{get_nth_set_bit, reset_u8, set_u8, test};

    #[test]
    fn bit_helpers_wrap_shift_counts_on_u64() {
        assert!(!test(0x01, 63));
        assert!(test(0x01, 0));
        assert_eq!(set_u8(0, 3), 0x08);
        assert_eq!(reset_u8(0xFF, 3), 0xF7);
        assert_eq!(get_nth_set_bit(0b10110, 0), Some(1));
        assert_eq!(get_nth_set_bit(0b10110, 2), Some(4));
        assert_eq!(get_nth_set_bit(0b10110, 3), None);
    }
}
