/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Header file for bridges (`bridge.h`): the bridge helpers it declares, whose bodies are in
//! `tunnelbridge_cmd.cpp`.
//!
//! The exports at the end are the shims `tunnelbridge_cmd.cpp` calls. The shared service table
//! one of them takes is the immutable process-lifetime table the native facade supplies.
//!
//! `BridgeSpec` stays a C++ record of `_bridge`, a static array that lives for the process,
//! until its storage port (#638), and is written through [`BridgeSpecRef`]. A sprite table
//! entry's address is live until that table is resized.
use crate::bridge_type::BridgePillarFlags;
use crate::direction_type::Axis;
use crate::newgrf_layout::PalSpriteID;
use crate::services::Services;
use crate::slope_func::{flattening_foundation, has_slope_highest_corner, inclined_foundation};
use crate::slope_type::{Foundation, Slope};
use crate::strings_type::StringID;
use crate::timer_game_calendar::CalendarYear;

/// Maximal number of available bridge specs.
pub(crate) const MAX_BRIDGES: u32 = 13;

/// Number of sprites there are per bridge piece.
pub(crate) const SPRITES_PER_BRIDGE_PIECE: u8 = 32;

/// `BridgeSpec`: struct containing information about a single bridge type. Stored in C++.
#[repr(C)]
pub struct BridgeSpec {
    _private: [u8; 0],
}

/// `BridgeSpec::ControlFlag`: internal flags about each `BridgeSpec`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ControlFlag(u8);
impl ControlFlag {
    /// Bridge has set custom pillar flags.
    pub const CUSTOM_PILLAR_FLAGS: Self = Self(0);
    /// Bridge pillar flags are not valid, i.e. only the tile layout has been modified.
    pub const INVALID_PILLAR_FLAGS: Self = Self(1);
}

/// `BridgeSpec::ControlFlags`, `EnumBitSet<ControlFlag, uint8_t>`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ControlFlags(u8);
crate::strong_typedef_type::impl_base!(ControlFlags, u8);
impl ControlFlags {
    /// `BaseBitSet::Test`: whether the flag is set.
    #[must_use]
    pub const fn test(self, flag: ControlFlag) -> bool {
        crate::base_bitset_type::test(self.0 as u64, flag.0)
    }

    /// `BaseBitSet::Set`: set the flag.
    pub const fn set(&mut self, flag: ControlFlag) {
        self.0 = crate::base_bitset_type::set_u8(self.0, flag.0);
    }

    /// `BaseBitSet::Reset`: clear the flag.
    pub const fn reset(&mut self, flag: ControlFlag) {
        self.0 = crate::base_bitset_type::reset_u8(self.0, flag.0);
    }
}

/// `&_bridge[id]`, with the shared table whose slots write its members.
#[derive(Clone, Copy)]
pub(crate) struct BridgeSpecRef<'a> {
    shared: &'a Services,
    bridge: *mut BridgeSpec,
}

/// `&_bridge[id]`, which the original takes once for each ID of the property's loop.
pub(crate) fn bridge_spec(shared: &Services, id: u32) -> BridgeSpecRef<'_> {
    BridgeSpecRef {
        shared,
        bridge: (shared.bridge_spec_get)(id),
    }
}

