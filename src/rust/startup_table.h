/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file startup_table.h The original C++ that start, exit and a new game call from Rust (`openttd.rs`); only the C++ that fills the table includes this header. */
#ifndef RUST_STARTUP_TABLE_H
#define RUST_STARTUP_TABLE_H
#include "byte_span_ffi.h"
#include "abi-table-startup.h"
extern "C" void openttd_rust_startup_bind(const OpenTTDStartupServices *services);
#endif /* RUST_STARTUP_TABLE_H */
