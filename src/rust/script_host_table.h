/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file script_host_table.h The script host table C++ fills for Rust; only the C++ that fills or calls it includes this header. */
#ifndef RUST_SCRIPT_HOST_TABLE_H
#define RUST_SCRIPT_HOST_TABLE_H
#include <stdint.h>
#include "service_defaults.hpp"

struct OpenTTDCommandServices;
/** The native leaves of the script host; see `script_host.rs` `Services`. */
struct OpenTTDScriptHostServices {
	const OpenTTDCommandServices *command;
};
#endif /* RUST_SCRIPT_HOST_TABLE_H */
