/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `timer/timer_game_common.h` and `.cpp`: the common class inherited by both calendar and
//! economy timers. [`timer_game!`] instantiates `TimerGame<T>` and `TimerGameConst<T>` in
//! `timer_game_calendar` and `timer_game_economy`, whose modules stand for the classes. This
//! module also holds the storage of both clocks ([`ClockState`]), which C++ reads in place; the
//! timer set of each clock's `TimerManager` with its `RegisterTimer`, `UnregisterTimer`,
//! `ChangeRegisteredTimerPeriod` and `Validate`; `IntervalTimer::Elapsed` and
//! `TimeoutTimer::Elapsed` ([`dispatch`]); and the bodies of the timers the owners' C++ files
//! register.
//!
//! Safety contract: the clock storage and both timer sets are process-wide statics serialised by
//! the game-state mutex. C++ placement-constructs the storage's strong-typed members once,
//! before it publishes its aliases, and the storage lives through the destruction of the native
//! static timers. Each access to it is a field-sized load or store that ends before any
//! callback, which may change either clock or timer set. A registered timer's `period` and
//! `binding` live at the addresses it registered until it unregisters. The copy of a timer set
//! that an `Elapsed` dispatches names timers whose objects live through that dispatch, as the
//! original's copy of its `std::set` does: a callback may unregister a copied timer, which is
//! still called, as the original calls it, while its object lives. Each timer callback's context
//! is the process-lifetime table its registration names.

use crate::game_state::GameState;
use std::collections::BTreeMap;
use std::ffi::c_void;

/// `TimerGame<T>::Month`: note, 0 based, i.e. 0 = January, 11 = December.
pub type Month = u8;
/// `TimerGame<T>::Day`: the day of the month, note, 1 based, first day of a month is 1.
pub type Day = u8;
/// `TimerGame<T>::DateFract`: the fraction of a date we're in, i.e. the number of ticks since
/// the last date changeover.
pub type DateFract = u16;
/// `TimerGame<T>::TElapsed`.
pub type TElapsed = u32;

/// `TimerGame<T>::Trigger`: the transition a timer fires on.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Trigger(pub u8);
impl Trigger {
    /// `DAY`.
    pub const DAY: Self = Self(0);
    /// `WEEK`.
    pub const WEEK: Self = Self(1);
    /// `MONTH`.
    pub const MONTH: Self = Self(2);
    /// `QUARTER`.
    pub const QUARTER: Self = Self(3);
    /// `YEAR`.
    pub const YEAR: Self = Self(4);
}

/// `TimerGame<T>::Priority`: the order of the timers of one trigger.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Priority(pub u8);
#[allow(
    dead_code,
    reason = "TimerGame<T>::Priority's whole set: the native registrations name the priorities"
)]
impl Priority {
    /// These timers can be executed in any order; there is no `Random()` in them, so order is not
    /// relevant.
    pub const NONE: Self = Self(0);

    // All other may have a `Random()` call in them, so order is important. For safety, you can
    // only setup a single timer on a single priority.
    /// `COMPANY`.
    pub const COMPANY: Self = Self(1);
    /// `DISASTER`.
    pub const DISASTER: Self = Self(2);
    /// `ENGINE`.
    pub const ENGINE: Self = Self(3);
    /// `INDUSTRY`.
    pub const INDUSTRY: Self = Self(4);
    /// `STATION`.
    pub const STATION: Self = Self(5);
    /// `SUBSIDY`.
    pub const SUBSIDY: Self = Self(6);
    /// `TOWN`.
    pub const TOWN: Self = Self(7);
    /// `VEHICLE`.
    pub const VEHICLE: Self = Self(8);
}

/// `TimerGame<T>::TPeriod`. The derived order compares the trigger, then the priority, as its
/// `operator <` does.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct TPeriod {
    /// `trigger`.
    pub trigger: Trigger,
    /// `priority`.
    pub priority: Priority,
}

/// One `StrongType::Typedef<int32_t, Tag, StrongType::Compare, StrongType::Integer>`: the base
/// integer, comparison, and `+` and `-` with its own type and with the base integer, wrapping as
/// the game's two's-complement `int32_t` does. `+=` and `-=` take its own type. The `const fn`
/// forms serve the constant initialisers, where Rust's operator traits are not usable.
macro_rules! strong_integer {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub i32);
        impl $name {
            /// `base()`.
            pub const fn base(self) -> i32 {
                self.0
            }
            /// `+` with the base integer, in a constant.
            #[must_use]
            pub const fn plus(self, other: i32) -> Self {
                Self(self.0.wrapping_add(other))
            }
            /// `-` with the base integer, in a constant.
            #[must_use]
            pub const fn minus(self, other: i32) -> Self {
                Self(self.0.wrapping_sub(other))
            }
        }
        impl std::ops::Add<i32> for $name {
            type Output = Self;
            fn add(self, other: i32) -> Self {
                self.plus(other)
            }
        }
        impl std::ops::Sub<i32> for $name {
            type Output = Self;
            fn sub(self, other: i32) -> Self {
                self.minus(other)
            }
        }
        impl std::ops::Add for $name {
            type Output = Self;
            fn add(self, other: Self) -> Self {
                self.plus(other.0)
            }
        }
        impl std::ops::Sub for $name {
            type Output = Self;
            fn sub(self, other: Self) -> Self {
                self.minus(other.0)
            }
        }
        impl std::ops::AddAssign for $name {
            fn add_assign(&mut self, other: Self) {
                *self = self.plus(other.0);
            }
        }
        impl std::ops::SubAssign for $name {
            fn sub_assign(&mut self, other: Self) {
                *self = self.minus(other.0);
            }
        }
    };
}
pub(crate) use strong_integer;

