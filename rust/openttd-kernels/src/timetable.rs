/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `timetable.h` definitions.

use crate::timer_game_economy::EconomyYear;

/// The maximum start date offset, in economy years.
pub const MAX_TIMETABLE_START_YEARS: EconomyYear = EconomyYear::from_base(15);

/// `TimetableMode`: time units for displaying and editing timetables, retaining every underlying
/// `u8` value.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct TimetableMode(u8);
crate::enum_type::impl_underlying!(TimetableMode, u8);

impl TimetableMode {
    /// Display timetable times in economy days.
    pub const Days: Self = Self(0);
    /// Display timetable times in real-time seconds.
    pub const Seconds: Self = Self(1);
    /// Display timetable times in game ticks.
    pub const Ticks: Self = Self(2);
}
