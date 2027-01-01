/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `livery.h`: the livery schemes, the livery flags and the `Livery` record that
//! `Company` and `Group` hold.
use crate::gfx_type::Colours;

/// `LIT_NONE`: don't show the liveries at all.
pub const LIT_NONE: u8 = 0;
/// `LIT_COMPANY`: show the liveries of your own company.
pub const LIT_COMPANY: u8 = 1;
/// `LIT_ALL`: show the liveries of all companies.
pub const LIT_ALL: u8 = 2;

/// List of different livery schemes, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LiveryScheme(u8);
crate::enum_type::impl_underlying!(LiveryScheme, u8);
crate::enum_type::impl_increment!(LiveryScheme, u8);

impl LiveryScheme {
    /// Native `LS_BEGIN`.
    pub const LS_BEGIN: Self = Self(0);
    /// Native `LS_DEFAULT`.
    pub const LS_DEFAULT: Self = Self(0);

    // Rail vehicles.
    /// Native `LS_STEAM`.
    pub const LS_STEAM: Self = Self(1);
    /// Native `LS_DIESEL`.
    pub const LS_DIESEL: Self = Self(2);
    /// Native `LS_ELECTRIC`.
    pub const LS_ELECTRIC: Self = Self(3);
    /// Native `LS_MONORAIL`.
    pub const LS_MONORAIL: Self = Self(4);
    /// Native `LS_MAGLEV`.
    pub const LS_MAGLEV: Self = Self(5);
    /// Native `LS_DMU`.
    pub const LS_DMU: Self = Self(6);
    /// Native `LS_EMU`.
    pub const LS_EMU: Self = Self(7);
    /// Native `LS_PASSENGER_WAGON_STEAM`.
    pub const LS_PASSENGER_WAGON_STEAM: Self = Self(8);
    /// Native `LS_PASSENGER_WAGON_DIESEL`.
    pub const LS_PASSENGER_WAGON_DIESEL: Self = Self(9);
    /// Native `LS_PASSENGER_WAGON_ELECTRIC`.
    pub const LS_PASSENGER_WAGON_ELECTRIC: Self = Self(10);
    /// Native `LS_PASSENGER_WAGON_MONORAIL`.
    pub const LS_PASSENGER_WAGON_MONORAIL: Self = Self(11);
    /// Native `LS_PASSENGER_WAGON_MAGLEV`.
    pub const LS_PASSENGER_WAGON_MAGLEV: Self = Self(12);
    /// Native `LS_FREIGHT_WAGON`.
    pub const LS_FREIGHT_WAGON: Self = Self(13);

    // Road vehicles.
    /// Native `LS_BUS`.
    pub const LS_BUS: Self = Self(14);
    /// Native `LS_TRUCK`.
    pub const LS_TRUCK: Self = Self(15);

    // Ships.
    /// Native `LS_PASSENGER_SHIP`.
    pub const LS_PASSENGER_SHIP: Self = Self(16);
    /// Native `LS_FREIGHT_SHIP`.
    pub const LS_FREIGHT_SHIP: Self = Self(17);

    // Aircraft.
    /// Native `LS_HELICOPTER`.
    pub const LS_HELICOPTER: Self = Self(18);
    /// Native `LS_SMALL_PLANE`.
    pub const LS_SMALL_PLANE: Self = Self(19);
    /// Native `LS_LARGE_PLANE`.
    pub const LS_LARGE_PLANE: Self = Self(20);

    // Trams (appear on Road Vehicles tab).
    /// Native `LS_PASSENGER_TRAM`.
    pub const LS_PASSENGER_TRAM: Self = Self(21);
    /// Native `LS_FREIGHT_TRAM`.
    pub const LS_FREIGHT_TRAM: Self = Self(22);
    /// Native `LS_END`.
    pub const LS_END: Self = Self(23);
}

/// `LiveryClass`: list of different livery classes, used only by the livery GUI.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LiveryClass(u8);
crate::enum_type::impl_underlying!(LiveryClass, u8);

impl LiveryClass {
    /// Native `LC_OTHER`.
    pub const LC_OTHER: Self = Self(0);
    /// Native `LC_RAIL`.
    pub const LC_RAIL: Self = Self(1);
    /// Native `LC_ROAD`.
    pub const LC_ROAD: Self = Self(2);
    /// Native `LC_SHIP`.
    pub const LC_SHIP: Self = Self(3);
    /// Native `LC_AIRCRAFT`.
    pub const LC_AIRCRAFT: Self = Self(4);
    /// Native `LC_GROUP_RAIL`.
    pub const LC_GROUP_RAIL: Self = Self(5);
    /// Native `LC_GROUP_ROAD`.
    pub const LC_GROUP_ROAD: Self = Self(6);
    /// Native `LC_GROUP_SHIP`.
    pub const LC_GROUP_SHIP: Self = Self(7);
    /// Native `LC_GROUP_AIRCRAFT`.
    pub const LC_GROUP_AIRCRAFT: Self = Self(8);
    /// Native `LC_END`.
    pub const LC_END: Self = Self(9);
}

/// `Livery::Flag`: the colours a livery sets.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LiveryFlag(u8);

impl LiveryFlag {
    /// Primary colour is set.
    pub const Primary: Self = Self(0);
    /// Secondary colour is set.
    pub const Secondary: Self = Self(1);
}

/// `Livery::Flags`, the `EnumBitSet` of `LiveryFlag`, retaining every underlying byte.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct LiveryFlags(u8);

crate::base_bitset_type::impl_enum_bitset!(
    LiveryFlags, LiveryFlag, u8;
    EMPTY, from_element, test, set_mut, set_to_mut, reset_mut, all, any;
    bitset_ops
);

impl LiveryFlags {
    /// Native `BaseBitSet::Reset` of a set.
    pub fn reset_set(&mut self, other: Self) {
        self.0 &= !other.0;
    }
    /// Native `BaseBitSet::Reset()`: clear every bit.
    pub fn reset_all(&mut self) {
        self.0 = 0;
    }
}

/// Information about a particular livery.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Livery {
    /// Livery flags.
    pub in_use: LiveryFlags,
    /// First colour, for all vehicles.
    pub colour1: Colours,
    /// Second colour, for vehicles with 2CC support.
    pub colour2: Colours,
}

crate::raw_field::record_accessors! {
    livery: Livery => livery;
    /// `Livery::colour1`: first colour, for all vehicles.
    get colour1: Colours;
    /// `Livery::colour2`: second colour, for vehicles with 2CC support.
    get colour2: Colours;
}

impl Default for Livery {
    /// The header's member initialisers: no flags and `COLOUR_BEGIN` for both colours.
    fn default() -> Self {
        Self {
            in_use: LiveryFlags::EMPTY,
            colour1: Colours::COLOUR_BEGIN,
            colour2: Colours::COLOUR_BEGIN,
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "Livery" ["company_economy"] => Livery {
        in_use,
        colour1,
        colour2,
    };
}
