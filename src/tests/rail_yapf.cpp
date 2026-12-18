/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file rail_yapf.cpp Finite-limit and heap ordering against unchanged YAPF. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "rail_yapf_protocol.hpp"
#include "../train.h"
TEST_CASE("Rail YAPF finite limit and heap ordering against unchanged reference")
{
	/* Loaded games clamp max_search_nodes to 500; the rail corpus closes at most
	 * ten nodes. Forced choices isolate one-tile segments and equal priorities.
	 * This compares the common base/heap, not full C++ rail cost semantics,
	 * physical tracks, train callbacks or reservation in a reachable world.
	 * Each row is what the unchanged CYapfBaseT gave over this fixture's
	 * follower, the same costs and estimates, at merge 227 (a503eead70):
	 * goal, limit, found, the first trackdir (UINT8_MAX for none), num_steps,
	 * OpenCount, ClosedCount, stats_cost_calcs and the best node's cost when found. */
	struct Row { uint32_t goal, limit; uint8_t found, td; int32_t num_steps, open, closed, cost_calcs, cost; };
	static constexpr Row rows[] = {
		{2, 0, 1, 0, 5, 9, 4, 12, 200},
		{2, 1, 0, 0, 2, 6, 1, 6, 0},
		{2, 2, 0, 0, 3, 8, 2, 9, 0},
		{2, 7, 1, 0, 5, 9, 4, 12, 200},
		{5, 0, 1, 0, 14, 27, 13, 39, 500},
		{5, 1, 0, 0, 2, 6, 1, 6, 0},
		{5, 2, 0, 0, 3, 8, 2, 9, 0},
		{5, 7, 0, 0, 8, 18, 7, 24, 0},
		{9, 0, 1, 0, 26, 51, 25, 75, 900},
		{9, 1, 0, 0, 2, 6, 1, 6, 0},
		{9, 2, 0, 0, 3, 8, 2, 9, 0},
		{9, 7, 0, 0, 8, 18, 7, 24, 0},
	};
	for (const Row &row : rows) {
		CAPTURE(row.goal, row.limit);
		RailYapfProbe::goal = row.goal;
		const auto result = RailYapfProbe::Run(row.limit);
		RailYapfProbe::follows.clear();
		CHECK(result.found == row.found);
		CHECK(result.td == row.td);

		CHECK(result.num_steps == row.num_steps);
		CHECK(result.open == row.open);
		CHECK(result.closed == row.closed);
		CHECK(result.cost_calcs == row.cost_calcs);
		CHECK(result.limits == static_cast<uint32_t>(row.found == 0 && row.limit != 0));
		if (row.found != 0) CHECK(result.cost == row.cost);
	}
}
TEST_CASE("Rail YAPF live global cache invalidation after tile mutation")
{
	RailYapfProbe::goal = 3;
	openttd_rust_rail_invalidate(INVALID_TILE.base(), INVALID_TRACK);
	CHECK(RailYapfProbe::Run(0, 100, true).found == 1);
	CHECK(RailYapfProbe::Run(0, 100, true).found == 1);
	CHECK(RailYapfProbe::stats.cache_hits > 0);
	CHECK(RailYapfProbe::stats.cost_calcs == 0);
	/* Same bank/settings, but the map now holds an uphill tile. Notify
	 * invalidation must discard costs from before the mutation. */
	RailYapfProbe::hill = true;
	openttd_rust_rail_invalidate(INVALID_TILE.base(), INVALID_TRACK);
	CHECK(RailYapfProbe::Run(0, 100, true).found == 1);
	CHECK(RailYapfProbe::stats.flushes == 1);
	CHECK(RailYapfProbe::stats.cost_calcs > 0);
	CHECK(RailYapfProbe::stats.cost == 350);
	RailYapfProbe::hill = false;
	openttd_rust_rail_invalidate(INVALID_TILE.base(), INVALID_TRACK);
}
TEST_CASE("Rail YAPF opposing PBS signals restored in insertion order on rollback")
{
	/* The real rail corpus reaches rollback but no opposing green PBS signal.
	 * Reuse the scalar graph to expose ordered red/unreserve/green writes. */
	RailYapfProbe::goal = 3; RailYapfProbe::rollback = true;
	openttd_rust_rail_invalidate(INVALID_TILE.base(), INVALID_TRACK);
	CHECK(RailYapfProbe::Run(0, 100, true, true).found == 1);
	const std::vector<uint32_t> expected{0x3001, 0x3085, 0x2001, 0x2085, 0x1001, 0x3002, 0x2002, 0x3086, 0x2086};
	CHECK(RailYapfProbe::writes == expected);
	CHECK(RailYapfProbe::stats.red == 2);
	CHECK(RailYapfProbe::stats.restored == 2);
	RailYapfProbe::rollback = false;
	openttd_rust_rail_invalidate(INVALID_TILE.base(), INVALID_TRACK);
}
TEST_CASE("Rail YAPF observes Follow then optional masking then speed limits")
{
	for (bool fail : {false, true}) for (uint8_t kind : {0, 3}) {
		RailYapfProbe::follow_fail = fail;
		openttd_rust_rail_invalidate(INVALID_TILE.base(), INVALID_TRACK);
		const auto result = RailYapfProbe::Run(1, 29, false, false, kind);
		/* After FindPath, SetReservationTarget's safe-position probes read
		 * neither a reservation nor a speed limit in these cases, and no
		 * reservation is made: every read is the search's. */
		const std::string reads(RailYapfProbe::follow_reads.begin(), RailYapfProbe::follow_reads.end());
		CAPTURE(kind, fail, reads);
		if (kind == 3 && fail) {
			// With the concrete missing track, the original safe-tile search
			// accepts its free line-end origin before calling PfFollowNode.
			CHECK(result.found == 1);
			CHECK(std::count(reads.begin(), reads.end(), 's') == 0);
			continue;
		}
		// ChooseRailTrack obtains its origin through FollowTrainReservation.
		std::string expected = kind == 0 ? "r" : "";
		/* With fail, one failed search-node follow adds no child segment, so
		 * no PfCalcCost reads a speed limit. */
		if (!fail) {
			// max_nodes=1 expands two search nodes, each with three reachable
			// child trackdirs. Only the safe tile search's PfFollowNode masks
			// reserved tracks; each child's PfCalcCost reads the speed limit of
			// the tile it was followed from once, inside the look-ahead radius,
			// and its segment ends at the next choice without another read.
			for (unsigned round = 0; round < 2; ++round) {
				expected += kind == 3 ? "r" : "";
				for (unsigned child = 0; child < 3; ++child) expected += "s";
			}
		}
		CHECK(std::string(reads.begin(), reads.end()) == expected);
	}
	RailYapfProbe::follow_fail = false;
	openttd_rust_rail_invalidate(INVALID_TILE.base(), INVALID_TRACK);
}
