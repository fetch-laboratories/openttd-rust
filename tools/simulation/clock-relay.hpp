/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file clock-relay.hpp A C++ timer callback that can throw, as the console's schedule was one. */
#ifndef SIMULATION_CLOCK_RELAY_HPP
#define SIMULATION_CLOCK_RELAY_HPP
#include "rust/clock_ffi.h"
#include "script/script_fatalerror.hpp"
#include <exception>
inline uint8_t RustClockRelayScheduledConsole(void (*run)(), void *exception) noexcept
{
	try {
		run();
		return 1;
	} catch (const Script_FatalError &) {
		*static_cast<std::exception_ptr *>(exception) = std::current_exception();
		return 0;
	}
}
#endif
