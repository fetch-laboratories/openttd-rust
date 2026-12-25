/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file currency.cpp Support for different currencies. */

#include "stdafx.h"
#include "currency.h"
#include "timer/timer.h"
#include "rust/clock_ffi.h"

#include "safeguards.h"

/* currency.rs lists the records. */
static_assert(CURRENCY_EUR == 2 && CURRENCY_CUSTOM == 31 && CURRENCY_END == 46);

extern "C" {
uint64_t openttd_rust_get_mask_of_allowed_currencies();
void openttd_rust_reset_currencies(bool preserve_custom);
}

/**
 * get a mask of the allowed currencies depending on the year
 * @return mask of currencies
 */
uint64_t GetMaskOfAllowedCurrencies()
{
	return openttd_rust_get_mask_of_allowed_currencies();
}

/**
 * Verify if the currency chosen by the user is about to be converted to Euro
 */
static const IntervalTimer<TimerGameCalendar> _check_switch_to_euro({TimerGameCalendar::YEAR, TimerGameCalendar::Priority::NONE}, RustClockCallback{openttd_rust_clock_check_switch_to_euro, &GetRustSharedServices()});

/**
 * Will fill _currency_specs array with
 * default values from origin_currency_specs
 * Called only from newgrf.cpp and settings.cpp.
 * @param preserve_custom will not reset custom currency
 */
void ResetCurrencies(bool preserve_custom)
{
	openttd_rust_reset_currencies(preserve_custom);
}
