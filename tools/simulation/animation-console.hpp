/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file animation-console.hpp The queue of animated tiles: its chunk with damaged input, its tiles removed by commands, and its state after a reload. */
#include "animated_tile_map.h"
#include "animated_tile_func.h"
#include "industrytype.h"
#include "industry_map.h"
#include "newgrf_house.h"
#include "newgrf_industrytiles.h"
#include "newgrf_station.h"
#include "newgrf_airporttiles.h"
#include "command-fixture.hpp"
#include "airport-spec-fixture.hpp"
#include "vehicle-record-fixture.hpp"
#include "newgrf_roadstop.h"
#include "timer/timer_game_tick.h"
#ifdef WITH_RUST
#include "rust/animation_ffi.h"
#include "rust/animation_save.hpp"
#include "saveload-codec-console.hpp"
static void InitializeAnimatedTiles() { openttd_rust_animation_initialize(); }
#else
extern std::vector<TileIndex> _animated_tiles;
#endif
#include "grf-file-fixture.hpp"
#include "object-spec-fixture.hpp"
#include "grf-config-fixture.hpp"
#include "house-spec-fixture.hpp"
#include "station-spec-fixture.hpp"
static std::vector<TileIndex> AnimationQueue()
{
#ifdef WITH_RUST
	std::vector<TileIndex> tiles;
	for (size_t i = 0; i < openttd_rust_animation_count(); ++i) tiles.emplace_back(openttd_rust_animation_at(i));
	return tiles;
#else
	return _animated_tiles;
#endif
}
static void RestoreAnimationQueue(const std::vector<TileIndex> &tiles)
{
	InitializeAnimatedTiles();
#ifdef WITH_RUST
	for (auto t : tiles) openttd_rust_animation_append(t.base());
#else
	_animated_tiles = tiles;
#endif
}
/** ANIT-only input stream; malformed cases terminate before the game can resume. */
struct AnimationInput : LoadFilter {
	std::vector<uint8_t> bytes;
	size_t position = 0;
	explicit AnimationInput(std::vector<uint8_t> bytes) : LoadFilter(nullptr), bytes(std::move(bytes)) {}
	size_t Read(uint8_t *out, size_t length) override {
		length = std::min(length, this->bytes.size() - this->position);
		std::copy_n(this->bytes.data() + this->position, length, out);
		this->position += length;
		return length;
	}
};
#ifdef WITH_RUST
struct AnimationOutput : SaveFilter {
	std::vector<uint8_t> bytes;
	AnimationOutput() : SaveFilter(nullptr) {}
	void Write(uint8_t *buf, size_t length) override { this->bytes.insert(this->bytes.end(), buf, buf + length); }
	void Finish() override {}
};
#endif
static void AnimationLoadProbe(std::string_view kind)
{
	const auto &handler = *SlFindChunkHandler('ANIT');
	RestoreAnimationQueue({TileIndex{333}, TileIndex{444}, TileIndex{555}});
#ifdef WITH_RUST
	ConsoleResetCodec(SLA_SAVE); _sl_version = SAVEGAME_VERSION;
	openttd_rust_saveload_dumper_open();
	SlSaveChunk(handler);
	AnimationOutput output;
	SlRaise(openttd_rust_saveload_flush(&_sl_services, &output));
	std::vector<uint8_t> bytes(output.bytes.begin() + 4, output.bytes.end());
#else
	_sl = {}; _sl.action = SLA_SAVE; _sl_version = SAVEGAME_VERSION;
	_sl.dumper = std::make_unique<MemoryDumper>();
	SlSaveChunk(handler);
	const auto size = _sl.dumper->GetSize();
	std::vector<uint8_t> bytes(_sl.dumper->blocks[0].get() + 4, _sl.dumper->blocks[0].get() + size);
#endif
	if (kind == "header") bytes = {CH_TABLE, 2, 0xFF}; // Invalid table field type, before vector decoding.
	if (kind == "partial") bytes.resize(bytes.size() - 5); // Two values decoded, third default-constructed.
	if (kind == "excess") { bytes.back() = 2; bytes.push_back(0); bytes.push_back(0); }
	if (kind == "fixed" || kind == "riff") {
		bytes = {CH_RIFF, 0, 0, 12, 0, 0, 1, 77, 0, 0, 1, 188};
		if (kind == "fixed") { bytes.resize(1028); bytes[2] = 4; bytes[3] = 0; }
	}
	RestoreAnimationQueue({TileIndex{11}, TileIndex{22}});
	if (AnimationQueue().size() != 2) std::abort();
	_sl_version = kind == "fixed" ? static_cast<SaveLoadVersion>(79) : kind == "riff" ? SLV_80 : SAVEGAME_VERSION;
#ifdef WITH_RUST
	ConsoleOpenReader(std::make_shared<AnimationInput>(std::move(bytes)));
#else
	_sl = {}; _sl.action = SLA_LOAD; _next_offs = 0;
	_sl.reader = std::make_unique<ReadBuffer>(std::make_shared<AnimationInput>(std::move(bytes)));
#endif
#ifdef WITH_RUST
	RustAnimationSave outer(false); // Load's nested staging must restore this exact active pointer on unwind.
#endif
	bool caught = false;
	try { SlLoadChunk(handler); } catch (const std::exception &) { caught = true; }
	bool restored = true;
#ifdef WITH_RUST
	restored = RustAnimationSave::active == &outer.tiles;
#endif
#ifdef WITH_RUST
	const auto action = _codec.action;
#else
	const auto action = _sl.action;
#endif
	if (!restored || AnimationQueue().empty() || caught != (kind != "valid" && kind != "fixed") || (caught && action != SLA_NULL)) std::abort();
	fmt::print(stderr, "OBJECT animation-load {} {} {} {} {} {}", kind, caught, action == SLA_NULL, restored, _sl.error_str, _sl.extra_msg);
	for (TileIndex tile : AnimationQueue()) fmt::print(stderr, " {}", tile.base());
	fmt::print(stderr, "\nOBJECT animation-load-complete {}\n", kind);
	std::fflush(stderr);
	std::_Exit(0); // SlNullPointers invalidates other pools; never return to play or normal shutdown.
}
static std::array<TileIndex, 6> AnimationFixtureTiles()
{
	std::array<TileIndex, 6> tiles; tiles.fill(INVALID_TILE);
	std::map<StationID, std::vector<TileIndex>> stops;
	for (TileIndex t : Map::Iterate()) {
		if (IsTileType(t, MP_HOUSE)) tiles[0] = t;
		if (IsTileType(t, MP_INDUSTRY)) tiles[1] = t;
		if (HasStationTileRail(t) && (tiles[2] == INVALID_TILE || FIXTURE_FIELD(BaseStation::GetByTile(t), train_station).w * FIXTURE_FIELD(BaseStation::GetByTile(t), train_station).h > FIXTURE_FIELD(BaseStation::GetByTile(tiles[2]), train_station).w * FIXTURE_FIELD(BaseStation::GetByTile(tiles[2]), train_station).h)) tiles[2] = t;
		if (IsTileType(t, MP_STATION) && IsAirport(t)) tiles[3] = t;
		if (IsAnyRoadStopTile(t)) stops[GetStationIndex(t)].push_back(t);
		if (IsTileType(t, MP_OBJECT)) tiles[5] = t;
	}
	size_t largest = 0; for (const auto &[id, members] : stops) if (members.size() > largest) { largest = members.size(); tiles[4] = members.front(); }
	if (std::ranges::find(tiles, INVALID_TILE) != tiles.end()) std::abort();
	return tiles;
}
static void AnimationReloadObservation()
{
	const auto queue = AnimationQueue(); if (queue.empty()) std::abort();
	fmt::print(stderr, "OBJECT animation-reload {} {} {}", queue.size(), _random.state[0], _random.state[1]);
	for (auto t : queue) fmt::print(stderr, " {}:{}:{}", t.base(), GetAnimationFrame(t), to_underlying(GetAnimatedTileState(t)));
	for (const auto *st : BaseStation::Iterate()) for (const auto &data : FIXTURE_FIELD(st, custom_roadstop_tile_data)) fmt::print(stderr, " r{}:{}:{}:{}", st->index.base(), data.tile.base(), data.random_bits, data.animation_frame);
	fmt::print(stderr, "\n");
}
#include "town_cmd.h"
#include "station_cmd.h"
#include "terraform_cmd.h"
void BuildOilRig(TileIndex tile);
static void AnimationLifecycleProbe(TileIndex scratch)
{
	const auto tiles = AnimationFixtureTiles();
	const auto queue = AnimationQueue();
	const std::array survivors{scratch + TileDiffXY(5, 9), scratch + TileDiffXY(6, 9)};
	for (auto t : survivors) { FixtureCanAllocateObject(); BuildObject(OBJECT_OWNED_LAND, t, _current_company); }
	AutoRestoreBackup<GameMode> editor(_game_mode, GM_EDITOR);
	auto exercise = [&](const char *key, TileIndex tile, auto operation) {
		for (auto t : AnimationQueue()) SetAnimatedTileState(t, AnimatedTileState::None);
		RestoreAnimationQueue({tile, survivors[0], survivors[1]});
		for (auto t : AnimationQueue()) SetAnimatedTileState(t, AnimatedTileState::Animated);
		auto observe = [&](const char *phase) {
			fmt::print(stderr, "OBJECT animation-lifecycle {} {} {}:{}", key, phase, tile.base(), to_underlying(GetAnimatedTileState(tile)));
			for (auto t : AnimationQueue()) fmt::print(stderr, " {}:{}", t.base(), to_underlying(GetAnimatedTileState(t)));
			fmt::print(stderr, "\n");
		};
		observe("before"); if (!operation()) std::abort(); observe("after");
		for (auto t : survivors) if (!IsTileType(t, MP_OBJECT) || GetAnimatedTileState(t) != AnimatedTileState::Animated || std::ranges::count(AnimationQueue(), t) != 1) std::abort();
	};
	exercise("house-replace", tiles[0], [&] { return CommandProc<CMD_PLACE_HOUSE>::Run(DoCommandFlag::Execute, tiles[0], 0, false, true).Succeeded() && IsTileType(tiles[0], MP_HOUSE); });
	exercise("house-clear", tiles[0], [&] { return Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, tiles[0]).Succeeded() && IsTileType(tiles[0], MP_CLEAR); });
	exercise("oilrig-convert", tiles[1], [&] { BuildOilRig(tiles[1]); return IsOilRig(tiles[1]); });
	TileIndex industry = INVALID_TILE; for (auto t : Map::Iterate()) if (IsTileType(t, MP_INDUSTRY) && GetTileZ(t) > 0 && GetTileSlope(t) == SLOPE_FLAT) { industry = t; break; }
	exercise("industry-terraform", industry, [&] { return std::get<0>(Command<CMD_TERRAFORM_LAND>::Do(DoCommandFlag::Execute, industry, SLOPE_N, false)).Succeeded(); });
	industry = INVALID_TILE; for (auto t : Map::Iterate()) if (IsTileType(t, MP_INDUSTRY)) { industry = t; break; }
	exercise("industry-clear", industry, [&] { return Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, industry).Succeeded() && !IsTileType(industry, MP_INDUSTRY); });
	for (auto [key, tile] : {std::pair{"rail-remove", tiles[2]}, {"roadstop-remove", tiles[4]}, {"airport-remove", tiles[3]}}) {
		if (std::string_view(key) == "airport-remove") { tile = scratch + TileDiffXY(0, 3); auto built = Command<CMD_BUILD_AIRPORT>::Do(DoCommandFlag::Execute, tile, AT_HELIPORT, 0, NEW_STATION, false); Result("lifecycle-airport-build", built); if (built.Failed()) std::abort(); }
		AutoRestoreBackup<CompanyID> owner(_current_company, GetTileOwner(tile));
		exercise(key, tile, [&] { return Command<CMD_LANDSCAPE_CLEAR>::Do({DoCommandFlag::Execute, DoCommandFlag::Bankrupt}, tile).Succeeded() && !IsTileType(tile, MP_STATION); });
	}
	TileIndex rail = INVALID_TILE; for (auto t : Map::Iterate()) if (HasStationTileRail(t)) { rail = t; break; }
	const auto rail_owner = GetTileOwner(rail);
	exercise("station-preserve", rail, [&] { ChangeTileOwner(rail, rail_owner, rail_owner); return HasStationTileRail(rail) && GetTileOwner(rail) == rail_owner; });
	exercise("station-remove", rail, [&] { ChangeTileOwner(rail, rail_owner, INVALID_OWNER); return !IsTileType(rail, MP_STATION); });
	TileIndex object = scratch + TileDiffXY(4, 9); FixtureCanAllocateObject(); BuildObject(OBJECT_OWNED_LAND, object, _current_company);
	exercise("object-preserve", object, [&] { ChangeTileOwner(object, _current_company, _current_company); return IsTileType(object, MP_OBJECT); });
	exercise("object-remove", object, [&] { ChangeTileOwner(object, _current_company, INVALID_OWNER); return !IsTileType(object, MP_OBJECT); });
	FixtureCanAllocateObject(); BuildObject(OBJECT_OWNED_LAND, object, _current_company);
	exercise("object-clear", object, [&] { return Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, object).Succeeded() && !IsTileType(object, MP_OBJECT); });
	for (auto t : AnimationQueue()) SetAnimatedTileState(t, AnimatedTileState::None);
	InitializeAnimatedTiles(); for (auto t : queue) if (MayAnimateTile(t)) AddAnimatedTile(t, false);
}
