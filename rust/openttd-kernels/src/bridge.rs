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
use crate::direction_type::Axis;
use crate::services::Services;
use crate::slope_func::{flattening_foundation, has_slope_highest_corner, inclined_foundation};
use crate::slope_type::{Foundation, Slope};

/// Maximal number of available bridge specs.
pub(crate) const MAX_BRIDGES: u32 = 13;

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
pub extern "C" fn openttd_rust_bridge_foundation(slope: u8, axis: Axis) -> Foundation {
    get_bridge_foundation(Slope(slope), axis)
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
    slope: u8,
    axis: Axis,
) -> u8 {
    // SAFETY: `s` is the canonical immutable table from the native facade.
    u8::from(has_bridge_flat_ramp(unsafe { &*s }, Slope(slope), axis))
}
