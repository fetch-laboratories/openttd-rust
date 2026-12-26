/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file screenshot_table.h The table C++ fills for the screenshots (`screenshot.rs`), and its entry; only the C++ that fills it includes this header. */
#ifndef RUST_SCREENSHOT_TABLE_H
#define RUST_SCREENSHOT_TABLE_H
#include "services_ffi.h"
#include "abi-table-screenshot.h"
extern "C" void openttd_rust_screenshot_bind(const OpenTTDScreenshotServices *services);
#endif /* RUST_SCREENSHOT_TABLE_H */
