/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file genworld.cpp Functions to generate a map. */

#include "stdafx.h"
#include "landscape.h"
#include "company_func.h"
#include "town_cmd.h"
#include "signs_cmd.h"
#include "3rdparty/nlohmann/json.hpp"
#include "strings_func.h"
#include "genworld.h"
#include "gfxinit.h"
#include "window_func.h"
#include "network/network.h"
#include "heightmap.h"
#include "viewport_func.h"
#include "timer/timer_game_calendar.h"
#include "timer/timer_game_tick.h"
#include "engine_func.h"
#include "water.h"
#include "video/video_driver.hpp"
#include "tilehighlight_func.h"
#include "saveload/saveload.h"
#include "void_map.h"
#include "town.h"
#include "newgrf.h"
#include "newgrf_house.h"
#include "core/random_func.hpp"
#include "core/backup_type.hpp"
#include "progress.h"
#include "error.h"
#include "game/game.hpp"
#include "game/game_instance.hpp"
#include "newgrf_railtype.h"
#include "newgrf_roadtype.h"
#include "string_func.h"
#include "thread.h"
#include "tgp.h"

#include "table/strings.h"

#include "rust/session_native.hpp"

#include "safeguards.h"


#include "rust/world_generation_ffi.h"
#include "industry.h"
#include "rust/landscape_generation_frame.hpp"
#include "rust/industry_generation_adapter.hpp"
#include "rust/services_object.h"
#include "rust/object_resolver_ffi.h"
#include "rust/company_services.h"
#include "rust/company_adapter.h"
#include "rust/settings_services.h"
#include "rust/environment_services.h"
#include "rust/presentation_services.h"
#include "rust/newgrf_storage_ffi.h"
#include "rust/services_map.h"
#include "rust/service_table_check.hpp"
#include "rust/town_data_ffi.h"
#include "rust/services_assert.h"
#include "abi-visit-OpenTTDTownDataServices.hpp"
#include "abi-visit-OpenTTDWorldServices.hpp"

static_assert(GWM_NEWGAME == 0 && GWM_EMPTY == 1 && GWM_RANDOM == 2 && GWM_HEIGHTMAP == 3 && LG_ORIGINAL == 0 && LG_TERRAGENESIS == 1 && CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY == 5 && CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY == 4 && MAP_HEIGHT_LIMIT_ORIGINAL == 15);
static_assert(GWP_MAP_INIT == 0 && GWP_LANDSCAPE == 1 && GWP_RIVER == 2 && GWP_ROUGH_ROCKY == 3 && GWP_TOWN == 4 && GWP_LAND_INDUSTRY == 5 && GWP_WATER_INDUSTRY == 6 && GWP_OBJECT == 7 && GWP_TREE == 8 && GWP_GAME_INIT == 9 && GWP_RUNTILELOOP == 10 && GWP_RUNSCRIPT == 11 && GWP_GAME_START == 12 && GWP_CLASS_COUNT == 13);
static_assert(GM_MENU == 0 && GM_EDITOR == 2 && SM_EDITOR == 4 && SM_MENU == 6 && WC_MODAL_PROGRESS == 66);
static_assert(MAP_HEIGHT_LIMIT_AUTO_MINIMUM == 30 && MAP_HEIGHT_LIMIT_AUTO_CEILING_ROOM == 15 && DEF_SNOWLINE_HEIGHT == 10 && MAX_MAP_HEIGHT_LIMIT == 255);
static_assert(GENERATE_NEW_SEED == UINT32_MAX && PSM_ENTER_GAMELOOP == 0 && PSM_LEAVE_GAMELOOP == 1);

void StartupCompanies();
void InitializeGame(uint size_x, uint size_y, bool reset_date, bool reset_settings);
std::exception_ptr TakeTreeGenerationException() noexcept;

