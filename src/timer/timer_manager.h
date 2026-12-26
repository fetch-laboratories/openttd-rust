/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file timer_manager.h Definition of the TimerManager */
/** @note don't include this file; include "timer.h". */

#ifndef TIMER_MANAGER_H
#define TIMER_MANAGER_H

template <typename TTimerType>
class BaseTimer;
#include "../rust/clock_timer.h"

/**
 * The TimerManager manages a single Timer-type.
 *
 * It allows for automatic registration and unregistration of timers like Interval and OneShot.
 *
 * Rust holds the timers of each Timer-type and calls them (timer_manager.rs and each Timer-type's module).
 */
template <typename TTimerType>
class TimerManager {
public:
	using TPeriod = typename TTimerType::TPeriod;
	using TElapsed = typename TTimerType::TElapsed;

	/* Avoid copying this object; it is a singleton object. */
	TimerManager(TimerManager const &) = delete;
	TimerManager &operator=(TimerManager const &) = delete;

	/**
	 * Register a timer.
	 *
	 * @param timer The timer to register.
	 */
	static void RegisterTimer(BaseTimer<TTimerType> &timer)
	{
		if constexpr (IsRustGameClock<TTimerType>) {
			RustClockRegister(timer);
		} else {
			TTimerType::Register(&timer, timer.period, timer.storage, timer.clock_binding);
		}
	}

	/**
	 * Unregister a timer.
	 *
	 * @param timer The timer to unregister.
	 */
	static void UnregisterTimer(BaseTimer<TTimerType> &timer)
	{
		if constexpr (IsRustGameClock<TTimerType>) {
			RustClockUnregister(timer);
		} else {
			TTimerType::Unregister(&timer, timer.period);
		}
	}

	/**
	 * Change the period of a registered timer.
	 *
	 * @param timer The timer to change the period of.
	 * @param new_period The new period value.
	 */
	static void ChangeRegisteredTimerPeriod(BaseTimer<TTimerType> &timer, TPeriod new_period)
	{
		/* Unregistration and re-registration is necessary because the period is used as the sort key of Rust's timer set. */
		UnregisterTimer(timer);
		timer.period = new_period;
		RegisterTimer(timer);
	}

	/**
	 * Called when time for this timer elapsed. Only TimerWindow's has a caller in C++ and is defined.
	 *
	 * @param value The amount of time that has elapsed.
	 * @return True iff time has progressed.
	 */
	static bool Elapsed(TElapsed value);
};

#endif /* TIMER_MANAGER_H */
