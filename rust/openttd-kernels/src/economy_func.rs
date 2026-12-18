/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `GetPrice` of `economy.cpp` and `ScaleByInverseCargoScale` of `economy_func.h`.
//! A setting address is a process-lifetime native field, read under the game-state mutex.
use crate::economy_type::Price;
use crate::newgrf::GRFFileRef;
use crate::services::Services;
use crate::settings_type::SettingAddresses;
use std::ffi::c_void;

/// Determine a certain price.
/// `index` is the price base, `cost_factor` the price factor, `grf_file` the `NewGRF` to use
/// local price multipliers from (null for none) and `shift` the extra bit shifting after the
/// computation. Returns the price. No member of the shared table is read: the file's
/// multiplier is a member of the file.
pub(crate) fn get_price(
    _shared: &Services,
    index: Price,
    cost_factor: u32,
    grf_file: Option<GRFFileRef<'_>>,
    mut shift: i32,
) -> i64 {
    if index >= Price::PR_END {
        return 0;
    }
    let cost = multiply_price(index, cost_factor);
    if let Some(grf_file) = grf_file {
        shift = shift.wrapping_add(i32::from(grf_file.price_base_multipliers(index)));
    }
    shift_price(cost, shift)
}

/// `_price[index] * cost_factor`: `Money` is an `OverflowSafeInt64`, whose `uint` product
/// saturates.
#[expect(
    clippy::cast_possible_wrap,
    reason = "`OverflowSafeInt::operator *(const uint)` passes `(int64_t)factor` to `operator *=(const int)`, which narrows it to `int`."
)]
fn multiply_price(index: Price, cost_factor: u32) -> i64 {
    let factor = cost_factor as i32;
    crate::company::price(index).saturating_mul(i64::from(factor))
}

/// The shift that ends `GetPrice`: left for a non-negative `shift`, else arithmetic right.
fn shift_price(cost: i64, shift: i32) -> i64 {
    if shift >= 0 {
        cost.wrapping_shl(shift.unsigned_abs())
    } else {
        cost >> (-shift)
    }
}

/// `GetPrice` for its native callers.
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // Export attribute and the caller's file.
pub extern "C" fn openttd_rust_economy_get_price(
    shared: &Services,
    index: u8,
    cost_factor: u32,
    grf_file: *const c_void,
    shift: i32,
) -> i64 {
    // SAFETY: A native caller's file is live for the call.
    let grf_file = unsafe { GRFFileRef::new(shared, grf_file.cast()) };
    get_price(
        shared,
        Price::from_underlying(index),
        cost_factor,
        grf_file,
        shift,
    )
}

/// `ScaleByInverseCargoScale` for its native caller, `ScaleByCargoScale` (`economy_func.h`).
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // Export attribute only.
pub extern "C" fn openttd_rust_economy_scale_by_inverse_cargo_scale(
    shared: &Services,
    num: u32,
    town: bool,
) -> u32 {
    scale_by_inverse_cargo_scale(shared.settings(), num, town)
}

/// Scale a number by the inverse of the cargo scale setting, e.g. a scale of 25% multiplies
/// the number by 4. `town` says whether town or industry production is scaled. Returns the
/// number scaled by the inverse of the cargo scale setting, minimum of 1.
#[allow(unsafe_code)] // The two setting reads.
pub(crate) fn scale_by_inverse_cargo_scale(
    settings: &SettingAddresses,
    num: u32,
    town: bool,
) -> u32 {
    // SAFETY: The module contract: both addresses are live native settings.
    let percentage = unsafe {
        if town {
            settings.town_cargo_scale.read()
        } else {
            settings.industry_cargo_scale.read()
        }
    };
    // We might not need to do anything.
    if percentage == 100 {
        return num;
    }
    // Never return 0, since we often divide by this number.
    (num.wrapping_mul(100) / u32::from(percentage)).max(1)
}

