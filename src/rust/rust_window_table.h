/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file rust_window_table.h The table C++ fills for the windows that are Rust (`window/rust_window.rs`); only rust_window.cpp includes this header. */
#ifndef RUST_RUST_WINDOW_TABLE_H
#define RUST_RUST_WINDOW_TABLE_H
struct OpenTTDWindow;
struct OpenTTDWindowDesc;
struct OpenTTDWindowHandler;
struct ViewportRecord;
#include "abi-table-rust_window.h"
extern "C" void openttd_rust_gui_bind();
extern "C" void openttd_rust_rust_window_bind(const OpenTTDRustWindowServices *services);
#endif /* RUST_RUST_WINDOW_TABLE_H */