impl BridgeSpecRef<'_> {
    /// Store `avail_year`: the year where it becomes available.
    pub(crate) fn set_avail_year(self, avail_year: CalendarYear) {
        (self.shared.bridge_spec_set_avail_year)(self.bridge, avail_year.base());
    }

    /// Store `min_length`: the minimum length (not counting start and end tile).
    pub(crate) fn set_min_length(self, min_length: u8) {
        (self.shared.bridge_spec_set_min_length)(self.bridge, min_length);
    }

    /// Store `max_length`: the maximum length (not counting start and end tile).
    pub(crate) fn set_max_length(self, max_length: u16) {
        (self.shared.bridge_spec_set_max_length)(self.bridge, max_length);
    }

    /// Store `price`: the price multiplier.
    pub(crate) fn set_price(self, price: u16) {
        (self.shared.bridge_spec_set_price)(self.bridge, price);
    }

    /// Store `speed`: maximum travel speed (1 unit = 1/1.6 mph = 1 km-ish/h).
    pub(crate) fn set_speed(self, speed: u16) {
        (self.shared.bridge_spec_set_speed)(self.bridge, speed);
    }

    /// `&material`: the string that contains the bridge description.
    pub(crate) fn material(self) -> *mut StringID {
        (self.shared.bridge_spec_material)(self.bridge)
    }

    /// `&transport_name[index]`: description of the bridge, when built for road or rail.
    pub(crate) fn transport_name(self, index: usize) -> *mut StringID {
        (self.shared.bridge_spec_transport_name)(self.bridge, index)
    }

    /// `sprite_table.size()`.
    pub(crate) fn sprite_table_size(self) -> usize {
        (self.shared.bridge_spec_sprite_table_size)(self.bridge)
    }

    /// `sprite_table.resize(size)`.
    pub(crate) fn sprite_table_resize(self, size: usize) {
        (self.shared.bridge_spec_sprite_table_resize)(self.bridge, size);
    }

    /// `sprite_table[piece].empty()`.
    pub(crate) fn sprite_table_empty(self, piece: usize) -> bool {
        (self.shared.bridge_spec_sprite_table_empty)(self.bridge, piece)
    }

    /// `sprite_table[piece].resize(size)`.
    pub(crate) fn sprite_table_piece_resize(self, piece: usize, size: usize) {
        (self.shared.bridge_spec_sprite_table_piece_resize)(self.bridge, piece, size);
    }

    /// `&sprite_table[piece][sprite]`, live until the table is resized.
    pub(crate) fn sprite_table_entry(self, piece: usize, sprite: usize) -> *mut PalSpriteID {
        (self.shared.bridge_spec_sprite_table_entry)(self.bridge, piece, sprite)
    }

    /// Store `flags`: bit 0 set: disable drawing of far pillars.
    pub(crate) fn set_flags(self, flags: u8) {
        (self.shared.bridge_spec_set_flags)(self.bridge, flags);
    }

    /// `ctrl_flags`: control flags.
    pub(crate) fn ctrl_flags(self) -> ControlFlags {
        ControlFlags::from_base((self.shared.bridge_spec_ctrl_flags)(self.bridge))
    }

    /// Store `ctrl_flags`.
    pub(crate) fn set_ctrl_flags(self, ctrl_flags: ControlFlags) {
        (self.shared.bridge_spec_set_ctrl_flags)(self.bridge, ctrl_flags.base());
    }

    /// Store `pillar_flags[piece][axis]`: bridge pillar flags.
    pub(crate) fn set_pillar_flags(self, piece: usize, axis: Axis, flags: BridgePillarFlags) {
        (self.shared.bridge_spec_set_pillar_flags)(self.bridge, piece, axis, flags.base());
    }
}

/// `CalcBridgeLenCostFactor`: calculate the price factor for building a long bridge.
/// Basically the cost delta is 1,1, 1, 2,2, 3,3,3, 4,4,4,4, 5,5,5,5,5, 6,6,6,6,6,6,
/// 7,7,7,7,7,7,7, 8,8,8,8,8,8,8,8,
pub(crate) fn calc_bridge_len_cost_factor(mut length: i32) -> i32 {
    if length < 2 {
        return length;
    }

    length = length.wrapping_sub(2);
    let mut sum: i32 = 2;
    let mut delta: i32 = 1;
    loop {
        for _count in 0..delta {
            if length == 0 {
                return sum;
            }
            sum = sum.wrapping_add(delta);
            length = length.wrapping_sub(1);
        }
        delta = delta.wrapping_add(1);
    }
}

/// `GetBridgeFoundation`: get the foundation for a bridge.
pub(crate) fn get_bridge_foundation(tileh: Slope, axis: Axis) -> Foundation {
    if tileh == Slope::SLOPE_FLAT
        || ((tileh == Slope::SLOPE_NE || tileh == Slope::SLOPE_SW) && axis == Axis::AXIS_X)
        || ((tileh == Slope::SLOPE_NW || tileh == Slope::SLOPE_SE) && axis == Axis::AXIS_Y)
    {
        return Foundation::FOUNDATION_NONE;
    }

    if has_slope_highest_corner(tileh) {
        inclined_foundation(axis)
    } else {
        flattening_foundation(tileh)
    }
}

/// `HasBridgeFlatRamp`: determines if the track on a bridge ramp is flat or goes up/down.
pub(crate) fn has_bridge_flat_ramp(s: &Services, tileh: Slope, axis: Axis) -> bool {
    let tileh = (s.apply_foundation)(get_bridge_foundation(tileh, axis), tileh).slope;
    /* If the foundation slope is flat the bridge has a non-flat ramp and vice versa. */
    tileh != Slope::SLOPE_FLAT
}

/// `CalcBridgeLenCostFactor` for `tunnelbridge_cmd.cpp`.
#[allow(unsafe_code, reason = "the export's #[unsafe(no_mangle)]")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_bridge_length_cost(length: i32) -> i32 {
    calc_bridge_len_cost_factor(length)
}

/// `GetBridgeFoundation` for `tunnelbridge_cmd.cpp`.
#[allow(unsafe_code, reason = "the export's #[unsafe(no_mangle)]")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_bridge_foundation(tileh: Slope, axis: Axis) -> Foundation {
    get_bridge_foundation(tileh, axis)
}

/// `HasBridgeFlatRamp` for `tunnelbridge_cmd.cpp`, as 0 or 1.
/// # Safety
/// `s` is the native facade's immutable process-lifetime shared table.
#[allow(
    unsafe_code,
    reason = "the export's #[unsafe(no_mangle)] and the table pointer it reads"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_bridge_flat_ramp_abi(
    s: *const Services,
    tileh: Slope,
    axis: Axis,
) -> u8 {
    // SAFETY: `s` is the canonical immutable table from the native facade.
    u8::from(has_bridge_flat_ramp(unsafe { &*s }, tileh, axis))
}
