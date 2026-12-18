/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file misc_sl_table.h The addresses of the DATE chunk's globals that C++ still stores; saveload.cpp fills them. */

#ifndef RUST_MISC_SL_TABLE_H
#define RUST_MISC_SL_TABLE_H

#include <stdbool.h>
#include <stdint.h>

struct Randomizer;

/** Each address lives for the process; the Rust DATE handler reads the record once per entry. */
struct OpenTTDDateAddresses {
	uint32_t *competitor_elapsed; ///< &_new_competitor_timeout.storage.elapsed.
	bool *competitor_fired; ///< &_new_competitor_timeout.fired.
	uint32_t *competitor_period; ///< &_new_competitor_timeout.period.value.
	int32_t *load_check_current_date; ///< &_load_check_data.current_date.
	struct Randomizer *random; ///< &_random.
	uint64_t *tick_counter; ///< &TimerGameTick::counter.
};

#endif /* RUST_MISC_SL_TABLE_H */
