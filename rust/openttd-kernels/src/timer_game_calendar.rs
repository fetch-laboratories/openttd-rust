/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `timer/timer_game_calendar.h` and `.cpp`: the game-calendar timer, `TimerGameCalendar`, and
//! the storage class for its constants, `CalendarTime`, which this module stands for. Its static
//! members are in `timer_game_common`'s clock storage.
//!
//! Timer that is increased every 27ms, and counts towards ticks / days / months / years.
//!
//! The amount of days in a month depends on the month and year (leap-years). There are always 74
//! ticks in a day (and with 27ms, this makes 1 day 1.998 seconds).
//!
//! Calendar time is used for technology and time-of-year changes, including:
//! - Vehicle, airport, station, object introduction and obsolescence
//! - Vehicle and engine age
//! - `NewGRF` variables for visual styles or behavior based on year or time of year (e.g. variable
//!   snow line)
//! - Inflation, since it is tied to original game years. One interpretation of inflation is that
//!   it compensates for faster and higher capacity vehicles, another is that it compensates for
//!   more established companies. Each of these point to a different choice of calendar versus
//!   economy time, but we have to pick one so we follow a previous decision to tie inflation to
//!   original TTD game years.

use crate::openttd::GameMode;
use crate::services_assert::native_assert;
use crate::timer_game_common::{
    self as common, ClockServices, ConsoleException, DateFract, Day, Month, TElapsed, Trigger,
};
use crate::timer_game_tick::DAY_TICKS;

common::timer_game!(
    date: CalendarDate,
    year: CalendarYear,
    time: CalendarTime,
    constants: [
        DAYS_IN_YEAR,
        DAYS_IN_LEAP_YEAR,
        MONTHS_IN_YEAR,
        SECONDS_PER_DAY,
        ORIGINAL_BASE_YEAR,
        ORIGINAL_MAX_YEAR,
        MAX_YEAR,
        MIN_YEAR,
        DAYS_TILL_ORIGINAL_BASE_YEAR,
        MAX_DATE,
        MIN_DATE,
        INVALID_DATE,
    ],
);

/// `TimerGame<T>::DateToYear`: calculate the year of a given date.
pub const fn date_to_year(date: CalendarDate) -> CalendarYear {
    // Hardcode the number of days in a year because we can't access CalendarTime from here.
    CalendarYear(date.base() / 366)
}

impl CalendarTime {
    /// The default number of real-time minutes per calendar year.
    pub const DEF_MINUTES_PER_YEAR: i32 = 12;
    /// Minutes per calendar year that freeze calendar time.
    pub const FROZEN_MINUTES_PER_YEAR: i32 = 0;
    /// One week of real time. The actual max that doesn't overflow
    /// `TimerGameCalendar::sub_date_fract` is 10627, but this is neater.
    pub const MAX_MINUTES_PER_YEAR: i32 = 10080;
}

/// `TimerGameCalendar::ConvertDateToYMD`: converts a Date to a Year, Month & Day.
pub fn convert_date_to_ymd(date: CalendarDate) -> YearMonthDay {
    // This wrapper function only exists because economy time sometimes does things differently,
    // when using wallclock units.
    calendar_convert_date_to_ymd(date)
}

/// `TimerGameCalendar::ConvertYMDToDate`: converts a tuple of Year, Month and Day to a Date. The
/// year is a number between `0..MAX_YEAR`, the month between 0..11 and the day between 1..31.
pub fn convert_ymd_to_date(year: CalendarYear, month: Month, day: Day) -> CalendarDate {
    // This wrapper function only exists because economy time sometimes does things differently,
    // when using wallclock units.
    calendar_convert_ymd_to_date(year, month, day)
}

/// `TimerGameCalendar::SetDate`: set the date; `fract` is the number of ticks that have passed on
/// this date.
pub fn set_date(date: CalendarDate, fract: DateFract) {
    native_assert!(i32::from(fract) < DAY_TICKS);

    common::set_calendar_date(date);
    common::set_calendar_date_fract(fract);
    let ymd = convert_date_to_ymd(date);
    common::set_calendar_year(ymd.year);
    common::set_calendar_month(ymd.month);
}

/// `TimerGameCalendar::ConvertDateToYMD` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_calendar_date_to_ymd(date: i32) -> crate::services::CalendarYmd {
    let ymd = convert_date_to_ymd(CalendarDate(date));
    crate::services::CalendarYmd {
        year: ymd.year.base(),
        month: ymd.month,
        day: ymd.day,
    }
}

/// `TimerGameCalendar::ConvertYMDToDate` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_calendar_ymd_to_date(year: i32, month: u8, day: u8) -> i32 {
    convert_ymd_to_date(CalendarYear(year), month, day).base()
}

/// `TimerGameCalendar::SetDate` for C++.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_calendar_set_date(date: i32, fract: u16) {
    set_date(CalendarDate(date), fract);
}

