/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
#ifndef SIMULATION_CLOCK_DATE_FIXTURE_HPP
#define SIMULATION_CLOCK_DATE_FIXTURE_HPP
#include "timer/timer_game_calendar.h"
#ifdef WITH_RUST
#include "rust/clock_ffi.h"
#endif
inline TimerGameCalendar::YearMonthDay FixtureCalendarDateToYMD(TimerGameCalendar::Date date)
{
#ifdef WITH_RUST
	auto ymd = openttd_rust_calendar_date_to_ymd(date.base());
	return {TimerGameCalendar::Year{ymd.year}, ymd.month, ymd.day};
#else
	return TimerGameCalendar::ConvertDateToYMD(date);
#endif
}
inline TimerGameCalendar::Date FixtureCalendarYmdToDate(TimerGameCalendar::Year year, TimerGameCalendar::Month month, TimerGameCalendar::Day day)
{
#ifdef WITH_RUST
	return TimerGameCalendar::Date{openttd_rust_calendar_ymd_to_date(year.base(), month, day)};
#else
	return TimerGameCalendar::ConvertYMDToDate(year, month, day);
#endif
}
#endif