struct RustWorldTownScratch { OpenTTDTownFoundingFrame frame; RustRoadCommandContext road; };
struct RustWorldObjectScratch { CommandCost out, tmp, aux; };
struct OpenTTDWorldFrame {
	std::exception_ptr cancellation;
	std::optional<Backup<CompanyID>> company;
	std::optional<OpenTTDLandscapeGenerationCall> landscape;
	std::optional<RustWorldTownScratch> town;
	std::optional<OpenTTDIndustryGenerationContext> industry;
	std::optional<RustWorldObjectScratch> objects;
	std::optional<OpenTTDSessionFrame> session;
};
/* Game::StartNew/GameLoop, completion callbacks, sprite loading, InitializeGame,
	* mode switching and SaveOrLoad may throw. Their native frames outlive Rust. */
template <typename F>
static bool WorldException(OpenTTDWorldFrame *frame, F &&operation) noexcept
{
	try { operation(); }
	catch (...) { frame->cancellation = std::current_exception(); return false; }
	return true;
}
static uint8_t WorldExceptionKind(OpenTTDWorldFrame *frame) noexcept
{
	if (!frame->cancellation) return 0;
	try { std::rethrow_exception(frame->cancellation); }
	catch (AbortGenerateWorldSignal &) { return 1; }
	catch (...) { return 2; }
}
const OpenTTDWorldServices &GetRustWorldServices() noexcept
{
	static const OpenTTDWorldServices services{
		.disasters = &DisasterServices(),
		.engines = &EngineServices(),
		.industry = &GetIndustryRustServices(),
		.industry_generation = &GetIndustryGenerationServices(),
		.landscape = &GetRustLandscapeGenerationServices(),
		.objects = &GetRustObjectServices(),
		.town = &GetRustTownFoundingServices(),

		.advance_tick = []() noexcept { TimerGameTick::counter++; },
		.busy = [](bool value) noexcept { SetMouseCursorBusy(value); },
		.close_windows = []() noexcept { CloseAllNonVitalWindows(); },
		.count_land = RustCountLandTiles,
		.dedicated = RustNetworkDedicated,
		.exit_game = RustExitGame,
		.hide_windows = []() noexcept { HideVitalWindows(); },
		.interactive_random = []() noexcept { return InteractiveRandom(); },
		.modal = RustHasModalProgress,
		.place_cursor = []() noexcept { SetObjectToPlace(SPR_CURSOR_ZZZ, PAL_NONE, HT_NONE, WC_MAIN_WINDOW, 0); },
		.prepare_progress = []() noexcept { PrepareGenerateWorldProgress(); },
		.random_seed = [](uint32_t value) noexcept { _random.SetSeed(value); },
		.randomizers = []() noexcept { ScriptObject::InitializeRandomizers(); },
		.reset_object = []() noexcept { ResetObjectToPlace(); },
		.reset_windows = RustResetWindowSystem,
		.script_exists = []() noexcept { return Game::GetInstance() != nullptr; },
		.script_sleeping = []() noexcept { return Game::GetInstance()->IsSleeping(); },
		.scroll = [](uint32_t tile) noexcept { ScrollMainWindowToTile(TileIndex(tile), true); },
		.set_exit = RustSetExitGame,
		.set_modal = [](bool value) noexcept { SetModalProgress(value); },
		.setup_windows = RustSetupColoursAndInitialWindow,
		.show_error = []() noexcept { ShowFirstError(); },
		.show_grf_error = []() noexcept { ShowNewGRFError(); },
		.show_progress = []() noexcept { ShowGenerateWorldProgress(); },
		.show_windows = []() noexcept { ShowVitalWindows(); },
		.startup_companies = []() noexcept { StartupCompanies(); },
		.string_widths = []() noexcept { LoadStringWidthTable(); },
		.unshow_error = []() noexcept { UnshowCriticalError(); },

		.callback = [](OpenTTDWorldFrame *f, GWDoneProc *proc) noexcept { return WorldException(f, [=] { proc(); }); },
		.company_valid = [](OpenTTDWorldFrame *f) noexcept { return f->company->IsValid(); },
		.exception_kind = WorldExceptionKind,
		.increase_progress = [](OpenTTDWorldFrame *f, GenWorldProgress p) noexcept { return RunGenerationProgress(f, [=] { RustIncreaseGeneratingWorldProgress(p); }); },
		.industry_begin = [](OpenTTDWorldFrame *f) noexcept { return &f->industry.emplace(); },
		.industry_end = [](OpenTTDWorldFrame *f) noexcept { f->cancellation = f->industry->cancellation; f->industry.reset(); },
		.initialize = [](OpenTTDWorldSetupFrame *f, uint32_t x, uint32_t y, bool reset) noexcept { try { InitializeGame(x, y, true, reset); } catch (...) { f->cancellation = std::current_exception(); return false; } return true; },
		.landscape_begin = [](OpenTTDWorldFrame *f) noexcept { auto &c = f->landscape.emplace(); return OpenTTDWorldLandscape{&c.frame, &c.heightmap.view}; },
		.landscape_end = [](OpenTTDWorldFrame *f) noexcept { f->cancellation = f->landscape->frame.cancellation; f->landscape.reset(); return !f->cancellation; },
		.load_sprites = [](OpenTTDWorldSetupFrame *f) noexcept { try { GfxLoadSprites(); } catch (...) { f->cancellation = std::current_exception(); return false; } return true; },
		.object_begin = [](OpenTTDWorldFrame *f) noexcept { auto &o = f->objects.emplace(); return OpenTTDWorldObject{RustCommandCost(&o.out), RustCommandCost(&o.tmp), RustCommandCost(&o.aux)}; },
		.object_end = [](OpenTTDWorldFrame *f) noexcept { f->objects.reset(); },
		.restore_company = [](OpenTTDWorldFrame *f) noexcept { f->company->Restore(); },
		.save = [](OpenTTDWorldFrame *f) noexcept { return WorldException(f, RustSaveDesyncGame); },
		.script_loop = [](OpenTTDWorldFrame *f) noexcept { return WorldException(f, [] { Game::GameLoop(); }); },
		.script_start = [](OpenTTDWorldFrame *f) noexcept { return WorldException(f, [] { Game::StartNew(); }); },
		.session_end = [](OpenTTDWorldFrame *f) noexcept { f->cancellation = f->session->exception; f->session.reset(); return !f->cancellation; },
		.session_frame = [](OpenTTDWorldFrame *f) noexcept { return &f->session.emplace(); },
		.set_progress = [](OpenTTDWorldFrame *f, GenWorldProgress p, uint32_t total) noexcept { return RunGenerationProgress(f, [=] { RustSetGeneratingWorldProgress(p, total); }); },
		.town_begin = [](OpenTTDWorldFrame *f) noexcept { auto &t = f->town.emplace(); return OpenTTDWorldTown{&t.frame, &t.frame.names, &t.road.view}; },
		.town_end = [](OpenTTDWorldFrame *f) noexcept { f->cancellation = f->town->frame.cancellation; f->town.reset(); return !f->cancellation; },
		.trash_company = [](OpenTTDWorldFrame *f) noexcept { f->company->Trash(); },
		.tree_end = [](OpenTTDWorldFrame *f) noexcept { f->cancellation = TakeTreeGenerationException(); },
	};
	return services;
}

