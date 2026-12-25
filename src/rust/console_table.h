/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file console_table.h What Rust's console, debug output and NewGRF profiler reach in C++, bound once for the process. */
#ifndef RUST_CONSOLE_TABLE_H
#define RUST_CONSOLE_TABLE_H
#include "call_ffi.h"
#include "abi-table-console.h"
extern "C" void OPENTTD_RUST_CALL openttd_rust_console_bind(const OpenTTDConsoleServices *services);
#endif /* RUST_CONSOLE_TABLE_H */
