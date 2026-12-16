/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `timer/timer_game_economy.h` and `.cpp`: the game-economy timer, `TimerGameEconomy`, and the
//! storage class for its constants, `EconomyTime`, which this module stands for. Its static
//! members are in `timer_game_common`'s clock storage.
//!
//! Timer that is increased every 27ms, and counts towards economy time units, expressed in days
//! / months / years.
//!
//! For now, this is kept in sync with the calendar date, so the amount of days in a month
//! depends on the month and year (leap-years). There are always 74 ticks in a day (and with 27ms,
//! this makes 1 day 1.998 seconds).
//!
//! Economy time is used for the regular pace of the game, including:
//! - Industry and house production/consumption
//! - Industry production changes, closure, and spawning
//! - Town growth
//! - Company age and financial statistics
//! - Vehicle financial statistics
//! - Vehicle aging, depreciation, reliability, and renewal
//! - Payment intervals for running and maintenance costs, loan interest, etc.
//! - Cargo payment "time" calculation
//! - Local authority and station ratings change intervals

use crate::openttd::GameMode;
use crate::pool::PoolId;
use crate::services_assert::native_assert;
use crate::timer_game_common::{
    self as common, ClockServices, ConsoleException, DateFract, Day, Month, TElapsed, Trigger,
};
use crate::timer_game_tick::DAY_TICKS;

common::timer_game!(
    date: EconomyDate,
    year: EconomyYear,
    time: EconomyTime,
    constants: [
        DAYS_IN_YEAR,
        DAYS_IN_LEAP_YEAR,
        MONTHS_IN_YEAR,
        SECONDS_PER_DAY,
        ORIGINAL_BASE_YEAR,
        MAX_YEAR,
        DAYS_TILL_ORIGINAL_BASE_YEAR,
        MAX_DATE,
        INVALID_DATE,
    ],
);

impl EconomyTime {
    /// Days in an economy year, when in wallclock timekeeping mode.
    pub const DAYS_IN_ECONOMY_YEAR: i32 = 360;
    /// Days in an economy month, when in wallclock timekeeping mode.
    pub const DAYS_IN_ECONOMY_MONTH: i32 = 30;
}

/// `TimerGameEconomy::UsingWallclockUnits`: whether the game, or with `newgame` the settings for
/// a new game, use wallclock units.
pub(crate) fn using_wallclock_units(services: &ClockServices, newgame: bool) -> bool {
    (services.using_wallclock_units)(newgame)
}

/// `TimerGameEconomy::ConvertDateToYMD`: converts a Date to a Year, Month & Day.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the int month and day are stored into the uint8_t members"
)]
pub fn convert_date_to_ymd(services: &ClockServices, date: EconomyDate) -> YearMonthDay {
    // If we're not using wallclock units, we keep the economy date in sync with the calendar.
    if !using_wallclock_units(services, false) {
        return calendar_convert_date_to_ymd(date);
    }

    // If we're using wallclock units, economy months have 30 days and an economy year has 360
    // days.
    YearMonthDay {
        year: EconomyYear(date.base() / EconomyTime::DAYS_IN_ECONOMY_YEAR),
        month: ((date.base() % EconomyTime::DAYS_IN_ECONOMY_YEAR)
            / EconomyTime::DAYS_IN_ECONOMY_MONTH) as Month,
        day: ((date.base() % EconomyTime::DAYS_IN_ECONOMY_MONTH) + 1) as Day,
    }
}

/// `TimerGameEconomy::ConvertYMDToDate`: converts a tuple of Year, Month and Day to a Date. The
/// year is a number between `0..MAX_YEAR`, the month between 0..11 and the day between 1..31.
pub fn convert_ymd_to_date(
    services: &ClockServices,
    year: EconomyYear,
    month: Month,
    day: Day,
) -> EconomyDate {
    // If we're not using wallclock units, we keep the economy date in sync with the calendar.
    if !using_wallclock_units(services, false) {
        return calendar_convert_ymd_to_date(year, month, day);
    }

    // If we're using wallclock units, economy months have 30 days and an economy year has 360
    // days.
    let total_months = year
        .base()
        .wrapping_mul(EconomyTime::MONTHS_IN_YEAR)
        .wrapping_add(i32::from(month));
    // Day is 1-indexed but Date is 0-indexed, hence the - 1.
    EconomyDate(
        total_months
            .wrapping_mul(EconomyTime::DAYS_IN_ECONOMY_MONTH)
            .wrapping_add(i32::from(day))
            .wrapping_sub(1),
    )
}