static const OpenTTDTownDataServices &GetRustTownDataServices() noexcept;
bool CheckAbi_genworld() { return AbiServicesComplete(GetRustWorldServices()) && AbiServicesComplete(GetRustTownDataServices()); }

static_assert(sizeof(OpenTTDWorldFrame) <= sizeof(OpenTTDWorldFrameStorage));
static_assert(alignof(OpenTTDWorldFrame) <= alignof(OpenTTDWorldFrameStorage));
OpenTTDWorldFrame *RustWorldFrameBegin(OpenTTDWorldFrameStorage *storage) noexcept
{
	auto *frame = new (storage) OpenTTDWorldFrame;
	frame->company.emplace(_current_company, OWNER_NONE);
	return frame;
}
bool RustWorldFrameEnd(OpenTTDSessionFrame *parent, OpenTTDWorldFrame *frame, uint8_t result) noexcept
{
	if (result == 2) parent->exception = frame->cancellation;
	std::destroy_at(frame);
	return result != 2;
}
void GenerateWorld(GenWorldMode mode, uint size_x, uint size_y, bool reset_settings, GWDoneProc *const *callback)
{
	OpenTTDSessionFrame frame;
	openttd_rust_generate_world(&GetRustSessionServices(), &frame, mode, size_x, size_y, reset_settings, callback);
	frame.Rethrow();
}
void AbortGeneratingWorld() { openttd_rust_world_request_abort(); }
bool IsGeneratingWorldAborted() { return openttd_rust_world_aborted(&GetRustWorldServices()); }
void HandleGeneratingWorldAbortion()
{
	OpenTTDWorldFrame frame;
	if (!openttd_rust_world_handle_abort(&GetRustWorldServices(), &frame)) std::rethrow_exception(frame.cancellation);
	throw AbortGenerateWorldSignal();
}

