/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared `BaseBitSet` operations from `core/base_bitset_type.hpp`.
/// `BaseBitSet::GetNthSetBit`, retaining ascending bit order and empty results.
#[must_use]
#[allow(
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

/// Test whether `value` is set in `data` (`BaseBitSet::Test`).
///
/// Computes `(data & (1ULL << value)) != 0`, shifting at the original 64-bit width so that an
/// element beyond a narrower storage tests false. A count of 64 or more, such as an invalid
/// type's, is left to the processor, which masks it to six bits; the wrapping shift does the
/// same.
#[must_use]
pub const fn test(data: u64, value: u8) -> bool {
    data & 1_u64.wrapping_shl(value as u32) != 0
}

/// Set `value` in `data` (`BaseBitSet::Set`).
///
/// Computes `data | (1ULL << value)`, shifting at the original 64-bit width as [`test`] does.
/// The caller stores the result to its set's `Tstorage`, which drops an element beyond that
/// width as the original's assignment does.
#[must_use]
pub const fn set(data: u64, value: u8) -> u64 {
    data | 1_u64.wrapping_shl(value as u32)
}

/// [`set`] on a `uint8_t` storage.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Set stores to a uint8_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn set_u8(data: u8, value: u8) -> u8 {
    set(data as u64, value) as u8
}

/// `BaseBitSet::Reset(Tvalue_type value)`: `data & ~(1ULL << value)`, shifting at the
/// original 64-bit width as [`set`] does. The caller stores the result to its set's
/// `Tstorage`.
#[must_use]
pub const fn reset(data: u64, value: u8) -> u64 {
    data & !1_u64.wrapping_shl(value as u32)
}

/// [`reset`] on a `uint8_t` storage.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Reset stores to a uint8_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn reset_u8(data: u8, value: u8) -> u8 {
    reset(data as u64, value) as u8
}

/// [`set`] on a `uint16_t` storage.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Set stores to a uint16_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn set_u16(data: u16, value: u8) -> u16 {
    set(data as u64, value) as u16
}

/// [`reset`] on a `uint16_t` storage.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Reset stores to a uint16_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn reset_u16(data: u16, value: u8) -> u16 {
    reset(data as u64, value) as u16
}

/// [`set`] on a `uint32_t` storage.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    reason = "BaseBitSet::Set stores to a uint32_t Tstorage (core/base_bitset_type.hpp)"
)]
pub const fn set_u32(data: u32, value: u8) -> u32 {
    set(data as u64, value) as u32
}

/// The `BaseBitSet` operations a caller generic over several sets uses; each set also has
/// them as inherent methods.
pub trait BaseBitSet: Copy {
    /// `Tvalue_type`, the element type.
    type Element: Copy;
    /// `BaseBitSet::Test`: whether the element is set.
    fn test(self, value: Self::Element) -> bool;
}

/// Bitwise operators shared by native bit-mask enums and unmasked `EnumBitSet`s.
/// Each wrapper keeps its original storage width, including unnamed high bits. A set whose
/// operators a constant expression uses, where the operator traits are not usable, names their
/// `const fn` forms after `;` (`impl_bitset_ops!(X; union, complement)`).
macro_rules! impl_bitset_ops {
    ($name:ty) => {
        impl std::ops::BitOr for $name {
            type Output = Self;
            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }
        impl std::ops::BitAnd for $name {
            type Output = Self;
            fn bitand(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }
        }
        impl std::ops::BitXor for $name {
            type Output = Self;
            fn bitxor(self, other: Self) -> Self {
                Self(self.0 ^ other.0)
            }
        }
        impl std::ops::Not for $name {
            type Output = Self;
            fn not(self) -> Self {
                Self(!self.0)
            }
        }
        impl std::ops::BitOrAssign for $name {
            fn bitor_assign(&mut self, other: Self) {
                self.0 |= other.0;
            }
        }
        impl std::ops::BitAndAssign for $name {
            fn bitand_assign(&mut self, other: Self) {
                self.0 &= other.0;
            }
        }
        impl std::ops::BitXorAssign for $name {
            fn bitxor_assign(&mut self, other: Self) {
                self.0 ^= other.0;
            }
        }
    };
    ($name:ty; $($function:ident),+) => {
        $crate::base_bitset_type::impl_bitset_ops!($name);
        impl $name {
            $($crate::base_bitset_type::impl_bitset_ops!(@$function);)+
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
pub(crate) use impl_bitset_ops;

#[cfg(test)]
mod tests {
    /// Pinned `core/base_bitset_type.hpp:141-144` shifts `1ULL`: a byte set with every
    /// storage bit set tests its eight elements true and elements 8 to 63 false.
    #[test]
    fn byte_sets_test_at_the_original_width() {
        use crate::road::{RoadTypeFlag, RoadTypeFlags};
        use crate::tile_cmd::{VehicleEnterTileState, VehicleEnterTileStates};
        for element in 0..64_u8 {
            let expected = element < 8;
            assert_eq!(super::test(0xff, element), expected, "element {element}");
            assert_eq!(
                RoadTypeFlags::from_base(0xff).test(RoadTypeFlag::from_underlying(element)),
                expected,
                "RoadTypeFlags element {element}"
            );
            assert_eq!(
                VehicleEnterTileStates::from_base(0xff)
                    .test(VehicleEnterTileState::from_underlying(element)),
                expected,
                "VehicleEnterTileStates element {element}"
            );
        }
    }

    /// Pinned `core/base_bitset_type.hpp:51-55` shifts `1ULL` and stores to `Tstorage`: a
    /// one-element `u8` set (`RoadStopCallbackMasks`) and `u16` set (`VehicleCallbackMasks`)
    /// hold the element's bit below their width and are empty from it up to 63.
    #[test]
    fn single_element_sets_store_at_the_original_width() {
        use crate::newgrf_callbacks::{
            RoadStopCallbackMask, RoadStopCallbackMasks, VehicleCallbackMask, VehicleCallbackMasks,
        };
        for element in 0..64_u8 {
            let byte =
                RoadStopCallbackMasks::from_element(RoadStopCallbackMask::from_underlying(element));
            let expected_byte = if element < 8 { 1_u8 << element } else { 0 };
            assert_eq!(byte.base(), expected_byte, "u8 set element {element}");
            let word =
                VehicleCallbackMasks::from_element(VehicleCallbackMask::from_underlying(element));
            let expected_word = if element < 16 { 1_u16 << element } else { 0 };
            assert_eq!(word.base(), expected_word, "u16 set element {element}");
            assert_eq!(
                super::set(0, element),
                1_u64 << element,
                "u64 element {element}"
            );
        }
    }
}
