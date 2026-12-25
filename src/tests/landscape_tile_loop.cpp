/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file landscape_tile_loop.cpp The C++ map accessors and pixel heights against the Rust ones. */
#include "../stdafx.h"
#include "../3rdparty/catch2/catch.hpp"
#include "../rust/movement_ffi.h"
#include "../tile_map.h"
#include "../slope_func.h"
#include "../landscape.h"
#include "../clear_map.h"
#include "../road_type.h"
#include "../road_map.h"
#include "../water_map.h"
#include "../tree_map.h"
#include "../station_type.h"
#include "../station_map.h"
#include "../rust/shared_services_table.h"
#include "../safeguards.h"

struct MapLeafOracle {
	uint32_t slope;
	int32_t z;
	uint32_t water_class;
	uint32_t coast;
	uint32_t non_flooding;
	uint32_t normal_road;
	uint32_t directions;
	uint32_t works;
	uint32_t road_bits;
	uint32_t tram_bits;
	uint32_t has_road;
	uint32_t has_tram;
	uint32_t tree_ground, tree_density, tree_type, tree_count, tree_growth;
	uint32_t clear_snow, clear_density, clear_counter;
	uint32_t fence_ne, fence_se, fence_sw, fence_nw, field_type, field_industry;
	int32_t tile_z;
	uint32_t tropic_zone, clear_ground, tile_type, may_have_road, station_type, tile_flat;
};
static void ObserveMapLeaves(uint32_t index, MapLeafOracle *out) noexcept
{
	TileIndex tile{index};
	*out = {};
	auto [slope, z] = GetTileSlopeZ(tile);
	out->slope = slope; out->z = z;
	out->tile_z = GetTileZ(tile); out->tropic_zone = GetTropicZone(tile);
	out->tile_type = GetTileType(tile); out->may_have_road = MayHaveRoad(tile); out->tile_flat = IsTileFlat(tile);
	if (IsTileType(tile, MP_STATION)) out->station_type = to_underlying(GetStationType(tile));
	if (IsTileType(tile, MP_WATER)) {
		out->water_class = to_underlying(GetWaterClass(tile));
		out->coast = IsCoast(tile); out->non_flooding = IsNonFloodingWaterTile(tile);
	}
	out->normal_road = IsNormalRoadTile(tile);
	if (out->normal_road) {
		out->directions = GetDisallowedRoadDirections(tile); out->works = HasRoadWorks(tile);
		out->road_bits = GetRoadBits(tile, RTT_ROAD); out->tram_bits = GetRoadBits(tile, RTT_TRAM);
	}
	if (MayHaveRoad(tile)) {
		out->has_road = HasTileRoadType(tile, RTT_ROAD); out->has_tram = HasTileRoadType(tile, RTT_TRAM);
	}
	if (IsTileType(tile, MP_TREES)) {
		out->tree_ground = GetTreeGround(tile); out->tree_density = GetTreeDensity(tile); out->tree_type = GetTreeType(tile); out->tree_count = GetTreeCount(tile); out->tree_growth = to_underlying(GetTreeGrowth(tile));
	}
	if (IsTileType(tile, MP_CLEAR)) {
		out->clear_snow = IsSnowTile(tile); out->clear_density = GetClearDensity(tile); out->clear_counter = GetClearCounter(tile);
		out->clear_ground = GetClearGround(tile);
		if (IsClearGround(tile, CLEAR_FIELDS)) {
			out->fence_ne = GetFence(tile, DIAGDIR_NE); out->fence_se = GetFence(tile, DIAGDIR_SE); out->fence_sw = GetFence(tile, DIAGDIR_SW); out->fence_nw = GetFence(tile, DIAGDIR_NW);
			out->field_type = GetFieldType(tile); out->field_industry = GetIndustryIndexOfField(tile).base();
		}
	}
}
extern "C" uint8_t openttd_test_map_read_probe(const OpenTTDMapStorage *, const OpenTTDSharedServices *, uint32_t, void (*)(uint32_t) noexcept, void (*)(uint32_t, MapLeafOracle *) noexcept);
TEST_CASE("Rust map fields preserve native helpers, mutation and reset")
{
	for (const uint size : {64U, 128U}) {
		Map::Allocate(size, 64);
		const auto statics = _rust_map;
		CHECK(statics.extended != nullptr);
		for (const TileIndex tile : {TileXY(1, 1), TileIndex{Map::Size() - 1}}) {
			for (const TileType kind : {MP_CLEAR, MP_RAILWAY, MP_ROAD, MP_TREES, MP_STATION, MP_WATER, MP_VOID, MP_TUNNELBRIDGE}) {
				for (uint value = 0; value < 256; value++) {
					Tile t{tile};
					t.type() = (kind << 4) | (value & 3);
					t.m1() = value; t.m2() = value * 257; t.m3() = value;
					t.m4() = value; t.m5() = kind == MP_ROAD ? value & 63 : value; t.m6() = value;
					t.m8() = value * 257;
					SetTileHeight(tile, value);
					CHECK(openttd_test_map_read_probe(&statics, &GetRustSharedServices(), tile.base(), [](uint32_t) noexcept {}, ObserveMapLeaves));
					auto unchecked = statics;
					unchecked.assertions = false;
					CHECK(openttd_test_map_read_probe(&unchecked, &GetRustSharedServices(), tile.base(), [](uint32_t) noexcept {}, ObserveMapLeaves));
				}
			}
		}
	}
	Map::Allocate(64, 64);
}
TEST_CASE("Rust movement map context rereads native mutations within an entry")
{
	for (const uint size : {64U, 128U}) {
		Map::Allocate(size, 64);
		for (const bool assertions : {false, true}) {
			auto statics = _rust_map;
			statics.assertions = assertions;
			for (const TileIndex tile : {TileXY(1, 1), TileIndex{Map::Size() - 1}}) {
				for (const TileType kind : {MP_CLEAR, MP_ROAD, MP_STATION, MP_TUNNELBRIDGE}) { // A clear tile's m5 mutation changes its ground.
					for (const bool change_type : {false, true}) {
						Tile t{tile};
						t.type() = kind << 4 | TROPICZONE_DESERT;
						t.m3() = 3; t.m4() = INVALID_ROADTYPE;
						t.m5() = kind == MP_TUNNELBRIDGE ? TRANSPORT_ROAD << 2 : 3;
						t.m6() = kind == MP_STATION ? static_cast<uint8_t>(StationType::Truck) << 3 : 0;
						t.m8() = INVALID_ROADTYPE << 6;
						const auto mutate_fields = [](uint32_t index) noexcept {
							Tile t{TileIndex{index}};
							t.m3() = 12; t.m4() = 0; t.m5() = 0x3C;
							t.m6() = 6 << 3; t.m8() = 0; const uint x = TileX(TileIndex{index}), y = TileY(TileIndex{index}), x1 = std::min(x + 1, Map::MaxX()), y1 = std::min(y + 1, Map::MaxY()); for (const TileIndex corner : {TileXY(x, y), TileXY(x1, y), TileXY(x, y1), TileXY(x1, y1)}) SetTileHeight(corner, TileHeight(corner) + 1); // Every corner rises: GetTileZ changes.
						};
						const auto mutate_type = [](uint32_t index) noexcept {
							Tile t{TileIndex{index}};
							t.type() = MP_CLEAR << 4;
						};
						CHECK(openttd_test_map_read_probe(&statics, &GetRustSharedServices(), tile.base(), change_type ? +mutate_type : +mutate_fields, ObserveMapLeaves));
					}
				}
			}
		}
	}
	Map::Allocate(64, 64);
}