/// `M(a, b)`: a month and a day of the month packed into one entry of
/// [`MONTH_DATE_FROM_YEAR_DAY`].
const fn m(a: u16, b: u16) -> u16 {
    (a << 5) | b
}

/// `ACCUM_JAN`.
const ACCUM_JAN: u16 = 0;
/// `ACCUM_FEB`.
const ACCUM_FEB: u16 = ACCUM_JAN + 31;
/// `ACCUM_MAR`.
pub(crate) const ACCUM_MAR: u16 = ACCUM_FEB + 29;
/// `ACCUM_APR`.
const ACCUM_APR: u16 = ACCUM_MAR + 31;
/// `ACCUM_MAY`.
const ACCUM_MAY: u16 = ACCUM_APR + 30;
/// `ACCUM_JUN`.
const ACCUM_JUN: u16 = ACCUM_MAY + 31;
/// `ACCUM_JUL`.
const ACCUM_JUL: u16 = ACCUM_JUN + 30;
/// `ACCUM_AUG`.
const ACCUM_AUG: u16 = ACCUM_JUL + 31;
/// `ACCUM_SEP`.
const ACCUM_SEP: u16 = ACCUM_AUG + 31;
/// `ACCUM_OCT`.
const ACCUM_OCT: u16 = ACCUM_SEP + 30;
/// `ACCUM_NOV`.
const ACCUM_NOV: u16 = ACCUM_OCT + 31;
/// `ACCUM_DEC`.
const ACCUM_DEC: u16 = ACCUM_NOV + 30;

/// `_accum_days_for_month`: number of days to pass from the first day in the year before
/// reaching the first of a month.
const ACCUM_DAYS_FOR_MONTH: [u16; 12] = [
    ACCUM_JAN, ACCUM_FEB, ACCUM_MAR, ACCUM_APR, ACCUM_MAY, ACCUM_JUN, ACCUM_JUL, ACCUM_AUG,
    ACCUM_SEP, ACCUM_OCT, ACCUM_NOV, ACCUM_DEC,
];

/// `_month_date_from_year_day`: `M(month, day)` for each day of a leap year. The original lists
/// the 366 entries; this builds the same list month by month, each month running to the next
/// month's [`ACCUM_DAYS_FOR_MONTH`] entry, and December to day 366.
const MONTH_DATE_FROM_YEAR_DAY: [u16; 366] = {
    let mut table = [0; 366];
    let mut index = 0;
    let mut month: u16 = 0;
    while month < 12 {
        let end = if month == 11 {
            366
        } else {
            ACCUM_DAYS_FOR_MONTH[month as usize + 1] as usize
        };
        let mut day = 1;
        while index < end {
            table[index] = m(month, day);
            day += 1;
            index += 1;
        }
        month += 1;
    }
    table
};

/// `_month_date_from_year_day[rem]` of `CalendarConvertDateToYMD`, unpacked as it stores the
/// entry into `ymd.month` and `ymd.day`.
#[allow(
    unsafe_code,
    reason = "the table is indexed unchecked, as the original indexes it"
)]
#[allow(
    clippy::cast_sign_loss,
    clippy::cast_possible_truncation,
    reason = "the int remainder indexes the table; x >> 5 and x & 0x1F are stored into uint8_t"
)]
pub(crate) fn month_date_from_year_day(rem: i32) -> (Month, Day) {
    // SAFETY: The original's precondition: a date whose day of the year indexes the table.
    let x = unsafe { *MONTH_DATE_FROM_YEAR_DAY.get_unchecked(rem as usize) };
    ((x >> 5) as Month, (x & 0x1F) as Day)
}

/// `_accum_days_for_month[month]` of `CalendarConvertYMDToDate`.
#[allow(
    unsafe_code,
    reason = "the table is indexed unchecked, as the original indexes it"
)]
pub(crate) fn accum_days_for_month(month: Month) -> u16 {
    // SAFETY: The original's precondition: a month between 0..11.
    unsafe { *ACCUM_DAYS_FOR_MONTH.get_unchecked(usize::from(month)) }
}

