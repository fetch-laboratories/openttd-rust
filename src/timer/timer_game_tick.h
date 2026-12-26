/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file timer_game_tick.h Definition of the tick-based game-timer */

#ifndef TIMER_GAME_TICK_H
#define TIMER_GAME_TICK_H

#include "../gfx_type.h"
#include "../rust/clock_timer.h"

#include <chrono>

extern "C" uint64_t _rust_tick_counter; ///< #TimerGameTick::counter, Rust's static (timer_game_tick.rs).

/**
 * Timer that represents the game-ticks. It will pause when the game is paused.
 *
 * @note Callbacks are executed in the game-thread.
 */
class TimerGameTick {
public:
	using Ticks = int32_t; ///< The type to store ticks in
	using TickCounter = uint64_t; ///< The type that the tick counter is stored in

	enum Priority : uint8_t {
		NONE, ///< These timers can be executed in any order; the order is not relevant.

		/* For all other priorities, the order is important.
		 * For safety, you can only setup a single timer on a single priority. */
		COMPETITOR_TIMEOUT,
	};

	struct TPeriod {
		Priority priority;
		uint value;

		TPeriod(Priority priority, uint value) : priority(priority), value(value)
		{}

		bool operator < (const TPeriod &other) const
		{
			/* Sort by priority before value, such that changes in value for priorities other than NONE do not change the container order */
			if (this->priority != other.priority) return this->priority < other.priority;
			return this->value < other.value;
		}

		bool operator == (const TPeriod &other) const
		{
			return this->priority == other.priority && this->value == other.value;
		}
	};

	using TElapsed = uint;
	struct TStorage {
		uint elapsed;
	};

	static inline TickCounter &counter = _rust_tick_counter; ///< Monotonic counter, in ticks, since start of game.

	static void Register(const void *timer, const TPeriod &period, TStorage &storage, const RustTimerBinding &binding) noexcept;
	static void Unregister(const void *timer, const TPeriod &period) noexcept;
};

using OpenTTDTickPeriod = TimerGameTick::TPeriod;
extern "C" {
void openttd_rust_tick_register(const void *timer, const OpenTTDTickPeriod *period, uint32_t *elapsed, const RustTimerBinding *binding) noexcept;
void openttd_rust_tick_unregister(const void *timer, const OpenTTDTickPeriod *period) noexcept;
}
inline void TimerGameTick::Register(const void *timer, const TPeriod &period, TStorage &storage, const RustTimerBinding &binding) noexcept { openttd_rust_tick_register(timer, &period, &storage.elapsed, &binding); }
inline void TimerGameTick::Unregister(const void *timer, const TPeriod &period) noexcept { openttd_rust_tick_unregister(timer, &period); }

/**
 * Storage class for Ticks constants.
 */
class Ticks {
public:
	static constexpr TimerGameTick::Ticks INVALID_TICKS = -1; ///< Representation of an invalid number of ticks.

	/**
	 * 1 day is 74 ticks; TimerGameCalendar::date_fract used to be uint16_t and incremented by 885. On an overflow the new day begun and 65535 / 885 = 74.
	 * 1 tick is approximately 27 ms.
	 * 1 day is thus about 2 seconds (74 * 27 = 1998) on a machine that can run OpenTTD normally
	 */
	static constexpr TimerGameTick::Ticks DAY_TICKS = 74; ///< ticks per day
	static constexpr TimerGameTick::Ticks TICKS_PER_SECOND = 1000 / MILLISECONDS_PER_TICK; ///< Estimation of how many ticks fit in a single second.

	static constexpr TimerGameTick::Ticks STATION_RATING_TICKS = 185; ///< Cycle duration for updating station rating.
};

#endif /* TIMER_GAME_TICK_H */
