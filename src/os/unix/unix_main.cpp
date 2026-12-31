/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file unix_main.cpp Main entry for Unix. */

#include "../../stdafx.h"

#include "../../rust/session_native.hpp"

#include "../../safeguards.h"

extern "C" int32_t openttd_rust_unix_main(const OpenTTDSessionServices *services, OpenTTDSessionFrame *frame, int32_t argc, char *const *argv);

int CDECL main(int argc, char *argv[])
{
	OpenTTDSessionFrame frame;
	int ret = openttd_rust_unix_main(&GetRustSessionServices(), &frame, argc, argv);
	frame.Rethrow();
	return ret;
}