/// `TimerGameEconomy::SetDate`: set the date; `fract` is the number of ticks that have passed on
/// this date.
pub fn set_date(services: &ClockServices, date: EconomyDate, fract: DateFract) {
    native_assert!(i32::from(fract) < DAY_TICKS);

    common::set_economy_date(date);
    common::set_economy_date_fract(fract);
    let ymd = convert_date_to_ymd(services, date);
    common::set_economy_year(ymd.year);
    common::set_economy_month(ymd.month);
}

/// `TimerGameEconomy::ConvertDateToYMD` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the native clock table")]
pub unsafe extern "C" fn openttd_rust_economy_date_to_ymd(
    services: *const ClockServices,
    date: i32,
) -> crate::services::CalendarYmd {
    // SAFETY: C++ passes its process-lifetime clock table.
    let ymd = convert_date_to_ymd(unsafe { &*services }, EconomyDate(date));
    crate::services::CalendarYmd {
        year: ymd.year.base(),
        month: ymd.month,
        day: ymd.day,
    }
}

/// `TimerGameEconomy::ConvertYMDToDate` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the native clock table")]
pub unsafe extern "C" fn openttd_rust_economy_ymd_to_date(
    services: *const ClockServices,
    year: i32,
    month: u8,
    day: u8,
) -> i32 {
    // SAFETY: C++ passes its process-lifetime clock table.
    convert_ymd_to_date(unsafe { &*services }, EconomyYear(year), month, day).base()
}

/// `TimerGameEconomy::SetDate` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the native clock table")]
pub unsafe extern "C" fn openttd_rust_economy_set_date(
    services: *const ClockServices,
    date: i32,
    fract: u16,
) {
    // SAFETY: C++ passes its process-lifetime clock table.
    set_date(unsafe { &*services }, EconomyDate(date), fract);
}

