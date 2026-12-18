/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared definitions from `newgrf_object.h`, and the default classes of `newgrf_object.cpp`.

use crate::game_state::GameState;
use crate::newgrf_class::{ClassSpec, Registry};
use crate::newgrf_specs::{SpecServices, Specs};
use crate::table::strings::{STR_OBJECT_CLASS_LTHS, STR_OBJECT_CLASS_TRNS};

/// Native `ObjectFlag`: various object behaviours, retaining every underlying `u8`
/// value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectFlag(u8);

#[allow(non_upper_case_globals, reason = "ObjectFlag enumerator spelling")]
impl ObjectFlag {
    /// Object can only be constructed in the scenario editor.
    pub const OnlyInScenedit: Self = Self(0);
    /// Object can not be removed.
    pub const CannotRemove: Self = Self(1);
    /// Object get automatically removed (like "owned land").
    pub const Autoremove: Self = Self(2);
    /// Object can be built on water (not required).
    pub const BuiltOnWater: Self = Self(3);
    /// When object is cleared a positive income is generated instead of a cost.
    pub const ClearIncome: Self = Self(4);
    /// Do not display foundations when on a slope.
    pub const HasNoFoundation: Self = Self(5);
    /// Object has animated tiles.
    pub const Animation: Self = Self(6);
    /// Object can only be built in game.
    pub const OnlyInGame: Self = Self(7);
    /// Object wants 2CC colour mapping.
    pub const Uses2CC: Self = Self(8);
    /// Object can not be on land, implicitly sets `ObjectFlag::BuiltOnWater`.
    pub const NotOnLand: Self = Self(9);
    /// Object wants to be drawn on water.
    pub const DrawWater: Self = Self(10);
    /// Object can built under a bridge.
    pub const AllowUnderBridge: Self = Self(11);
    /// Object wants random bits in "next animation frame" callback.
    pub const AnimRandomBits: Self = Self(12);
    /// Object count is roughly scaled by water amount at edges.
    pub const ScaleByWater: Self = Self(13);
}

/// The value of a `NewGRF`'s size property when the object is 1x1 tiles: low nibble for X,
/// high nibble for Y.
pub const OBJECT_SIZE_1X1: u8 = 0x11;

/// Native `ObjectFlags`, an `EnumBitSet<ObjectFlag, uint16_t>` retaining every
/// underlying `u16` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ObjectFlags(u16);
crate::strong_typedef_type::impl_base!(ObjectFlags, u16);

impl ObjectFlags {
    /// Native `EnumBitSet(Tenum value)`: the set holding one element.
    #[must_use]
    pub const fn from_element(element: ObjectFlag) -> Self {
        Self(crate::base_bitset_type::set_u16(0, element.0))
    }
    /// Native `BaseBitSet::Set`, with an element rather than a set mask.
    #[must_use]
    pub const fn set(self, element: ObjectFlag) -> Self {
        Self(crate::base_bitset_type::set_u16(self.0, element.0))
    }
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: ObjectFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native `BaseBitSet::Any(const Timpl &other)`: test if any of the given values are set.
    #[must_use]
    pub const fn any(self, other: Self) -> bool {
        self.0 & other.0 != 0
    }
}

/// Native `ObjectClassID`: class IDs for objects.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectClassID(u16);
crate::enum_type::impl_underlying!(ObjectClassID, u16);
impl ObjectClassID {
    /// Maximum number of classes.
    pub const OBJECT_CLASS_MAX: Self = Self(u16::MAX);
}

/// `ObjectClass`: the class registry of the object specs.
pub(crate) type ObjectClass = crate::newgrf_class::NewGRFClass<crate::objects::ObjectSpec>;

static OBJECT_REGISTRY: GameState<Registry<crate::objects::ObjectSpec>> =
    GameState::new(Registry::new());
static OBJECT_SERVICES: GameState<
    *const crate::newgrf_class::Services<crate::objects::ObjectSpec>,
> = GameState::new(std::ptr::null());
impl crate::newgrf_class::NativeClassSpec for crate::objects::ObjectSpec {
    type Triggers = u16;
    const SPEC_SERVICES: fn(&Specs) -> &SpecServices<Self, Self::Triggers> = Specs::object;
    fn services_slot() -> &'static GameState<*const crate::newgrf_class::Services<Self>> {
        &OBJECT_SERVICES
    }
}
#[expect(
    unsafe_code,
    reason = "the native leaves of a live spec and the class table's shared table"
)]
impl ClassSpec for crate::objects::ObjectSpec {
    type Index = ObjectClassID;
    fn registry() -> *mut Registry<Self> {
        OBJECT_REGISTRY.get()
    }
    crate::newgrf_class::native_class_spec_reads!();
    /// `ObjectClass::IsUIAvailable`.
    #[allow(
        unsafe_code,
        reason = "Dereferences the object table the instantiation's service table names."
    )]
    fn is_ui_available(class: crate::newgrf_class::ClassRef<Self>, index: u32) -> bool {
        // SAFETY: Only the object instantiation's table names the object table.
        crate::objects::is_ever_available(
            unsafe { &*<Self as crate::newgrf_class::NativeClassSpec>::services().object },
            class.get_spec(index),
        )
    }
    /// `ObjectClass::InsertDefaults`.
    fn insert_defaults() {
        let max = ObjectClassID::OBJECT_CLASS_MAX;
        ObjectClass::get(ObjectClass::allocate(u32::from_be_bytes(*b"LTHS"), max))
            .set_name(STR_OBJECT_CLASS_LTHS);
        ObjectClass::get(ObjectClass::allocate(u32::from_be_bytes(*b"TRNS"), max))
            .set_name(STR_OBJECT_CLASS_TRNS);
    }
}
