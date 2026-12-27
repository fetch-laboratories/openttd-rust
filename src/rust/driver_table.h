/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file driver_table.h The table C++ fills for the drivers that are still its objects (`driver.rs`), and its entry; only the C++ that fills it includes this header. */
#ifndef RUST_DRIVER_TABLE_H
#define RUST_DRIVER_TABLE_H
#include "byte_span_ffi.h"
#include "string_sink_ffi.h"
#include "abi-table-driver.h"
extern "C" void openttd_rust_driver_bind(const OpenTTDDriverServices *services);
#endif /* RUST_DRIVER_TABLE_H */
