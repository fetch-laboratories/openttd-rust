/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file timetable.h Functions related to time tabling. */

#ifndef TIMETABLE_H
#define TIMETABLE_H

#include "rust/call_ffi.h"
#include "strings_type.h"
#include "timer/timer_game_tick.h"
#include "timer/timer_game_economy.h"
#include "vehicle_type.h"
#include "window_type.h"

struct OpenTTDWindow;

enum class TimetableMode : uint8_t {
	Days,
	Seconds,
	Ticks,
};

TimerGameEconomy::Date GetDateFromStartTick(TimerGameTick::TickCounter start_tick);

void ShowTimetableWindow(const Vehicle *v);

extern "C" void OPENTTD_RUST_CALL openttd_rust_show_timetable_start_window(OpenTTDWindow *parent, uint32_t v, bool ctrl);

/**
 * Let the player choose the date at which a timetable starts.
 * @param parent The window of the timetable.
 * @param v The vehicle.
 * @param ctrl Whether to set it for all vehicles that share the orders.
 */
inline void ShowTimetableStartWindow(OpenTTDWindow *parent, VehicleID v, bool ctrl) { openttd_rust_show_timetable_start_window(parent, v.base(), ctrl); }

std::pair<StringParameter, StringParameter> GetTimetableParameters(TimerGameTick::Ticks ticks);

#endif /* TIMETABLE_H */
