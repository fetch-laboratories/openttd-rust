/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `engine_type.h` values. `services.cpp` asserts every value.

/// `VisualEffect`: meaning of the various bits of the visual effect.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VisualEffect(u8);
crate::enum_type::impl_underlying!(VisualEffect, u8; to_underlying);
impl VisualEffect {
    /// First bit that contains the offset (0 = front, 8 = centre, 15 = rear)
    pub const VE_OFFSET_START: Self = Self(0);
    /// Number of bits used for the offset
    pub const VE_OFFSET_COUNT: Self = Self(4);
    /// Value of offset corresponding to a position above the centre of the vehicle
    pub const VE_OFFSET_CENTRE: Self = Self(8);
    /// First bit used for the type of effect
    pub const VE_TYPE_START: Self = Self(4);
    /// Number of bits used for the effect type
    pub const VE_TYPE_COUNT: Self = Self(2);
    /// Use default from engine class
    pub const VE_TYPE_DEFAULT: Self = Self(0);
    /// Steam plumes
    pub const VE_TYPE_STEAM: Self = Self(1);
    /// Diesel fumes
    pub const VE_TYPE_DIESEL: Self = Self(2);
    /// Electric sparks
    pub const VE_TYPE_ELECTRIC: Self = Self(3);
    /// Flag to disable visual effect
    pub const VE_DISABLE_EFFECT: Self = Self(6);
    /// Flag for advanced effects
    pub const VE_ADVANCED_EFFECT: Self = Self::VE_DISABLE_EFFECT;
    /// Flag to disable wagon power
    pub const VE_DISABLE_WAGON_POWER: Self = Self(7);
    /// Default value to indicate that visual effect should be based on engine class
    pub const VE_DEFAULT: Self = Self(0xFF);
}

/// `AircraftSubTypeBits`: `AircraftVehicleInfo` subtypes, bitmask type.
/// If bit 0 is 0 then it is a helicopter, otherwise it is a plane
/// in which case bit 1 tells us whether it's a big(fast) plane or not.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AircraftSubTypeBits(u8);
crate::enum_type::impl_underlying!(AircraftSubTypeBits, u8);
impl AircraftSubTypeBits {
    /// Native `AIR_HELI`.
    pub const AIR_HELI: Self = Self(0);
    /// Conventional Take Off and Landing, i.e. planes
    pub const AIR_CTOL: Self = Self(1);
    /// Native `AIR_FAST`.
    pub const AIR_FAST: Self = Self(2);
}

/// Native identity and formatting shell, released with its last native consumer.
#[repr(C)]
pub struct NativeEngine {
    _private: [u8; 0],
}

/// Native `EngineID` with its full original integer domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineID(u16);
crate::strong_typedef_type::impl_base!(EngineID, u16);
crate::enum_type::impl_increment!(EngineID, u16; increment);
#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (engine_type.h)"
)]
impl EngineID {
    /// Native invalid sentinel.
    pub const Invalid: Self = Self(u16::MAX);
}

/// Native `RailVehicleTypes : uint8_t`, with the same unrestricted byte domain.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RailVehicleTypes(u8);
crate::enum_type::impl_underlying!(RailVehicleTypes, u8);

impl RailVehicleTypes {
    /// indicates a "standalone" locomotive
    pub const RAILVEH_SINGLEHEAD: Self = Self(0);
    /// indicates a combination of two locomotives
    pub const RAILVEH_MULTIHEAD: Self = Self(1);
    /// simple wagon, not motorized
    pub const RAILVEH_WAGON: Self = Self(2);
}

/// Native `EngineClass`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineClass(u8);
crate::enum_type::impl_underlying!(EngineClass, u8);

impl EngineClass {
    /// Steam rail engine.
    pub const EC_STEAM: Self = Self(0);
    /// Diesel rail engine.
    pub const EC_DIESEL: Self = Self(1);
    /// Electric rail engine.
    pub const EC_ELECTRIC: Self = Self(2);
    /// Mono rail engine.
    pub const EC_MONORAIL: Self = Self(3);
    /// Maglev engine.
    pub const EC_MAGLEV: Self = Self(4);
}