/// `TimerManager<TimerGameEconomy>::Elapsed`. It returns false where the original returns false,
/// and where a callback stopped on a native exception, which `console_exception` holds. Each
/// clock member is loaded and stored at the original's point; the callbacks may change either
/// clock.
#[allow(
    unsafe_code,
    reason = "copies the serialised timer set and walks the vehicle and link graph pools"
)]
pub(crate) fn elapsed(
    services: &ClockServices,
    delta: TElapsed,
    console_exception: *mut ConsoleException,
) -> bool {
    native_assert!(delta == 1);

    if crate::session::game_mode() == GameMode::GM_MENU {
        return false;
    }

    let date_fract = common::economy_date_fract().wrapping_add(1);
    common::set_economy_date_fract(date_fract);
    if i32::from(date_fract) < DAY_TICKS {
        return true;
    }
    common::set_economy_date_fract(0);

    // increase day counter
    let date = common::economy_date() + 1;
    common::set_economy_date(date);
    common::set_days_since_last_month(common::days_since_last_month().wrapping_add(1));

    let ymd = convert_date_to_ymd(services, date);

    // check if we entered a new month?
    let new_month = ymd.month != common::economy_month();

    // check if we entered a new year?
    let new_year = ymd.year != common::economy_year();

    // update internal variables before calling the daily/monthly/yearly loops
    common::set_economy_month(ymd.month);
    common::set_economy_year(ymd.year);

    // Make a temporary copy of the timers, as a timer's callback might add/remove other timers.
    // SAFETY: The serialised timer set, borrowed for the copy only.
    let timers: Vec<_> = unsafe { &*common::ECONOMY.get() }
        .values()
        .copied()
        .collect();

    if !common::dispatch(&timers, Trigger::DAY, console_exception) {
        return false;
    }

    if common::economy_date().base() % 7 == 3
        && !common::dispatch(&timers, Trigger::WEEK, console_exception)
    {
        return false;
    }

    if new_month {
        if !common::dispatch(&timers, Trigger::MONTH, console_exception) {
            return false;
        }

        if common::economy_month().is_multiple_of(3)
            && !common::dispatch(&timers, Trigger::QUARTER, console_exception)
        {
            return false;
        }
    }

    if new_year && !common::dispatch(&timers, Trigger::YEAR, console_exception) {
        return false;
    }

    if new_month {
        common::set_days_since_last_month(0);
    }

    // check if we reached the maximum year, decrement dates by a year
    if common::economy_year() == EconomyTime::MAX_YEAR + 1 {
        let year = common::economy_year() - 1;
        common::set_economy_year(year);
        let days_this_year = if is_leap_year(year) {
            EconomyTime::DAYS_IN_LEAP_YEAR
        } else {
            EconomyTime::DAYS_IN_YEAR
        };
        common::set_economy_date(common::economy_date() - EconomyDate(days_this_year));

        let vehicles = services.scheduler().pool();
        let mut index = 0;
        // SAFETY: The live vehicle pool; `Vehicle::ShiftDates` neither allocates nor frees.
        while let Some((id, _, v)) = unsafe { crate::vehicle_base::next_vehicle(&vehicles, index) }
        {
            index = id.index() + 1;
            (services.vehicle_shift_dates)(v, -days_this_year);
        }

        let graphs = services.graphs().pool();
        let mut index = 0;
        // SAFETY: The live link graph pool; `LinkGraph::ShiftDates` neither allocates nor frees.
        while let Some((index_found, _, lg)) = unsafe { graphs.next_item(index) } {
            index = index_found + 1;
            // SAFETY: A live graph of the pool, which nothing else borrows during the shift.
            unsafe { &mut *lg }.shift_dates(EconomyDate(-days_this_year));
        }
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    extern "C" fn wallclock(_: bool) -> bool {
        true
    }
    extern "C" fn calendar(_: bool) -> bool {
        false
    }
    const fn clock(using_wallclock_units: extern "C" fn(bool) -> bool) -> ClockServices {
        ClockServices {
            using_wallclock_units,
            ..crate::test_tables::CLOCK
        }
    }
    const fn ymd(year: i32, month: Month, day: Day) -> YearMonthDay {
        YearMonthDay {
            year: EconomyYear(year),
            month,
            day,
        }
    }

    /// `TimerGameEconomy::ConvertDateToYMD` and `ConvertYMDToDate` ask `UsingWallclockUnits`
    /// themselves, and in wallclock units count 30-day months and 360-day years: the first and
    /// last day of an economy year, and a date whose month differs from the calendar's, against
    /// the original's expressions. The editor scenarios reach only the start of year 1.
    #[test]
    fn wallclock_conversions_count_economy_months_and_years() {
        let wallclock = clock(wallclock);
        for (date, expected) in [
            (3 * 360, ymd(3, 0, 1)),
            (3 * 360 + 359, ymd(3, 11, 30)),
            (30, ymd(0, 1, 1)),
        ] {
            assert_eq!(convert_date_to_ymd(&wallclock, EconomyDate(date)), expected);
            assert_eq!(
                convert_ymd_to_date(&wallclock, expected.year, expected.month, expected.day),
                EconomyDate(date)
            );
        }

        // Without wallclock units the economy date is the calendar's: day 30 is January 31.
        let calendar = clock(calendar);
        assert_eq!(
            convert_date_to_ymd(&calendar, EconomyDate(30)),
            ymd(0, 0, 31)
        );
        assert_eq!(
            convert_ymd_to_date(&calendar, EconomyYear(0), 0, 31),
            EconomyDate(30)
        );
    }

    extern "C" fn unused_not_reached(_: *const u8, _: usize, _: u32) {
        std::process::abort();
    }

    /// `TimerGameEconomy::SetDate` asserts its fraction only where the build asserts: under
    /// each policy, an out-of-range fraction is stored, and the failure is reported with
    /// `SetDate`'s own predicate exactly where the policy asserts.
    #[test]
    fn set_date_asserts_its_fraction_only_where_the_build_asserts() {
        if crate::services_assert::isolate_test_record(
            "timer_game_economy::tests::set_date_asserts_its_fraction_only_where_the_build_asserts",
        ) {
            return;
        }
        let calendar = clock(calendar);
        for asserting in [false, true] {
            crate::services_assert::bind_test_table(
                crate::services_assert::record,
                unused_not_reached,
                asserting,
            );
            crate::services_assert::clear_failures();
            let fract = DateFract::try_from(DAY_TICKS).unwrap();
            // A fraction left by the other policy's call cannot stand in for this one's store.
            common::set_economy_date_fract(0);
            set_date(&calendar, EconomyDate(3), fract);
            assert_eq!(common::economy_date_fract(), fract);
            let failures = crate::services_assert::failures();
            assert_eq!(failures.len(), usize::from(asserting), "{failures:?}");
            if asserting {
                assert_eq!(failures[0].expression, "i32::from(fract) < DAY_TICKS");
                assert!(failures[0].file.ends_with("timer_game_economy.rs"));
            }
        }
    }
}
