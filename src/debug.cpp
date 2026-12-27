/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file debug.cpp The C++ callers' side of debug.h, whose bodies are Rust's (debug.rs). */

#include "stdafx.h"
#include "debug.h"
#include "rust/console_ffi.h"
#include "rust/debug_ffi.h"

#include "safeguards.h"

/**
 * Internal function for outputting the debug line.
 * @param category Debug category, a string that lives for the process.
 * @param level Debug level.
 * @param message The message to output.
 */
void DebugPrint(std::string_view category, int level, std::string &&message)
{
	openttd_rust_debug_print(ConsoleSpan(category), level, ConsoleSpan(message));
}

/**
 * Reconsider whether we need to send debug messages to either NetworkAdminConsole
 * or IConsolePrint.
 */
void DebugReconsiderSendRemoteMessages()
{
	openttd_rust_debug_reconsider_send_remote_messages();
}
