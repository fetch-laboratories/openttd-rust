/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file gfxinit_table.h The table C++ fills for the initializing of the graphics (`gfxinit.rs`), and its entries; only the C++ that fills or calls it includes this header. */
#ifndef RUST_GFXINIT_TABLE_H
#define RUST_GFXINIT_TABLE_H
#include "call_ffi.h"
struct OpenTTDGrfLoadingServices;
#include "abi-table-gfxinit.h"
extern "C" {
void openttd_rust_check_blitter();
void openttd_rust_gfxinit_bind(const OpenTTDGfxInitServices *services);
}
#endif /* RUST_GFXINIT_TABLE_H */
