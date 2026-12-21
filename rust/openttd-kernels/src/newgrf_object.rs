/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared definitions from `newgrf_object.h`, and the default classes of `newgrf_object.cpp`.

use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::landscape_type::LandscapeTypes;
use crate::newgrf_animation_type::AnimationStatus;
use crate::newgrf_badge_type::BadgeID;
use crate::newgrf_callbacks::ObjectCallbackMasks;
use crate::newgrf_class::{ClassSpec, Registry};
use crate::newgrf_commons::StandardProps;
use crate::object_type::{ObjectAnimationTriggers, ObjectType};
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::table::strings::{STR_OBJECT_CLASS_LTHS, STR_OBJECT_CLASS_TRNS};
use crate::timer_game_calendar::CalendarDate;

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
    /// Class for the less fortunate.
    pub const INVALID_OBJECT_CLASS: Self = Self(u16::MAX);
}

/// `ObjectClass`: the class registry of the object specs.
pub(crate) type ObjectClass = crate::newgrf_class::NewGRFClass<ObjectSpec>;

static OBJECT_REGISTRY: GameState<Registry<ObjectSpec>> = GameState::new(Registry::new());
impl ClassSpec for ObjectSpec {
    type Index = ObjectClassID;
    fn registry() -> *mut Registry<Self> {
        OBJECT_REGISTRY.get()
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn class_index(spec: *const Self) -> ObjectClassID {
        // SAFETY: The class module's contract: a live spec.
        unsafe { (*spec).class_index }
    }
    #[expect(unsafe_code, reason = "a field-sized store to a live spec")]
    fn set_index(spec: *mut Self, index: u16) {
        // SAFETY: The class module's contract: a live spec no reference reaches.
        unsafe { (*spec).index = index };
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn local_id(spec: *const Self) -> u16 {
        // SAFETY: The class module's contract: a live spec.
        unsafe { (*spec).grf_prop.local_id }
    }
    #[expect(unsafe_code, reason = "a field-sized load of a live spec")]
    fn grfid(spec: *const Self) -> u32 {
        // SAFETY: The class module's contract: a live spec.
        unsafe { (*spec).grf_prop.grfid }
    }
    /// `ObjectClass::IsUIAvailable`.
    fn is_ui_available(class: crate::newgrf_class::ClassRef<Self>, index: u32) -> bool {
        crate::objects::is_ever_available(crate::objects::services(), class.get_spec(index))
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

/// `AnimationInfo<ObjectAnimationTriggers>`: information about the animation of an object.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ObjectAnimationInfo {
    /// The number of frames.
    pub frames: u8,
    /// Status.
    pub status: AnimationStatus,
    /// The speed: time between frames = 2^speed ticks.
    pub speed: u8,
    /// The enabled animation triggers.
    pub triggers: ObjectAnimationTriggers,
}
crate::abi::layouts! {
    fn abi_layout;
    "AnimationInfo<ObjectAnimationTriggers>" ["object_spec"] => ObjectAnimationInfo { frames, status, speed, triggers };
}

crate::abi::shared_records! {
    fn abi_record;
    /// `ObjectSpec`: an object that isn't use for transport, industries or houses.
    ///
    /// The members of its `NewGRFSpecBase` base come first. C++ declares `ObjectSpec` as a
    /// struct deriving from this record, which adds the original's member functions and no data.
    #[derive(Clone)]
    "OpenTTDObjectSpec" ["object_spec"] => pub struct ObjectSpec {
        /// Class index of this spec, invalid until class is allocated.
        pub class_index: ObjectClassID => "ObjectClassID",
        /// Index within class of this spec, invalid until inserted into class.
        pub index: u16,
        /// Properties related the the grf file
        pub grf_prop: StandardProps => "StandardGRFFileProps",
        /// Information about the animation.
        pub animation: ObjectAnimationInfo => "AnimationInfo<ObjectAnimationTriggers>",
        /// The name for this object.
        pub name: StringID => "StringID",
        /// In which climates is this object available?
        pub climate: LandscapeTypes => "LandscapeTypes",
        /// The size of this objects; low nibble for X, high nibble for Y.
        pub size: u8,
        /// Build cost multiplier per tile.
        pub build_cost_multiplier: u8,
        /// Clear cost multiplier per tile.
        pub clear_cost_multiplier: u8,
        /// From when can this object be built.
        pub introduction_date: CalendarDate => "TimerGameCalendar::Date",
        /// When can't this object be built anymore.
        pub end_of_life_date: CalendarDate => "TimerGameCalendar::Date",
        /// Flags/settings related to the object.
        pub flags: ObjectFlags => "ObjectFlags",
        /// Bitmask of requested/allowed callbacks.
        pub callback_mask: ObjectCallbackMasks => "ObjectCallbackMasks",
        /// The height of this structure, in heightlevels; max `MAX_TILE_HEIGHT`.
        pub height: u8,
        /// The number of views.
        pub views: u8,
        /// Number of objects which are attempted to be generated per 256^2 map during world
        /// generation.
        pub generate_amount: u8,
        /// The badges of this object.
        pub badges: NativeVec<BadgeID> => "RustVector<BadgeID>",
    }
}

/// `_object_specs` and `ObjectSpec::Get`'s `empty`, which C++ reads in place.
struct ObjectSpecs {
    /// All the object specifications.
    specs: NativeVec<ObjectSpec>,
    /// Empty object, for an index out of range -- this might happen if `NewGRFs` are changed.
    /// Nothing writes it.
    empty: ObjectSpec,
}

impl ObjectSpec {
    /// `ObjectSpec{}`: zero, with `animation` `{0, AnimationStatus::NoAnimation, 0, {}}`.
    pub const DEFAULT: Self = Self {
        class_index: ObjectClassID(0),
        index: 0,
        grf_prop: StandardProps::DEFAULT,
        animation: ObjectAnimationInfo {
            frames: 0,
            status: AnimationStatus::NoAnimation,
            speed: 0,
            triggers: ObjectAnimationTriggers::EMPTY,
        },
        name: StringID::from_base(0),
        climate: LandscapeTypes::EMPTY,
        size: 0,
        build_cost_multiplier: 0,
        clear_cost_multiplier: 0,
        introduction_date: CalendarDate::from_base(0),
        end_of_life_date: CalendarDate::from_base(0),
        flags: ObjectFlags(0),
        callback_mask: ObjectCallbackMasks::from_base(0),
        height: 0,
        views: 0,
        generate_amount: 0,
        badges: NativeVec::new(),
    };

    /// `ObjectSpec::IsEnabled`: test if this object is enabled.
    pub(crate) fn is_enabled(&self) -> bool {
        self.views > 0
    }

    /// `_object_specs`.
    fn storage() -> *mut ObjectSpecs {
        OBJECT_SPECS.get()
    }

    /// `ObjectSpec::Count`.
    #[expect(unsafe_code, reason = "a load of the specs' length")]
    pub(crate) fn count() -> usize {
        // SAFETY: The module's contract: the specs change only between entries that read them.
        unsafe { (*Self::storage()).specs.len() }
    }

    /// `ObjectSpec::Get`: get the specification associated with a specific `ObjectType`. The
    /// address is valid until the next `ResetObjects` or growth of the specs.
    #[expect(unsafe_code, reason = "the address of a live spec")]
    pub(crate) fn get(index: ObjectType) -> *const ObjectSpec {
        native_assert!(index < ObjectType::NUM_OBJECTS);
        let storage = Self::storage();
        // SAFETY: The module's contract; `index` is in range when it is below the length.
        unsafe {
            if usize::from(index.base()) >= (*storage).specs.len() {
                return &raw const (*storage).empty;
            }
            (*storage).specs.as_ptr().add(usize::from(index.base()))
        }
    }
}

/// Every object spec, and `ObjectSpec::Get`'s fallback. Process-wide game state: read and
/// written only under the game-state mutex, between the entries that hold element addresses.
static OBJECT_SPECS: GameState<ObjectSpecs> = GameState::new(ObjectSpecs {
    specs: NativeVec::new(),
    empty: ObjectSpec::DEFAULT,
});

/// The address of `_object_specs`, stable for the process, which C++ reads in place between the
/// entries that change the specs.
#[expect(
    unsafe_code,
    reason = "the exported symbol and the address of the static's member"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_specs() -> *const NativeVec<ObjectSpec> {
    // SAFETY: The address of the process-lifetime static's member; nothing is read.
    unsafe { &raw const (*ObjectSpec::storage()).specs }
}

/// The address of `ObjectSpec::Get`'s `empty`, stable for the process.
#[expect(
    unsafe_code,
    reason = "the exported symbol and the address of the static's member"
)]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_object_spec_empty() -> *const ObjectSpec {
    // SAFETY: As above.
    unsafe { &raw const (*ObjectSpec::storage()).empty }
}

/// `ObjectSpec::BindToClasses`: tie all `ObjectSpecs` to their class.
#[expect(unsafe_code, reason = "each live spec, assigned in index order")]
pub(crate) fn bind_to_classes() {
    for index in 0..ObjectSpec::count() {
        // SAFETY: The module's contract; `Assign` grows no spec vector, so each address stays
        // valid, and no borrow spans the call.
        unsafe {
            let spec = (*ObjectSpec::storage()).specs.as_mut_ptr().add(index);
            if (*spec).is_enabled() && (*spec).class_index != ObjectClassID::INVALID_OBJECT_CLASS {
                ObjectClass::assign(spec);
            }
        }
    }
}

/// `ResetObjects`: this function initialize the spec arrays of objects.
#[expect(unsafe_code, reason = "the specs, under the game-state mutex")]
pub(crate) fn reset_objects() {
    // SAFETY: The module's contract; no borrow spans the class allocations below.
    unsafe {
        let specs = &mut (*ObjectSpec::storage()).specs;
        /* Clean the pool. */
        specs.clear();

        /* And add our originals. */
        specs.reserve(usize::from(ObjectType::NEW_OBJECT_OFFSET.base()));

        for (i, mut spec) in (0_u16..).zip(crate::table::object_land::original_objects()) {
            spec.grf_prop.local_id = i;
            specs.push(spec);
        }
    }

    /* Set class for originals. */
    let lighthouse = ObjectClass::allocate(
        u32::from_be_bytes(*b"LTHS"),
        ObjectClassID::OBJECT_CLASS_MAX,
    );
    // SAFETY: As above; the originals are in the specs.
    unsafe {
        let specs = &mut (*ObjectSpec::storage()).specs;
        specs[usize::from(ObjectType::OBJECT_LIGHTHOUSE.base())].class_index = lighthouse;
    }
    let transmitter = ObjectClass::allocate(
        u32::from_be_bytes(*b"TRNS"),
        ObjectClassID::OBJECT_CLASS_MAX,
    );
    // SAFETY: As above.
    unsafe {
        let specs = &mut (*ObjectSpec::storage()).specs;
        specs[usize::from(ObjectType::OBJECT_TRANSMITTER.base())].class_index = transmitter;
    }
}

/// `ObjectOverrideManager::SetEntitySpec`: method to install the new object data in its proper
/// slot. The slot assignment is internal of this method, since it requires checking what is
/// available. `spec` is the `ObjectSpec` that comes from the grf decoding process; it moves
/// into the slot, or stays as it is when there is none.
#[expect(unsafe_code, reason = "the object override manager and the specs")]
pub(crate) fn set_entity_spec(spec: &mut ObjectSpec) {
    let manager = crate::override_manager::object_mngr();
    /* First step : We need to find if this object is already specified in the savegame data. */
    // SAFETY: The module's contract: the manager lives for the process, and no reference to
    // it is live.
    let mut r#type = unsafe { (*manager).get_id(spec.grf_prop.local_id, spec.grf_prop.grfid) };
    // SAFETY: As above.
    let invalid_id = unsafe { (*manager).invalid_id() };

    if r#type == invalid_id {
        /* Not found.
         * Or it has already been overridden, so you've lost your place.
         * Or it is a simple substitute.
         * We need to find a free available slot */
        // SAFETY: As above.
        r#type = unsafe {
            crate::override_manager::object_add_entity_id(
                manager,
                spec.grf_prop.local_id,
                spec.grf_prop.grfid,
                ObjectType::OBJECT_TRANSMITTER.base(),
            )
        };
    }

    if r#type == invalid_id {
        crate::debug::grf_msg!(
            1,
            "Object.SetEntitySpec: Too many objects allocated. Ignoring."
        );
        return;
    }

    /* Now that we know we can use the given id, copy the spec to its final destination. */
    // SAFETY: The module's contract; no element address is held across the resize.
    unsafe {
        let specs = &mut (*ObjectSpec::storage()).specs;
        if usize::from(r#type) >= specs.len() {
            specs.resize_with(usize::from(r#type) + 1, || ObjectSpec::DEFAULT);
        }
        specs[usize::from(r#type)] = std::mem::replace(spec, ObjectSpec::DEFAULT);
    }
}

#[cfg(test)]
mod tests;
