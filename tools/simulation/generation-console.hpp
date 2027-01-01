/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file generation-console.hpp World generation through its own entry, its cancellations and callbacks, and heightmap inputs. */
#include "heightmap.h"
#include "landscape.h"
#include "openttd.h"
#include "fios.h"
#include "core/random_func.hpp"
#include "error-messages-fixture.hpp"
#include "strings_func.h"
#include <fstream>
#ifdef WITH_RUST
#include "rust/world_generation_ffi.h"
#include "rust/landscape_generation_frame.hpp"
#include "rust/session_native.hpp"
#include "tests/world_generation_probe.hpp"
static void GenerationSetAbort(GWAbortProc *proc) { openttd_test_world_set_abort_callback(proc); }
#else
extern "C" void __real__Z26SetGeneratingWorldProgress16GenWorldProgressj(GenWorldProgress, uint);
extern "C" void __real__Z31IncreaseGeneratingWorldProgress16GenWorldProgress(GenWorldProgress);
static void GenerationSetAbort(GWAbortProc *proc) { GenerateWorldSetAbortCallback(proc); }
#endif
static bool GenerationLoadHeightmap(DetailedFileType type, std::string_view filename)
{
#ifdef WITH_RUST
	return openttd_test_load_heightmap(&GetRustLandscapeGenerationServices(), type, RustByteSpan(filename)) != 0;
#else
	return LoadHeightmap(type, filename);
#endif
}
static bool generation_heightmap = false;
static uint generation_landscape_steps = 0, generation_river_steps = 0;
static void GenerationSnapshot(std::string_view name);
#include "progress.h"
#include "network/network.h"
#include "storage-fixture.hpp"
#include "game/game.hpp"
#include "game/game_config.hpp"
static bool generation_lifecycle = false, generation_rocky = false;
static int generation_target = -1, generation_done = 0, generation_outer_abort = 0;
static uint generation_warmup = 0, generation_script = 0;
static Randomizer generation_rough_previous;
static FixtureFreeStorage *generation_storage = nullptr;
static bool &GenerationModal() { extern bool _in_modal_progress; return _in_modal_progress; }
/* Whether a progress call saw the modal progress since this was last cleared. */
static bool generation_modal = false;
/* 1 where the clean-up of a generation ended the modal progress that its progress calls saw. */
static int GenerationCleanup() { return generation_modal && !GenerationModal(); }
static void GenerationOuterAbort() { generation_outer_abort++; }
static void GenerationDone() { generation_done++; }
static bool GenerationOuterProgress(GenWorldProgress stage, bool set)
{
	if (!generation_lifecycle) return false;
	if (GenerationModal()) generation_modal = true;
	if (stage == GWP_RUNTILELOOP && !set) generation_warmup++;
	if (stage == GWP_RUNSCRIPT && !set) generation_script++;
	if (stage == GWP_ROUGH_ROCKY) {
		if (set) { generation_rough_previous = _random; generation_rocky = false; }
		else {
			Randomizer next = generation_rough_previous;
			next.Next();
			if ((_random.state[0] != generation_rough_previous.state[0] || _random.state[1] != generation_rough_previous.state[1]) && (_random.state[0] != next.state[0] || _random.state[1] != next.state[1])) generation_rocky = true;
			generation_rough_previous = _random;
		}
	}
	bool cancel = (generation_target == 0 && stage == GWP_MAP_INIT && set) ||
		(generation_target == 1 && stage == GWP_ROUGH_ROCKY && !set && !generation_rocky) ||
		(generation_target == 2 && stage == GWP_ROUGH_ROCKY && !set && generation_rocky) ||
		(generation_target == 3 && stage == GWP_RUNTILELOOP && !set) ||
		(generation_target == 4 && stage == GWP_GAME_START && !set) ||
		(generation_target == 5 && stage == GWP_MAP_INIT && !set);
	if (!cancel) return false;
	generation_storage->StoreValue(0, 33);
	generation_target = -1;
	GenerationSetAbort(GenerationOuterAbort);
#ifdef WITH_RUST
	openttd_test_handle_generating_world_abortion();
	return true;
#else
	HandleGeneratingWorldAbortion();
	return false;
#endif
}
#ifdef WITH_RUST
static uint8_t GenerationProgressObserver(uint8_t is_set, uint8_t raw_stage, uint32_t total) noexcept
{
	GenWorldProgress stage = static_cast<GenWorldProgress>(raw_stage);
	if (is_set != 0) {
		if (generation_heightmap) {
			fmt::print(stderr, "GENERATION progress set {} {}\n", stage, total);
			if (stage == GWP_RIVER) GenerationSnapshot("heightmap-climate");
		}
		return GenerationOuterProgress(stage, true) ? 1 : 0;
	}
	if (generation_heightmap) {
		if (stage == GWP_LANDSCAPE) {
			++generation_landscape_steps;
			GenerationSnapshot("heightmap-progress");
		}
		if (stage == GWP_RIVER) ++generation_river_steps;
	}
	return GenerationOuterProgress(stage, false) ? 1 : 0;
}
#endif
#ifdef WITH_RUST
/** One generation in a frame of its own. */
static void GenerateWorld(GenWorldMode mode, uint size_x, uint size_y, bool reset_settings, GWDoneProc *const *callback)
{
	OpenTTDSessionFrame frame;
	openttd_rust_generate_world_abi(&GetRustSessionServices(), &frame, mode, size_x, size_y, reset_settings, callback);
	frame.Rethrow();
}
#endif
static void GenerationNative(GWDoneProc *const *callback = nullptr)
{
#ifdef WITH_RUST
	GenerateWorld(GWM_EMPTY, 64, 64, false, callback);
#else
	if (callback != nullptr) GenerateWorldSetCallback(*callback);
	GenerateWorld(GWM_EMPTY, 64, 64, false);
#endif
}
struct GenerationCallbackFailure {};
static int generation_callback_case, generation_callback_dispatch;
static void GenerationSecond() { generation_callback_dispatch = generation_callback_dispatch * 10 + 2; }
static void GenerationFirst()
{
	extern bool _in_modal_progress;
	generation_callback_dispatch = generation_callback_dispatch * 10 + 1;
	fmt::print(stderr, "GENERATION callback-stage {} {} {} {} {} {} {}\n", generation_callback_case, generation_callback_dispatch, _in_modal_progress, _generating_world, _current_company.base(), _local_company.base(), GenerationCleanup());
	if (generation_callback_dispatch != 1 || generation_callback_case < 3 || generation_callback_case > 6) return;
	GWDoneProc *replacement = generation_callback_case == 4 ? nullptr : GenerationSecond;
	GenerationNative(generation_callback_case == 3 ? nullptr : &replacement);
	if (generation_callback_case != 6) throw GenerationCallbackFailure{};
}
static void GenerationCallbacks()
{
	extern bool _in_modal_progress;
	for (generation_callback_case = 0; generation_callback_case < 8; generation_callback_case++) {
		generation_callback_dispatch = 0;
		generation_modal = false;
		_current_company = _local_company = COMPANY_SPECTATOR;
		GWDoneProc *first = GenerationFirst;
		GWDoneProc *replacement = generation_callback_case == 2 ? GenerationSecond : nullptr;
		GenerationModal() = true;
		GenerationNative(&first);
		if (generation_callback_case == 1 || generation_callback_case == 2) GenerationNative(&replacement);
		for (int attempt = 0; attempt < 2; attempt++) {
			GenerationModal() = generation_modal = false;
			bool caught = false;
			try { GenerationNative(generation_callback_case == 7 && attempt == 0 ? &replacement : nullptr); }
			catch (GenerationCallbackFailure &) { caught = true; }
			fmt::print(stderr, "GENERATION callback-result {} {} {} {} {} {} {} {} {}\n", generation_callback_case, attempt, generation_callback_dispatch, caught, _in_modal_progress, GenerationCleanup(), _generating_world, _current_company.base(), _local_company.base());
		}
	}
}
static void GenerationLifecycle()
{
	extern bool _in_modal_progress;
	bool saved_exit = _exit_game;
	AutoRestoreBackup<bool> modal(_in_modal_progress, false), dedicated(_network_dedicated, true);
	_exit_game = false;
	AutoRestoreBackup<SwitchMode> switching(_switch_mode, _switch_mode);
	generation_lifecycle = true;
#ifdef WITH_RUST
	openttd_test_observe_generation_progress(GenerationProgressObserver);
#endif
	/* Kinds 16 to 19 are one heightmap world in each climate, with rivers. */
	AutoRestoreBackup<LandscapeType> climate(_settings_game.game_creation.landscape, _settings_game.game_creation.landscape);
	AutoRestoreBackup<uint8_t> rivers(_settings_game.game_creation.amount_of_rivers, _settings_game.game_creation.amount_of_rivers), length(_settings_game.game_creation.min_river_length, _settings_game.game_creation.min_river_length);
	AutoRestoreBackup<uint8_t> snow(_settings_game.game_creation.snow_line_height, _settings_game.game_creation.snow_line_height);
	for (int kind = 0; kind < 20; kind++) {
		const bool heightmap = kind >= 16;
		if (heightmap) {
			_settings_game.game_creation.landscape = static_cast<LandscapeType>(kind - 16);
			_settings_game.game_creation.amount_of_rivers = 2;
			_settings_game.game_creation.min_river_length = 4;
		}
		_game_mode = kind < 6 || (kind >= 12 && kind <= 14) || heightmap ? GM_NORMAL : GM_EDITOR;
		_network_dedicated = kind != 14;
		_exit_game = false;
		_settings_game.game_creation.generation_seed = 12345;
		_settings_game.game_creation.se_flat_world_height = 41;
		_settings_game.game_creation.heightmap_height = 63;
		_settings_game.game_creation.land_generator = kind == 10 ? LG_ORIGINAL : LG_TERRAGENESIS;
		_settings_game.construction.map_height_limit = 0;
		_settings_game.construction.freeform_edges = kind % 2 == 0;
		_settings_game.difficulty.number_towns = 1;
		_settings_game.difficulty.industry_density = ID_FUND_ONLY;
		GenWorldMode mode = kind < 6 || kind == 10 || (kind >= 12 && kind <= 14) ? GWM_NEWGAME : kind == 8 || heightmap ? GWM_HEIGHTMAP : kind == 9 ? GWM_RANDOM : GWM_EMPTY;
		_file_to_saveload.name = heightmap ? std::string(std::getenv("HOME")) + "/wide.bmp" : "generation-missing.bmp";
		_file_to_saveload.ftype.detailed = DFT_HEIGHTMAP_BMP;
		generation_target = kind < 6 ? kind : kind == 14 ? 0 : -1;
		generation_done = generation_outer_abort = 0;
		generation_modal = false;
		generation_warmup = generation_script = generation_landscape_steps = generation_river_steps = 0;
		generation_heightmap = heightmap;
		FixtureFreeStorage storage;
		generation_storage = &storage;
		_current_company = _local_company = COMPANY_SPECTATOR;
		if (kind == 12 || kind == 13) GameConfig::GetConfig(GameConfig::SSS_FORCE_GAME)->Change(kind == 12 ? "GenerationSleep" : "GenerationCap");
#ifdef WITH_RUST
		GWDoneProc *done = GenerationDone;
		GenerateWorld(mode, 64, 64, false, &done);
#else
		GenerateWorldSetCallback(GenerationDone);
		GenerateWorld(mode, 64, 64, false);
#endif
		fmt::print(stderr, "GENERATION lifecycle {} {} {} {} {} {} {} {} {} {} {} {} {} {}\n", kind, mode, _settings_game.construction.map_height_limit, generation_done, GenerationCleanup(), generation_outer_abort, _current_company.base(), _local_company.base(), _generating_world, storage.GetValue(0), _exit_game.load(), generation_warmup, generation_script, _game_mode);
		GenerationSnapshot("lifecycle");
		generation_heightmap = false;
		if (heightmap) fmt::print(stderr, "GENERATION heightmap-world {} {} {}\n", _settings_game.game_creation.landscape, generation_landscape_steps, generation_river_steps);
		if (kind == 12 || kind == 13) { Game::Uninitialize(true); GameConfig::GetConfig(GameConfig::SSS_FORCE_GAME)->Change(std::nullopt); }
	}
	GenerationCallbacks();
#ifdef WITH_RUST
	openttd_test_observe_generation_progress(nullptr);
#endif
	generation_lifecycle = false; generation_target = -1; generation_storage = nullptr;
	_exit_game = saved_exit;
	_game_mode = GM_NORMAL;
	/* The enclosing new-game callback still owes its final progress increment. */
	GenerationModal() = true;
#ifdef WITH_RUST
	openttd_test_set_generating_world_progress(GWP_GAME_START, 1);
#else
	SetGeneratingWorldProgress(GWP_GAME_START, 1);
#endif
	_current_company = _local_company = COMPANY_SPECTATOR;
}

