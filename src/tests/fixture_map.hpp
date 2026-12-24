/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file fixture_map.hpp A map record of its own for native protocol fixtures. */
#ifndef TESTS_FIXTURE_MAP_HPP
#define TESTS_FIXTURE_MAP_HPP
#include "../rust/services_ffi.h"

/* Fixture stand-in for the game's map; a zero size is an empty allocation, from
 * which no tile is read. Every tile counts as land. Shared tables hold the
 * record's address, so it neither moves nor copies. */
struct OpenTTDFixtureMap {
	std::unique_ptr<TileBaseStorage[]> base;
	std::unique_ptr<TileExtendedStorage[]> extended;
	mutable OpenTTDMapStorage statics{};
	uint32_t &size = this->statics.size;
	uint32_t &log_x = this->statics.log_x;
	uint32_t &log_y = this->statics.log_y;
	explicit OpenTTDFixtureMap(uint32_t log_x, uint32_t size = 0) { this->Resize(log_x, size); }
	void Resize(uint32_t log_x, uint32_t size)
	{
		this->base = std::make_unique<TileBaseStorage[]>(size);
		this->extended = std::make_unique<TileExtendedStorage[]>(size);
		const uint32_t log_y = size == 0 ? log_x : std::countr_zero(size) - log_x;
		this->statics = {
			.base = this->base.get(),
			.extended = this->extended.get(),
			.log_x = log_x,
			.log_y = log_y,
			.size_x = 1U << log_x,
			.size_y = 1U << log_y,
			.size = size,
			.tile_mask = size - 1,
			.initial_land_count = size,
			.assertions = true,
		};
	}
	OpenTTDFixtureMap(const OpenTTDFixtureMap &) = delete;
	OpenTTDFixtureMap &operator=(const OpenTTDFixtureMap &) = delete;
};

#endif /* TESTS_FIXTURE_MAP_HPP */
