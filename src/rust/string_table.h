/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file string_table.h The operating system's comparison and search of text, which Rust reads through a table bound once for the process. */
#ifndef RUST_STRING_TABLE_H
#define RUST_STRING_TABLE_H
#include "byte_span_ffi.h"
#include "call_ffi.h"
#include "abi-table-string.h"
extern "C" void OPENTTD_RUST_CALL openttd_rust_string_bind(const OpenTTDStringServices *services);
#endif /* RUST_STRING_TABLE_H */
