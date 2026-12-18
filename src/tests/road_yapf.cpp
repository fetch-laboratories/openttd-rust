/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file road_yapf.cpp Native road heap ordering and ABI evidence. */
#include "../stdafx.h"
#include "fixture_map.hpp"
#include "../3rdparty/catch2/catch.hpp"
#include "../pathfinder/pathfinder_type.h"
#include "../track_func.h"
#include "../roadveh.h"
#include "../rust/road_yapf_ffi.h"
#include "../rust/movement_ffi.h"
#include "../rust/shared_services_table.h"
#include "../tile_type.h"
#include "../landscape.h"
#include "../pathfinder/follow_track.hpp"
#include "follower_fixture.hpp"
#include "follower_probe.hpp"
#include "../safeguards.h"

TEST_CASE("Road YAPF origin masks match shared track constants", "[road][rust]")
{
	/* Each case's start tile carries one road trackdir, as its road bits and one-way state
	 * leave it. Its exit neighbour is a full junction and the destination tile, so a
	 * reachable origin finds the destination one step on. */
	constexpr uint32_t start = 32 + 32 * 64;
	constexpr uint8_t bits[]{10, 5, 9, 6, 3, 12};
	constexpr int32_t exit_offset[]{-1, 64, 1, -64};
	OpenTTDRoadState *state = openttd_rust_road_new();
	for (uint8_t entry = 0; entry < 4; ++entry) {
		for (uint8_t td = 0; td < 14; ++td) {
			if (td == 6 || td == 7) continue;
			CAPTURE(entry, td);
			FollowerFixture map;
			map.Tile(start, MP_ROAD, bits[td & 7] | ((td > 7 ? 1 : 2) << 4));
			const uint32_t exit = start + exit_offset[TrackdirToExitdir(static_cast<Trackdir>(td))];
			map.Tile(exit, MP_ROAD, ROAD_ALL);
			OpenTTDRoadYapfInput input{};
			input.dest_tile = exit;
			auto result = openttd_rust_road_yapf_choose(state, &input, &map.shared, map.Vehicle(), start, entry, TRACKDIR_BIT_Y_NW, true);
			bool reachable = ((1U << td) & DiagdirReachesTrackdirs(static_cast<DiagDirection>(entry))) != 0;
			REQUIRE(result.direction == (reachable ? td : static_cast<uint8_t>(TRACKDIR_Y_NW)));
			REQUIRE(result.found == static_cast<uint8_t>(reachable));
		}
	}
	openttd_rust_road_destroy(state);
}

/* Loaded games clamp max_search_nodes. The production depot search is checked
 * at low limits and open-key replacement on a concrete junction grid with the
 * production follower, against the rows the unchanged generic search gave. */
namespace RoadLimit {
inline uint32_t goal, start = 32 + 32 * 64;
}
TEST_CASE("Road YAPF low-limit timing and exit-key replacement match reference", "[road][rust]")
{
	/* Each row is what the unchanged CYapfBaseT over CRoadNodeList gave on this
	 * junction grid with the production follower, the same costs and a zero
	 * estimate, at merge 227 (a503eead70): limit, distance, max_cost, found,
	 * the best node's segment end (UINT32_MAX for none) and cost, num_steps,
	 * OpenCount, ClosedCount and stats_cost_calcs. */
	struct Row { int limit; uint32_t distance; int max_cost; uint8_t found; uint32_t tile; int32_t cost, rounds, open, closed, calcs; };
	static constexpr Row rows[] = {
		{0, 2, 0, 1, 2078, 200, 10, 19, 9, 27},
		{0, 2, 70, 0, UINT32_MAX, 0, 2, 0, 1, 3},
		{0, 2, 71, 0, UINT32_MAX, 0, 4, 0, 3, 9},
		{0, 2, 100, 1, 2078, 200, 4, 1, 3, 9},
		{0, 10, 0, 1, 2070, 1000, 968, 170, 967, 2901},
		{0, 10, 70, 0, UINT32_MAX, 0, 2, 0, 1, 3},
		{0, 10, 71, 0, UINT32_MAX, 0, 4, 0, 3, 9},
		{0, 10, 100, 0, UINT32_MAX, 0, 5, 0, 4, 12},
		{1, 2, 0, 0, 2078, 200, 2, 6, 1, 6},
		{1, 2, 70, 0, UINT32_MAX, 0, 2, 0, 1, 3},
		{1, 2, 71, 0, 2079, 71, 2, 2, 1, 6},
		{1, 2, 100, 0, 2078, 200, 2, 3, 1, 6},
		{1, 10, 0, 0, 2079, 100, 2, 6, 1, 6},
		{1, 10, 70, 0, UINT32_MAX, 0, 2, 0, 1, 3},
		{1, 10, 71, 0, 2079, 71, 2, 2, 1, 6},
		{1, 10, 100, 0, 2079, 100, 2, 3, 1, 6},
		{2, 2, 0, 0, 2078, 200, 3, 8, 2, 9},
		{2, 2, 70, 0, UINT32_MAX, 0, 2, 0, 1, 3},
		{2, 2, 71, 0, 2079, 71, 3, 1, 2, 9},
		{2, 2, 100, 0, 2078, 200, 3, 2, 2, 9},
		{2, 10, 0, 0, 2079, 100, 3, 8, 2, 9},
		{2, 10, 70, 0, UINT32_MAX, 0, 2, 0, 1, 3},
		{2, 10, 71, 0, 2079, 71, 3, 1, 2, 9},
		{2, 10, 100, 0, 2079, 100, 3, 2, 2, 9},
		{7, 2, 0, 0, 2078, 200, 8, 18, 7, 24},
		{7, 2, 70, 0, UINT32_MAX, 0, 2, 0, 1, 3},
		{7, 2, 71, 0, 2079, 71, 4, 0, 3, 9},
		{7, 2, 100, 1, 2078, 200, 4, 1, 3, 9},
		{7, 10, 0, 0, 2079, 100, 8, 18, 7, 24},
		{7, 10, 70, 0, UINT32_MAX, 0, 2, 0, 1, 3},
		{7, 10, 71, 0, 2079, 71, 4, 0, 3, 9},
		{7, 10, 100, 0, 2079, 100, 5, 0, 4, 12},
	};
	FollowerFixture map;
	for (uint32_t t = 0; t < map.tiles.size; ++t) map.Tile(t, MP_ROAD, 15);
	for (const Row &row : rows) {
		CAPTURE(row.limit, row.distance, row.max_cost);
		RoadLimit::goal = RoadLimit::start - row.distance;
		map.tiles.base[RoadLimit::goal].m5 = 0x82;
		OpenTTDRoadYapfInput input{}; input.max_nodes = row.limit; input.tile = RoadLimit::start;
		auto result = openttd_rust_road_yapf_depot(&input, &map.shared, map.Vehicle(), row.max_cost);
		REQUIRE(result.found == row.found);
		REQUIRE(result.tile == row.tile);
		REQUIRE(result.cost == row.cost);
		REQUIRE(result.rounds == row.rounds);
		REQUIRE(result.open == row.open);
		REQUIRE(result.closed == row.closed);
		REQUIRE(result.calcs == row.calcs);
		map.tiles.base[RoadLimit::goal].m5 = 15;
	}
}