/// Instantiates `TimerGame<T>` and `TimerGameConst<T>` for one clock in the invoking module,
/// which stands for both classes: `Date`, `Year` and `YearMonthDay`, the template's static
/// functions as free functions, and the constants of `TimerGameConst<T>` the clock's users name,
/// as associated constants of the clock's time class. `DateToYear` has only calendar users and
/// is in `timer_game_calendar`.
macro_rules! timer_game {
    (
        date: $date:ident,
        year: $year:ident,
        time: $time:ident,
        constants: [$($constant:ident),* $(,)?] $(,)?
    ) => {
        $crate::timer_game_common::strong_integer!(
            /// `TimerGame<T>::Date`: the type to store our dates in.
            $date
        );
        $crate::timer_game_common::strong_integer!(
            /// `TimerGame<T>::Year`: type for the year, note: 0 based, i.e. starts at the year 0.
            $year
        );

        /// `TimerGame<T>::YearMonthDay`: data structure to convert between Date and triplet
        /// (year, month, and day).
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct YearMonthDay {
            /// Year (0...)
            pub year: $year,
            /// Month (0..11)
            pub month: $crate::timer_game_common::Month,
            /// Day (1..31)
            pub day: $crate::timer_game_common::Day,
        }

        /// `TimerGame<T>::IsLeapYear`: checks whether the given year is a leap year or not.
        pub const fn is_leap_year(year: $year) -> bool {
            let year_as_int = year.base();
            year_as_int % 4 == 0 && (year_as_int % 100 != 0 || year_as_int % 400 == 0)
        }

        /// `TimerGame<T>::DateAtStartOfYear`: calculate the date of the first day of a given
        /// year.
        pub const fn date_at_start_of_year(year: $year) -> $date {
            let year_as_int = year.base();
            let number_of_leap_years = if year_as_int == 0 {
                0
            } else {
                (year_as_int.wrapping_sub(1) / 4)
                    .wrapping_sub(year_as_int.wrapping_sub(1) / 100)
                    .wrapping_add(year_as_int.wrapping_sub(1) / 400)
                    .wrapping_add(1)
            };

            // Hardcode the number of days in a year because we can't access CalendarTime from
            // here.
            $date(365_i32.wrapping_mul(year_as_int).wrapping_add(number_of_leap_years))
        }

        /// `TimerGame<T>::CalendarConvertDateToYMD`: converts a Date to a Year, Month & Day.
        pub fn calendar_convert_date_to_ymd(date: $date) -> YearMonthDay {
            // Year determination in multiple steps to account for leap years. First do the large
            // steps, then the smaller ones.

            // There are 97 leap years in 400 years
            let mut yr = $year(400 * (date.base() / ($time::DAYS_IN_YEAR * 400 + 97)));
            let mut rem = date.base() % ($time::DAYS_IN_YEAR * 400 + 97);

            if rem >= $time::DAYS_IN_YEAR * 100 + 25 {
                // There are 25 leap years in the first 100 years after every 400th year, as every
                // 400th year is a leap year
                yr += $year(100);
                rem -= $time::DAYS_IN_YEAR * 100 + 25;

                // There are 24 leap years in the next couple of 100 years
                yr += $year(100 * (rem / ($time::DAYS_IN_YEAR * 100 + 24)));
                rem %= $time::DAYS_IN_YEAR * 100 + 24;
            }

            if !is_leap_year(yr) && rem >= $time::DAYS_IN_YEAR * 4 {
                // The first 4 year of the century are not always a leap year
                yr += $year(4);
                rem -= $time::DAYS_IN_YEAR * 4;
            }

            // There is 1 leap year every 4 years
            yr += $year(4 * (rem / ($time::DAYS_IN_YEAR * 4 + 1)));
            rem %= $time::DAYS_IN_YEAR * 4 + 1;

            // The last (max 3) years to account for; the first one can be, but is not necessarily
            // a leap year
            while rem
                >= if is_leap_year(yr) {
                    $time::DAYS_IN_LEAP_YEAR
                } else {
                    $time::DAYS_IN_YEAR
                }
            {
                rem -= if is_leap_year(yr) {
                    $time::DAYS_IN_LEAP_YEAR
                } else {
                    $time::DAYS_IN_YEAR
                };
                yr += $year(1);
            }

            // Skip the 29th of February in non-leap years
            if !is_leap_year(yr) && rem >= i32::from($crate::timer_game_common::ACCUM_MAR) - 1 {
                rem += 1;
            }

            let (month, day) = $crate::timer_game_common::month_date_from_year_day(rem);
            YearMonthDay {
                year: yr,
                month,
                day,
            }
        }

        /// `TimerGame<T>::CalendarConvertYMDToDate`: converts a tuple of Year, Month and Day to
        /// a Date. The year is a number between `0..MAX_YEAR`, the month between 0..11 and the day
        /// between 1..31.
        pub fn calendar_convert_ymd_to_date(
            year: $year,
            month: $crate::timer_game_common::Month,
            day: $crate::timer_game_common::Day,
        ) -> $date {
            // Day-offset in a leap year
            let accum = $crate::timer_game_common::accum_days_for_month(month);
            let mut days = i32::from(accum) + i32::from(day) - 1;

            // Account for the missing of the 29th of February in non-leap years
            if !is_leap_year(year) && days >= i32::from($crate::timer_game_common::ACCUM_MAR) {
                days -= 1;
            }

            date_at_start_of_year(year) + days
        }

        /// `TimerGameConst<T>`: time constants shared by both Calendar and Economy time.
        pub struct $time;
        impl $time {
            $($crate::timer_game_common::timer_game_const!($constant, $date, $year);)*
        }
    };
}
pub(crate) use timer_game;

