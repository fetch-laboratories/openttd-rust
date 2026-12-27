/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file session-console.cpp Actual session entries, reset/reload and unsaved exception effects. */
#include "stdafx.h"
#include <filesystem>
#include "console_internal.h"
#include "console_func.h"
#include "openttd.h"
#include "progress.h"
#include "company_base.h"
#include "company_func.h"
#include "core/backup_type.hpp"
#include "core/random_func.hpp"
#include "timer/timer.h"
#include "timer/timer_game_calendar.h"
#include "timer/timer_game_economy.h"
#include "timer/timer_game_tick.h"
#include "saveload/saveload.h"
#include "fios.h"
#include "command-fixture.hpp"
#include "storage-fixture.hpp"
#include "newgrf_config.h"
#include "misc_cmd.h"
#include "tile_map.h"
#include "water_map.h"
#include "vehicle_base.h"
#include "linkgraph/linkgraph.h"
#include "network/network.h"
#include "genworld.h"
#include "script/script_fatalerror.hpp"
#include "command_func.h"
#include "settings_cmd.h"
#include "settings_func.h"
#include "settings_internal.h"
#include "settings_type.h"
#include "order_func.h"
#include "vehicle_type.h"
/** A company's members: the candidate's record, the reference's company. */
#ifdef WITH_RUST
template <class T> static auto &CompanyMembers(T *c) { return c->Record(); }
#else
template <class T> static auto &CompanyMembers(T *c) { return *c; }
#endif
#ifdef WITH_RUST
#include "clock-relay.hpp"
#include "rust/script_core_ffi.h"
#include "rust/script_host_ffi.h"
#include "rust/script_instance_table.h"
#include "rust/session_native.hpp"
#include "rust/string_sink_ffi.h"
#endif
extern void MakeNewgameSettingsLive();
#ifdef WITH_RUST
extern "C" uint8_t openttd_test_safe_load(const OpenTTDSessionServices *, OpenTTDSessionFrame *, OpenTTDByteSpan filename, SaveLoadOperation, DetailedFileType, GameMode, Subdirectory);
extern "C" void openttd_test_save_load_error_message(OpenTTDRustStringSink sink, void *target);
static bool SafeLoad(const std::string &filename, SaveLoadOperation fop, DetailedFileType dft, GameMode newgm, Subdirectory subdir, std::nullptr_t)
{
	OpenTTDSessionFrame frame;
	bool result = openttd_test_safe_load(&GetRustSessionServices(), &frame, RustByteSpan(filename), fop, dft, newgm, subdir) != 0;
	frame.Rethrow();
	return result;
}
/** One state loop in a frame of its own. */
static void StateGameLoop()
{
	OpenTTDSessionFrame frame;
	openttd_rust_session_state_loop_abi(&GetRustSessionServices(), &frame);
	frame.Rethrow();
}
/** The title of an old savegame. */
static std::string SessionTitle(const std::string &file, std::string_view ext)
{
	FiosType type;
	std::string title;
	openttd_rust_fios_get_savegame_list_callback(SLO_LOAD, RustByteSpan(file), RustByteSpan(ext), &type, RustStringAppend, &title);
	return title;
}
static EncodedString GetSaveLoadErrorMessage()
{
	std::string message;
	openttd_test_save_load_error_message(RustStringAppend, &message);
	return RustEncodedString(message);
}
#else
extern bool SafeLoad(const std::string &, SaveLoadOperation, DetailedFileType, GameMode, Subdirectory, std::shared_ptr<LoadFilter>);
static std::string SessionTitle(const std::string &file, std::string_view ext) { return std::get<1>(FiosGetSavegameListCallback(SLO_LOAD, file, ext)); }
#endif
extern bool _in_modal_progress;
static bool session_active = false;
static int session_failure = 0, session_scans = 0;
static FixtureFreeStorage *session_storage;
static void SessionCheck(std::string_view name, bool value)
{
	fmt::print(stderr, "SESSION check {} {}\n", name, value);
	if (!value) std::abort();
}
static void SessionObserve(std::string_view label)
{
	uint64_t map = 14695981039346656037ULL, credit = 0;
	for (TileIndex tile : Map::Iterate()) {
		Tile t{tile};
		for (uint32_t v : {uint32_t(t.type()), uint32_t(t.height()), uint32_t(t.m1()), uint32_t(t.m2()), uint32_t(t.m3()), uint32_t(t.m4()), uint32_t(t.m5()), uint32_t(t.m6()), uint32_t(t.m7()), uint32_t(t.m8())}) map = (map ^ v) * 1099511628211ULL;
	}
	for (Company *c : Company::Iterate()) {
#ifdef WITH_RUST
		const auto &f = c->Finances();
#else
		const auto &f = *c;
#endif
		credit += uint64_t(f.clear_limit) + f.terraform_limit + f.tree_limit + f.build_object_limit;
	}
	fmt::print(stderr, "SESSION state {} {} {} {} {} {} {} {} {} {} {} {} {} {} {} {}\n", label, _game_mode, _switch_mode, _pause_mode.base(), TimerGameCalendar::date.base(), TimerGameCalendar::date_fract, TimerGameCalendar::sub_date_fract, TimerGameEconomy::date.base(), TimerGameEconomy::date_fract, TimerGameTick::counter, _random.state[0], _random.state[1], credit, map, _current_company.base(), _local_company.base());
}
static void SessionSave(const std::string &folder, std::string_view label)
{
	SessionObserve(label);
	if (SaveOrLoad(folder + "/" + std::string(label) + ".sav", SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) != SL_OK) std::abort();
}
static void SessionThrow()
{
	session_storage->StoreValue(0, 11);
	_current_company = OWNER_DEITY;
	throw Script_FatalError("session exception fixture");
}
#ifdef WITH_RUST
/* Game::GameLoop is Rust's: the script exception comes from the instance table's game loop
 * frame under a stand-in Game Script host, as a running script's raise would. */