#ifndef WITH_RUST
extern "C" void __wrap__Z26SetGeneratingWorldProgress16GenWorldProgressj(GenWorldProgress stage, uint total)
{
	if (generation_heightmap) {
		fmt::print(stderr, "GENERATION progress set {} {}\n", stage, total);
		if (stage == GWP_RIVER) GenerationSnapshot("heightmap-climate");
	}
	GenerationOuterProgress(stage, true);
	__real__Z26SetGeneratingWorldProgress16GenWorldProgressj(stage, total);
}
extern "C" void __wrap__Z31IncreaseGeneratingWorldProgress16GenWorldProgress(GenWorldProgress stage)
{
	if (generation_heightmap) {
		if (stage == GWP_LANDSCAPE) {
			++generation_landscape_steps;
			GenerationSnapshot("heightmap-progress");
		}
		if (stage == GWP_RIVER) ++generation_river_steps;
	}
	GenerationOuterProgress(stage, false);
	__real__Z31IncreaseGeneratingWorldProgress16GenWorldProgress(stage);
}
#endif
static std::array<uint32_t, 10> GenerationTile(Tile t)
{
	return {t.type(), t.height(), t.m2(), t.m1(), t.m3(), t.m4(), t.m5(), t.m6(), t.m7(), t.m8()};
}
static void GenerationSnapshot(std::string_view name)
{
	uint64_t map = 14695981039346656037ULL;
	for (TileIndex tile : Map::Iterate()) for (uint32_t value : GenerationTile(Tile{tile})) map = (map ^ value) * 1099511628211ULL;
	fmt::print(stderr, "GENERATION map {} {} {} {} {} {} {} {}\n", name, map, _random.state[0], _random.state[1], _settings_game.construction.freeform_edges, _settings_game.game_creation.snow_line_height, _interactive_random.state[0], _interactive_random.state[1]);
}
/* Real PNG and BMP inputs listed by landscape.py: dimensions, then a full load, alternating rotation. */
static void GenerationInputs()
{
	std::string home = std::getenv("HOME");
	std::ifstream list(home + "/heightmap-inputs.txt");
	uint8_t rotate = HM_COUNTER_CLOCKWISE;
	for (std::string name; std::getline(list, name); rotate ^= 1) {
		DetailedFileType type = name.ends_with(".png") ? DFT_HEIGHTMAP_PNG : DFT_HEIGHTMAP_BMP;
		std::string path = home + "/heightmap-inputs/" + name;
		_settings_game.game_creation.heightmap_rotation = rotate;
		uint x = UINT_MAX, y = UINT_MAX;
		bool dimensions, loaded;
		size_t dimension_errors = PrintErrorMessagesOf("GENERATION error", [&] { dimensions = GetHeightmapDimensions(type, path, &x, &y); });
		size_t load_errors = PrintErrorMessagesOf("GENERATION error", [&] { loaded = GenerationLoadHeightmap(type, path); });
		fmt::print(stderr, "GENERATION input {} {} {} {} {} {} {}\n", name, dimensions, x, y, dimension_errors, loaded, load_errors);
		GenerationSnapshot("input");
	}
}
static bool GenerationScenario(std::span<std::string_view> args)
{
	if (args.size() != 2) return false;
	AutoRestoreBackup<Randomizer> interactive_seed(_interactive_random, _interactive_random);
	_interactive_random.SetSeed(12345);
	GenerationSnapshot("early");
	if (args[1] == "snapshot") return true;
	if (args[1] == "lifecycle") { GenerationLifecycle(); return true; }
	/* Nested probes must not replace the enclosing new-game progress stage. */
	extern bool _in_modal_progress; AutoRestoreBackup<bool> modal(_in_modal_progress, false);
	SavedRandomSeeds seeds; SaveRandomSeeds(&seeds);
	AutoRestoreBackup<uint8_t> rotation(_settings_game.game_creation.heightmap_rotation, _settings_game.game_creation.heightmap_rotation), height(_settings_game.game_creation.heightmap_height, 31);
	AutoRestoreBackup<bool> freeform(_settings_game.construction.freeform_edges, _settings_game.construction.freeform_edges);
	AutoRestoreBackup<uint8_t> limit(_settings_game.construction.map_height_limit, 32);
	std::vector<std::array<uint32_t, 10>> map; for (TileIndex tile : Map::Iterate()) map.push_back(GenerationTile(Tile{tile}));
	for (const char *aspect : {"wide", "tall"}) for (uint8_t rotate : {HM_COUNTER_CLOCKWISE, HM_CLOCKWISE}) for (bool edges : {false, true}) {
		_settings_game.game_creation.heightmap_rotation = rotate; _settings_game.construction.freeform_edges = edges;
		std::string filename = std::string(std::getenv("HOME")) + "/" + aspect + ".bmp";
		bool loaded = GenerationLoadHeightmap(DFT_HEIGHTMAP_BMP, filename);
		fmt::print(stderr, "GENERATION heightmap {} {} {} {}\n", aspect, rotate, edges, loaded);
		GenerationSnapshot("heightmap");
	}
	bool loaded;
	PrintErrorMessagesOf("GENERATION error", [&] { loaded = GenerationLoadHeightmap(DFT_HEIGHTMAP_BMP, "generation-missing.bmp"); });
	GenerationInputs();
	fmt::print(stderr, "GENERATION missing {}\n", loaded);
	for (TileIndex index : Map::Iterate()) {
		Tile t{index}; auto &v = map[index.base()];
		t.type() = v[0]; t.height() = v[1]; t.m2() = v[2]; t.m1() = v[3]; t.m3() = v[4]; t.m4() = v[5]; t.m5() = v[6]; t.m6() = v[7]; t.m7() = v[8]; t.m8() = v[9];
	}
	RestoreRandomSeeds(seeds);
	std::fflush(stderr); return true;
}