/// One constant of `TimerGameConst<T>`, written as the original writes it, for
/// [`timer_game!`].
macro_rules! timer_game_const {
    (DAYS_IN_YEAR, $date:ident, $year:ident) => {
        /// days per year
        pub const DAYS_IN_YEAR: i32 = 365;
    };
    (DAYS_IN_LEAP_YEAR, $date:ident, $year:ident) => {
        /// sometimes, you need one day more...
        pub const DAYS_IN_LEAP_YEAR: i32 = 366;
    };
    (MONTHS_IN_YEAR, $date:ident, $year:ident) => {
        /// months per year
        pub const MONTHS_IN_YEAR: i32 = 12;
    };
    (SECONDS_PER_DAY, $date:ident, $year:ident) => {
        /// approximate seconds per day, not for precise calculations
        pub const SECONDS_PER_DAY: i32 = 2;
    };
    (ORIGINAL_BASE_YEAR, $date:ident, $year:ident) => {
        /// The minimum starting year/base year of the original TTD.
        ///
        /// `ORIGINAL_BASE_YEAR`, `ORIGINAL_MAX_YEAR` and `DAYS_TILL_ORIGINAL_BASE_YEAR` are primarily
        /// used for loading newgrf and savegame data and returning some newgrf (callback)
        /// functions that were in the original (TTD) inherited format, where
        /// `TimerGame<T>::date == 0` meant that it was 1920-01-01.
        pub const ORIGINAL_BASE_YEAR: $year = $year(1920);
    };
    (ORIGINAL_END_YEAR, $date:ident, $year:ident) => {
        /// The original ending year
        pub const ORIGINAL_END_YEAR: $year = $year(2051);
    };
    (ORIGINAL_MAX_YEAR, $date:ident, $year:ident) => {
        /// The maximum year of the original TTD
        pub const ORIGINAL_MAX_YEAR: $year = $year(2090);
    };
    (MAX_YEAR, $date:ident, $year:ident) => {
        /// `MAX_YEAR`, nicely rounded value of the number of years that can be encoded in a single
        /// 32 bits date, about 2^31 / 366 years.
        pub const MAX_YEAR: $year = $year(5_000_000);
    };
    (MIN_YEAR, $date:ident, $year:ident) => {
        /// The absolute minimum year in OTTD
        pub const MIN_YEAR: $year = $year(0);
    };
    (DEF_START_YEAR, $date:ident, $year:ident) => {
        /// The default starting year
        pub const DEF_START_YEAR: $year = $year(1950);
    };
    (DEF_END_YEAR, $date:ident, $year:ident) => {
        /// The default scoring end year
        pub const DEF_END_YEAR: $year = Self::ORIGINAL_END_YEAR.minus(1);
    };
    (DAYS_TILL_ORIGINAL_BASE_YEAR, $date:ident, $year:ident) => {
        /// The date of the first day of the original base year.
        pub const DAYS_TILL_ORIGINAL_BASE_YEAR: $date =
            date_at_start_of_year(Self::ORIGINAL_BASE_YEAR);
    };
    (MAX_DATE, $date:ident, $year:ident) => {
        /// The date of the last day of the max year.
        pub const MAX_DATE: $date = date_at_start_of_year(Self::MAX_YEAR.plus(1)).minus(1);
    };
    (MIN_DATE, $date:ident, $year:ident) => {
        /// The date on January 1, year 0.
        pub const MIN_DATE: $date = $date(0);
    };
    (INVALID_YEAR, $date:ident, $year:ident) => {
        /// Representation of an invalid year
        pub const INVALID_YEAR: $year = $year(-1);
    };
    (INVALID_DATE, $date:ident, $year:ident) => {
        /// Representation of an invalid date
        pub const INVALID_DATE: $date = $date(-1);
    };
}
pub(crate) use timer_game_const;

/// `EconomyTime::INVALID_DATE` as its base integer, for the files no pass has finished.
pub const INVALID_DATE: i32 = crate::timer_game_economy::EconomyTime::INVALID_DATE.base();
/// `CalendarTime::ORIGINAL_BASE_YEAR` as its base integer, for the files no pass has finished.
pub const ORIGINAL_BASE_YEAR: i32 =
    crate::timer_game_calendar::CalendarTime::ORIGINAL_BASE_YEAR.base();
/// `CalendarTime::ORIGINAL_MAX_YEAR` as its base integer, for the files no pass has finished.
pub const ORIGINAL_MAX_YEAR: i32 =
    crate::timer_game_calendar::CalendarTime::ORIGINAL_MAX_YEAR.base();
/// `CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR` as its base integer, for the files no pass has
/// finished.
pub const DAYS_TILL_ORIGINAL_BASE_YEAR: i32 =
    crate::timer_game_calendar::CalendarTime::DAYS_TILL_ORIGINAL_BASE_YEAR.base();