/// `EconomyIsInRecession`: is the economy in recession?
pub(crate) fn economy_is_in_recession() -> bool {
    crate::company::economy_fluct() <= 0
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::test_tables::SHARED;

    /// `get_price` with a file whose `PR_BUILD_OBJECT` multiplier is -3 and every other 5; the
    /// handle stays inside this call.
    #[expect(unsafe_code, reason = "a live record the test owns")]
    fn get_price_with_file(index: Price, cost_factor: u32, shift: i32) -> i64 {
        let mut record = crate::newgrf::GRFFile::new();
        record.price_base_multipliers.fill(5);
        record.price_base_multipliers[usize::from(Price::PR_BUILD_OBJECT.to_underlying())] = -3;
        // SAFETY: `record` is live for the call, and only the handle reaches it.
        let file = unsafe { GRFFileRef::of(&SHARED, &raw const record) };
        get_price(&SHARED, index, cost_factor, Some(file), shift)
    }

    /// Store `_price[index]` and return its earlier value, under `GLOBAL_LOCK`.
    pub(crate) fn set_price(index: Price, value: i64) -> i64 {
        let earlier = crate::company::price(index);
        crate::company::testing::set_price(index, value);
        earlier
    }

    /// `economy.cpp`: `index >= PR_END` returns 0 before `_price` or the file is read; a read
    /// past the file's multipliers would panic.
    #[test]
    fn get_price_end_returns_zero_without_the_file() {
        assert_eq!(get_price_with_file(Price::PR_END, 1, 0), 0);
        assert_eq!(
            get_price_with_file(
                Price::from_underlying(Price::PR_END.to_underlying() + 1),
                1,
                0
            ),
            0
        );
    }

    /// A null file adds nothing; a file's multiplier adds to `shift`, and a negative total
    /// shifts right arithmetically.
    #[test]
    fn get_price_shifts_by_the_file_multiplier() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let earlier = set_price(Price::PR_BUILD_OBJECT, -800);
        let none = SHARED;
        assert_eq!(get_price(&none, Price::PR_BUILD_OBJECT, 3, None, 2), -9600);
        assert_eq!(get_price(&none, Price::PR_BUILD_OBJECT, 3, None, -4), -150);
        assert_eq!(get_price_with_file(Price::PR_BUILD_OBJECT, 3, 2), -1200);
        set_price(Price::PR_BUILD_OBJECT, earlier);
    }

    /// The `uint` factor narrows to `int` and the product saturates as `OverflowSafeInt64`.
    #[test]
    fn get_price_multiplies_as_overflow_safe_int() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        let earlier = set_price(Price::PR_BUILD_OBJECT, i64::MAX / 2);
        let none = SHARED;
        assert_eq!(
            get_price(&none, Price::PR_BUILD_OBJECT, 3, None, 0),
            i64::MAX
        );
        set_price(Price::PR_BUILD_OBJECT, 5);
        assert_eq!(
            get_price(&none, Price::PR_BUILD_OBJECT, u32::MAX, None, 0),
            -5
        );
        set_price(Price::PR_BUILD_OBJECT, earlier);
    }

    /// `ScaleByInverseCargoScale` reads the town or the industry setting by `town`, returns
    /// `num` at 100% and never less than 1.
    #[test]
    fn scale_by_inverse_cargo_scale_reads_the_selected_setting() {
        let town_scale: u16 = 25;
        let industry_scale: u16 = 400;
        let mut settings = crate::settings_type::SettingAddresses::NULL;
        settings.town_cargo_scale = &raw const town_scale;
        settings.industry_cargo_scale = &raw const industry_scale;
        assert_eq!(scale_by_inverse_cargo_scale(&settings, 256, true), 1024);
        assert_eq!(scale_by_inverse_cargo_scale(&settings, 256, false), 64);
        assert_eq!(scale_by_inverse_cargo_scale(&settings, 3, false), 1);
        let hundred: u16 = 100;
        settings.town_cargo_scale = &raw const hundred;
        assert_eq!(scale_by_inverse_cargo_scale(&settings, 0, true), 0);
    }
}
