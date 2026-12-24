/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/* Real Action2 programs through house callbacks, plus native state inputs absent
 * from external-GRF-free saves. Every transient spec/group is restored. */
#ifdef WITH_RUST
#include "tests/station_spatial_fixture.hpp"
#include "rust/landscape_generation_frame.hpp"
extern "C" void openttd_test_tile_loop(const OpenTTDGenerationLoop *input);
static void RebuildTownCaches() { openttd_rust_house_rebuild_caches(&GetRustTownServices(), &GetRustSharedServices()); }
#else
#include "landscape.h"
extern TileIndex _cur_tileloop_tile;
extern void RebuildTownCaches();
#endif
#include "newgrf_house.h"
#include "grf-file-fixture.hpp"
#include "house-spec-fixture.hpp"
#include "vehicle-record-fixture.hpp"
#include "newgrf_town.h"
#include "station_map.h"
/* One scheduler batch from `tile` with every tile but the house's four `parts` void in
 * both games: TileLoopNorth recurses to the other three parts, where the original asserts a
 * house tile. Void tiles flood no neighbour above sea level and draw no random bits. */
/* Run the tile loop over `tile` with only the four parts on the map; `standing`, where given,
 * is whether `tile` is still a house before the other tiles' types come back. */
static void HouseResolverTileLoop(TileIndex tile, const std::array<TileIndex, 4> &parts, bool *standing = nullptr)
{
	std::vector<uint8_t> types;
	for (const TileIndex at : Map::Iterate()) {
		Tile one(at); types.push_back(one.type());
		if (std::ranges::find(parts, at) == parts.end()) one.type() = MP_VOID << 4;
	}
	AutoRestoreBackup<decltype(TimerGameTick::counter)> tick(TimerGameTick::counter, 1);
#ifdef WITH_RUST
	auto &cursor = *openttd_rust_tile_loop_cursor();
	const auto saved_cursor = cursor;
	cursor = tile.base();
	RustGenerationLoop loop;
	openttd_test_tile_loop(&loop.view);
#else
	auto &cursor = _cur_tileloop_tile;
	const auto saved_cursor = cursor;
	cursor = tile;
	RunTileLoop();
#endif
	cursor = saved_cursor;
	if (standing != nullptr) *standing = IsTileType(tile, MP_HOUSE);
	uint i = 0;
	for (const TileIndex at : Map::Iterate()) Tile(at).type() = types[i++];
}
static void HouseResolverScenario(const std::vector<std::pair<TileIndex, HouseID>> &sites)
{
	auto require = [](bool condition) { if (!condition) std::abort(); };
#ifdef WITH_RUST
	auto reset_classes = [] {
		openttd_rust_house_resolver_exchange(&GetHouseResolverServices());
		openttd_rust_house_classes_reset();
	};
	auto allocate_class = openttd_rust_house_class_allocate;
#else
	auto reset_classes = ResetHouseClassIDs;
	auto allocate_class = AllocateHouseClassID;
#endif
	auto origin = std::ranges::find_if(sites, [](const auto &s) { return GetHouseSpec(s.second)->building_flags.Test(BuildingFlag::Size2x2); });
	require(origin != sites.end());
	const TileIndex tile = origin->first;
	Town *town = GetTownByTile(tile);
	const HouseID old_size = static_cast<HouseID>(GetHouseSpecs().size());
	const HouseID first = old_size + 3;
	std::array<TileIndex, 4> parts{tile, tile + TileDiffXY(0, 1), tile + TileDiffXY(1, 0), tile + TileDiffXY(1, 1)};
	std::array<HouseID, 4> old_ids;
	std::array<EntityIDMapping, 4> old_mappings;
	FixtureGRFFile grf, foreign; grf.grfid = 0x40912345; grf.grf_version = 8; foreign.grfid = 0x40954321; foreign.grf_version = 7;
	const CargoType cargo = GetCargoTypeByLabel(CT_PASSENGERS);
	require(IsValidCargoType(cargo)); FixtureAssign(grf.cargo_list, {CT_PASSENGERS});
	reset_classes();
	require(allocate_class(42, grf.grfid) == 1 && allocate_class(42, foreign.grfid) == 2 && allocate_class(42, grf.grfid) == 1);
	reset_classes();
	require(allocate_class(7, foreign.grfid) == 1 && allocate_class(42, grf.grfid) == 2);
	ResizeHouseSpecs(first + 4);
	for (size_t i = 0; i < parts.size(); ++i) {
		old_ids[i] = GetHouseType(parts[i]);
		old_mappings[i] = _house_mngr.mappings[first + i];
		_house_mngr.mappings[first + i] = {.grfid = grf.grfid, .entity_id = static_cast<uint16_t>(0x45 + i), .substitute_id = old_ids[i]};
		CopyHouseSpec(GetHouseSpec(first + i), GetHouseSpec(old_ids[i]));
		auto *spec = GetHouseSpec(first + i);
		spec->grf_prop.grffile = &grf; spec->grf_prop.grfid = grf.grfid; spec->grf_prop.local_id = 0x345 + i; spec->class_id = 2;
		SetHouseType(parts[i], first + i);
	}
	RebuildTownCaches();
	fmt::print(stderr, "HOUSE_RESOLVER class-reset true\n");
	FixtureStack<CallbackResultSpriteGroup> result(7), error(0x7FFE);
	FixtureStack<DeterministicSpriteGroup> program;
	program.size = DSG_SIZE_DWORD; program.var_scope = VSG_SCOPE_SELF;
	program.default_result.group = FixtureBase(&result); program.error_group = FixtureBase(&error);
	int32_t offset = 0;
	auto run = [&](const char *label, CallbackID callback, uint8_t variable, uint8_t parameter, bool prospective, TileIndex where, int view = 0, VarSpriteGroupScope scope = VSG_SCOPE_SELF) {
		program.var_scope = scope;
		FixtureAssign(program.adjusts, {
			{.operation = DSGA_OP_RST, .variable = variable, .parameter = parameter, .and_mask = UINT32_MAX},
			{.operation = DSGA_OP_STO, .variable = 0x1A, .and_mask = 0x101},
		});
		if (variable == 0x64) {
			std::vector<DeterministicSpriteGroupAdjust> adjusts{
				{.operation = DSGA_OP_RST, .variable = 0x1A, .and_mask = static_cast<uint32_t>(offset)},
				{.operation = DSGA_OP_STO, .variable = 0x1A, .and_mask = 0x100},
			};
			auto old = FixtureCopy(program.adjusts);
			adjusts.insert(adjusts.end(), old.begin(), old.end());
			FixtureAssign(program.adjusts, adjusts);
		}
		GetHouseSpec(first)->grf_prop.SetSpriteGroup(StandardSpriteGroup::Default, FixtureBase(&program));
		GetHouseSpec(first)->grf_prop.SetSpriteGroup(StandardSpriteGroup::Purchase, FixtureBase(&program));
		std::array<int32_t, 2> registers{};
		uint16_t cb = GetHouseCallback(callback, 0x1234, 0x5678, first, town, where, registers, prospective, 0xA5, CargoTypes{1} << cargo, view);
		fmt::print(stderr, "HOUSE_RESOLVER {} {:X} {} {} {} {}\n", label, variable, parameter, cb, registers[0], registers[1]);
		require(cb == 7 || cb == 0x7FFE);
		return static_cast<uint32_t>(registers[1]);
	};
	for (uint8_t var : {0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x60, 0x61, 0x62, 0x63, 0x66, 0x67}) {
		run("construction", CBID_HOUSE_ALLOW_CONSTRUCTION, var, 0, true, tile);
		run("production", CBID_HOUSE_PRODUCE_CARGO, var, 0, false, tile);
		run("prototype", CBID_HOUSE_ALLOW_CONSTRUCTION, var, 0, true, INVALID_TILE, 5);
	}
	require(run("local-mapping", CBID_HOUSE_PRODUCE_CARGO, 0x61, 0x45, false, tile) == 0x04040101);
	GetHouseSpec(first + 1)->grf_prop.grffile = &foreign;
	run("foreign-house", CBID_HOUSE_PRODUCE_CARGO, 0x66, 0x10, false, tile);
	GetHouseSpec(first + 1)->grf_prop.grffile = nullptr;
	run("missing-house-file", CBID_HOUSE_PRODUCE_CARGO, 0x66, 0x10, false, tile);
	require(run("missing-house-grfid", CBID_HOUSE_PRODUCE_CARGO, 0x67, 0x10, false, tile) == grf.grfid);
	GetHouseSpec(first + 1)->grf_prop.grffile = &grf;
	/* Construction checks run over unrelated houses; random bits/triggers must
	 * use the supplied prospective state rather than the existing map fields. */
	FixtureStack<RandomizedSpriteGroup> random;
	random.var_scope = VSG_SCOPE_SELF; random.lowest_randbit = 0; random.triggers = 1;
	FixtureStack<CallbackResultSpriteGroup> zero(10), one(11); FixtureAssign(random.groups, {FixtureBase(&zero), FixtureBase(&one)});
	GetHouseSpec(first)->grf_prop.SetSpriteGroup(StandardSpriteGroup::Purchase, FixtureBase(&random));
	require(GetHouseCallback(CBID_HOUSE_ALLOW_CONSTRUCTION, 0, 0, first, town, tile, {}, true, 0xA5) == 11);
	GetHouseSpec(first)->grf_prop.SetSpriteGroup(StandardSpriteGroup::Default, FixtureBase(&random));
	HouseResolverObject rerandom(first, tile, town, CBID_RANDOM_TRIGGER);
	rerandom.SetWaitingRandomTriggers(HouseRandomTriggers{1}); rerandom.ResolveRerandomisation();
	fmt::print(stderr, "HOUSE_RESOLVER random {} {} true\n", rerandom.GetReseedSum(), rerandom.GetUsedRandomTriggers().base());
	/* The production rerandomisation: TileLoop_Town's NewHouseTileLoop triggers TileLoop, which
	 * the group (triggers 1, RSG_CMP_ANY) consumes and reseeds bit 0 for, then TileLoopNorth,
	 * which it leaves waiting. The rebuild countdown is held off. */
	{
		AutoRestoreBackup<uint16_t> rebuild(town->time_until_rebuild, UINT16_MAX);
		const uint8_t old_time = GetHouseProcessingTime(tile);
		const uint8_t old_bits = GetHouseRandomBits(tile);
		const HouseRandomTriggers old_triggers = GetHouseRandomTriggers(tile);
		SetHouseProcessingTime(tile, 0); SetHouseRandomTriggers(tile, {}); SetHouseRandomBits(tile, 0xFE);
		HouseResolverTileLoop(tile, parts);
		const uint8_t bits = GetHouseRandomBits(tile);
		const HouseRandomTriggers triggers = GetHouseRandomTriggers(tile);
		require(GetHouseType(tile) == first && triggers.base() == 2 && (bits & 0xFE) == 0xFE);
		fmt::print(stderr, "HOUSE_RESOLVER tile-loop {} {}\n", bits, triggers.base());
		SetHouseProcessingTime(tile, old_time); SetHouseRandomBits(tile, old_bits); SetHouseRandomTriggers(tile, old_triggers);
		fmt::print(stderr, "HOUSE_RESOLVER tile-loop-rerandomised true\n");
	}
	/* No other house shares this file: all four parts of the origin must be
	 * excluded, even when queried from the south-east part. */
	for (size_t i = 0; i < parts.size(); ++i) {
		HouseResolverObject query(first + i, parts[i], town);
		bool available = true;
		uint32_t distance = query.GetScope()->GetVariable(0x65, 0x83, available);
		require(available && distance == 0);
	}
	run("origin-exclusion", CBID_HOUSE_PRODUCE_CARGO, 0x65, 0x83, false, tile);
	for (TileIndex nearby : SpiralTileSequence(tile, 9)) {
		if (!IsTileType(nearby, MP_HOUSE) || std::ranges::find(parts, nearby) != parts.end()) continue;
		HouseID old = GetHouseType(nearby); SetHouseType(nearby, first);
		require(run("nearest-match", CBID_HOUSE_PRODUCE_CARGO, 0x65, 0x84, false, tile) == DistanceManhattan(tile, nearby));
		SetHouseType(nearby, old); break;
	}
	town->cache.building_counts.id_count[first] = UINT16_MAX;
	town->cache.building_counts.class_count[2] = UINT16_MAX;
	require(run("count-clamps", CBID_HOUSE_PRODUCE_CARGO, 0x44, 0, false, tile) == 0x04FF01FF);

	/* Ordered StationFinder must OR canonical acceptance histories. It is
	 * call-local, independent of TileLoop_Town's static finder. Four one-tile
	 * rail stations within reach of every part take CmdBuildRailStation's
	 * rectangle and tile steps; the settings-path catchment recompute enters
	 * them in the town's nearby set. The replaced tiles are restored afterwards. */
	struct SavedTile { TileIndex tile; uint8_t type, height, m1, m3, m4, m5, m6, m7; uint16_t m2, m8; };
	std::vector<SavedTile> saved;
	std::vector<Station *> stations;
	const std::array<uint8_t, 4> states{4, 8, 16, 32};
	TileArea nearby(tile, 2, 2);
	nearby.Expand(3);
	for (TileIndex near : nearby) {
		if (stations.size() == states.size()) break;
		if (!IsTileType(near, MP_CLEAR) && !IsTileType(near, MP_TREES) && !(IsTileType(near, MP_ROAD) && IsNormalRoad(near))) continue;
		require(Station::CanAllocateItem());
		Tile raw(near);
		saved.push_back({near, raw.type(), raw.height(), raw.m1(), raw.m3(), raw.m4(), raw.m5(), raw.m6(), raw.m7(), raw.m2(), raw.m8()});
		Station *station = new Station(near);
#ifdef WITH_RUST
	openttd_test_station_insert(&GetRustSharedServices(), &station->Record());
#else
	_station_kdtree.Insert(station->index);
#endif
	FIXTURE_FIELD(station, town) = town; FIXTURE_FIELD(station, owner) = OWNER_NONE;
		FIXTURE_FIELD(station, goods)[cargo].status = GoodsEntry::States{states[stations.size()]};
		FIXTURE_FIELD(station, rect).BeforeAddTile(near, StationRect::ADD_FORCE);
		MakeRailStation(near, OWNER_NONE, station->index, AXIS_X, 0, RAILTYPE_RAIL);
		FIXTURE_FIELD(station, train_station) = TileArea(near, 1, 1); FIXTURE_FIELD(station, facilities).Set(StationFacility::Train);
		stations.push_back(station);
	}
	require(stations.size() == states.size());
	Station::RecomputeCatchmentForAll();
	for (Station *station : stations) require(FixtureStationsNear(town).find(station) != FixtureStationsNear(town).end());
	offset = 0;
	require(run("acceptance-history", CBID_HOUSE_ANIMATION_TRIGGER_WATCHED_CARGO_ACCEPTED, 0x64, 0, false, tile) == 31);
	offset = 0xFFFF;
	require(run("signed-offset", CBID_HOUSE_ANIMATION_TRIGGER_WATCHED_CARGO_ACCEPTED, 0x64, 0, false, parts[3]) == 31);
	run("invalid-cargo", CBID_HOUSE_ANIMATION_TRIGGER_WATCHED_CARGO_ACCEPTED, 0x64, 255, false, tile);
	for (auto *station : stations) delete station;
	for (const SavedTile &t : saved) {
		Tile raw(t.tile);
		raw.type() = t.type; raw.height() = t.height; raw.m1() = t.m1; raw.m2() = t.m2; raw.m3() = t.m3; raw.m4() = t.m4; raw.m5() = t.m5; raw.m6() = t.m6; raw.m7() = t.m7; raw.m8() = t.m8;
	}
	/* Preserve signed ratings, high-byte aliases, transported percentages,
	 * native history periods and null/unavailable parent behavior. */
	const auto old_rating = town->ratings[0]; town->ratings[0] = -1234;
	const auto old_received = town->received; const auto old_population = town->cache.population;
	town->cache.population = UINT32_MAX;
	town->received[TAE_FOOD].new_act = 0xABCD; town->received[TAE_FOOD].old_act = 0x5678;
	town->received[TAE_WATER].new_act = 0x2345; town->received[TAE_WATER].old_act = 0xFEDC;

	for (CargoLabel label : {CT_PASSENGERS, CT_MAIL}) {
		CargoType type = GetCargoTypeByLabel(label); if (!IsValidCargoType(type)) continue;
		auto &supply = FixtureSupplied(town, type);
		supply.history[THIS_MONTH].production = 100000; supply.history[THIS_MONTH].transported = 45678;
		supply.history[LAST_MONTH].production = 456; supply.history[LAST_MONTH].transported = 123;
	}

	for (uint8_t var : {0x40, 0x41, 0x80, 0x81, 0x82, 0x83, 0x8A, 0x92, 0x93, 0x94, 0x95, 0x9C, 0x9D, 0x9E, 0x9F, 0xAE, 0xB2, 0xB6, 0xB9, 0xBA, 0xBB, 0xBC, 0xBD, 0xBE, 0xBF, 0xC0, 0xC1, 0xC2, 0xC3, 0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xCB, 0xCC, 0xCD, 0xCE, 0xCF, 0xD0, 0xD1, 0xD2, 0xD3, 0xD4, 0xD5, 0xFF}) {
		run("parent", CBID_HOUSE_ALLOW_CONSTRUCTION, var, 0, true, tile, 0, VSG_SCOPE_PARENT);
	}
	town->ratings[0] = old_rating; town->received = old_received; town->cache.population = old_population;
	HouseResolverObject future(first, tile, town, CBID_HOUSE_ALLOW_CONSTRUCTION, 0, 0, true);
	const size_t psa_count = town->psa_list.size(); future.GetScope(VSG_SCOPE_PARENT)->StorePSA(0, 409);
	require(psa_count == town->psa_list.size());
	program.var_scope = VSG_SCOPE_PARENT;
	FixtureAssign(program.adjusts, {{.operation = DSGA_OP_RST, .variable = 0x1A, .and_mask = 409}, {.operation = DSGA_OP_STOP, .variable = 0x1A, .and_mask = 3}});
	GetHouseSpec(first)->grf_prop.SetSpriteGroup(StandardSpriteGroup::Purchase, FixtureBase(&program));
	require(GetHouseCallback(CBID_HOUSE_ALLOW_CONSTRUCTION, 0, 0, first, town, tile, {}, true) == 7 && psa_count == town->psa_list.size());
	TownResolverObject null_town(&grf, nullptr, true); bool available = true;
	require(null_town.GetScope()->GetVariable(0x41, 0, available) == UINT32_MAX && !available);
	fmt::print(stderr, "HOUSE_RESOLVER parent-readonly-null true\n");
	/* Variable 0x7A reads the house's badges against the resolving file's badge list: list
	 * entry 1 is the house's badge, entry 0 is not, and entry 2 is past the list. */
	FixtureAssign(GetHouseSpec(first)->badges, {BadgeID{5}});
	FixtureAssign(grf.badge_list, {BadgeID{9}, BadgeID{5}});
	for (bool prospective : {false, true}) {
		const TileIndex where = prospective ? INVALID_TILE : tile;
		const CallbackID callback = prospective ? CBID_HOUSE_ALLOW_CONSTRUCTION : CBID_HOUSE_PRODUCE_CARGO;
		require(run("badge-listed", callback, 0x7A, 1, prospective, where) == 1);
		require(run("badge-absent", callback, 0x7A, 0, prospective, where) == 0);
		require(run("badge-past-list", callback, 0x7A, 2, prospective, where) == UINT32_MAX);
	}
	/* Callback 21 through TileLoop_Town's NewHouseTileLoop, from a version-8 file: a false
	 * answer continues to the processing-time write, a true one clears the house. The four
	 * tiles, the town's flags and its nearby stations come back afterwards. */
	{
		AutoRestoreBackup<uint16_t> rebuild(town->time_until_rebuild, UINT16_MAX);
		struct SavedPart { uint8_t type, height, m1, m3, m4, m5, m6, m7; uint16_t m2, m8; };
		std::array<SavedPart, 4> kept;
		for (size_t i = 0; i < parts.size(); ++i) {
			Tile raw(parts[i]);
			kept[i] = {raw.type(), raw.height(), raw.m1(), raw.m3(), raw.m4(), raw.m5(), raw.m6(), raw.m7(), raw.m2(), raw.m8()};
		}
		const TownFlags old_flags = town->flags;
		HouseSpec *spec = GetHouseSpec(first);
		const HouseCallbackMasks old_mask = spec->callback_mask;
		const uint8_t old_processing = spec->processing_time;
		spec->callback_mask.Set(HouseCallbackMask::Destruction);
		spec->processing_time = 5;
		FixtureStack<CallbackResultSpriteGroup> unanswered(CALLBACK_FAILED);
		for (uint16_t answer : {0, 1}) {
			/* Only callback 21 answers; every other callback fails. */
			FixtureStack<CallbackResultSpriteGroup> destroy(answer);
			FixtureStack<DeterministicSpriteGroup> select;
			select.size = DSG_SIZE_DWORD; select.var_scope = VSG_SCOPE_SELF;
			FixtureAssign(select.adjusts, {{.operation = DSGA_OP_RST, .variable = 0x0C, .and_mask = 0xFFFF}});
			FixtureAssign(select.ranges, {{{.group = FixtureBase(&destroy)}, CBID_HOUSE_DESTRUCTION, CBID_HOUSE_DESTRUCTION}});
			select.default_result.group = FixtureBase(&unanswered);
			spec->grf_prop.SetSpriteGroup(StandardSpriteGroup::Default, FixtureBase(&select));
			SetHouseProcessingTime(tile, 0);
			bool standing = false;
			HouseResolverTileLoop(tile, parts, &standing);
			fmt::print(stderr, "HOUSE_RESOLVER destruction {} {} {}\n", answer, standing, standing ? GetHouseProcessingTime(tile) : 0);
			require(standing == (answer == 0) && (!standing || GetHouseProcessingTime(tile) == 5));
		}
		for (size_t i = 0; i < parts.size(); ++i) {
			Tile raw(parts[i]);
			const SavedPart &t = kept[i];
			raw.type() = t.type; raw.height() = t.height; raw.m1() = t.m1; raw.m2() = t.m2; raw.m3() = t.m3; raw.m4() = t.m4; raw.m5() = t.m5; raw.m6() = t.m6; raw.m7() = t.m7; raw.m8() = t.m8;
		}
		town->flags = old_flags;
		spec->callback_mask = old_mask;
		spec->processing_time = old_processing;
		spec->grf_prop.SetSpriteGroup(StandardSpriteGroup::Default, FixtureBase(&program));
		Station::RecomputeCatchmentForAll();
		fmt::print(stderr, "HOUSE_RESOLVER destruction-callback true\n");
	}
	for (size_t i = 0; i < parts.size(); ++i) { SetHouseType(parts[i], old_ids[i]); _house_mngr.mappings[first + i] = old_mappings[i]; }
	ResizeHouseSpecs(old_size); reset_classes(); RebuildTownCaches();
	fmt::print(stderr, "HOUSE_RESOLVER construction-production-var44-var64-var65 true\n");
}