/** Parsed document and current feature name for native command and presentation calls. */
struct OpenTTDTownDataFrame {
	nlohmann::json town_data;
	std::string name;
};
static_assert(TSZ_SMALL == 0 && to_underlying(TownExpandMode::Buildings) == 0 && to_underlying(TownExpandMode::Roads) == 1);
static bool TownDataLoad(OpenTTDTownDataFrame *frame) noexcept
{
	size_t filesize;
	auto f = FioFOpenFile(_file_to_saveload.name, "rb", HEIGHTMAP_DIR, &filesize);
	if (!f.has_value()) return false;
	std::string text(filesize, '\0');
	size_t len = fread(text.data(), filesize, 1, *f);
	f.reset();
	if (len != 1) return false;
	try {
		frame->town_data = nlohmann::json::parse(text);
	} catch (nlohmann::json::exception &) {
		return false;
	}
	return frame->town_data.is_array();
}
/* The original's type checks, in order, then its get_to conversions. */
static uint8_t TownDataFeature(OpenTTDTownDataFrame *frame, size_t index, OpenTTDTownDataFeature *out) noexcept
{
	if (index >= frame->town_data.size()) return OPENTTD_TOWN_DATA_END;
	auto &feature = frame->town_data[index];
	if (!feature.is_object()) return OPENTTD_TOWN_DATA_MALFORMED;
	if (!feature.contains("name") || !feature.at("name").is_string()) return OPENTTD_TOWN_DATA_MALFORMED;
	feature.at("name").get_to(frame->name);
	if (!feature.contains("population") || !feature.at("population").is_number() ||
			!feature.contains("city") || !feature.at("city").is_boolean() ||
			!feature.contains("x") || !feature.at("x").is_number() ||
			!feature.contains("y") || !feature.at("y").is_number()) {
		return OPENTTD_TOWN_DATA_NAMED_MALFORMED;
	}
	feature.at("population").get_to(out->population);
	feature.at("city").get_to(out->city);
	feature.at("x").get_to(out->x);
	feature.at("y").get_to(out->y);
	return OPENTTD_TOWN_DATA_OK;
}
static const OpenTTDTownDataServices &GetRustTownDataServices() noexcept
{
	static const OpenTTDTownDataServices services{
		.shared = &GetRustSharedServices(),
		.founding = &GetRustTownFoundingServices(),
		.load = TownDataLoad,
		.feature = TownDataFeature,
		.named_error = [](uint32_t summary, uint32_t detail, const OpenTTDTownDataFrame *frame) noexcept { ShowErrorMessage(GetEncodedString(summary), GetEncodedString(detail, frame->name), WL_ERROR); },
		.found = [](const OpenTTDTownDataFrame *frame, uint32_t tile, TownSize size, bool city, TownLayout layout, bool random, uint32_t parts) noexcept {
			return std::get<TownID>(Command<CMD_FOUND_TOWN>::Do(DoCommandFlag::Execute, TileIndex(tile), size, city, layout, random, parts, frame->name)).base();
		},
		.place_sign = [](uint32_t tile, const OpenTTDTownDataFrame *frame) noexcept { Command<CMD_PLACE_SIGN>::Post(TileIndex(tile), frame->name); },
		.expand = [](uint16_t town, uint32_t amount, uint8_t modes) noexcept { Command<CMD_EXPAND_TOWN>::Post(TownID(town), amount, TownExpandModes(modes)); },
	};
	return services;
}

/**
 * Load town data from _file_to_saveload, place towns at the appropriate locations, and expand them to their target populations.
 */
void LoadTownData()
{
	OpenTTDTownDataFrame frame;
	openttd_rust_load_town_data(&GetRustTownDataServices(), &frame, _settings_game.game_creation.heightmap_rotation);
}
