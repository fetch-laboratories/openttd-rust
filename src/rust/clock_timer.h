/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file clock_timer.h The binding of each clock's timers, and the calendar's and economy's registration. */
#ifndef RUST_CLOCK_TIMER_H
#define RUST_CLOCK_TIMER_H
#include <exception>
class TimerGameCalendar;
class TimerGameEconomy;
class TimerGameRealtime;
template <typename T> class BaseTimer;
template <typename T> class IntervalTimer;
template <typename T> class TimeoutTimer;
template <typename T> inline constexpr bool IsRustGameClock = std::is_same_v<T, TimerGameCalendar> || std::is_same_v<T, TimerGameEconomy>;
struct RustClockCallback {
	uint8_t (*invoke)(const void *, void *) noexcept;
	const void *context;
};
struct RustClockBinding {
	RustClockCallback callback{};
	bool *fired = nullptr;
};
/** What a timer of a clock that counts elapsed time binds: its callback, called with the timer and the count of an interval, which returns 0 with an exception in the slot; and a timeout's fired. */
struct RustTimerBinding {
	uint8_t (*invoke)(const void *timer, uint32_t count, void *exception) noexcept;
	bool *fired;
};
/** Run a timer's callback, whose exception Rust relays to the caller of Elapsed. The timers of windows have no slot for one: it ends the game. */
template <typename F> inline uint8_t RustTimerCallback(void *exception, F &&callback) noexcept
{
	if (exception == nullptr) {
		callback();
		return 1;
	}
	try {
		callback();
		return 1;
	} catch (...) {
		*static_cast<std::exception_ptr *>(exception) = std::current_exception();
		return 0;
	}
}
void RustClockRegister(BaseTimer<TimerGameCalendar> &timer) noexcept;
void RustClockRegister(BaseTimer<TimerGameEconomy> &timer) noexcept;
void RustClockUnregister(BaseTimer<TimerGameCalendar> &timer) noexcept;
void RustClockUnregister(BaseTimer<TimerGameEconomy> &timer) noexcept;
void RustClockBind(BaseTimer<TimerGameCalendar> &timer, RustClockCallback callback, bool *fired) noexcept;
void RustClockBind(BaseTimer<TimerGameEconomy> &timer, RustClockCallback callback, bool *fired) noexcept;
#endif
