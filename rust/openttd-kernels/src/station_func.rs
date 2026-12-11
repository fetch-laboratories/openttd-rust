/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to stations (`station_func.h`).
use crate::economy_type::Price;

/// `StationMaintenanceCost`: calculates the maintenance cost of a number of station tiles.
///
/// Each factor reaches `Money`'s `operator*=(const int)`, so `num` and `1 + IntSqrt(num)`
/// pass through `int` before the saturating multiplication.
#[allow(
    clippy::cast_possible_wrap,
    reason = "OverflowSafeInt::operator*(uint)'s conversion of its factor to operator*=(const int)"
)]
pub(crate) fn station_maintenance_cost(num: u32) -> i64 {
    // 7 bits scaling.
    crate::company::price(Price::PR_INFRASTRUCTURE_STATION)
        .saturating_mul(i64::from(num as i32))
        .saturating_mul(i64::from((1 + crate::math::int_sqrt(num)) as i32))
        >> 7
}

#[cfg(test)]
mod tests {
    use super::station_maintenance_cost;
    use crate::company::price;
    use crate::company::testing::set_price;
    use crate::economy_type::Price;

    /// `StationMaintenanceCost` is `_price[PR_INFRASTRUCTURE_STATION]` times `num` and
    /// `1 + IntSqrt(num)`, shifted right by 7, in `Money`, worked out by hand: each factor
    /// passes through `OverflowSafeInt::operator*=(const int)`, so a `num` past `INT32_MAX`
    /// multiplies as its negative `int`, and a product past `Money`'s range saturates before
    /// the shift.
    #[test]
    fn station_maintenance_cost_follows_the_original_formula() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let saved = price(Price::PR_INFRASTRUCTURE_STATION);
        let cost = |price: i64, num: u32| {
            set_price(Price::PR_INFRASTRUCTURE_STATION, price);
            station_maintenance_cost(num)
        };
        // 1000 * 5 * (1 + 2) = 15,000; >> 7 = 117.
        assert_eq!(cost(1000, 5), 117);
        // `int(4,000,000,000)` is -294,967,296 and `IntSqrt` rounds to 63,246:
        // 3 * -294,967,296 * 63,247 = -55,967,389,710,336; >> 7 = -437,245,232,112.
        assert_eq!(cost(3, 4_000_000_000), -437_245_232_112);
        // Saturation at either end of `Money`, then the arithmetic shift.
        assert_eq!(cost(i64::MAX / 2, 3), i64::MAX >> 7);
        assert_eq!(cost(i64::MIN / 2, 3), i64::MIN >> 7);
        set_price(Price::PR_INFRASTRUCTURE_STATION, saved);
    }
}
