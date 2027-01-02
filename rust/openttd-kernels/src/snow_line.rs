/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Snowline functions and data structures (`SnowLineGroup` of `landscape.cpp` and
//! `landscape.h`).
//!
//! `_snow_line` is a process-wide static, serialised by the game-state mutex like every
//! other entry. No borrow of it crosses a call.

use crate::game_state::GameState;
use crate::settings_type::settings_game;

/// Number of months in the snow line table.
pub(crate) const SNOW_LINE_MONTHS: usize = 12;
/// Number of days in each month in the snow line table.
pub(crate) const SNOW_LINE_DAYS: usize = 32;

/// Structure describing the height of the snow line each day of the year.
pub(crate) struct SnowLine {
    /// Height of the snow line each day of the year.
    pub(crate) table: [[u8; SNOW_LINE_DAYS]; SNOW_LINE_MONTHS],
    /// Highest snow line of the year.
    pub(crate) highest_value: u8,
    /// Lowest snow line of the year.
    pub(crate) lowest_value: u8,
}

impl SnowLine {
    /// Default-initialised `SnowLine` matching `landscape.h`.
    pub(crate) const fn new() -> Self {
        Self {
            table: [[0; SNOW_LINE_DAYS]; SNOW_LINE_MONTHS],
            highest_value: 0,
            lowest_value: u8::MAX,
        }
    }
}

/// `_snow_line`: description of the snow line throughout the year.
///
/// If it is `None`, a static snowline height is used, as set by
/// `_settings_game.game_creation.snow_line_height`. Otherwise it holds a table loaded
/// from a newGRF file that describes the variable snowline.
static SNOW_LINE: GameState<Option<SnowLine>> = GameState::new(None);

/// `IsSnowLineSet`: has a snow line table already been loaded.
#[expect(unsafe_code, reason = "reads the module's serialized static")]
pub(crate) fn is_snow_line_set() -> bool {
    // SAFETY: The module's contract: the game-state mutex serialises the static.
    unsafe { (*SNOW_LINE.get()).is_some() }
}

/// `SetSnowLine`: set a variable snow line, as loaded from a newgrf file.
#[expect(unsafe_code, reason = "writes the module's serialized static")]
pub(crate) fn set_snow_line(snow_line: Option<SnowLine>) {
    // SAFETY: The module's contract: no borrow of `_snow_line` is live.
    unsafe { *SNOW_LINE.get() = snow_line };
}

/// `GetSnowLine`: get the current snow line, either variable or static.
#[must_use]
#[expect(unsafe_code, reason = "reads the live variable snow line")]
pub fn get_snow_line() -> u8 {
    if !is_snow_line_set() {
        return settings_game().game_creation.snow_line_height.get();
    }

    let ymd =
        crate::timer_game_calendar::convert_date_to_ymd(crate::timer_game_common::calendar_date());
    // SAFETY: The module's contract; `is_snow_line_set()` just checked it is `Some`.
    match unsafe { &*SNOW_LINE.get() } {
        Some(snow_line) => snow_line.table[usize::from(ymd.month)][usize::from(ymd.day)],
        None => settings_game().game_creation.snow_line_height.get(),
    }
}

/// `HighestSnowLine`: get the highest possible snow line height, either variable or static.
#[expect(unsafe_code, reason = "reads the live variable snow line")]
pub(crate) fn highest_snow_line() -> u8 {
    // SAFETY: The module's contract; the borrow ends before any fallback read.
    unsafe { &*SNOW_LINE.get() }.as_ref().map_or_else(
        || settings_game().game_creation.snow_line_height.get(),
        |snow_line| snow_line.highest_value,
    )
}

/// `LowestSnowLine`: get the lowest possible snow line height, either variable or static.
#[must_use]
#[expect(unsafe_code, reason = "reads the live variable snow line")]
pub fn lowest_snow_line() -> u8 {
    // SAFETY: As `highest_snow_line`.
    unsafe { &*SNOW_LINE.get() }.as_ref().map_or_else(
        || settings_game().game_creation.snow_line_height.get(),
        |snow_line| snow_line.lowest_value,
    )
}

/// `ClearSnowLine`: clear the variable snow line table.
pub(crate) fn clear_snow_line() {
    set_snow_line(None);
}

/// Export of `IsSnowLineSet` for its C++ facade.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snow_line_is_set_abi() -> u8 {
    u8::from(is_snow_line_set())
}

/// Export of `GetSnowLine` for its C++ facade.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snow_line_get() -> u8 {
    get_snow_line()
}

/// Export of `LowestSnowLine` for its C++ facade.
#[expect(unsafe_code, reason = "exports the shim under its C name")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snow_line_lowest() -> u8 {
    lowest_snow_line()
}

#[cfg(test)]
mod tests {
    use super::{
        SnowLine, clear_snow_line, get_snow_line, highest_snow_line, is_snow_line_set,
        lowest_snow_line, set_snow_line,
    };
    use crate::settings_type::settings_game;
    use crate::timer_game_calendar::{CalendarYear, convert_date_to_ymd, convert_ymd_to_date};
    use crate::timer_game_common::set_calendar_date;

    fn lines() -> (bool, u8, u8, u8) {
        (
            is_snow_line_set(),
            get_snow_line(),
            highest_snow_line(),
            lowest_snow_line(),
        )
    }

    /// Without a table all three snow lines are the setting's height, on any date. With one,
    /// which another thread may have installed, the line is the entry of the date's month and
    /// day through leap and common years, and the highest and lowest are the table's own
    /// values, whatever its entries.
    #[test]
    fn the_snow_line_follows_the_date_through_its_table() {
        crate::services_assert::isolate_test!(isolate_test_record);
        let height = &settings_game().game_creation.snow_line_height;
        let day = |year, month, day| convert_ymd_to_date(CalendarYear::from_base(year), month, day);
        for value in [0, 255, 19] {
            height.set(value);
            assert_eq!(lines(), (false, value, value, value));
        }

        let entry = |month: usize, day: usize| u8::try_from((month * 37 + day * 11) % 256).unwrap();
        let mut table = SnowLine {
            table: [[0; super::SNOW_LINE_DAYS]; super::SNOW_LINE_MONTHS],
            highest_value: 3,
            lowest_value: 249,
        };
        for (month, days) in table.table.iter_mut().enumerate() {
            for (day, value) in days.iter_mut().enumerate() {
                *value = entry(month, day);
            }
        }
        std::thread::scope(|scope| {
            scope.spawn(move || set_snow_line(Some(table)));
        });
        let mut days = 0;
        for year in [1999, 2000, 2001, 2100] {
            let (first, end) = (day(year, 0, 1), day(year + 1, 0, 1));
            let mut date = first;
            while date < end {
                set_calendar_date(date);
                let ymd = convert_date_to_ymd(date);
                let value = entry(usize::from(ymd.month), usize::from(ymd.day));
                assert_eq!(lines(), (true, value, 3, 249));
                date = date + 1;
                days += 1;
            }
        }
        assert_eq!(days, 365 * 4 + 1);

        let mut table = SnowLine::new();
        table.table[0][1] = 255;
        set_calendar_date(day(2000, 0, 1));
        set_snow_line(Some(table));
        assert_eq!(lines(), (true, 255, 0, 255));
        for _ in 0..2 {
            clear_snow_line();
            assert_eq!(lines(), (false, 19, 19, 19));
        }
    }
}