/// The static members of `TimerGameCalendar` and `TimerGameEconomy`, the `calendar_` and
/// `economy_` prefix standing for the class. C++ binds each member's alias to its field here.
#[repr(C)]
pub struct ClockState {
    /// `TimerGameCalendar::year`: current year, starting at 0.
    pub calendar_year: crate::timer_game_calendar::CalendarYear,
    /// `TimerGameCalendar::date`: current date in days (day counter).
    pub calendar_date: crate::timer_game_calendar::CalendarDate,
    /// `TimerGameEconomy::year`: current year, starting at 0.
    pub economy_year: crate::timer_game_economy::EconomyYear,
    /// `TimerGameEconomy::date`: current date in days (day counter).
    pub economy_date: crate::timer_game_economy::EconomyDate,
    /// `TimerGameEconomy::days_since_last_month`: number of days that have elapsed since the
    /// last month.
    pub days_since_last_month: u32,
    /// `TimerGameCalendar::date_fract`: fractional part of the day.
    pub calendar_date_fract: DateFract,
    /// `TimerGameCalendar::sub_date_fract`: subpart of `date_fract` that we use when calendar days
    /// are slower than economy days.
    pub calendar_sub_date_fract: u16,
    /// `TimerGameEconomy::date_fract`: fractional part of the day.
    pub economy_date_fract: DateFract,
    /// `TimerGameCalendar::month`: current month (0..11).
    pub calendar_month: Month,
    /// `TimerGameEconomy::month`: current month (0..11).
    pub economy_month: Month,
}
static CLOCK: GameState<std::mem::MaybeUninit<ClockState>> =
    GameState::new(std::mem::MaybeUninit::zeroed());

/// The storage C++ placement-constructs and binds its aliases to.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "an export")]
pub extern "C" fn openttd_rust_clock_storage() -> *mut ClockState {
    CLOCK.get().cast()
}

/// One member of [`ClockState`]: a place in the storage, loaded and stored field by field.
#[derive(Clone, Copy)]
struct Member<T>(*mut T);
impl<T: Copy> Member<T> {
    /// A field-sized load.
    #[allow(unsafe_code, reason = "a field-sized load of the clock storage")]
    fn load(self) -> T {
        // SAFETY: The module's contract: the storage is constructed and serialised.
        unsafe { self.0.read() }
    }
    /// A field-sized store.
    #[allow(unsafe_code, reason = "a field-sized store of the clock storage")]
    fn store(self, value: T) {
        // SAFETY: The module's contract: the storage is constructed and serialised.
        unsafe { self.0.write(value) }
    }
}

/// The reader and the writer of one member of [`ClockState`].
macro_rules! clock_member {
    ($member:ident, $set:ident, $ty:ty) => {
        #[doc = concat!("`", stringify!($member), "`, read in place.")]
        pub fn $member() -> $ty {
            Member::<$ty>(
                CLOCK
                    .get()
                    .wrapping_byte_add(std::mem::offset_of!(ClockState, $member))
                    .cast(),
            )
            .load()
        }
        #[doc = concat!("`", stringify!($member), "`, written in place.")]
        pub fn $set(value: $ty) {
            Member::<$ty>(
                CLOCK
                    .get()
                    .wrapping_byte_add(std::mem::offset_of!(ClockState, $member))
                    .cast(),
            )
            .store(value);
        }
    };
}
clock_member!(
    calendar_year,
    set_calendar_year,
    crate::timer_game_calendar::CalendarYear
);
clock_member!(
    calendar_date,
    set_calendar_date,
    crate::timer_game_calendar::CalendarDate
);
clock_member!(
    economy_year,
    set_economy_year,
    crate::timer_game_economy::EconomyYear
);
clock_member!(
    economy_date,
    set_economy_date,
    crate::timer_game_economy::EconomyDate
);
clock_member!(days_since_last_month, set_days_since_last_month, u32);
clock_member!(calendar_date_fract, set_calendar_date_fract, DateFract);
clock_member!(calendar_sub_date_fract, set_calendar_sub_date_fract, u16);
clock_member!(economy_date_fract, set_economy_date_fract, DateFract);
clock_member!(calendar_month, set_calendar_month, Month);
clock_member!(economy_month, set_economy_month, Month);

/// A native `BaseTimer<T>`, named by its address.
#[repr(C)]
pub struct NativeClockTimer {
    _opaque: [u8; 0],
}
/// The native slot a callback stores a script's fatal error into.
#[repr(C)]
pub struct ConsoleException {
    _opaque: [u8; 0],
}

/// The callback of one timer: its `callback` member, called with the timer or table it was
/// registered with. It returns 0 when a native exception stopped it.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Callback {
    /// The callback.
    pub invoke: unsafe extern "C" fn(*const c_void, *mut ConsoleException) -> u8,
    /// Its context.
    pub context: *const c_void,
}
/// What a timer registers beside its period: its callback, and a `TimeoutTimer`'s `fired`.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Binding {
    /// The callback.
    pub callback: Callback,
    /// `TimeoutTimer::fired`, or null for an `IntervalTimer`.
    pub fired: *mut bool,
}
/// One entry of a timer set: the registered timer's live `period` and `binding`.
#[derive(Clone, Copy)]
pub(crate) struct Subscription {
    period: *const TPeriod,
    binding: *const Binding,
}
/// `TimerManager<T>::GetTimers()`'s set, ordered as `base_timer_sorter` orders it: by period,
/// then by the timer's address.
pub(crate) type Registry = BTreeMap<(TPeriod, usize), Subscription>;
/// `TimerManager<TimerGameCalendar>::GetTimers()`.
pub(crate) static CALENDAR: GameState<Registry> = GameState::new(BTreeMap::new());
/// `TimerManager<TimerGameEconomy>::GetTimers()`.
pub(crate) static ECONOMY: GameState<Registry> = GameState::new(BTreeMap::new());

