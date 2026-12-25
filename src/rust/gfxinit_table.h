/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file gfxinit_table.h The table C++ fills for the initializing of the graphics (`gfxinit.rs`), and its entries; only the C++ that fills or calls it includes this header. */
#ifndef RUST_GFXINIT_TABLE_H
#define RUST_GFXINIT_TABLE_H
#include "byte_span_ffi.h"
#include "call_ffi.h"
struct OpenTTDGrfLoadingServices;
#include "abi-table-gfxinit.h"
extern "C" {
void openttd_rust_check_blitter();
void openttd_rust_gfxinit_bind(const OpenTTDGfxInitServices *services);
/** Runs on the main thread, from the video driver's queue. */
void openttd_rust_real_change_blitter(OpenTTDByteSpan repl_blitter);
}
#endif /* RUST_GFXINIT_TABLE_H */
