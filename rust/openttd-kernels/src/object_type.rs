/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Object IDs, animation triggers and types from `object_type.h`.

/// Native `ObjectID`, retaining every underlying `u32` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectID(u32);
crate::strong_typedef_type::impl_base!(ObjectID, u32);

impl ObjectID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(16_711_680);
    /// Native `PoolID::Invalid()`.
    pub const Invalid: Self = Self(4_294_967_295);
}

/// Native `ObjectAnimationTrigger`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectAnimationTrigger(u8);
crate::enum_type::impl_underlying!(ObjectAnimationTrigger, u8; to_underlying);

impl ObjectAnimationTrigger {
    /// Triggered when the object is built (for all tiles at the same time).
    pub const Built: Self = Self(0);
    /// Triggered in the periodic tile loop.
    pub const TileLoop: Self = Self(1);
    /// Triggered every 256 ticks (for all tiles at the same time).
    pub const TileLoopNorth: Self = Self(2);
}

/// Native `ObjectAnimationTriggers`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectAnimationTriggers(u16);
crate::strong_typedef_type::impl_base!(ObjectAnimationTriggers, u16);

crate::base_bitset_type::impl_enum_bitset!(
    ObjectAnimationTriggers, ObjectAnimationTrigger, u16;
    EMPTY, from_element, test, with
);

crate::base_bitset_type::impl_bitset_ops!(ObjectAnimationTriggers);

/// Native `ObjectType`, retaining every underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectType(u16);
crate::strong_typedef_type::impl_base!(ObjectType, u16);

impl ObjectType {
    /// The large antenna.
    pub const OBJECT_TRANSMITTER: Self = Self(0);
    /// The nice lighthouse.
    pub const OBJECT_LIGHTHOUSE: Self = Self(1);
    /// Statue in towns.
    pub const OBJECT_STATUE: Self = Self(2);
    /// Owned land flag.
    pub const OBJECT_OWNED_LAND: Self = Self(3);
    /// Headquarters of a player.
    pub const OBJECT_HQ: Self = Self(4);
    /// Offset for new objects.
    pub const NEW_OBJECT_OFFSET: Self = Self(5);
    /// Number of supported objects overall.
    pub const NUM_OBJECTS: Self = Self(64000);
    /// Number of supported objects per `NewGRF`.
    pub const NUM_OBJECTS_PER_GRF: Self = Self::NUM_OBJECTS;
    /// An invalid object type.
    pub const INVALID_OBJECT_TYPE: Self = Self(0xFFFF);
}