/// `TimerManager<TimerGameCalendar>::Elapsed`. It returns false where the original returns false,
/// and where a callback stopped on a native exception, which `console_exception` holds. Each
/// clock member is loaded and stored at the original's point; the callbacks may change either
/// clock.
#[allow(unsafe_code, reason = "copies the serialised timer set")]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the uint16_t sub_date_fract and threshold take int arithmetic as the original does"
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

    // The original's three reads of the setting have no write to it or call between them.
    let minutes_per_calendar_year =
        i32::from(services.shared().settings().minutes_per_calendar_year());

    // If calendar day progress is frozen, don't try to advance time.
    if minutes_per_calendar_year == CalendarTime::FROZEN_MINUTES_PER_YEAR {
        return false;
    }

    // If we are using a non-default calendar progression speed, we need to check the
    // sub_date_fract before updating date_fract.
    if minutes_per_calendar_year != CalendarTime::DEF_MINUTES_PER_YEAR {
        let sub_date_fract = (i32::from(common::calendar_sub_date_fract()) + DAY_TICKS) as u16;
        common::set_calendar_sub_date_fract(sub_date_fract);

        // Check if we are ready to increment date_fract
        let threshold =
            ((minutes_per_calendar_year * DAY_TICKS) / CalendarTime::DEF_MINUTES_PER_YEAR) as u16;
        if sub_date_fract < threshold {
            return false;
        }

        common::set_calendar_sub_date_fract(std::cmp::min(
            (i32::from(sub_date_fract) - i32::from(threshold)) as u16,
            (DAY_TICKS - 1) as u16,
        ));
    }

    let date_fract = common::calendar_date_fract().wrapping_add(1);
    common::set_calendar_date_fract(date_fract);

    // Check if we entered a new day.
    if i32::from(date_fract) < DAY_TICKS {
        return true;
    }
    common::set_calendar_date_fract(0);
    common::set_calendar_sub_date_fract(0);

    // Increase day counter.
    let date = common::calendar_date() + 1;
    common::set_calendar_date(date);

    let ymd = convert_date_to_ymd(date);

    // Check if we entered a new month.
    let new_month = ymd.month != common::calendar_month();

    // Check if we entered a new year.
    let new_year = ymd.year != common::calendar_year();

    // Update internal variables before calling the daily/monthly/yearly loops.
    common::set_calendar_month(ymd.month);
    common::set_calendar_year(ymd.year);

    // Make a temporary copy of the timers, as a timer's callback might add/remove other timers.
    // SAFETY: The serialised timer set, borrowed for the copy only.
    let timers: Vec<_> = unsafe { &*common::CALENDAR.get() }
        .values()
        .copied()
        .collect();

    if !common::dispatch(&timers, Trigger::DAY, console_exception) {
        return false;
    }

    if new_month && !common::dispatch(&timers, Trigger::MONTH, console_exception) {
        return false;
    }

    if new_year && !common::dispatch(&timers, Trigger::YEAR, console_exception) {
        return false;
    }

    // If we reached the maximum year, decrement dates by a year.
    if common::calendar_year() == CalendarTime::MAX_YEAR + 1 {
        let year = common::calendar_year() - 1;
        common::set_calendar_year(year);
        let days_this_year = CalendarDate(if is_leap_year(year) {
            CalendarTime::DAYS_IN_LEAP_YEAR
        } else {
            CalendarTime::DAYS_IN_YEAR
        });
        common::set_calendar_date(common::calendar_date() - days_this_year);
    }

    true
}

/// `IsInsideMM(introduction_date, 0, CalendarTime::MAX_DATE.base())`, the rail and road type
/// introduction-date gate, with the date converted to `size_t` as the originals' call
/// converts it.
#[allow(
    clippy::cast_sign_loss,
    reason = "IsInsideMM converts the signed introduction_date to size_t"
)]
pub(crate) fn is_introduction_date(date: CalendarDate) -> bool {
    crate::math::is_inside_mm(
        date.base() as usize,
        0,
        CalendarTime::MAX_DATE.base() as usize,
    )
}

#[cfg(test)]
mod tests {
    extern "C" fn unused_not_reached(_: *const u8, _: usize, _: u32) {
        std::process::abort();
    }

    /// `TimerGameCalendar::SetDate` asserts its fraction only where the build asserts: under
    /// each policy, an out-of-range fraction is stored, and the failure is reported with
    /// `SetDate`'s own predicate exactly where the policy asserts.
    #[test]
    fn set_date_asserts_its_fraction_only_where_the_build_asserts() {
        if crate::services_assert::isolate_test_record(
            "timer_game_calendar::tests::set_date_asserts_its_fraction_only_where_the_build_asserts",
        ) {
            return;
        }
        for asserting in [false, true] {
            crate::services_assert::bind_test_table(
                crate::services_assert::record,
                unused_not_reached,
                asserting,
            );
            crate::services_assert::clear_failures();
            let fract = super::DateFract::try_from(super::DAY_TICKS).unwrap();
            // A fraction left by the other policy's call cannot stand in for this one's store.
            super::common::set_calendar_date_fract(0);
            super::set_date(super::CalendarDate(3), fract);
            assert_eq!(super::common::calendar_date_fract(), fract);
            let failures = crate::services_assert::failures();
            assert_eq!(failures.len(), usize::from(asserting), "{failures:?}");
            if asserting {
                assert_eq!(failures[0].expression, "i32::from(fract) < DAY_TICKS");
                assert!(failures[0].file.ends_with("timer_game_calendar.rs"));
            }
        }
    }
}
