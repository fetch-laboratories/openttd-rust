/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file clock-step.hpp The monotonic clock of both builds, which a console step moves on. */
#ifndef CLOCK_STEP_HPP
#define CLOCK_STEP_HPP

#include "network/network_func.h"
#include "3rdparty/fmt/format.h"
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstdio>
#include <time.h>

/* An adapter that includes this wraps console_adapter.CLOCK_STEP. Rust reads the clock by the
 * first symbol, C++ by the second, whose library calls the system by itself. */
static std::atomic<int64_t> _clock_offset = 0; ///< Seconds that the clock is ahead of the system's.

extern "C" int __real_clock_gettime(clockid_t, timespec *);
extern "C" int __wrap_clock_gettime(clockid_t clock, timespec *time)
{
	int result = __real_clock_gettime(clock, time);
	if (result == 0 && clock == CLOCK_MONOTONIC) time->tv_sec += _clock_offset;
	return result;
}

extern "C" std::chrono::steady_clock::time_point __real__ZNSt6chrono3_V212steady_clock3nowEv() noexcept;
extern "C" std::chrono::steady_clock::time_point __wrap__ZNSt6chrono3_V212steady_clock3nowEv() noexcept
{
	return __real__ZNSt6chrono3_V212steady_clock3nowEv() + std::chrono::seconds(_clock_offset);
}

/** Move the clock on, and let the network see what came before this and the new time. */
static void StepClock(int64_t seconds)
{
	_clock_offset += seconds;
	/* One turn closes a connection that the other end has left, the next has its consequence. */
	for (int i = 0; i < 3; i++) NetworkBackgroundLoop();
	fmt::print(stderr, "CLOCK stepped {}\n", seconds);
}

#endif /* CLOCK_STEP_HPP */
