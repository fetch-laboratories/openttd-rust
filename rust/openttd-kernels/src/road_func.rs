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
    RoadBits::from_underlying(gb_u8(r.to_underlying(), 0, 2) << 2 | gb_u8(r.to_underlying(), 2, 2))
}

/// `ComplementRoadBits`: calculate the complement of a `RoadBits` value.
#[inline]
pub fn complement_road_bits(r: RoadBits, check: impl Fn(bool)) -> RoadBits {
    if !is_valid_road_bits(r) {
        check(false);
    }
    RoadBits::ROAD_ALL ^ r
}

/// `IsStraightRoad`: check if we've got a straight road.
#[inline]
pub fn is_straight_road(r: RoadBits, check: impl Fn(bool)) -> bool {
    if !is_valid_road_bits(r) {
        check(false);
    }
    r == RoadBits::ROAD_X || r == RoadBits::ROAD_Y
}

/// `DiagDirToRoadBits`: create the road-part which belongs to the given `DiagDirection`.
#[inline]
pub fn diag_dir_to_road_bits(d: DiagDirection, check: impl Fn(bool)) -> RoadBits {
    if !is_valid_diag_direction(d) {
        check(false);
    }
    RoadBits::from_underlying(
        (u32::from(RoadBits::ROAD_NW.to_underlying())
            .wrapping_shl(u32::from(3 ^ d.to_underlying()))
            & 0xff) as u8,
    )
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
///
/// Each factor reaches `Money`'s `operator*=(const int)`, so `num` and `1 + IntSqrt(total_num)`
/// pass through `int` before the saturating multiplication.
#[inline]
#[allow(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt::operator*(uint)'s conversion of its factor to operator*=(const int)"
)]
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
        .saturating_mul(i64::from(num as i32))
        .saturating_mul(i64::from((1 + crate::math::int_sqrt(total_num)) as i32))
        >> 12
}

#[cfg(test)]
mod tests {
    use super::road_maintenance_cost;
    use crate::company::price;
    use crate::company::testing::set_price;
    use crate::economy_type::Price;
    use crate::road::RoadTypeInfo;
    use crate::road_type::RoadType;
    use std::cell::Cell;

    /// The one stand-in `RoadTypeInfo`, whose maintenance multiplier `MULTIPLIER` holds.
    static INFO: u8 = 0;
    thread_local! {
        static MULTIPLIER: Cell<u16> = const { Cell::new(0) };
        static TYPES: Cell<*const crate::type_availability::Services> =
            const { Cell::new(std::ptr::null()) };
    }
    extern "C" fn road_info(rt: RoadType) -> *const RoadTypeInfo {
        assert_eq!(rt, RoadType::ROADTYPE_TRAM);
        (&raw const INFO).cast()
    }
    extern "C" fn maintenance_multiplier(rti: *const RoadTypeInfo) -> u16 {
        assert_eq!(rti, (&raw const INFO).cast());
        MULTIPLIER.with(Cell::get)
    }
    extern "C" fn type_availability() -> *const crate::type_availability::Services {
        TYPES.with(Cell::get)
    }

    /// `RoadMaintenanceCost` is `_price[PR_INFRASTRUCTURE_ROAD]` times `maintenance_multiplier`,
    /// `num` and `1 + IntSqrt(total_num)`, shifted right by 12, in `Money`, worked out by hand:
    /// each factor passes through `OverflowSafeInt::operator*=(const int)`, so a `num` past
    /// `INT32_MAX` multiplies as its negative `int`, and a product past `Money`'s range
    /// saturates before the shift.
    #[test]
    fn road_maintenance_cost_follows_the_original_formula() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        TYPES.with(|t| {
            t.set(Box::leak(Box::new(crate::type_availability::Services {
                road_info,
                road_maintenance_multiplier: maintenance_multiplier,
                ..crate::test_tables::TYPE_AVAILABILITY
            })));
        });
        let s = crate::services::Services {
            type_availability,
            ..crate::test_tables::SHARED
        };
        let saved = price(Price::PR_INFRASTRUCTURE_ROAD);
        let cost = |price: i64, multiplier: u16, num: u32, total_num: u32| {
            set_price(Price::PR_INFRASTRUCTURE_ROAD, price);
            MULTIPLIER.with(|m| m.set(multiplier));
            road_maintenance_cost(&s, RoadType::ROADTYPE_TRAM, num, total_num)
        };
        // 1000 * 20 * 5 * (1 + 10) = 1,100,000; >> 12 = 268.
        assert_eq!(cost(1000, 20, 5, 100), 268);
        // `int(4,000,000,000)` is -294,967,296: 3 * 1 * -294,967,296 * (1 + 65536) =
        // -57,993,815,033,856; >> 12 = -14,158,646,249, the pinned original's result.
        assert_eq!(cost(3, 1, 4_000_000_000, u32::MAX), -14_158_646_249);
        // Saturation at either end of `Money`, then the arithmetic shift.
        assert_eq!(cost(i64::MAX / 2, 3, 1, 0), i64::MAX >> 12);
        assert_eq!(cost(i64::MIN / 2, 3, 1, 0), i64::MIN >> 12);
        set_price(Price::PR_INFRASTRUCTURE_ROAD, saved);
    }
}
