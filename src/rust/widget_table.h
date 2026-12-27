/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file widget_table.h The tables C++ fills for the window system (`window_gui.rs`, `widget_type.rs`); only the C++ that fills or calls them includes this header. */
#ifndef RUST_WIDGET_TABLE_H
#define RUST_WIDGET_TABLE_H
#include "abi-table-widget.h"
#include "abi-table-window_gui.h"
extern "C" void openttd_rust_window_system_bind(const OpenTTDWindowSystemServices *services);
#endif /* RUST_WIDGET_TABLE_H */
