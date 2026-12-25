/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file debug.cpp The C++ callers' side of debug.h, whose bodies are Rust's (debug.rs). */

#include "stdafx.h"
#include "debug.h"
#include "fileio_func.h"
#include "rust/console_ffi.h"
#include "rust/debug_ffi.h"

#include "safeguards.h"

#ifdef RANDOM_DEBUG
int _debug_random_level;
#endif

/**
 * Dump the available debug facility names in the help text.
 * @param output_iterator The iterator to write the string to.
 */
void DumpDebugFacilityNames(std::back_insert_iterator<std::string> &output_iterator)
{
	openttd_rust_debug_facility_names([](void *target, const uint8_t *bytes, size_t length) noexcept {
		std::copy_n(bytes, length, *static_cast<std::back_insert_iterator<std::string> *>(target));
	}, &output_iterator);
}

/**
 * Internal function for outputting the debug line.
 * @param category Debug category, a string that lives for the process.
 * @param level Debug level.
 * @param message The message to output.
 */
void DebugPrint(std::string_view category, int level, std::string &&message)
{
#ifdef RANDOM_DEBUG
	if (category == "random") {
		static auto f = FioFOpenFile("random-out.log", "wb", AUTOSAVE_DIR);
		if (!f.has_value()) return;

		fmt::print(*f, "{}\n", message);
		fflush(*f);
		return;
	}
#endif
	openttd_rust_debug_print(ConsoleSpan(category), level, ConsoleSpan(message));
}

/**
 * Set debugging levels by parsing the text in \a s.
 * For setting individual levels a string like \c "net=3,grf=6" should be used.
 * If the string starts with a number, the number is used as global debugging level.
 * @param s Text describing the wanted debugging levels.
 * @param error_func The function to call if a parse error occurs.
 */
void SetDebugString(std::string_view s, SetDebugStringErrorFunc error_func)
{
	openttd_rust_set_debug_string(ConsoleSpan(s), [](void *target, const uint8_t *bytes, size_t length) noexcept {
		(*static_cast<SetDebugStringErrorFunc **>(target))({reinterpret_cast<const char *>(bytes), length});
	}, &error_func);
}

/**
 * Reconsider whether we need to send debug messages to either NetworkAdminConsole
 * or IConsolePrint.
 */
void DebugReconsiderSendRemoteMessages()
{
	openttd_rust_debug_reconsider_send_remote_messages();
}
