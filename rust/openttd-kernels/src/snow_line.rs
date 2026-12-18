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
//! other entry. The record it holds is a live C++ allocation, made by the `NewGRF`
//! snow-line property, from `set_snow_line` until `Support::destroy` deletes it on the
//! next replacement or clear. It is read by field-sized loads only, and no reference to it
//! is formed, so none spans that deletion.

use crate::game_state::GameState;
use crate::services::Services;
use std::ptr;

/// Number of months in the snow line table.
pub(crate) const SNOW_LINE_MONTHS: usize = 12;
/// Number of days in each month in the snow line table.
pub(crate) const SNOW_LINE_DAYS: usize = 32;

/// Structure describing the height of the snow line each day of the year.
#[repr(C)]
pub struct SnowLine {
    /// Height of the snow line each day of the year.
    pub table: [[u8; SNOW_LINE_DAYS]; SNOW_LINE_MONTHS],
    /// Highest snow line of the year.
    pub highest_value: u8,
    /// Lowest snow line of the year.
    pub lowest_value: u8,
}

/// The C++ leaves that allocate a record for the snow-line property, as the original's
/// `std::make_unique<SnowLine>()` does, and delete a record `SetSnowLine` released, as its
/// `std::unique_ptr` does.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Support {
    /// `new SnowLine()`: a value-initialised record.
    pub create: extern "C" fn() -> *mut SnowLine,
    /// `delete` of a record the snow-line property allocated.
    pub destroy: unsafe extern "C" fn(*mut SnowLine),
}

/// `_snow_line`: description of the snow line throughout the year.
///
/// If it is null, a static snowline height is used, as set by
/// `_settings_game.game_creation.snow_line_height`. Otherwise it points to a table loaded
/// from a newGRF file that describes the variable snowline.
static SNOW_LINE: GameState<*mut SnowLine> = GameState::new(ptr::null_mut());

/// The record `_snow_line` holds, loaded at the observation point.
#[allow(unsafe_code)]
fn snow_line() -> *mut SnowLine {
    // SAFETY: The module's contract: the game-state mutex serialises the static.
    unsafe { SNOW_LINE.get().read() }
}

/// `IsSnowLineSet`: has a snow line table already been loaded.
pub(crate) fn is_snow_line_set() -> bool {
    !snow_line().is_null()
}

/// `SetSnowLine`: set a variable snow line, as loaded from a newgrf file. The record
/// replaced, if any, is deleted after the new one is stored.
///
/// # Safety
/// `snow_line` is null or a C++ allocation that `support.destroy` deletes, whose ownership
/// passes to `_snow_line`.
#[allow(unsafe_code)]
pub(crate) unsafe fn set_snow_line(support: &Support, snow_line: *mut SnowLine) {
    // SAFETY: The module's contract; the caller passes ownership of the record.
    let old = unsafe { ptr::replace(SNOW_LINE.get(), snow_line) };
    if !old.is_null() {
        // SAFETY: `old` is the allocation `_snow_line` owned, and nothing reads it again.
        unsafe { (support.destroy)(old) };
    }
}

/// `GetSnowLine`: get the current snow line, either variable or static.
#[allow(unsafe_code)]
pub(crate) fn get_snow_line(s: &Services) -> u8 {
    let snow_line = snow_line();
    if snow_line.is_null() {
        return s.settings().snow_line_height();
    }

    let ymd =
        crate::timer_game_calendar::convert_date_to_ymd(crate::timer_game_common::calendar_date());
    // SAFETY: The module's contract: a non-null record is live until it is replaced.
    unsafe {
        ptr::addr_of!((*snow_line).table[usize::from(ymd.month)][usize::from(ymd.day)]).read()
    }
}

/// `HighestSnowLine`: get the highest possible snow line height, either variable or static.
#[allow(unsafe_code)]
pub(crate) fn highest_snow_line(s: &Services) -> u8 {
    let snow_line = snow_line();
    if snow_line.is_null() {
        s.settings().snow_line_height()
    } else {
        // SAFETY: As `get_snow_line`.
        unsafe { ptr::addr_of!((*snow_line).highest_value).read() }
    }
}

/// `LowestSnowLine`: get the lowest possible snow line height, either variable or static.
#[allow(unsafe_code)]
pub(crate) fn lowest_snow_line(s: &Services) -> u8 {
    let snow_line = snow_line();
    if snow_line.is_null() {
        s.settings().snow_line_height()
    } else {
        // SAFETY: As `get_snow_line`.
        unsafe { ptr::addr_of!((*snow_line).lowest_value).read() }
    }
}

/// `ClearSnowLine`: clear the variable snow line table and free the memory.
#[allow(unsafe_code)]
pub(crate) fn clear_snow_line(s: &Services) {
    // SAFETY: Null passes no ownership.
    unsafe { set_snow_line(&s.snow_line_support, ptr::null_mut()) };
}

/// Export of `IsSnowLineSet` for its C++ facade.
#[allow(unsafe_code)] // Only the exported symbol attribute.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snow_line_is_set_abi() -> u8 {
    u8::from(is_snow_line_set())
}

/// Export of `SetSnowLine` for its C++ facade, which releases the `std::unique_ptr`.
///
/// # Safety
/// As `set_snow_line`.
#[allow(unsafe_code)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_snow_line_set(support: &Support, snow_line: *mut SnowLine) {
    // SAFETY: The caller's contract is `set_snow_line`'s.
    unsafe { set_snow_line(support, snow_line) };
}

/// Export of `ClearSnowLine` for its C++ facade.
#[allow(unsafe_code)] // Only the exported symbol attribute.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snow_line_clear(s: &Services) {
    clear_snow_line(s);
}

/// Export of `GetSnowLine` for its C++ facade.
#[allow(unsafe_code)] // Only the exported symbol attribute.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snow_line_get(s: &Services) -> u8 {
    get_snow_line(s)
}

/// Export of `LowestSnowLine` for its C++ facade.
#[allow(unsafe_code)] // Only the exported symbol attribute.
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_snow_line_lowest(s: &Services) -> u8 {
    lowest_snow_line(s)
}

crate::abi::layouts! {
    fn abi_layout;
    "SnowLine" ["landscape"] => SnowLine { table, highest_value, lowest_value };
    "OpenTTDSnowLineSupport" ["landscape"] => Support { create, destroy };
}
