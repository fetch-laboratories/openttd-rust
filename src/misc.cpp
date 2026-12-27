/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file misc.cpp Misc functions that shouldn't be here. */

#include "stdafx.h"
#include "rust/session_native.hpp"

#include "safeguards.h"

extern "C" void openttd_rust_initialize_game(const OpenTTDSessionServices *, OpenTTDSessionFrame *, uint32_t size_x, uint32_t size_y, bool reset_date, bool reset_settings);

/** Reset everything a game holds, for a load (#1406). */
void InitializeGame(uint size_x, uint size_y, bool reset_date, bool reset_settings)
{
	OpenTTDSessionFrame frame;
	openttd_rust_initialize_game(&GetRustSessionServices(), &frame, size_x, size_y, reset_date, reset_settings);
	frame.Rethrow();
}
