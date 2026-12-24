/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Class that handles all date related (calculation) functions (`script/api/script_date.cpp`),
//! over the economy date. A year of 360 days applies when the game uses wallclock units, which
//! the clock table tells.

use crate::timer_game_common::ClockServices;
use crate::timer_game_economy::{
    EconomyDate, EconomyTime, EconomyYear, YearMonthDay, convert_date_to_ymd, convert_ymd_to_date,
};

/// `ScriptDate::Date`: date data type is an integer value. Use `ScriptDate::GetDate` to
/// compose valid date values for a known year, month and day.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date(i32);
crate::enum_type::impl_underlying!(Date, i32);
impl Date {
    /// A value representing an invalid date.
    pub const DATE_INVALID: Self = Self(EconomyTime::INVALID_DATE.base());
}

/// `ScriptDate::IsValidDate`: validates if a date value represent a valid date.
pub(crate) fn is_valid_date(date: Date) -> bool {
    date.0 >= 0
}

/// `TimerGameEconomy::ConvertDateToYMD` of a valid date.
fn to_ymd(clock: &ClockServices, date: Date) -> Option<YearMonthDay> {
    is_valid_date(date).then(|| convert_date_to_ymd(clock, EconomyDate::from_base(date.0)))
}

/// The `DATE_INVALID` a getter returns as `SQInteger`.
const INVALID: i64 = Date::DATE_INVALID.0 as i64;

/// `ScriptDate::GetYear`: get the year of the given date.
pub(crate) fn get_year(clock: &ClockServices, date: Date) -> i64 {
    to_ymd(clock, date).map_or(INVALID, |ymd| i64::from(ymd.year.base()))
}

/// `ScriptDate::GetMonth`: get the month of the given date.
pub(crate) fn get_month(clock: &ClockServices, date: Date) -> i64 {
    to_ymd(clock, date).map_or(INVALID, |ymd| i64::from(ymd.month) + 1)
}

/// `ScriptDate::GetDayOfMonth`: get the day (of the month) of the given date.
pub(crate) fn get_day_of_month(clock: &ClockServices, date: Date) -> i64 {
    to_ymd(clock, date).map_or(INVALID, |ymd| i64::from(ymd.day))
}

/// `ScriptDate::GetDate`: get the date given a year, month and day of month.
pub(crate) fn get_date(clock: &ClockServices, year: i64, month: i64, day_of_month: i64) -> Date {
    let (Ok(month @ 1..=12), Ok(day_of_month @ 1..=31)) =
        (u8::try_from(month), u8::try_from(day_of_month))
    else {
        return Date::DATE_INVALID;
    };

    // `ClampTo<int32_t>(year)`: a year past the `int32_t` range is outside the bounds too.
    let Ok(year) = i32::try_from(year) else {
        return Date::DATE_INVALID;
    };
    let timer_year = EconomyYear::from_base(year);
    if timer_year < EconomyTime::MIN_YEAR || timer_year > EconomyTime::MAX_YEAR {
        return Date::DATE_INVALID;
    }

    Date(convert_ymd_to_date(clock, timer_year, month - 1, day_of_month).base())
}

/// `ScriptDate::GetSystemTime`: get the time of the host system, in seconds since 1970-01-01.
pub(crate) fn get_system_time() -> i64 {
    std::time::UNIX_EPOCH
        .elapsed()
        .map_or(0, |time| time.as_secs().cast_signed())
}

/// `ScriptDate::IsValidDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_date_is_valid_date(date: Date) -> u8 {
    u8::from(is_valid_date(date))
}

/// `ScriptDate::GetCurrentDate`: get the current date. This is the number of days since epoch
/// under the assumption that there is a leap year every 4 years, except when dividable by 100
/// but not by 400.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_date_get_current_date() -> Date {
    Date(crate::timer_game_common::economy_date().base())
}

/// `ScriptDate::GetYear`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_date_get_year(clock: &ClockServices, date: Date) -> i64 {
    get_year(clock, date)
}

/// `ScriptDate::GetMonth`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_date_get_month(clock: &ClockServices, date: Date) -> i64 {
    get_month(clock, date)
}

/// `ScriptDate::GetDayOfMonth`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_date_get_day_of_month(
    clock: &ClockServices,
    date: Date,
) -> i64 {
    get_day_of_month(clock, date)
}

/// `ScriptDate::GetDate`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_date_get_date(
    clock: &ClockServices,
    year: i64,
    month: i64,
    day_of_month: i64,
) -> Date {
    get_date(clock, year, month, day_of_month)
}

/// `ScriptDate::GetSystemTime`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_date_get_system_time() -> i64 {
    get_system_time()
}
