/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file landscape_protocol.hpp Actual scalar native-to-Rust-to-native ABI calls. */
#ifndef TESTS_LANDSCAPE_PROTOCOL_HPP
#define TESTS_LANDSCAPE_PROTOCOL_HPP
#include "../../tools/simulation/session-fixture.hpp"
#include "fixture_map.hpp"
#include "../tile_cmd.h"
#include "../water_map.h"
#include "../object_base.h"
#include "../newgrf_object.h"
#include "../rust/landscape_loop_ffi.h"
#include "../rust/station_lifecycle_ffi.h"
#include "../rust/pbs_ffi.h"
#include "../rust/tile_owner_ffi.h"
#include "../rust/abi_ffi.h"
#include "../rust/shared_services_table.h"
#include <array>
#include <type_traits>

namespace LandscapeProbe {
static_assert(std::is_same_v<TileLoopProc, void(uint32_t) noexcept>);
static inline uint32_t calls, seen, expected_tile;
static inline bool passed;
static inline TileBaseStorage *base;
static constexpr std::array<uint8_t, 4> NATIVE_TYPES{5, 10, 10, 5}; // Other kinds dispatch to Rust owners.
template<uint8_t Kind> static void Visit(uint32_t tile_index) noexcept
{
	/* Exactly the local strong-index construction used by every native handler. */
	const TileIndex tile{tile_index};
	passed &= tile.base() == expected_tile && Kind == NATIVE_TYPES[calls % NATIVE_TYPES.size()];
	seen |= 1U << Kind;
	calls++;
	/* Only the tile due next belongs to object 0, the headquarters. */
	base[expected_tile].m2 = 1;
	expected_tile = (expected_tile >> 1) ^ ((0U - (expected_tile & 1U)) & 0xD8FU);
	base[expected_tile].m2 = 0;
}
/* The Rust object loop reads its object in place and draws Random once for each OBJECT_HQ tile: the draw is
 * the visit. The other object tiles belong to object 1, a transmitter, for which it draws nothing, so a loop
 * handed the wrong object tile makes no visit. A draw of all ones makes no cargo. */
static uint32_t ProbeObjectRandom(void *) noexcept
{
	Visit<10>(expected_tile);
	return UINT32_MAX;
}
template<typename Check> void Run(Check check)
{
	calls = seen = 0;
	expected_tile = 1;
	passed = true;
	/* A 64x64 map read in place: TileLoop_Object reads IsTileOnWater from it. Each tile the
	 * scheduler visits holds the kind expected at its visit, objects on land and stations with
	 * buoys of no water class, which flood nothing. */
	const OpenTTDFixtureMap tiles{6, 64 * 64};
	for (uint32_t k = 0, t = 1; k < 16; k++, t = (t >> 1) ^ ((0U - (t & 1U)) & 0xD8FU)) {
		tiles.base[t].type = NATIVE_TYPES[k % NATIVE_TYPES.size()] << 4;
		tiles.base[t].m1 = to_underlying(WaterClass::Invalid) << 5;
		tiles.base[t].m2 = t != 1;
		tiles.extended[t].m6 = to_underlying(StationType::Buoy) << 3;
	}
	auto shared = OpenTTDSharedServices{};
	shared.map = &tiles.statics;
	/* The Rust station loop fetches the water table once for a buoy, whose station is a hole of the pool. */
	static const OpenTTDWaterGroundServices water{};
	shared.station_pool = &SessionFixture::station_holes_address;
	shared.water_services = []() noexcept -> const OpenTTDWaterGroundServices * { Visit<5>(expected_tile); return &water; };
	auto station = OpenTTDStationLifecycleServices{};
	station.shared = &shared;
	auto objects = OpenTTDObjectServices{};
	objects.shared = &shared;
	/* BuildObject takes slots 0 and 1 of the empty pool; no spec is loaded, so the objects have no tiles of their own. */
	check(_object_pool.GetNumItems() == 0 && GetObjectSpecCount() == 0);
	shared.random = [](void *) noexcept -> uint32_t { return 0; };
	alignas(void *) uint8_t town[1]{}; // Never read: only its address is stored.
	for (ObjectType type : {OBJECT_HQ, OBJECT_TRANSMITTER}) {
		check(openttd_rust_pool_can_allocate(openttd_rust_object_pool(), 1) != 0);
		openttd_rust_object_build(&objects, type, expected_tile, OWNER_NONE.base(), reinterpret_cast<Town *>(town), 0);
	}
	shared.random = ProbeObjectRandom;
	base = tiles.base.get();
	const OpenTTDLandscapeLoopServices services{
		.shared = &shared,
		.trees = nullptr,
		.industry = {},
		.ground = {},
		.town = nullptr,
		.station = &station,
		.objects = &objects,
	};
	shared.tick_counter = []() noexcept -> uint64_t { return 1; };
	const OpenTTDTreeLoopSettings settings{.size_x = 64, .climate = 0, .extra = 0, .ambient = false, .ambient_callback = false};
	const auto saved_cursor = *openttd_rust_tile_loop_cursor();
	*openttd_rust_tile_loop_cursor() = 1;
	SessionFixture fixture;
	fixture.loop = {settings, &services};
	check(fixture.Run());
	check(passed && calls == 16 && seen == 0x420 && *openttd_rust_tile_loop_cursor() == expected_tile);
	*openttd_rust_tile_loop_cursor() = saved_cursor;
	openttd_rust_pool_clean(openttd_rust_object_pool());
	openttd_rust_object_counts_reset();
}
} // namespace LandscapeProbe
#endif /* TESTS_LANDSCAPE_PROTOCOL_HPP */
