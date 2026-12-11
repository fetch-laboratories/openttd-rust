/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared constants from `rail_type.h`.

/// Native `RailType` with its unchanged uint8 representation.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailType(pub u8);
crate::enum_type::impl_underlying!(RailType, u8);
crate::enum_type::impl_increment!(RailType, u8);

impl RailType {
    /// Used for iterations
    pub const RAILTYPE_BEGIN: Self = Self(0);
    /// Standard non-electric rails
    pub const RAILTYPE_RAIL: Self = Self(0);
    /// Electric rails
    pub const RAILTYPE_ELECTRIC: Self = Self(1);
    /// Monorail
    pub const RAILTYPE_MONO: Self = Self(2);
    /// Maglev
    pub const RAILTYPE_MAGLEV: Self = Self(3);
    /// Used for iterations
    pub const RAILTYPE_END: Self = Self(64);
    /// Flag for invalid railtype
    pub const INVALID_RAILTYPE: Self = Self(255);
}

/// Native `RailTypes`, retaining every underlying `u64` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailTypes(pub u64);
crate::strong_typedef_type::impl_base!(RailTypes, u64);

impl RailTypes {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: RailType) -> Self {
        Self(crate::base_bitset_type::set(0, element.0))
    }
}

impl RailTypes {
    /// Native `BaseBitSet::Any`: true iff any of the values are set.
    #[must_use]
    pub const fn any(self) -> bool {
        self.0 != 0
    }
    /// `BaseBitSet::Any(other)`: whether any of the rail types of `other` is in the set.
    #[must_use]
    pub const fn any_of(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: RailType) -> bool {
        crate::base_bitset_type::test(self.0, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
    /// Native `BaseBitSet::Set(value, set)`: set or reset `element` depending on `set`.
    #[must_use]
    pub const fn set(self, element: RailType, set: bool) -> Self {
        if set {
            Self(crate::base_bitset_type::set(self.0, element.0))
        } else {
            Self(crate::base_bitset_type::reset(self.0, element.0))
        }
    }
    /// Native `BaseBitSet::Reset` of every element in `other`.
    #[must_use]
    pub const fn reset(self, other: Self) -> Self {
        Self(self.0 & !other.0)
    }
    /// Native `BaseBitSet::All`: test if all of the given values are set.
    #[must_use]
    pub const fn all(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }
}

/// Native `RailTypeLabel`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailTypeLabel(pub u32);
crate::strong_typedef_type::impl_base!(RailTypeLabel, u32);

impl RailTypes {
    /// All-types sentinel.
    pub const INVALID_RAILTYPES: Self = Self(u64::MAX);
    /// Native `BaseBitSet` iteration, visiting set elements in ascending bit order.
    pub fn iter(self) -> impl Iterator<Item = RailType> {
        let mut bits = self.0;
        std::iter::from_fn(move || {
            if bits == 0 {
                return None;
            }
            let element = RailType(crate::bitmath_func::find_first_bit(bits));
            bits &= bits - 1;
            Some(element)
        })
    }
}

crate::base_bitset_type::impl_bitset_ops!(RailTypes);

impl RailTypeLabel {
    /// Standard railway label.
    pub const RAILTYPE_LABEL_RAIL: Self = Self(u32::from_be_bytes(*b"RAIL"));
    /// Electrified railway label.
    pub const RAILTYPE_LABEL_ELECTRIC: Self = Self(u32::from_be_bytes(*b"ELRL"));
    /// Monorail label.
    pub const RAILTYPE_LABEL_MONO: Self = Self(u32::from_be_bytes(*b"MONO"));
    /// Maglev label.
    pub const RAILTYPE_LABEL_MAGLEV: Self = Self(u32::from_be_bytes(*b"MGLV"));
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `BaseBitSet::Test` with `INVALID_RAILTYPE` (255) tests bit 63, as the original's
    /// shift does on x86-64, where `GetTileRailType` hands it to `HasPowerOnRail` on a tile
    /// with no rail; a checked shift would end the game instead.
    #[test]
    fn test_masks_an_out_of_range_rail_type_as_the_processor_does() {
        let invalid = RailType::INVALID_RAILTYPE;
        assert!(!RailTypes(0).test(invalid));
        assert!(!RailTypes(u64::MAX >> 1).test(invalid));
        assert!(RailTypes(1 << 63).test(invalid));
        assert!(RailTypes(1 << 3).test(RailType(3)));
    }
}