/// `TimerManager<T>::Validate`: whether `period` may register. The native registration asserts
/// the result, where the original's `RegisterTimer` validates under `WITH_ASSERT`.
#[allow(unsafe_code, reason = "reads each registered timer's live period")]
fn validate(registry: &Registry, period: TPeriod) -> bool {
    if period.priority == Priority::NONE {
        return true;
    }

    // Validate we didn't make a developer error and scheduled more than one entry on the same
    // priority/trigger. There can only be one timer on a specific trigger/priority, to ensure we
    // are deterministic.
    for timer in registry.values() {
        // SAFETY: The module's contract: a registered timer's period lives.
        if unsafe { std::ptr::addr_of!((*timer.period).trigger).read() } != period.trigger {
            continue;
        }

        // `assert(timer->period.priority != period.priority)`.
        // SAFETY: As above.
        if unsafe { std::ptr::addr_of!((*timer.period).priority).read() } == period.priority {
            return false;
        }
    }
    true
}

/// `TimerManager<T>::RegisterTimer`: register a timer, inserting it after the native
/// registration validated its period.
fn register_timer(
    registry: &mut Registry,
    timer: *const NativeClockTimer,
    period: *const TPeriod,
    binding: *const Binding,
    current: TPeriod,
) {
    // `#ifdef WITH_ASSERT`: `Validate(timer.period)` runs in the native registration, before
    // this insertion.
    registry
        .entry((current, timer as usize))
        .or_insert(Subscription { period, binding });
}

/// `TimerManager<T>::UnregisterTimer`: unregister a timer.
fn unregister_timer(registry: &mut Registry, timer: *const NativeClockTimer, period: TPeriod) {
    registry.remove(&(period, timer as usize));
}

/// `TimerManager<T>::ChangeRegisteredTimerPeriod`: change the period of a registered timer.
/// `assert_valid` is the native assertion of `RegisterTimer`'s `Validate`.
#[allow(unsafe_code, reason = "writes the timer's live period")]
fn change_registered_timer_period(
    registry: &mut Registry,
    timer: *const NativeClockTimer,
    period: *mut TPeriod,
    binding: *const Binding,
    new_period: TPeriod,
    assert_valid: extern "C" fn(bool),
) {
    // Unregistration and re-registration is necessary because the period is used as the sort key
    // in base_timer_sorter
    // SAFETY: The module's contract: a registered timer's period lives.
    unregister_timer(registry, timer, unsafe { period.read() });
    // SAFETY: As above.
    unsafe { period.write(new_period) };
    assert_valid(validate(registry, new_period));
    register_timer(registry, timer, period, binding, new_period);
}

/// `TimerManager<TimerGameCalendar>::Validate`, returning 1 where the period is valid.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub extern "C" fn openttd_rust_calendar_validate(period: TPeriod) -> u8 {
    // SAFETY: The module's contract: the timer set is serialised.
    u8::from(validate(unsafe { &*CALENDAR.get() }, period))
}
/// `TimerManager<TimerGameCalendar>::RegisterTimer`'s insertion.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub unsafe extern "C" fn openttd_rust_calendar_register(
    timer: *const NativeClockTimer,
    period: *const TPeriod,
    binding: *const Binding,
) {
    // SAFETY: The module's contract: the timer set is serialised and the registering timer's
    // period lives.
    let (registry, current) = unsafe { (&mut *CALENDAR.get(), period.read()) };
    register_timer(registry, timer, period, binding, current);
}
/// `TimerManager<TimerGameCalendar>::UnregisterTimer`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub unsafe extern "C" fn openttd_rust_calendar_unregister(
    timer: *const NativeClockTimer,
    period: TPeriod,
) {
    // SAFETY: The module's contract: the timer set is serialised.
    unregister_timer(unsafe { &mut *CALENDAR.get() }, timer, period);
}
/// `TimerManager<TimerGameCalendar>::ChangeRegisteredTimerPeriod`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub unsafe extern "C" fn openttd_rust_calendar_change(
    timer: *const NativeClockTimer,
    period: *mut TPeriod,
    binding: *const Binding,
    new_period: TPeriod,
    assert_valid: extern "C" fn(bool),
) {
    change_registered_timer_period(
        // SAFETY: The module's contract: the timer set is serialised.
        unsafe { &mut *CALENDAR.get() },
        timer,
        period,
        binding,
        new_period,
        assert_valid,
    );
}

/// `TimerManager<TimerGameEconomy>::Validate`, returning 1 where the period is valid.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub extern "C" fn openttd_rust_economy_validate(period: TPeriod) -> u8 {
    // SAFETY: The module's contract: the timer set is serialised.
    u8::from(validate(unsafe { &*ECONOMY.get() }, period))
}
/// `TimerManager<TimerGameEconomy>::RegisterTimer`'s insertion.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub unsafe extern "C" fn openttd_rust_economy_register(
    timer: *const NativeClockTimer,
    period: *const TPeriod,
    binding: *const Binding,
) {
    // SAFETY: The module's contract: the timer set is serialised and the registering timer's
    // period lives.
    let (registry, current) = unsafe { (&mut *ECONOMY.get(), period.read()) };
    register_timer(registry, timer, period, binding, current);
}
/// `TimerManager<TimerGameEconomy>::UnregisterTimer`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub unsafe extern "C" fn openttd_rust_economy_unregister(
    timer: *const NativeClockTimer,
    period: TPeriod,
) {
    // SAFETY: The module's contract: the timer set is serialised.
    unregister_timer(unsafe { &mut *ECONOMY.get() }, timer, period);
}
/// `TimerManager<TimerGameEconomy>::ChangeRegisteredTimerPeriod`.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "borrows the serialised timer set for the call")]
pub unsafe extern "C" fn openttd_rust_economy_change(
    timer: *const NativeClockTimer,
    period: *mut TPeriod,
    binding: *const Binding,
    new_period: TPeriod,
    assert_valid: extern "C" fn(bool),
) {
    change_registered_timer_period(
        // SAFETY: The module's contract: the timer set is serialised.
        unsafe { &mut *ECONOMY.get() },
        timer,
        period,
        binding,
        new_period,
        assert_valid,
    );
}

