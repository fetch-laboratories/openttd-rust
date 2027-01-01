/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `landscape_type.h` climate identifiers.

/// `NUM_LANDSCAPE`: number of original climates. The pin's `uint`, held as `u8` since it is
/// compared with the `uint8_t` landscape.
pub const NUM_LANDSCAPE: u8 = 4;

/// Native `LandscapeType : uint8_t`; every underlying byte remains valid.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LandscapeType(u8);
crate::enum_type::impl_underlying!(LandscapeType, u8);

impl LandscapeType {
    /// Native `Temperate`.
    pub const Temperate: Self = Self(0);
    /// Native `Arctic`.
    pub const Arctic: Self = Self(1);
    /// Native `Tropic`.
    pub const Tropic: Self = Self(2);
    /// Native `Toyland`.
    pub const Toyland: Self = Self(3);
}

/// Native `LandscapeTypes`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LandscapeTypes(u8);
crate::strong_typedef_type::impl_base!(LandscapeTypes, u8);

crate::base_bitset_type::impl_enum_bitset!(
    LandscapeTypes, LandscapeType, u8;
    EMPTY, from_element, test, with
);

crate::base_bitset_type::impl_bitset_ops!(LandscapeTypes);

/// Native `BorderFlag : uint8_t`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BorderFlag(u8);

impl BorderFlag {
    /// Border on North East.
    pub const NorthEast: Self = Self(0);
    /// Border on South East.
    pub const SouthEast: Self = Self(1);
    /// Border on South West.
    pub const SouthWest: Self = Self(2);
    /// Border on North West.
    pub const NorthWest: Self = Self(3);
    /// Randomise borders.
    pub const Random: Self = Self(4);
}

/// Native `BorderFlags`, `EnumBitSet<BorderFlag, uint8_t>`, retaining every underlying `u8`
/// value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct BorderFlags(u8);
crate::strong_typedef_type::impl_base!(BorderFlags, u8; from_base);

crate::base_bitset_type::impl_enum_bitset!(BorderFlags, BorderFlag, u8; EMPTY, from_element, test, flip);

/// `BORDERFLAGS_ALL`: border on all sides.
pub const BORDERFLAGS_ALL: BorderFlags = BorderFlags(
    BorderFlags::from_element(BorderFlag::NorthEast).0
        | BorderFlags::from_element(BorderFlag::SouthEast).0
        | BorderFlags::from_element(BorderFlag::SouthWest).0
        | BorderFlags::from_element(BorderFlag::NorthWest).0,
);
