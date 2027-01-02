/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
#ifndef SIMULATION_CLOCK_FIXTURE_HPP
#define SIMULATION_CLOCK_FIXTURE_HPP
#include "clock-date-fixture.hpp"
#ifdef WITH_RUST
#include "rust/clock_ffi.h"
#include "rust/debug_ffi.h"
#include "session-fixture.hpp"
extern "C" OpenTTDDebugPrint *openttd_test_debug_print_exchange(OpenTTDDebugPrint *print);
struct ClockFixture : SessionFixture {
	std::exception_ptr exception;
	uint checks = 0;
	bool advanced = false;
	/* The clocks run with the caller's units and calendar speed. */
	ClockFixture()
	{
		_settings_game.economy.minutes_per_calendar_year = this->saved_economy.minutes_per_calendar_year;
		_settings_game.economy.timekeeping_units = this->saved_economy.timekeeping_units;
	}
	OpenTTDDebugPrint *print = nullptr;
	/* The stop drops StateGameLoop's company backup, which prints a line that the reference's
	 * bare Elapsed has no counterpart of. Nothing else runs before the loop returns. */
	bool Stop() noexcept
	{
		print = openttd_test_debug_print_exchange([](OpenTTDByteSpan, int, OpenTTDByteSpan) noexcept {});
		return true;
	}
	static ClockFixture &Current() { return *static_cast<ClockFixture *>(active); }
};
#endif
/* Stop the production session immediately after its clocks. Its vehicle-table
 * observation exposes the calendar's return without a fixture-only export. */
template <typename Clock> static bool FixtureClockElapsed()
{
#ifdef WITH_RUST
	ClockFixture fixture;
	fixture.clock = GetRustClockServices();
	fixture.skip_animation = true;
	fixture.services.console_exception = [](OpenTTDSessionFrame *) noexcept {
		ClockFixture::Current().EndAnimation();
		return reinterpret_cast<OpenTTDConsoleException *>(&ClockFixture::Current().exception);
	};
	fixture.services.failed = [](OpenTTDSessionFrame *) noexcept {
		auto &current = ClockFixture::Current();
		if (current.exception || current.checks++ != 0) return current.Stop();
		// Calendar-only probes freeze the following economy step at its native
		// menu gate; all calendar callbacks have already returned here.
		if constexpr (std::is_same_v<Clock, TimerGameCalendar>) _game_mode = GM_MENU;
		return false;
	};
	fixture.services.vehicle_calendar_tables = []() noexcept {
		auto &current = ClockFixture::Current();
		current.advanced = true;
		return current.tables;
	};
	if constexpr (std::is_same_v<Clock, TimerGameEconomy>) {
		_settings_game.economy.minutes_per_calendar_year = CalendarTime::FROZEN_MINUTES_PER_YEAR;
		fixture.clock.shared = &fixture.shared;
	}
	const auto saved_mode = _game_mode;
	const auto saved_pause = _pause_mode;
	if (_game_mode == GM_EDITOR) _game_mode = GM_NORMAL;
	_pause_mode = {};
	fixture.BeginAnimation();
	openttd_rust_session_state_loop_abi(&fixture.services, nullptr);
	if (fixture.print != nullptr) openttd_test_debug_print_exchange(fixture.print);
	// The intentional phase stop leaves storage entered, just like a real
	// exception. Restore the fixture scope before relaying an exception.
	openttd_rust_storage_switch_mode(PSM_LEAVE_GAMELOOP, true);
	_game_mode = saved_mode;
	_pause_mode = saved_pause;
	if (fixture.exception) std::rethrow_exception(fixture.exception);
	if constexpr (std::is_same_v<Clock, TimerGameCalendar>) return fixture.advanced;
	else return saved_mode != GM_MENU;
#else
	return TimerManager<Clock>::Elapsed(1);
#endif
}
inline void FixtureCalendarSetDate(TimerGameCalendar::Date date, TimerGameCalendar::DateFract fract)
{
#ifdef WITH_RUST
	openttd_rust_calendar_set_date(date.base(), fract);
#else
	TimerGameCalendar::SetDate(date, fract);
#endif
}
inline void FixtureEconomySetDate(TimerGameEconomy::Date date, TimerGameEconomy::DateFract fract)
{
#ifdef WITH_RUST
	openttd_rust_economy_set_date(date.base(), fract);
#else
	TimerGameEconomy::SetDate(date, fract);
#endif
}
inline TimerGameEconomy::YearMonthDay FixtureEconomyDateToYMD(TimerGameEconomy::Date date)
{
#ifdef WITH_RUST
	auto ymd = openttd_rust_economy_date_to_ymd(date.base());
	return {TimerGameEconomy::Year{ymd.year}, ymd.month, ymd.day};
#else
	return TimerGameEconomy::ConvertDateToYMD(date);
#endif
}
inline TimerGameEconomy::Date FixtureEconomyYmdToDate(TimerGameEconomy::Year year, TimerGameEconomy::Month month, TimerGameEconomy::Day day)
{
#ifdef WITH_RUST
	return TimerGameEconomy::Date{openttd_rust_economy_ymd_to_date(year.base(), month, day)};
#else
	return TimerGameEconomy::ConvertYMDToDate(year, month, day);
#endif
}
#endif
