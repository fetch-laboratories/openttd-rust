/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file mock_spritecache.cpp Mock sprite cache implementation. */

#include "../stdafx.h"

#include "../blitter/factory.hpp"
#include "../rust/call_ffi.h"
#include "mock_spritecache.h"

#include "../safeguards.h"

extern "C" void OPENTTD_RUST_CALL openttd_test_load_mock_sprites();

void MockGfxLoadSprites()
{
	/* Force blitter 'null', which loads no sprite's pixels. */
	BlitterFactory::SelectBlitter("null");

	openttd_test_load_mock_sprites();
}
