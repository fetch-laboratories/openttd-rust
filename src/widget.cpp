/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file widget.cpp What widgets need of windows that are still C++ (`widget.rs`). */

#include "stdafx.h"
#include "window_gui.h"
#include "querystring_gui.h"

#include "rust/service_table_check.hpp"
#include "rust/widget_table.h"

#include "safeguards.h"

static const OpenTTDWindowSystemServices _rust_window_system_services{
	.make_function_widget = [](const NWidgetPart *part) noexcept -> OpenTTDNWidget * { return part->u.func_ptr().release(); },
};
/* Bound before main, as the other tables are. */
[[maybe_unused]] static const bool _rust_window_system_bound = (openttd_rust_window_system_bind(&_rust_window_system_services), true);
#include "abi-visit-OpenTTDWindowSystemServices.hpp"
/** Whether a QueryString has the address of its record, as Rust relies on. */
static bool IsQueryStringAtItsRecord()
{
	alignas(QueryString) static uint8_t place[sizeof(QueryString)];
	return static_cast<void *>(static_cast<OpenTTDQueryString *>(reinterpret_cast<QueryString *>(place))) == place;
}
bool CheckAbi_widget() { return AbiServicesComplete(_rust_window_system_services) && IsQueryStringAtItsRecord(); }
