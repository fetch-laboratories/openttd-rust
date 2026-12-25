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
use crate::openttd::GameMode;
use crate::random_func::chance16;
use crate::services::Services;
use crate::session::game_mode;
use crate::settings_type::settings_game;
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

/// `ScaleByCargoScale`: scale a number by the cargo scale setting. `town` says whether town or
/// industry production is scaled. Returns the number scaled by the current cargo scale setting;
/// may be 0.
pub(crate) fn scale_by_cargo_scale(num: u32, town: bool) -> u32 {
    // Don't bother scaling in the menu, especially since settings don't exist when starting
    // OpenTTD and trying to read them crashes the game.
    if game_mode() == GameMode::GM_MENU {
        return num;
    }

    if num == 0 {
        return num;
    }

    let percentage = cargo_scale(town);

    // We might not need to do anything.
    if percentage == 100 {
        return num;
    }

    let scaled = num.wrapping_mul(u32::from(percentage)) / 100;

    // We might round down to 0, so we compensate with a random chance approximately equal to
    // the economy scale, e.g. at 25% scale there's a 1/4 chance to round up to 1.
    if scaled == 0 && chance16(1, scale_by_inverse_cargo_scale(1, town)) {
        return 1;
    }

    scaled
}

/// The town or the industry cargo scale setting, a percentage.
fn cargo_scale(town: bool) -> u16 {
    let economy = &settings_game().economy;
    if town {
        economy.town_cargo_scale.get()
    } else {
        economy.industry_cargo_scale.get()
    }
}

/// `ScaleByInverseCargoScale` for its native caller, `ScaleByCargoScale` (`economy_func.h`).
#[unsafe(no_mangle)]
#[allow(unsafe_code)] // Export attribute only.
pub extern "C" fn openttd_rust_economy_scale_by_inverse_cargo_scale(num: u32, town: bool) -> u32 {
    scale_by_inverse_cargo_scale(num, town)
}

/// Scale a number by the inverse of the cargo scale setting, e.g. a scale of 25% multiplies
/// the number by 4. `town` says whether town or industry production is scaled. Returns the
/// number scaled by the inverse of the cargo scale setting, minimum of 1.
pub(crate) fn scale_by_inverse_cargo_scale(num: u32, town: bool) -> u32 {
    let percentage = cargo_scale(town);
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

    /// Store `_price[index]` and return its earlier value.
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
        let economy = &settings_game().economy;
        economy.town_cargo_scale.set(25);
        economy.industry_cargo_scale.set(400);
        assert_eq!(scale_by_inverse_cargo_scale(256, true), 1024);
        assert_eq!(scale_by_inverse_cargo_scale(256, false), 64);
        assert_eq!(scale_by_inverse_cargo_scale(3, false), 1);
        economy.town_cargo_scale.set(100);
        assert_eq!(scale_by_inverse_cargo_scale(0, true), 0);
    }

    /// `ScaleByCargoScale` draws only for a product that rounds down to 0, which it raises to 1
    /// with the chance of the scale: at 25% one of four, by the draw's low 16 bits.
    #[test]
    fn scale_by_cargo_scale_draws_only_for_a_product_of_zero() {
        use crate::random_func::testing::GAME;
        crate::session::set_game_mode(GameMode::GM_NORMAL);
        settings_game().economy.town_cargo_scale.set(25);
        settings_game().economy.industry_cargo_scale.set(100);
        GAME.set(0, 0);
        assert_eq!(scale_by_cargo_scale(8, true), 2);
        assert_eq!(scale_by_cargo_scale(0, true), 0);
        assert_eq!(scale_by_cargo_scale(3, false), 3);
        assert_eq!(GAME.taken(), 0);
        for (draw, scaled) in [(0, 1), (0x3FFF, 1), (0x4000, 0), (0xFFFF, 0)] {
            GAME.set(draw, 0);
            assert_eq!(scale_by_cargo_scale(3, true), scaled, "{draw:#X}");
            assert_eq!(GAME.taken(), 1);
        }
    }
}