static const OpenTTDScriptInstanceServices &SessionRaisingInstances()
{
	static OpenTTDScriptInstanceServices services = [] {
		OpenTTDScriptInstanceServices table = GetRustScriptInstanceServices();
		table.game_loop = [](ScriptUnwind *unwind, ScriptInstance *) noexcept {
			try { SessionThrow(); } catch (...) { *reinterpret_cast<std::exception_ptr *>(unwind) = std::current_exception(); }
			return false;
		};
		return table;
	}();
	return services;
}
#else
extern "C" void __real__ZN4Game8GameLoopEv();
extern "C" void __wrap__ZN4Game8GameLoopEv()
{
	if (session_failure == 2) SessionThrow();
	__real__ZN4Game8GameLoopEv();
}
#endif
static void SessionExceptions()
{
	using C = TimerGameCalendar;
	using E = TimerGameEconomy;
	for (int phase : {1, 2}) {
		FixtureFreeStorage storage;
		session_storage = &storage; session_failure = phase;
		C::SetDate(C::ConvertYMDToDate(C::Year{2000}, 0, 31), phase == 1 ? 73 : 1);
		E::date_fract = 5;
		std::optional<IntervalTimer<C>> throwing;
		if (phase == 1) {
#ifdef WITH_RUST
			throwing.emplace(C::TPeriod{C::MONTH, C::NONE}, RustClockCallback{[](const void *, void *exception) noexcept { return RustClockRelayScheduledConsole(SessionThrow, exception); }, nullptr});
#else
			throwing.emplace(C::TPeriod{C::MONTH, C::NONE}, [](auto) { SessionThrow(); });
#endif
		}
		auto company = _current_company;
		auto tick = TimerGameTick::counter;
		bool caught = false;
#ifdef WITH_RUST
		OpenTTDScriptHost *host = phase == 2 ? openttd_rust_script_host_new(nullptr) : nullptr;
		RustGameCore().instance = host;
		if (host != nullptr) openttd_rust_script_instance_bind(&SessionRaisingInstances());
#endif
		try { StateGameLoop(); } catch (const Script_FatalError &) { caught = true; }
#ifdef WITH_RUST
		RustGameCore().instance = nullptr;
		if (host != nullptr) {
			openttd_rust_script_instance_bind(&GetRustScriptInstanceServices());
			openttd_rust_script_host_free(host);
		}
#endif
		session_failure = 0;
		storage.StoreValue(1, 22);
		BasePersistentStorageArray::SwitchMode(PSM_LEAVE_GAMELOOP, true);
		SessionCheck(phase == 1 ? "clock-exception" : "script-exception", caught && _current_company == company && E::date_fract == (phase == 1 ? 5 : 6) && TimerGameTick::counter == tick + (phase == 1 ? 0 : 1) && storage.GetValue(0) == (phase == 1 ? 11 : 0) && storage.GetValue(1) == (phase == 1 ? 22 : 0));
		SessionObserve(phase == 1 ? "clock-exception" : "script-exception");
	}
	session_storage = nullptr;
}
/** The setting commands, or SetSettingValue's direct client-default write in the menu. */
static void SessionSetting(std::string_view name, int32_t value)
{
	const std::string setting(name);
	if (!setting.starts_with("company.")) {
		Command<CMD_CHANGE_SETTING>::Do(DoCommandFlag::Execute, setting, value);
	} else if (_game_mode == GM_MENU) {
		SetSettingValue(GetSettingFromName(setting)->AsIntSetting(), value);
	} else {
		Command<CMD_CHANGE_COMPANY_SETTING>::Do(DoCommandFlag::Execute, setting, value);
	}
}
/** Setting transitions in a loaded game with trains, road vehicles, ships, stations and link graphs. */
static void SessionLandscapingRates()
{
	for (uint32_t round : {1U, 2U}) {
		const uint32_t rate = round * 65536, burst = round + 1;
		for (std::string_view field : {"terraform", "clear", "tree", "build_object"}) {
			SessionSetting(fmt::format("construction.{}_per_64k_frames", field), rate);
			SessionSetting(fmt::format("construction.{}_frame_burst", field), burst);
		}
		uint64_t expected = 0;
		for (Company *c : Company::Iterate()) {
#ifdef WITH_RUST
			const auto &f = c->Finances();
#else
			const auto &f = *c;
#endif
			for (uint32_t value : {f.terraform_limit, f.clear_limit, f.tree_limit, f.build_object_limit}) expected += std::min<uint64_t>(uint64_t(value) + rate, uint64_t(burst) << 16);
		}
		StateGameLoop();
		uint64_t observed = 0;
		for (Company *c : Company::Iterate()) {
#ifdef WITH_RUST
			const auto &f = c->Finances();
#else
			const auto &f = *c;
#endif
			observed += uint64_t(f.terraform_limit) + f.clear_limit + f.tree_limit + f.build_object_limit;
		}
		SessionCheck("landscaping-live-rates", observed == expected);
	}
}
/** Whether the local company has a primary vehicle without a custom service interval, and each such vehicle's percent flag is `percent`, with the percent default when set. */
static bool SessionVehicleIntervals(bool percent)
{
	bool found = false;
	for (const Vehicle *v : Vehicle::Iterate()) {
#ifdef WITH_RUST
		const Owner owner = v->GetOwner();
#else
		const Owner owner = v->owner;
#endif
		if (owner != _local_company || !v->IsPrimaryVehicle() || v->ServiceIntervalIsCustom()) continue;
		found = true;
		if (v->ServiceIntervalIsPercent() != percent || (percent && v->GetServiceInterval() != DEF_SERVINT_PERCENT)) return false;
	}
	return found;
}
static void SessionLiveSettings()
{
	auto &vehicle = _settings_game.vehicle;
	SessionSetting("vehicle.train_acceleration_model", 1 - vehicle.train_acceleration_model);
	SessionSetting("vehicle.train_slope_steepness", vehicle.train_slope_steepness == 3 ? 7 : 3);
	SessionSetting("vehicle.roadveh_acceleration_model", 1 - vehicle.roadveh_acceleration_model);
	if (vehicle.roadveh_acceleration_model == AM_ORIGINAL) SessionSetting("vehicle.roadveh_acceleration_model", 1);
	SessionSetting("vehicle.roadveh_slope_steepness", vehicle.roadveh_slope_steepness == 3 ? 7 : 3);
	SessionSetting("vehicle.wagon_speed_limits", !vehicle.wagon_speed_limits);
	SessionSetting("vehicle.freight_trains", vehicle.freight_trains == 1 ? 3 : 1);
	for (bool disable : {true, false}) SessionSetting("vehicle.disable_elrails", disable); // The trains keep AllowedOnNormalRail.
	SessionSetting("difficulty.town_council_tolerance", _settings_game.difficulty.town_council_tolerance == 0 ? 2 : 0);
	SessionSetting("station.modified_catchment", !_settings_game.station.modified_catchment);
	SessionSetting("construction.extra_tree_placement", _settings_game.construction.extra_tree_placement == 2 ? 3 : 2);
	SessionSetting("economy.industry_cargo_scale", _settings_game.economy.industry_cargo_scale == 100 ? 200 : 100);
	SetSettingValue(GetSettingFromName("sound.ambient")->AsIntSetting(), !_settings_client.sound.ambient);
	const uint8_t road_side = vehicle.road_side;
	SessionSetting("vehicle.road_side", 1 - road_side);
	SessionCheck("settings-road-side-refused", vehicle.road_side == road_side);
	const bool dynamic = vehicle.dynamic_engines;
	SessionSetting("vehicle.dynamic_engines", !dynamic);
	SessionCheck("settings-dynamic-refused", vehicle.dynamic_engines == dynamic);
	const uint8_t height = _settings_game.construction.map_height_limit;
	SessionSetting("construction.map_height_limit", height == 30 ? 40 : 30);
	SessionCheck("settings-height-live-refused", _settings_game.construction.map_height_limit == height);
	const bool edges = _settings_game.construction.freeform_edges;
	SessionSetting("construction.freeform_edges", !edges);
	SessionCheck("settings-edges-live", _settings_game.construction.freeform_edges == edges);
	const Company *c = Company::Get(_local_company);
	SessionSetting("company.servint_ispercent", 0);
	SessionSetting("company.servint_ispercent", 1);
	SessionCheck("settings-percent", CompanyMembers(c).settings.vehicle.servint_ispercent && CompanyMembers(c).settings.vehicle.servint_trains == 50 && SessionVehicleIntervals(true));
	SessionSetting("company.servint_trains", 40);
	SessionSetting("company.servint_roadveh", 30);
	SessionSetting("company.servint_ispercent", 0);
	SessionCheck("settings-days", !CompanyMembers(c).settings.vehicle.servint_ispercent && CompanyMembers(c).settings.vehicle.servint_ships == 360 && SessionVehicleIntervals(false));
	SessionSetting("company.servint_ships", 200);
	SessionCheck("settings-unknown", Command<CMD_CHANGE_SETTING>::Do(DoCommandFlag::Execute, "settings.unknown", 1).Failed()
		&& Command<CMD_CHANGE_SETTING>::Do(DoCommandFlag::Execute, "", 1).Failed()
		&& Command<CMD_CHANGE_SETTING>::Do(DoCommandFlag::Execute, "network.server_name", 1).Failed()
		&& Command<CMD_CHANGE_SETTING>::Do(DoCommandFlag::Execute, "game_creation.landscape", 1).Failed()
		&& Command<CMD_CHANGE_COMPANY_SETTING>::Do(DoCommandFlag::Execute, "company.unknown", 1).Failed()
		&& Command<CMD_CHANGE_COMPANY_SETTING>::Do(DoCommandFlag::Execute, "", 1).Failed());
	SessionCheck("settings-test-only", Command<CMD_CHANGE_SETTING>::Do({}, "vehicle.plane_speed", 2).Succeeded() && Command<CMD_CHANGE_COMPANY_SETTING>::Do({}, "company.servint_aircraft", 150).Succeeded() && CompanyMembers(c).settings.vehicle.servint_aircraft == 100);
	SessionCheck("settings-company-command", Command<CMD_CHANGE_COMPANY_SETTING>::Do(DoCommandFlag::Execute, "company.servint_aircraft", 150).Succeeded() && CompanyMembers(c).settings.vehicle.servint_aircraft == 150);
}
/** Editor-only transitions on the fresh scenario editor map. */
static void SessionEditorSettings()
{
	auto &construction = _settings_game.construction;
	SessionSetting("construction.map_height_limit", 60);
	SetTileHeight(TileXY(4, 4), 50);
	SessionSetting("construction.map_height_limit", 40);
	SessionCheck("settings-height-refused", construction.map_height_limit == 60);
	SetTileHeight(TileXY(4, 4), 0);
	SessionSetting("construction.map_height_limit", 40);
	SessionCheck("settings-height-editor", construction.map_height_limit == 40);
	SessionCheck("settings-edges-freeform", construction.freeform_edges);
	SessionSetting("construction.freeform_edges", 0);
	SessionCheck("settings-edges-refused", construction.freeform_edges);
	/* CheckFreeformEdges needs flat inner borders and water along the far edges. */
	for (uint i = 0; i < Map::MaxX(); i++) SetTileHeight(TileXY(i, 1), 0);
	for (uint i = 0; i < Map::MaxY(); i++) SetTileHeight(TileXY(1, i), 0);
	for (uint i = 0; i <= Map::MaxX(); i++) SetTileHeight(TileXY(i, Map::MaxY()), 0);
	for (uint i = 0; i <= Map::MaxY(); i++) SetTileHeight(TileXY(Map::MaxX(), i), 0);
	for (uint i = 1; i < Map::MaxX(); i++) { SetTileHeight(TileXY(i, Map::MaxY() - 1), 0); MakeSea(TileXY(i, Map::MaxY() - 1)); }
	for (uint i = 1; i < Map::MaxY(); i++) { SetTileHeight(TileXY(Map::MaxX() - 1, i), 0); MakeSea(TileXY(Map::MaxX() - 1, i)); }
	SessionSetting("construction.freeform_edges", 0);
	SessionCheck("settings-edges-water", !construction.freeform_edges && IsTileType(TileXY(0, 5), MP_WATER) && IsTileType(TileXY(5, 0), MP_WATER));
	SessionSetting("construction.freeform_edges", 1);
	SessionCheck("settings-edges-void", construction.freeform_edges && IsTileType(TileXY(0, 5), MP_VOID) && IsTileType(TileXY(5, 0), MP_VOID));
	SessionSetting("economy.timekeeping_units", TKU_WALLCLOCK);
	SessionCheck("settings-wallclock-editor", TimerGameEconomy::UsingWallclockUnits() && TimerGameEconomy::year == 1);
	const auto timetable_mode = _settings_client.gui.timetable_mode;
	const int32_t next_timetable_mode = (static_cast<int32_t>(timetable_mode) + 1) % 3;
	const auto *timetable_setting = GetSettingFromName("gui.timetable_mode")->AsIntSetting();
	SetSettingValue(timetable_setting, next_timetable_mode);
	SessionCheck("settings-timetable-refused", _settings_client.gui.timetable_mode == timetable_mode);
	SessionSetting("economy.minutes_per_calendar_year", 0);
	SessionCheck("settings-frozen", _settings_game.economy.minutes_per_calendar_year == CalendarTime::FROZEN_MINUTES_PER_YEAR);
	SessionSetting("economy.minutes_per_calendar_year", 1);
	SessionCheck("settings-thawed", _settings_game.economy.minutes_per_calendar_year == CalendarTime::DEF_MINUTES_PER_YEAR);
	SessionSetting("economy.timekeeping_units", TKU_CALENDAR);
	SessionCheck("settings-calendar-editor", !TimerGameEconomy::UsingWallclockUnits() && TimerGameEconomy::date.base() == TimerGameCalendar::date.base());
	SetSettingValue(timetable_setting, next_timetable_mode);
	SessionCheck("settings-timetable-calendar", static_cast<int32_t>(_settings_client.gui.timetable_mode) == next_timetable_mode);
}
/** Menu transitions write the new-game and client defaults. */
static void SessionMenuSettings()
{
	SessionSetting("economy.timekeeping_units", TKU_WALLCLOCK);
	SessionSetting("economy.minutes_per_calendar_year", 30);
	SessionCheck("settings-menu-minutes", _settings_newgame.economy.minutes_per_calendar_year == 30 && TimerGameEconomy::UsingWallclockUnits(true));
	SessionSetting("company.servint_ispercent", 1);
	SessionSetting("company.servint_ispercent", 0);
	SessionCheck("settings-menu-client", _settings_client.company.vehicle.servint_trains == 5);
	SessionSetting("economy.timekeeping_units", TKU_CALENDAR);
	SessionCheck("settings-menu-calendar", _settings_newgame.economy.minutes_per_calendar_year == CalendarTime::DEF_MINUTES_PER_YEAR && _settings_client.company.vehicle.servint_trains == 150);
	SessionSetting("vehicle.road_side", 1 - _settings_newgame.vehicle.road_side);
}
struct SessionScan final : NewGRFScanCallback {
	void OnNewGRFsScanned() override {
		++session_scans;
		SessionCheck("scan-reentry", !RequestNewGRFScan(nullptr));
		delete this;
	}
};
static bool SessionScenario(std::span<std::string_view> args)
{
	if (session_active) return true;
	if (args.size() != 3) return false;
	if (args[1] == "inspect") { SessionObserve("reloaded"); SessionCheck("reload-mode", _game_mode == GM_NORMAL); return true; }
	session_active = true;
	const std::string folder(args[2]);
	AutoRestoreBackup<bool> modal(_in_modal_progress, false), networking(_networking, false), dedicated(_network_dedicated, false), available(_network_available, false);
	_pause_mode = {}; _switch_mode = SM_NONE; _game_mode = GM_NORMAL;
	for (Company *c : Company::Iterate()) {
#ifdef WITH_RUST
		auto &f = c->Finances();
#else
		auto &f = *c;
#endif
		f.clear_limit = f.terraform_limit = f.tree_limit = f.build_object_limit = 0;
	}
	SessionObserve("before-normal"); StateGameLoop(); SessionSave(folder, "normal");
	CommandProc<CMD_PAUSE>::Run(DoCommandFlag::Execute, PauseMode::Normal, true);
	StateGameLoop(); SessionSave(folder, "paused");
	_in_modal_progress = true; StateGameLoop(); SessionObserve("modal-paused");
	_pause_mode = {}; StateGameLoop(); SessionObserve("modal"); _in_modal_progress = false;
	_pause_mode = PauseMode::Normal; SessionLandscapingRates(); _pause_mode = {};
	_settings_game.economy.minutes_per_calendar_year = 0;
	StateGameLoop(); SessionSave(folder, "frozen-calendar");
	_settings_game.economy.minutes_per_calendar_year = CalendarTime::DEF_MINUTES_PER_YEAR;
	SessionLiveSettings(); StateGameLoop(); SessionSave(folder, "settings-live");
	SessionExceptions();
	_pause_mode = PauseMode::Normal;
	for (int scan = 0; scan < 2; scan++) {
		SessionCheck("scan-request", RequestNewGRFScan(new SessionScan()));
		SessionCheck("scan-busy", !RequestNewGRFScan(nullptr)); GameLoop();
	}
	SessionCheck("scan-replacement", session_scans == 2);
	_game_mode = GM_BOOTSTRAP; GameLoop(); SessionObserve("bootstrap"); _game_mode = GM_NORMAL;
	/* A whole copy would share the separators' storage, which each object of the Rust build owns. */
	_settings_newgame.difficulty = _settings_game.difficulty;
	_settings_newgame.game_creation = _settings_game.game_creation;
	_settings_newgame.construction = _settings_game.construction;
	_settings_newgame.ai = _settings_game.ai;
	_settings_newgame.script = _settings_game.script;
	_settings_newgame.pf = _settings_game.pf;
	_settings_newgame.order = _settings_game.order;
	_settings_newgame.vehicle = _settings_game.vehicle;
	_settings_newgame.economy = _settings_game.economy;
	_settings_newgame.linkgraph = _settings_game.linkgraph;
	_settings_newgame.station = _settings_game.station;
	_settings_newgame.locale.currency = _settings_game.locale.currency;
	_settings_newgame.locale.units_velocity = _settings_game.locale.units_velocity;
	_settings_newgame.locale.units_velocity_nautical = _settings_game.locale.units_velocity_nautical;
	_settings_newgame.locale.units_power = _settings_game.locale.units_power;
	_settings_newgame.locale.units_weight = _settings_game.locale.units_weight;
	_settings_newgame.locale.units_volume = _settings_game.locale.units_volume;
	_settings_newgame.locale.units_force = _settings_game.locale.units_force;
	_settings_newgame.locale.units_height = _settings_game.locale.units_height;
	_settings_newgame.game_creation.map_x = 6; _settings_newgame.game_creation.map_y = 7;
	_settings_newgame.game_creation.generation_seed = 12345;
	_settings_newgame.game_creation.starting_year = TimerGameCalendar::Year{1950};
	_settings_newgame.difficulty.max_no_competitors = 0;
	_settings_newgame.difficulty.industry_density = ID_FUND_ONLY;
	_settings_client.gui.pause_on_newgame = true;
	MakeNewgameSettingsLive();
	SessionCheck("configured-dimensions-differ", Map::SizeX() != 64 || Map::SizeY() != 128);
	SwitchToMode(SM_NEWGAME);
	SessionCheck("configured-dimensions-generated", Map::SizeX() == 64 && Map::SizeY() == 128); SessionCheck("new-settings", TimerGameCalendar::year == 1950 && _settings_game.game_creation.generation_seed == 12345 && _pause_mode.Test(PauseMode::Normal)); SessionSave(folder, "newgame");
	_settings_game.game_creation.generation_seed = 777;
	_settings_game.game_creation.starting_year = TimerGameCalendar::Year{1960};
	_settings_client.gui.pause_on_newgame = false;
	SwitchToMode(SM_RESTARTGAME); SessionCheck("current-settings", TimerGameCalendar::year == 1960 && _settings_game.game_creation.generation_seed == 777); SessionSave(folder, "restart");
	SwitchToMode(SM_RELOADGAME); SessionSave(folder, "reload-random");
	SwitchToMode(SM_EDITOR); SessionCheck("editor-owner", _local_company == OWNER_NONE); _pause_mode = {}; SessionObserve("before-editor"); StateGameLoop(); SessionSave(folder, "editor");
	SessionEditorSettings(); SessionSave(folder, "settings-editor");
	_file_to_saveload.SetMode(FIOS_TYPE_BMP, SLO_LOAD); _file_to_saveload.name = std::string(std::getenv("HOME")) + "/wide.bmp";
	SwitchToMode(SM_LOAD_HEIGHTMAP); SessionSave(folder, "editor-heightmap");
	SwitchToMode(SM_RELOADGAME); SessionSave(folder, "reload-heightmap");
	SwitchToMode(SM_START_HEIGHTMAP); SessionCheck("heightmap-new-settings", TimerGameCalendar::year == 1950 && _settings_game.game_creation.generation_seed == 12345); SessionSave(folder, "new-heightmap");
	SwitchToMode(SM_RESTART_HEIGHTMAP); SessionSave(folder, "restart-heightmap");
	_file_to_saveload.SetMode(FIOS_TYPE_SCENARIO, SLO_LOAD); _file_to_saveload.name = folder + "/editor.sav";
	SwitchToMode(SM_LOAD_SCENARIO); SessionSave(folder, "load-scenario");
	SwitchToMode(SM_RELOADGAME); SessionSave(folder, "reload-scenario");
	_file_to_saveload.SetMode(FIOS_TYPE_SCENARIO, SLO_LOAD); _file_to_saveload.name = folder + "/settings-live.sav";
	SwitchToMode(SM_LOAD_SCENARIO); SessionCheck("settings-editor-records", _game_mode == GM_EDITOR && !Vehicle::Iterate().empty() && !LinkGraph::Iterate().empty());
	SessionSetting("economy.timekeeping_units", TKU_WALLCLOCK); SessionSave(folder, "settings-editor-wallclock");
	SessionSetting("economy.timekeeping_units", TKU_CALENDAR); SessionSave(folder, "settings-editor-calendar");
	SessionCheck("missing-load", !SafeLoad("session-missing.sav", SLO_LOAD, DFT_GAME_FILE, GM_NORMAL, NO_DIRECTORY, nullptr) && _game_mode == GM_EDITOR);
	SessionSave(folder, "missing-load");
	SessionCheck("partial-load", !SafeLoad(std::string(std::getenv("HOME")) + "/partial.sav", SLO_LOAD, DFT_GAME_FILE, GM_NORMAL, NO_DIRECTORY, nullptr));
	SessionSave(folder, "partial-load");
	/* Old saves the original rejects in AfterLoadGame (legacy_saves.py) or its old loader (old_saves.py): each recovers to a new editor world. */
	std::vector<std::filesystem::path> rejected;
	for (const auto &entry : std::filesystem::directory_iterator(std::string(std::getenv("HOME")) + "/legacy-rejected")) rejected.push_back(entry.path());
	std::ranges::sort(rejected);
	for (const auto &path : rejected) {
		const std::string label = "legacy-rejected-" + path.stem().string();
		SessionCheck(label, !SafeLoad(path.string(), SLO_LOAD, path.extension() == ".sv1" ? DFT_OLD_GAME_FILE : DFT_GAME_FILE, GM_NORMAL, NO_DIRECTORY, nullptr));
		fmt::print(stderr, "SESSION error {} {}\n", label, GetSaveLoadErrorMessage().GetDecodedString());
		SessionSave(folder, label);
	}
	SessionCheck("old-missing-load", !SafeLoad("session-missing.sv1", SLO_LOAD, DFT_OLD_GAME_FILE, GM_NORMAL, NO_DIRECTORY, nullptr));
	fmt::print(stderr, "SESSION error old-missing-load {}\n", GetSaveLoadErrorMessage().GetDecodedString());
	SessionSave(folder, "old-missing-load");
	/* A TTO load seeds its engines from the generation seed it keeps from the world before it, which the game draws from the clock (old_saves.py). */
	_settings_game.game_creation.generation_seed = 1;
	const std::string tto = std::string(std::getenv("HOME")) + "/oldloader-tto.sv1";
	SessionCheck("oldloader-tto", SafeLoad(tto, SLO_LOAD, DFT_OLD_GAME_FILE, GM_NORMAL, NO_DIRECTORY, nullptr));
	fmt::print(stderr, "SESSION title oldloader-tto {}\n", SessionTitle(tto, ".sv1"));
	SessionSave(folder, "oldloader-tto");
	/* The loaded TTO world runs once the console unpauses it: no other pause cause holds it, and a day of ticks advances its economy date (the calendar may be frozen by the settings it keeps). */
	const TimerGameEconomy::Date tto_date = TimerGameEconomy::date;
	IConsoleCmdExec("unpause");
	SessionCheck("oldloader-tto-unpaused", _pause_mode.None());
	for (int i = 0; i < Ticks::DAY_TICKS; i++) StateGameLoop();
	SessionCheck("oldloader-tto-runs", TimerGameEconomy::date > tto_date);
	SessionObserve("oldloader-tto-ticked");
	_file_to_saveload.SetMode(FIOS_TYPE_SCENARIO, SLO_LOAD); _file_to_saveload.name = folder + "/normal.sav";
	SwitchToMode(SM_LOAD_GAME); SessionSave(folder, "play-scenario");
	_file_to_saveload.SetMode(FIOS_TYPE_FILE, SLO_LOAD);
	SwitchToMode(SM_RELOADGAME); SessionSave(folder, "reload-save");
	SwitchToMode(SM_MENU); SessionSave(folder, "intro");
	SessionMenuSettings();
	_switch_mode = SM_EDITOR; GameLoop(); SessionSave(folder, "outer-editor");
	_switch_mode = SM_NEWGAME; GameLoop(); _pause_mode = {}; SessionSave(folder, "final");
	session_active = false;
	return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("session_scenario", SessionScenario);
}
