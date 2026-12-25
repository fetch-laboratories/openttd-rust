/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file timer_window.h Definition of the Window system */

#ifndef TIMER_WINDOW_H
#define TIMER_WINDOW_H

#include <chrono>
#include "../rust/clock_timer.h"

/**
 * Timer that represents the real time, usable for the Window system.
 *
 * This can be used to create intervals based on milliseconds, seconds, etc.
 * Mostly used for animation, scrolling, etc.
 *
 * Please be mindful that the order in which timers are called is not guaranteed.
 *
 * @note The lowest possible interval is 1ms.
 * @note These timers can only be used in the Window system.
 */
class TimerWindow {
public:
	using TPeriod = std::chrono::milliseconds;
	using TElapsed = std::chrono::milliseconds;
	struct TStorage {
		std::chrono::milliseconds elapsed;
	};

	static void Register(const void *timer, const TPeriod &period, TStorage &storage, const RustTimerBinding &binding) noexcept;
	static void Unregister(const void *timer, const TPeriod &period) noexcept;
};

/* A duration of milliseconds crosses to Rust as its int64_t count. */
static_assert(std::is_same_v<std::chrono::milliseconds::rep, int64_t> && sizeof(std::chrono::milliseconds) == sizeof(int64_t) && alignof(std::chrono::milliseconds) == alignof(int64_t));
extern "C" {
uint8_t openttd_rust_window_elapsed(int64_t delta, void *exception) noexcept;
void openttd_rust_window_register(const void *timer, const std::chrono::milliseconds *period, std::chrono::milliseconds *elapsed, const RustTimerBinding *binding) noexcept;
void openttd_rust_window_unregister(const void *timer, const std::chrono::milliseconds *period) noexcept;
}
inline void TimerWindow::Register(const void *timer, const TPeriod &period, TStorage &storage, const RustTimerBinding &binding) noexcept { openttd_rust_window_register(timer, &period, &storage.elapsed, &binding); }
inline void TimerWindow::Unregister(const void *timer, const TPeriod &period) noexcept { openttd_rust_window_unregister(timer, &period); }

/** Interval used by blinking interface elements. */
static constexpr std::chrono::milliseconds TIMER_BLINK_INTERVAL{450};

#endif /* TIMER_WINDOW_H */
