/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared inline cargo identities from `cargo_type.h`.
//!
//! A native `CargoArray` crosses as a pointer to its `data()`: the pointer names a live
//! `CargoArray` of `NUM_CARGO` elements, and no callback runs while it is read.
/// Native `CargoArray`: one amount per cargo type.
pub type CargoArray = [u32; CargoType::NUM_CARGO.0 as usize];

/// Original `CargoArray::GetCount` over the native stack array's actual `data()`.
///
/// # Safety
/// `data` is a live `CargoArray`'s `data()`, as the module states.
#[allow(
    unsafe_code,
    reason = "reads the elements of a native CargoArray through its data() pointer"
)]
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetCount's conversion of a count of at most NUM_CARGO to uint"
)]
pub(crate) unsafe fn cargo_array_count(data: *const u32) -> u32 {
    (0..usize::from(CargoType::NUM_CARGO.0))
        // SAFETY: The module's contract: `data` has `NUM_CARGO` live elements.
        .filter(|i| unsafe { data.add(*i).read() != 0 })
        .count() as u32
}

/// `MixedCargoType`: mixed cargo types for definitions with cargo that can vary depending on
/// climate.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MixedCargoType(u8);
crate::enum_type::impl_underlying!(MixedCargoType, u8);
impl MixedCargoType {
    /// Cargo can be livestock or fruit.
    pub const MCT_LIVESTOCK_FRUIT: Self = Self(0);
    /// Cargo can be grain, wheat or maize.
    pub const MCT_GRAIN_WHEAT_MAIZE: Self = Self(1);
    /// Cargo can be valuables, gold or diamonds.
    pub const MCT_VALUABLES_GOLD_DIAMONDS: Self = Self(2);
}

/// Native `CargoType`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CargoType(u8);
crate::strong_typedef_type::impl_base!(CargoType, u8);

/// Native `CargoTypes`, retaining every underlying `u64` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CargoTypes(u64);
crate::strong_typedef_type::impl_base!(CargoTypes, u64);

/// Native `CargoLabel`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CargoLabel(u32);
crate::strong_typedef_type::impl_base!(CargoLabel, u32);

impl CargoType {
    /// Original number of cargo types.
    pub const NUM_ORIGINAL_CARGO: Self = Self(12);
    /// Maximum number of cargo types in a game.
    pub const NUM_CARGO: Self = Self(64);
    /// Automatically choose cargo type when auto-refitting; stored in saves.
    pub const CARGO_AUTO_REFIT: Self = Self(0xFD);
    /// Do not refit cargo; stored in saves.
    pub const CARGO_NO_REFIT: Self = Self(0xFE);
    /// Invalid cargo slot.
    pub const INVALID_CARGO: Self = Self(u8::MAX);
}

/// Original `IsValidCargoType`: whether `cargo` is not `INVALID_CARGO`. Validity differs from
/// cargo-spec validity.
#[must_use]
pub const fn is_valid_cargo_type(cargo: CargoType) -> bool {
    !matches!(cargo, CargoType::INVALID_CARGO)
}

impl CargoTypes {
    /// All cargo slots, including undefined slots.
    pub const ALL_CARGOTYPES: Self = Self(u64::MAX);

    /// `HasBit(cargoes, cargo)`.
    #[must_use]
    pub fn has_bit(self, cargo: CargoType) -> bool {
        crate::bitmath_func::has_bit64(self.0, cargo.0)
    }

    /// `SetBit(cargoes, cargo)`.
    pub fn set_bit(&mut self, cargo: CargoType) {
        crate::bitmath_func::set_bit64(&mut self.0, cargo.0);
    }

    /// `ClrBit(cargoes, cargo)`.
    pub fn clr_bit(&mut self, cargo: CargoType) {
        crate::bitmath_func::clr_bit64(&mut self.0, cargo.0);
    }
}

crate::base_bitset_type::impl_bitset_ops!(CargoTypes);