/// Native `VehicleAccelerationModel`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleAccelerationModel(u8);
crate::enum_type::impl_underlying!(VehicleAccelerationModel, u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class VehicleAccelerationModel` (engine_type.h)"
)]
impl VehicleAccelerationModel {
    /// Default acceleration model.
    pub const Normal: Self = Self(0);
    /// Monorail acceleration model.
    pub const Monorail: Self = Self(1);
    /// Maglev acceleration model.
    pub const Maglev: Self = Self(2);
}

/// Native `ExtraEngineFlag`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExtraEngineFlag(u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class ExtraEngineFlag` (engine_type.h)"
)]
impl ExtraEngineFlag {
    /// No 'new vehicle' news will be generated.
    pub const NoNews: Self = Self(0);
    /// No exclusive preview will be offered.
    pub const NoPreview: Self = Self(1);
    /// Engine will join exclusive preview with variant parent.
    pub const JoinPreview: Self = Self(2);
    /// Engine reliability will be synced with variant parent.
    pub const SyncReliability: Self = Self(3);
}

/// Native `EngineMiscFlag`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineMiscFlag(u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class EngineMiscFlag` (engine_type.h)"
)]
impl EngineMiscFlag {
    /// Rail vehicle tilts in curves
    pub const RailTilts: Self = Self(0);
    /// Road vehicle is a tram/light rail vehicle
    pub const RoadIsTram: Self = Self(0);
    /// Vehicle uses two company colours
    pub const Uses2CC: Self = Self(1);
    /// Rail vehicle is a multiple-unit (DMU/EMU)
    pub const RailIsMU: Self = Self(2);
    /// Rail vehicle has old depot-flip handling
    pub const RailFlips: Self = Self(3);
    /// Automatic refitting is allowed
    pub const AutoRefit: Self = Self(4);
    /// Use the new capacity algorithm. The default cargotype of the vehicle does not affect capacity multipliers. CB 15 is also called in purchase list.
    pub const NoDefaultCargoMultiplier: Self = Self(5);
    /// Do not show black smoke during a breakdown.
    pub const NoBreakdownSmoke: Self = Self(6);
    /// Draw vehicle by stacking multiple sprites.
    pub const SpriteStack: Self = Self(7);
}

/// Native `EngineFlag`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineFlag(u8);

#[allow(
    non_upper_case_globals,
    reason = "the enumerators of `enum class EngineFlag` (engine_type.h)"
)]
impl EngineFlag {
    /// This vehicle is available to everyone.
    pub const Available: Self = Self(0);
    /// This vehicle is in the exclusive preview stage, either being used or being offered to a company.
    pub const ExclusivePreview: Self = Self(1);
    /// `EngineFlag{2}` of old savegames: `ENGINE_OFFER_WINDOW_OPEN`.
    pub const OfferWindowOpen: Self = Self(2);
}

/// Native `ExtraEngineFlags`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ExtraEngineFlags(u8);
crate::strong_typedef_type::impl_base!(ExtraEngineFlags, u8);

impl ExtraEngineFlags {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: ExtraEngineFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
}

/// Native `EngineMiscFlags`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineMiscFlags(u8);
crate::strong_typedef_type::impl_base!(EngineMiscFlags, u8);

impl EngineMiscFlags {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: EngineMiscFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
}

/// Native `EngineFlags`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineFlags(u8);
crate::strong_typedef_type::impl_base!(EngineFlags, u8);

impl EngineFlags {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: EngineFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
}

#[allow(
    non_upper_case_globals,
    reason = "`PoolID::Begin`, `End` and `Invalid` (engine_type.h)"
)]
impl EngineID {
    /// Native `PoolID::Begin()`.
    pub const Begin: Self = Self(0);
    /// Native `PoolID::End()`.
    pub const End: Self = Self(64000);
}

