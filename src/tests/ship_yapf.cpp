/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file ship_yapf.cpp Ship path ownership and production ship searches. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "ship_yapf_protocol.hpp"
#include "../ship.h"
#include "../safeguards.h"

TEST_CASE("Ship YAPF Rust heap and path ownership")
{
	/* The unchanged generic search's follows on its chain at the 5120 node limit,
	 * which the Rust test of the shared loop observes against the pinned original. */
	ShipYapfProbe::Run([](bool value) { CHECK(value); }, 5121);
}
