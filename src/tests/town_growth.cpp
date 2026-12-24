/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file town_growth.cpp The cache snapshot, raw flags and legacy growth conversion that stay native. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../town.h"
#include "../town_cache_snapshot.h"
#include "../safeguards.h"

TEST_CASE("Town cache - a snapshot keeps the values it copied")
{
	REQUIRE(_town_pool.GetNumItems() == 0);
	Town *t = MakeTownAtIndex(TownID(17));
	t->cache.population = 999;
	const TownCacheSnapshot snapshot(t->cache);
	CHECK(snapshot == TownCacheSnapshot(t->cache));
	t->cache.population = 1000;
	CHECK((snapshot.population == 999 && snapshot != TownCacheSnapshot(t->cache)));
	openttd_rust_pool_clean(openttd_rust_town_pool());
}

TEST_CASE("Town growth - raw flags and the conversion of legacy counters")
{
	REQUIRE(_town_pool.GetNumItems() == 0);
	Town *a = MakeTownAtIndex(TownID(17));
	Town *b = MakeTownAtIndex(TownID(19));
	b->flags = TownFlags(0xFA);
	CHECK(b->flags.base() == 0xFA);
	a->grow_counter = 61; a->growth_rate = 0x8005;
	/* The pre-SLV165 adapter's high bit is preserved before conversion, including
	 * the disabled sentinel. Widths/narrowing are the original CITY/TTD descriptors. */
	if (a->growth_rate & 0x8000) a->flags.Set(TownFlag::CustomGrowth);
	a->growth_rate = TownTicksToGameTicks(a->growth_rate & ~0x8000);
	a->grow_counter = TownTicksToGameTicks(a->grow_counter) + a->index.base() % Ticks::TOWN_GROWTH_TICKS;
	CHECK(a->flags.Test(TownFlag::CustomGrowth));
	CHECK(a->growth_rate == 419);
	CHECK(a->grow_counter == 4356);
	openttd_rust_pool_clean(openttd_rust_town_pool());
}