/// `IntervalTimer<T>::Elapsed` and `TimeoutTimer<T>::Elapsed` of each timer of `timers`, the
/// copy of the timer set the clock's `Elapsed` makes, in its order. It returns false when a
/// callback stopped on a native exception, which the caller relays.
#[allow(
    unsafe_code,
    reason = "reads each copied timer's live period and binding"
)]
pub(crate) fn dispatch(
    timers: &[Subscription],
    trigger: Trigger,
    exception: *mut ConsoleException,
) -> bool {
    for timer in timers {
        // SAFETY: The module's contract: a copied timer's binding lives through the dispatch.
        let fired = unsafe { std::ptr::addr_of!((*timer.binding).fired).read() };
        // `TimeoutTimer::Elapsed`: `if (this->fired) return;`.
        // SAFETY: As above, for the timer's `fired`.
        if !fired.is_null() && unsafe { fired.read() } {
            continue;
        }

        // SAFETY: As above, for the period.
        if unsafe { std::ptr::addr_of!((*timer.period).trigger).read() } != trigger {
            continue;
        }
        // BaseTimer registers before derived construction binds the callback, so the binding is
        // read at the call.
        // SAFETY: As above.
        let callback = unsafe { std::ptr::addr_of!((*timer.binding).callback).read() };
        // SAFETY: The registration's callback with its context.
        if unsafe { (callback.invoke)(callback.context, exception) } == 0 {
            return false;
        }
        if !fired.is_null() {
            // SAFETY: As above, for the timer's `fired`.
            unsafe { fired.write(true) };
        }
    }
    true
}

/// What both clocks' `Elapsed` and the economy conversions reach: the shared table, the vehicle
/// scheduler's table for `Vehicle::Iterate()`, the live link graphs' table for
/// `LinkGraph::Iterate()`, and the leaves C++ keeps.
#[repr(C)]
pub struct ClockServices {
    /// The live link graphs' table.
    pub graphs: *const crate::linkgraph::live::Services,
    /// The vehicle scheduler's table.
    pub scheduler: *const crate::vehicle::scheduler::SchedulerServices,
    /// The shared table.
    pub shared: *const crate::services::Services,
    /// `TimerGameEconomy::UsingWallclockUnits`.
    pub using_wallclock_units: extern "C" fn(bool) -> bool,
    /// `Vehicle::index` of a shell.
    pub vehicle_id: extern "C" fn(*const c_void) -> u32,
    /// `Vehicle::ShiftDates`.
    pub vehicle_shift_dates: extern "C" fn(crate::vehicle::VehicleRef, i32),
}
#[allow(
    unsafe_code,
    reason = "dereferences the table's process-lifetime links"
)]
impl ClockServices {
    /// The shared table.
    pub(crate) fn shared(&self) -> &crate::services::Services {
        // SAFETY: The link names a process-lifetime table.
        unsafe { &*self.shared }
    }
    /// The vehicle scheduler's table.
    pub(crate) fn scheduler(&self) -> &crate::vehicle::scheduler::SchedulerServices {
        // SAFETY: The link names a process-lifetime table.
        unsafe { &*self.scheduler }
    }
    /// The live link graphs' table.
    pub(crate) fn graphs(&self) -> &crate::linkgraph::live::Services {
        // SAFETY: The link names a process-lifetime table.
        unsafe { &*self.graphs }
    }
}

/// The context of the industries' timers.
#[repr(C)]
pub struct ClockIndustry {
    /// The industry builder.
    pub builder: *mut crate::industry::Builder,
    /// The industry table.
    pub services: *const crate::industry::Services,
}
/// The context of the towns' timers.
#[repr(C)]
pub struct ClockTown {
    /// The town leaves.
    pub leaves: *const crate::town::Leaves,
    /// The shared table.
    pub shared: *const crate::services::Services,
}
/// The context of the companies' timers.
#[repr(C)]
pub struct ClockCompany {
    /// The company table.
    pub services: *const crate::company::Services,
}