impl CargoLabel {
    /// Native `CT_PASSENGERS` cargo label.
    pub const CT_PASSENGERS: Self = Self(u32::from_be_bytes(*b"PASS"));
    /// Native `CT_COAL` cargo label.
    pub const CT_COAL: Self = Self(u32::from_be_bytes(*b"COAL"));
    /// Native `CT_MAIL` cargo label.
    pub const CT_MAIL: Self = Self(u32::from_be_bytes(*b"MAIL"));
    /// Native `CT_OIL` cargo label.
    pub const CT_OIL: Self = Self(u32::from_be_bytes(*b"OIL_"));
    /// Native `CT_LIVESTOCK` cargo label.
    pub const CT_LIVESTOCK: Self = Self(u32::from_be_bytes(*b"LVST"));
    /// Native `CT_GOODS` cargo label.
    pub const CT_GOODS: Self = Self(u32::from_be_bytes(*b"GOOD"));
    /// Native `CT_GRAIN` cargo label.
    pub const CT_GRAIN: Self = Self(u32::from_be_bytes(*b"GRAI"));
    /// Native `CT_WOOD` cargo label.
    pub const CT_WOOD: Self = Self(u32::from_be_bytes(*b"WOOD"));
    /// Native `CT_IRON_ORE` cargo label.
    pub const CT_IRON_ORE: Self = Self(u32::from_be_bytes(*b"IORE"));
    /// Native `CT_STEEL` cargo label.
    pub const CT_STEEL: Self = Self(u32::from_be_bytes(*b"STEL"));
    /// Native `CT_VALUABLES` cargo label.
    pub const CT_VALUABLES: Self = Self(u32::from_be_bytes(*b"VALU"));
    /// Native `CT_WHEAT` cargo label.
    pub const CT_WHEAT: Self = Self(u32::from_be_bytes(*b"WHEA"));
    /// Native `CT_PAPER` cargo label.
    pub const CT_PAPER: Self = Self(u32::from_be_bytes(*b"PAPR"));
    /// Native `CT_GOLD` cargo label.
    pub const CT_GOLD: Self = Self(u32::from_be_bytes(*b"GOLD"));
    /// Native `CT_FOOD` cargo label.
    pub const CT_FOOD: Self = Self(u32::from_be_bytes(*b"FOOD"));
    /// Native `CT_RUBBER` cargo label.
    pub const CT_RUBBER: Self = Self(u32::from_be_bytes(*b"RUBR"));
    /// Native `CT_FRUIT` cargo label.
    pub const CT_FRUIT: Self = Self(u32::from_be_bytes(*b"FRUT"));
    /// Native `CT_MAIZE` cargo label.
    pub const CT_MAIZE: Self = Self(u32::from_be_bytes(*b"MAIZ"));
    /// Native `CT_COPPER_ORE` cargo label.
    pub const CT_COPPER_ORE: Self = Self(u32::from_be_bytes(*b"CORE"));
    /// Native `CT_WATER` cargo label.
    pub const CT_WATER: Self = Self(u32::from_be_bytes(*b"WATR"));
    /// Native `CT_DIAMONDS` cargo label.
    pub const CT_DIAMONDS: Self = Self(u32::from_be_bytes(*b"DIAM"));
    /// Native `CT_SUGAR` cargo label.
    pub const CT_SUGAR: Self = Self(u32::from_be_bytes(*b"SUGR"));
    /// Native `CT_TOYS` cargo label.
    pub const CT_TOYS: Self = Self(u32::from_be_bytes(*b"TOYS"));
    /// Native `CT_BATTERIES` cargo label.
    pub const CT_BATTERIES: Self = Self(u32::from_be_bytes(*b"BATT"));
    /// Native `CT_CANDY` cargo label.
    pub const CT_CANDY: Self = Self(u32::from_be_bytes(*b"SWET"));
    /// Native `CT_TOFFEE` cargo label.
    pub const CT_TOFFEE: Self = Self(u32::from_be_bytes(*b"TOFF"));
    /// Native `CT_COLA` cargo label.
    pub const CT_COLA: Self = Self(u32::from_be_bytes(*b"COLA"));
    /// Native `CT_COTTON_CANDY` cargo label.
    pub const CT_COTTON_CANDY: Self = Self(u32::from_be_bytes(*b"CTCD"));
    /// Native `CT_BUBBLES` cargo label.
    pub const CT_BUBBLES: Self = Self(u32::from_be_bytes(*b"BUBL"));
    /// Native `CT_PLASTIC` cargo label.
    pub const CT_PLASTIC: Self = Self(u32::from_be_bytes(*b"PLST"));
    /// Native `CT_FIZZY_DRINKS` cargo label.
    pub const CT_FIZZY_DRINKS: Self = Self(u32::from_be_bytes(*b"FZDR"));
    /// Invalid cargo label.
    pub const CT_INVALID: Self = Self(u32::MAX);
}

impl CargoLabel {
    /// Dummy label for engines with no cargo (zero passengers); the pin defines it as
    /// `CT_PASSENGERS` (`cargo_type.h:68`).
    pub const CT_NONE: Self = Self::CT_PASSENGERS;
}

/// The pairs of amounts that `CargoArray::GetSum` adds first, two for each four elements.
///
/// `std::reduce` over random access iterators (libstdc++'s `<numeric>`) adds each four elements
/// as two pairs before the running total. A pair of `uint` amounts wraps, and only its result
/// converts to the type of the sum.
fn summed_pairs(
    amounts: &[u32; CargoType::NUM_CARGO.base() as usize],
) -> impl Iterator<Item = [u32; 2]> {
    const { assert!(CargoType::NUM_CARGO.base().is_multiple_of(4)) };
    let fours = amounts.as_chunks::<4>().0.iter();
    fours.map(|&[a, b, c, d]| [a.wrapping_add(b), c.wrapping_add(d)])
}

/// `CargoArray::GetSum<OverflowSafeInt32>()`: the sum of all amounts, saturating but for
/// [`summed_pairs`].
#[expect(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt32's construction from uint"
)]
pub(crate) fn get_sum_i32(amounts: &[u32; CargoType::NUM_CARGO.base() as usize]) -> i32 {
    summed_pairs(amounts).fold(0_i32, |sum, [first, second]| {
        sum.saturating_add((first as i32).saturating_add(second as i32))
    })
}

/// `CargoArray::GetSum<OverflowSafeInt64>()`: the sum of all amounts, saturating but for
/// [`summed_pairs`].
pub(crate) fn get_sum_i64(amounts: &[u32; CargoType::NUM_CARGO.base() as usize]) -> i64 {
    summed_pairs(amounts).fold(0_i64, |sum, [first, second]| {
        sum.saturating_add(i64::from(first).saturating_add(i64::from(second)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The delivered amounts of a quarter, zero but for the first four.
    fn delivered(first: [u32; 4]) -> [u32; CargoType::NUM_CARGO.base() as usize] {
        let mut amounts = [0; CargoType::NUM_CARGO.base() as usize];
        amounts[..4].copy_from_slice(&first);
        amounts
    }

    #[test]
    fn only_a_pair_of_amounts_wraps() {
        assert_eq!(get_sum_i64(&delivered([u32::MAX, 7, 40, 0])), 46);
        assert_eq!(get_sum_i64(&delivered([u32::MAX, 0, 7, 0])), 0x1_0000_0006);
    }
}
