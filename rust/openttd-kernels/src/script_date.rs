/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types from `script/api/script_date.hpp`.

/// `ScriptDate::Date`: date data type is an integer value. Use `ScriptDate::GetDate` to
/// compose valid date values for a known year, month and day.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date(i32);
crate::enum_type::impl_underlying!(Date, i32);
impl Date {
    /// A value representing an invalid date.
    pub const DATE_INVALID: Self =
        Self(crate::timer_game_economy::EconomyTime::INVALID_DATE.base());
}
