/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Shared animation statuses and information from `newgrf_animation_type.h`.
use crate::station_type::{AirportAnimationTriggers, StationAnimationTriggers};

/// Native `AnimationStatus`, retaining every underlying `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct AnimationStatus(u8);
crate::enum_type::impl_underlying!(AnimationStatus, u8);

#[allow(
    non_upper_case_globals,
    reason = "Preserves AnimationStatus enumerator spelling from newgrf_animation_type.h"
)]
impl AnimationStatus {
    /// Animation is not looping.
    pub const NonLooping: Self = Self(0);
    /// Animation is looping.
    pub const Looping: Self = Self(1);
    /// There is no animation.
    pub const NoAnimation: Self = Self(255);
}

/// `AnimationInfo<void>`: information about the animation of a spec without animation
/// triggers.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AnimationInfo {
    /// The number of frames.
    pub frames: u8,
    /// Status.
    pub status: AnimationStatus,
    /// The speed: time between frames = 2^speed ticks.
    pub speed: u8,
}
impl AnimationInfo {
    /// `AnimationInfo<void>{}`.
    pub const DEFAULT: Self = Self {
        frames: 0,
        status: AnimationStatus::NoAnimation,
        speed: 2,
    };
}

/// `AnimationInfo<StationAnimationTriggers>`: information about the animation of a station
/// or road stop spec.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct StationAnimationInfo {
    /// The number of frames.
    pub frames: u8,
    /// Status.
    pub status: AnimationStatus,
    /// The speed: time between frames = 2^speed ticks.
    pub speed: u8,
    /// The enabled animation triggers.
    pub triggers: StationAnimationTriggers,
}
impl StationAnimationInfo {
    /// `AnimationInfo<StationAnimationTriggers>{}`.
    pub const DEFAULT: Self = Self {
        frames: 0,
        status: AnimationStatus::NoAnimation,
        speed: 2,
        triggers: StationAnimationTriggers::EMPTY,
    };
}

/// `AnimationInfo<AirportAnimationTriggers>`: information about the animation of an airport
/// tile spec.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct AirportAnimationInfo {
    /// The number of frames.
    pub frames: u8,
    /// Status.
    pub status: AnimationStatus,
    /// The speed: time between frames = 2^speed ticks.
    pub speed: u8,
    /// The enabled animation triggers.
    pub triggers: AirportAnimationTriggers,
}
impl AirportAnimationInfo {
    /// `AnimationInfo<AirportAnimationTriggers>{}`.
    pub const DEFAULT: Self = Self {
        frames: 0,
        status: AnimationStatus::NoAnimation,
        speed: 2,
        triggers: AirportAnimationTriggers::EMPTY,
    };
}

crate::abi::layouts! {
    fn abi_layout;
    "AnimationInfo<AirportAnimationTriggers>" ["airport_spec"] => AirportAnimationInfo { frames, status, speed, triggers };
    "AnimationInfo<StationAnimationTriggers>" ["station_spec"] => StationAnimationInfo { frames, status, speed, triggers };
    "AnimationInfo<void>" ["house_spec"] => AnimationInfo { frames, status, speed };
}