/* The road type limit is observed once per accepted continuation, after
 * transient rejection, destination, junction and cost-limit checks; the order's
 * speed limit beside it is read in place from the vehicle record. */
namespace RoadOrder {
inline std::vector<char> limits;
}
TEST_CASE("Road YAPF observes accepted traversal once after transient exits", "[road][rust]")
{
	enum Mode { Rejected, Junction, Destination, MaxCost, Accepted, Startup };
	for (Mode mode : {Rejected, Junction, Destination, MaxCost, Accepted, Startup}) {
		CAPTURE(mode);
		FollowerFixture map;
		/* One-way NE road along row 2, clear of the map edge, so that no step from its tiles
		 * leaves the map: a missing next tile cannot be replaced by a reversal. */
		constexpr uint32_t row = 2 * 64 + 31;
		for (uint32_t t : {row + 3, row + 2, row + 1, row}) map.Tile(t, MP_ROAD, ROAD_X | 0x20);
		if (mode == Rejected) map.Tile(row + 1, MP_CLEAR);
		/* The goal is a depot facing south-west. In Junction mode the junction takes the goal's
		 * tile, there is no depot, and the junction's exits are unenterable, so that no
		 * continuation is accepted. */
		if (mode == Junction) {
			map.tiles.base[row + 1].m5 = ROAD_ALL;
			map.Tile(row, MP_CLEAR);
		} else if (mode != Rejected) {
			map.tiles.base[mode == Startup ? row + 3 : mode == Destination ? row + 2 : row + 1].m5 = 0x80 | DIAGDIR_SW;
		}
		/* Raising the north corner of tile row + 1 raises its centre above flat tile
		 * row + 2, so the accepted step pays the uphill penalty. */
		map.tiles.base[row + 1].height = 1;
		map.shared.apply_foundation = GetRustSharedServices().apply_foundation;
		RoadOrder::limits.clear();
		map.record.cached_max_speed = 200; // RoadVehicle::GetDisplayMaxSpeed() is 100.
		map.movement.road_type_speed = [](RoadType) noexcept -> uint16_t { RoadOrder::limits.push_back('R'); return 40; };
		/* The fixture's order limit of 40 caps the vehicle at 80, under its display speed of
		 * 100, so the accepted step pays 100 * (80 - 40) * 4 / 80 = 200 for the road limit of
		 * 40; an unlimited order would pay 240, for a cost of 457 instead of 417. */
		OpenTTDRoadYapfInput input{}; input.tile = row + 3; input.slope = 17;
		auto result = openttd_rust_road_yapf_depot(&input, &map.shared, map.Vehicle(), mode == MaxCost ? 99 : 0);
		if (mode == Accepted) {
			CHECK((RoadOrder::limits == std::vector<char>{'R'}));
			CHECK(result.found == 1); CHECK(result.cost == 417);
		} else {
			CHECK(RoadOrder::limits.empty());
			if (mode == Destination) { CHECK(result.found == 1); CHECK(result.cost == 100); }
			if (mode == Startup) { CHECK(result.found == 1); CHECK(result.cost == 0); }
			if (mode == Rejected || mode == MaxCost) CHECK(result.found == 0);
		}
	}
}
