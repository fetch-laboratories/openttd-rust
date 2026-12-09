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
static constexpr std::array<uint8_t, 4> NATIVE_TYPES{5, 10, 10, 5}; // Other kinds dispatch to Rust owners.
template<uint8_t Kind> static void Visit(uint32_t tile_index) noexcept
{
	/* Exactly the local strong-index construction used by every native handler. */
	const TileIndex tile{tile_index};
	passed &= tile.base() == expected_tile && Kind == NATIVE_TYPES[calls % NATIVE_TYPES.size()];
	seen |= 1U << Kind;
	calls++;
	expected_tile = (expected_tile >> 1) ^ ((0U - (expected_tile & 1U)) & 0xD8FU);
}
/* The Rust object loop's first native call is ObjectSpec::GetByTile; its spec has no animation. */
static const ObjectSpec *ProbeObjectSpec(uint32_t tile) noexcept { Visit<10>(tile); return reinterpret_cast<const ObjectSpec *>(&calls); }
static const uint16_t *ProbeObjectFlags(const ObjectSpec *) noexcept { static const uint16_t none = 0; return &none; }
static uint16_t ProbeObjectType(uint32_t) noexcept { return 0; } // Not OBJECT_HQ.
template<typename Check> void Run(Check check)
{
	calls = seen = 0;
	expected_tile = 1;
	passed = true;
	/* A 64x64 map read in place: TileLoop_Object reads IsTileOnWater from it. Each tile the
	 * scheduler visits holds the kind expected at its visit, objects on land and stations with
	 * no station type. */
	const OpenTTDFixtureMap tiles{6, 64 * 64};
	for (uint32_t k = 0, t = 1; k < 16; k++, t = (t >> 1) ^ ((0U - (t & 1U)) & 0xD8FU)) {
		tiles.base[t].type = NATIVE_TYPES[k % NATIVE_TYPES.size()] << 4;
		tiles.base[t].m1 = to_underlying(WaterClass::Invalid) << 5;
		tiles.extended[t].m6 = to_underlying(StationType::End) << 3;
	}
	auto shared = OpenTTDSharedServices{};
	shared.map = &tiles.statics;
	shared.station_type = [](uint32_t) noexcept { return StationType::End; };
	/* The Rust station loop's first native call is GetByTile, through the PBS table. */
	static OpenTTDPbsServices pbs{};
	pbs.station = [](uint32_t tile) noexcept -> BaseStation * { Visit<5>(tile); return nullptr; };
	shared.pbs_services = [](const OpenTTDSharedServices *) noexcept -> const OpenTTDPbsServices * { return &pbs; };
	auto station = OpenTTDStationLifecycleServices{};
	station.shared = &shared;
	auto objects = OpenTTDObjectServices{};
	objects.shared = &shared;
	objects.spec_get_by_tile = ProbeObjectSpec;
	objects.flags = ProbeObjectFlags;
	objects.get_object_type = ProbeObjectType;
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
	const OpenTTDTreeLoopSettings settings{.tick_counter = 0, .size_x = 64, .climate = 0, .extra = 0, .ambient = false, .ambient_callback = false};
	const auto saved_cursor = *openttd_rust_tile_loop_cursor();
	*openttd_rust_tile_loop_cursor() = 1;
	SessionFixture fixture;
	fixture.loop = {settings, &services};
	check(fixture.Run());
	check(passed && calls == 16 && seen == 0x420 && *openttd_rust_tile_loop_cursor() == expected_tile);
	*openttd_rust_tile_loop_cursor() = saved_cursor;
}
} // namespace LandscapeProbe
#endif /* TESTS_LANDSCAPE_PROTOCOL_HPP */