TEST_CASE("Rust production pixel entries observe live native corners and reallocation")
{
	const Slope slopes[]{SLOPE_FLAT, SLOPE_W, SLOPE_S, SLOPE_SW, SLOPE_E, SLOPE_EW, SLOPE_SE, SLOPE_WSE, SLOPE_N, SLOPE_NW, SLOPE_NS, SLOPE_ENW, SLOPE_NE, SLOPE_SEN, SLOPE_NWS, SLOPE_STEEP_W, SLOPE_STEEP_S, SLOPE_STEEP_E, SLOPE_STEEP_N};
	for (uint width : {64U, 128U}) {
		Map::Allocate(width, 64);
		for (TileIndex t : {TileXY(1, 1), TileXY(Map::MaxX(), Map::MaxY())}) {
			const uint x = TileX(t), y = TileY(t);
			const uint east = std::min(x + 1, Map::MaxX()), south = std::min(y + 1, Map::MaxY());
			for (Slope slope : slopes) {
				SetTileHeight(t, 3 + GetSlopeZInCorner(slope, CORNER_N));
				SetTileHeight(TileXY(east, y), 3 + GetSlopeZInCorner(slope, CORNER_W));
				SetTileHeight(TileXY(x, south), 3 + GetSlopeZInCorner(slope, CORNER_E));
				SetTileHeight(TileXY(east, south), 3 + GetSlopeZInCorner(slope, CORNER_S));
				for (TileType kind : {MP_CLEAR, MP_TREES, MP_STATION, MP_VOID}) {
					Tile{t}.type() = kind << 4;
					auto [native_slope, z] = GetTilePixelSlope(t);
					for (int frac : {0, 8, 15}) {
						const int px = x * TILE_SIZE + frac, py = y * TILE_SIZE + frac;
						const int expected = kind == MP_STATION ? GetTileMaxPixelZ(t) : z + GetPartialPixelZ(frac, frac, native_slope);
						CHECK(openttd_rust_movement_pixel_z(&GetRustMovementServices(), px, py, false) == expected);
					}
				}
			}
			Tile{t}.type() = MP_CLEAR << 4;
			SetTileHeight(t, 9);
			SetTileHeight(TileXY(east, y), 9);
			SetTileHeight(TileXY(x, south), 9);
			SetTileHeight(TileXY(east, south), 9);
			auto [slope, z] = GetTilePixelSlope(t);
			CHECK(openttd_rust_movement_pixel_z(&GetRustMovementServices(), x * TILE_SIZE, y * TILE_SIZE, false) == z + static_cast<int>(GetPartialPixelZ(0, 0, slope)));
		}
	}
	Map::Allocate(64, 64);
}