/// `_economy_industries_daily` (`industry_cmd.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_industry_daily(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<ClockIndustry>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::industry::economy_industries_daily(c.builder, c.services);
    }
    1
}
/// `_economy_industries_monthly` (`industry_cmd.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_industry_monthly(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<ClockIndustry>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::industry::economy_industries_monthly(c.builder, c.services);
    }
    1
}
/// `_calendar_engines_daily` (`engine.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_engine_daily(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<crate::engine::Services>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::engine::openttd_rust_engine_daily(c);
    }
    1
}
/// `_calendar_engines_monthly` (`engine.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_engine_monthly(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<crate::engine::Services>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::engine::calendar_engines_monthly_loop(c);
    }
    1
}
/// `_economy_stations_monthly` (`station_cmd.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_station_monthly(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<crate::station_service::World>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::station_service::station_monthly_loop(c);
    }
    1
}
/// `_economy_subsidies_monthly` (`subsidy.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_subsidy_monthly(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<crate::subsidy::Services>() };
    let mut cargo = [0; crate::cargo_type::NUM_CARGO as usize];
    // SAFETY: The owner's entry, on the table its registration names.
    unsafe {
        crate::subsidy::openttd_rust_subsidy_monthly(
            c,
            crate::subsidy::Cargo {
                data: cargo.as_mut_ptr(),
            },
        );
    }
    1
}
/// `_economy_towns_monthly` (`town_cmd.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_town_monthly(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<ClockTown>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::town::openttd_rust_town_monthly_all(c.leaves, c.shared, economy_month());
    }
    1
}
/// `_economy_towns_yearly` (`town_cmd.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_town_yearly(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<ClockTown>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::town::house::openttd_rust_house_age_all(c.leaves, c.shared);
    }
    1
}
/// `_economy_disaster_daily` (`disaster_vehicle.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_disaster_daily(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<crate::disaster::Services>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::disaster::economy_disaster_daily(c);
    }
    1
}
/// `_economy_companies_monthly` (`economy.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_economy_month(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<ClockCompany>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::company::economy_companies_monthly(&*c.services);
    }
    1
}
/// `_calendar_inflation_monthly` (`economy.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_economy_calendar_month(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<ClockCompany>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::company::calendar_inflation_monthly(&*c.services);
    }
    1
}
/// `_economy_companies_yearly` (`company_cmd.cpp`), on its registered context.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "the registered context and the owner's entry")]
pub unsafe extern "C" fn openttd_rust_clock_company_yearly(
    context: *const c_void,
    _: *mut ConsoleException,
) -> u8 {
    // SAFETY: The module's contract: the context is the registration's table.
    let c = unsafe { &*context.cast::<ClockCompany>() };
    // SAFETY: The owner's entry, on the tables its registration names.
    unsafe {
        crate::company::economy_companies_yearly(&*c.services);
    }
    1
}

crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDClockIndustry" ["clocks"] => ClockIndustry { builder, services };
    "OpenTTDClockTown" ["clocks"] => ClockTown { leaves, shared };
    "OpenTTDClockCompany" ["clocks"] => ClockCompany { services };
    "OpenTTDClockState" ["clocks"] => ClockState { calendar_year, calendar_date, economy_year, economy_date, days_since_last_month, calendar_date_fract, calendar_sub_date_fract, economy_date_fract, calendar_month, economy_month };
    "OpenTTDClockPeriod" ["clocks"] => TPeriod { trigger, priority };
    "OpenTTDEconomyClockPeriod" ["clocks"] => TPeriod { trigger, priority };
    "RustClockCallback" ["clocks"] => Callback { invoke, context };
    "RustClockBinding" ["clocks"] => Binding { callback, fired };
    "OpenTTDClockServices" ["clocks"] => ClockServices { graphs, scheduler, shared, using_wallclock_units, vehicle_id, vehicle_shift_dates };
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A timer set of the given periods, each registered at its own address.
    fn registry(periods: &[TPeriod]) -> Registry {
        let binding = Binding {
            callback: Callback {
                invoke: never,
                context: std::ptr::null(),
            },
            fired: std::ptr::null_mut(),
        };
        let binding: &'static Binding = Box::leak(Box::new(binding));
        let mut registry = Registry::new();
        for (timer, period) in periods.iter().enumerate() {
            let period: &'static TPeriod = Box::leak(Box::new(*period));
            register_timer(
                &mut registry,
                std::ptr::without_provenance(timer + 1),
                period,
                binding,
                *period,
            );
        }
        registry
    }
    extern "C" fn never(_: *const c_void, _: *mut ConsoleException) -> u8 {
        unreachable!("validation calls no callback")
    }
    const fn period(trigger: Trigger, priority: Priority) -> TPeriod {
        TPeriod { trigger, priority }
    }

    /// `TimerManager<T>::Validate` accepts a second `Priority::NONE` timer on one trigger and a
    /// second timer of one priority on another trigger, which the native clock probe never
    /// registers; the probe's duplicate-priority case observes the rejection, which this test
    /// repeats on a local timer set.
    #[test]
    fn validate_accepts_none_and_other_triggers_and_rejects_a_repeat() {
        let timers = registry(&[
            period(Trigger::DAY, Priority::NONE),
            period(Trigger::DAY, Priority::COMPANY),
            period(Trigger::MONTH, Priority::DISASTER),
        ]);
        assert!(validate(&timers, period(Trigger::DAY, Priority::NONE)));
        assert!(validate(&timers, period(Trigger::DAY, Priority::ENGINE)));
        assert!(validate(&timers, period(Trigger::MONTH, Priority::COMPANY)));
        assert!(validate(&timers, period(Trigger::YEAR, Priority::DISASTER)));
        assert!(!validate(&timers, period(Trigger::DAY, Priority::COMPANY)));
        assert!(!validate(
            &timers,
            period(Trigger::MONTH, Priority::DISASTER)
        ));
    }
}