impl ExtraEngineFlags {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: ExtraEngineFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl EngineMiscFlags {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: EngineMiscFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl EngineFlags {
    /// Native `BaseBitSet::Test`, with an element rather than a set mask.
    #[must_use]
    pub const fn test(self, element: EngineFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, element.0)
    }
    /// Native `BaseBitSet::Reset`, with an element rather than a set mask.
    #[must_use]
    pub const fn reset(self, element: EngineFlag) -> Self {
        Self(crate::base_bitset_type::reset_u8(self.0, element.0))
    }
    /// Native bit-set union.
    #[must_use]
    pub const fn with(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

crate::base_bitset_type::impl_bitset_ops!(ExtraEngineFlags);
crate::base_bitset_type::impl_bitset_ops!(EngineMiscFlags);
crate::base_bitset_type::impl_bitset_ops!(EngineFlags);

/// Native `EngineDisplayFlag` (`engine_base.h`): flags used client-side in the
/// purchase/autorenew engine list.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineDisplayFlag(u8);

#[allow(
    non_upper_case_globals,
    dead_code,
    reason = "the original's `EngineDisplayFlag` enumerator spellings (engine_base.h), its whole enum; Rust sets HasVariants and IsFolded only"
)]
impl EngineDisplayFlag {
    /// Set if engine has variants.
    pub const HasVariants: Self = Self(0);
    /// Set if display of variants should be folded (hidden).
    pub const IsFolded: Self = Self(1);
    /// Set if engine should be masked.
    pub const Shaded: Self = Self(2);
}

/// Native `EngineDisplayFlags` (`engine_base.h`), retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EngineDisplayFlags(u8);
crate::strong_typedef_type::impl_base!(EngineDisplayFlags, u8);

impl EngineDisplayFlags {
    /// Empty native bit set.
    pub const EMPTY: Self = Self(0);
    /// Set containing the named element (the element is a bit position).
    #[must_use]
    pub const fn from_element(element: EngineDisplayFlag) -> Self {
        Self(crate::base_bitset_type::set_u8(0, element.0))
    }
}

crate::base_bitset_type::impl_bitset_ops!(EngineDisplayFlags);

/// `EngineNameContext`: contexts an engine name can be shown in.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EngineNameContext(u8);

#[allow(
    non_upper_case_globals,
    reason = "the original's `EngineNameContext` enumerator spellings"
)]
impl EngineNameContext {
    /// Name is shown in exclusive preview or newspaper.
    pub const PreviewNews: Self = Self(0x21);
}

/// `PackEngineNameDParam`: combine an engine ID and a name context to an engine name
/// `StringParameter`; pass 0 for the original's default `extra_data`.
#[must_use]
pub const fn pack_engine_name_d_param(
    engine_id: EngineID,
    context: EngineNameContext,
    extra_data: u32,
) -> u64 {
    engine_id.0 as u64 | ((context.0 as u64) << 32) | ((extra_data as u64) << 40)
}

/// The maximum length of an engine name in characters including '\0'.
pub const MAX_LENGTH_ENGINE_NAME_CHARS: u32 = 32;

/// `ShipVehicleInfo::ApplyWaterClassSpeedFrac`: apply ocean/canal speed fraction
/// to a velocity, given the info's `ocean_speed_frac` and `canal_speed_frac`.
pub(crate) const fn apply_water_class_speed_frac(
    raw_speed: u32,
    is_ocean: bool,
    ocean_speed_frac: u8,
    canal_speed_frac: u8,
) -> u32 {
    /* speed_frac == 0 means no reduction while 0xFF means reduction to 1/256. */
    let speed_frac = if is_ocean {
        ocean_speed_frac
    } else {
        canal_speed_frac
    };
    raw_speed.wrapping_mul(256 - speed_frac as u32) / 256
}
