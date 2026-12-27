/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file clock_ffi.h Calendar/economy clock ownership boundary. */
#ifndef RUST_CLOCK_FFI_H
#define RUST_CLOCK_FFI_H
#include "clock_state.h"
#include "clock_timer.h"
#include "services_ffi.h"
#include "service_defaults.hpp"
#include "../openttd.h"
#include "../timer/timer_game_calendar.h"
#include "../timer/timer_game_economy.h"
struct OpenTTDNativeClockTimer;
struct OpenTTDConsoleException;
struct OpenTTDVehicle;
using OpenTTDClockPeriod = TimerGameCalendar::TPeriod;
using OpenTTDEconomyClockPeriod = TimerGameEconomy::TPeriod;
struct OpenTTDLiveGraphServices;
struct OpenTTDVehicleSchedulerServices;
struct OpenTTDClockServices;
struct OpenTTDCompanyServices;
const OpenTTDClockServices &GetRustClockServices() noexcept;
extern "C" {
void openttd_rust_clock_economy_month(const OpenTTDCompanyServices &) noexcept;
OpenTTDCalendarYMD openttd_rust_calendar_date_to_ymd(int32_t) noexcept;
int32_t openttd_rust_calendar_ymd_to_date(int32_t, uint8_t, uint8_t) noexcept;
OpenTTDCalendarYMD openttd_rust_economy_date_to_ymd(int32_t) noexcept;
int32_t openttd_rust_economy_ymd_to_date(int32_t, uint8_t, uint8_t) noexcept;
void openttd_rust_calendar_set_date(int32_t, uint16_t) noexcept;
void openttd_rust_economy_set_date(int32_t, uint16_t) noexcept;
void openttd_rust_calendar_register(const OpenTTDNativeClockTimer *, const OpenTTDClockPeriod *, const RustClockBinding *) noexcept;
void openttd_rust_economy_register(const OpenTTDNativeClockTimer *, const OpenTTDEconomyClockPeriod *, const RustClockBinding *) noexcept;
void openttd_rust_calendar_unregister(const OpenTTDNativeClockTimer *, OpenTTDClockPeriod) noexcept;
void openttd_rust_economy_unregister(const OpenTTDNativeClockTimer *, OpenTTDEconomyClockPeriod) noexcept;
}
#endif
