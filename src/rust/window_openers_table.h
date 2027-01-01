/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file window_openers_table.h The functions of C++ windows that Rust calls (`window_openers.rs`), and their entry; only the C++ that fills the table includes this header. */
#ifndef RUST_WINDOW_OPENERS_TABLE_H
#define RUST_WINDOW_OPENERS_TABLE_H
#include "abi-record-station_gui.h"
#include "byte_span_ffi.h"
struct ContentInfo;
struct OpenTTDVehicle;
struct OpenTTDWindow;
#include "abi-table-window_openers.h"
extern "C" void openttd_rust_window_openers_bind(const OpenTTDWindowOpeners *openers);
#endif /* RUST_WINDOW_OPENERS_TABLE_H */
