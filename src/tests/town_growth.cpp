/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file town_growth.cpp The cache snapshot that stays native. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../town.h"
#include "../town_cache_snapshot.h"
#include "../safeguards.h"

extern "C" Town *openttd_test_town_new_at(uint16_t index);

TEST_CASE("Town cache - a snapshot keeps the values it copied")
{
	REQUIRE(_town_pool.GetNumItems() == 0);
	Town *t = openttd_test_town_new_at(17);
	t->cache.population = 999;
	const TownCacheSnapshot snapshot(t->cache);
	CHECK(snapshot == TownCacheSnapshot(t->cache));
	t->cache.population = 1000;
	CHECK((snapshot.population == 999 && snapshot != TownCacheSnapshot(t->cache)));
	openttd_rust_pool_clean(openttd_rust_town_pool());
}
