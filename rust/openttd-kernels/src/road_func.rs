/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to roads (`road_func.h`).
use crate::bitmath_func::gb_u8;
use crate::direction_func::{is_valid_axis, is_valid_diag_direction};
use crate::direction_type::{Axis, DiagDirection};
use crate::economy_type::Price;
use crate::road_type::{RoadBits, RoadType};

/// `IsValidRoadBits`: whether the given value is a valid `RoadBits`.
#[inline]
pub fn is_valid_road_bits(r: RoadBits) -> bool {
    r < RoadBits::ROAD_END
}

/// `MirrorRoadBits`: calculate the mirrored `RoadBits`. Requires `IsValidRoadBits(r)`.
#[inline]
pub fn mirror_road_bits(r: RoadBits, check: impl Fn(bool)) -> RoadBits {
    if !is_valid_road_bits(r) {
        check(false);
    }
    RoadBits(gb_u8(r.0, 0, 2) << 2 | gb_u8(r.0, 2, 2))
}

/// `DiagDirToRoadBits`: create the road-part which belongs to the given `DiagDirection`.
#[inline]
pub fn diag_dir_to_road_bits(d: DiagDirection, check: impl Fn(bool)) -> RoadBits {
    if !is_valid_diag_direction(d) {
        check(false);
    }
    RoadBits((u32::from(RoadBits::ROAD_NW.0).wrapping_shl(u32::from(3 ^ d.0)) & 0xff) as u8)
}

/// `AxisToRoadBits`: create the road-part which belongs to the given `Axis`.
#[inline]
pub(crate) fn axis_to_road_bits(a: Axis, check: impl Fn(bool)) -> RoadBits {
    if !is_valid_axis(a) {
        check(false);
    }
    if a == Axis::AXIS_X {
        RoadBits::ROAD_X
    } else {
        RoadBits::ROAD_Y
    }
}

/// `RoadMaintenanceCost`: calculates the maintenance cost of a number of road bits.
#[inline]
pub(crate) fn road_maintenance_cost(
    shared: &crate::services::Services,
    roadtype: RoadType,
    num: u32,
    total_num: u32,
) -> i64 {
    crate::services_assert::assert_with(|| roadtype < RoadType::ROADTYPE_END);
    let rti = crate::road::get_road_type_info(crate::type_availability::services(shared), roadtype);
    crate::company::price(Price::PR_INFRASTRUCTURE_ROAD)
        .saturating_mul(i64::from(rti.maintenance_multiplier()))
        .saturating_mul(i64::from(num))
        .saturating_mul(i64::from(1 + crate::math::int_sqrt(total_num)))
        >> 12
}

/// Raw adapter: `DiagDirToRoadBits` over base values, for `script_tunnelbridge.rs` until its
/// pass.
pub fn diag_dir_to_road_bits_raw(dir: u8, check: impl Fn(bool)) -> u8 {
    diag_dir_to_road_bits(DiagDirection(dir), check).0
}
