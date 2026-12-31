/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file win32_main.cpp Implementation main for Windows. */

#include "../../stdafx.h"
#include "../../rust/session_native.hpp"

#include <windows.h>
#include <mmsystem.h>

#include "../../safeguards.h"

extern "C" int32_t openttd_rust_win32_main(const OpenTTDSessionServices *services, OpenTTDSessionFrame *frame);

int APIENTRY WinMain(HINSTANCE, HINSTANCE, LPSTR, int)
{
	OpenTTDSessionFrame frame;
	int ret = openttd_rust_win32_main(&GetRustSessionServices(), &frame);
	/* This completes a map save that interrupted the exit, or leaves with a script's exception. */
	frame.Rethrow();

	/* Restore system timer resolution. */
	timeEndPeriod(1);

	return ret;
}
