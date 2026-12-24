/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file town_cache_snapshot.h A copy of a town's cache that owns its building counts, for comparing the cache before and after a rebuild. */

#ifndef TOWN_CACHE_SNAPSHOT_H
#define TOWN_CACHE_SNAPSHOT_H

#include "town.h"

/** The members of TownCache, by value. */
struct TownCacheSnapshot {
	uint32_t num_houses;
	uint32_t population;
	TrackedViewportSign sign;
	PartsOfSubsidy part_of_subsidy;
	std::array<uint32_t, NUM_HOUSE_ZONES> squared_town_zone_radius;
	std::vector<uint16_t> id_count;
	std::vector<uint16_t> class_count;

	explicit TownCacheSnapshot(const TownCache &cache) :
		num_houses(cache.num_houses),
		population(cache.population),
		sign(cache.sign),
		part_of_subsidy(cache.part_of_subsidy),
		squared_town_zone_radius(cache.squared_town_zone_radius),
		id_count(cache.building_counts.id_count.begin(), cache.building_counts.id_count.end()),
		class_count(cache.building_counts.class_count.begin(), cache.building_counts.class_count.end()) {}

	bool operator==(const TownCacheSnapshot &) const = default;
};

#endif /* TOWN_CACHE_SNAPSHOT_H */
