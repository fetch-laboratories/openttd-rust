/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file misc_sl_table.h The address of the DATE chunk's global that C++ still stores; saveload.cpp fills it. */

#ifndef RUST_MISC_SL_TABLE_H
#define RUST_MISC_SL_TABLE_H

#include <stdint.h>

/** The address lives for the process; the Rust DATE handler reads the record once per entry. */
struct OpenTTDDateAddresses {
	int32_t *load_check_current_date; ///< &_load_check_data.current_date.
};

#endif /* RUST_MISC_SL_TABLE_H */
