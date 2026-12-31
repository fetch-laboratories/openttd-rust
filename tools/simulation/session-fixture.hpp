/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
#ifndef SIMULATION_SESSION_FIXTURE_HPP
#define SIMULATION_SESSION_FIXTURE_HPP
#include "../../src/rust/session_ffi.h"
#include "../../src/rust/clock_table.h"
#include "../../src/rust/command_services_table.h"
#include "../../src/tests/fixture_map.hpp"
#include "../../src/rust/fleet_table.h"
#include "../../src/rust/company_identity_ffi.h"
#include "../../src/rust/station_lifecycle_ffi.h"
#include "../../src/rust/animation_save.hpp"
#include "../../src/rust/animation_table.h"
#include "../../src/rust/newgrf_storage_ffi.h"
#include "../../src/rust/engine_capabilities_ffi.h"
#include "../../src/rust/newgrf_vehicle_table.h"
#include "../../src/rust/landscape_generation_table.h"
#include "../../src/rust/linkgraph_schedule_table.h"
#include "../../src/rust/shared_services_table.h"
#include "../../src/rust/vehicle_services_table.h"
#include "../../src/rust/company_table.h"
#include "../../src/rust/industry_table.h"
#include "../../src/rust/station_service_table.h"
#include "../../src/rust/town_table.h"
#include "../../src/company_func.h"
#include "../../src/progress.h"
#include "../../src/debug.h"
#include "../../src/network/network.h"
#include "../../src/newgrf_storage.h"
#include "../../src/settings_type.h"
#include "../../src/timer/timer_game_tick.h"
/* Narrow owner fixtures enter the production state loop. Unrelated phases use
 * empty typed worlds; each fixture replaces only its observed native services. */
struct SessionFixture {
	static inline SessionFixture *active = nullptr;
	SessionFixture *previous = active;
	const CompanyID outer_company = _current_company;
	const TimerGameTick::TickCounter outer_tick = TimerGameTick::counter;
	/* A 64 by 64 map of station tiles whose station type is End. */
	OpenTTDFixtureMap map{6, 4096};
	/* The game settings the constructor found, which the destructor restores: fixtures nest. */
	const DifficultySettings saved_difficulty = _settings_game.difficulty;
	const GameCreationSettings saved_game_creation = _settings_game.game_creation;
	const ConstructionSettings saved_construction = _settings_game.construction;
	const EconomySettings saved_economy = _settings_game.economy;
	const LinkGraphSettings saved_linkgraph = _settings_game.linkgraph;
	/* The same for the client settings. */
	const uint8_t saved_max_companies = _settings_client.network.max_companies;
	const bool saved_networking = _networking;
	const bool saved_network_server = _network_server;
	const bool saved_ambient = _settings_client.sound.ambient;
	const bool saved_modal = std::exchange(_in_modal_progress, false); ///< The real game may be scanning NewGRFs.
	OpenTTDSharedServices shared{};
	OpenTTDClockServices clock{};
	OpenTTDLandscapeLoopServices tiles{};
	OpenTTDStationLifecycleServices station_tiles{};
	OpenTTDGenerationLoop loop{};
	OpenTTDVehicleServices vehicles{};
	OpenTTDVehicleSchedulerServices scheduler{};
	OpenTTDFleetTransactionServices transaction{};
	OpenTTDCommandServices commands{};
	OpenTTDFleetGroupServices group{};
	OpenTTDVehicleSchedulerTables tables{};
	OpenTTDTownLeaves towns{};
	OpenTTDTreeServices trees{};
	OpenTTDStationServices stations{};
	OpenTTDStationLinks links{};
	OpenTTDVehicleVisits visits{};
	OpenTTDIndustryServices industries{};
	OpenTTDWorldServices world{};
	OpenTTDCompanyServices companies{};
	OpenTTDCompanyIdentityServices company_identity{};
	OpenTTDCompanyFinanceServices finance{};
	OpenTTDScheduleServices schedule{};
	OpenTTDSessionServices services{};
	bool animate = false;
	bool in_loop = false;
	bool skip_animation = false;
	OpenTTDAnimationServices animation{};
	std::optional<RustAnimationScope> animation_scope;
	std::optional<RustAnimationSave> animation_queue;
	std::optional<int> saved_desync_level;
	/* An empty vehicle and company pool, and a resolver table that no vehicle reaches. The tick entry
	 * holds the resolver for the process, so it and the tables it links are static. */
	static inline RustPoolDescriptor empty_pool{};
	static inline const RustPoolDescriptor *const empty_pool_address = &empty_pool;
	/* A station pool of holes: its extent covers the station indices of the map's tiles, 0 and 1. */
	static inline RustPoolSlot station_hole_slots[2]{};
	static inline RustPoolDescriptor station_holes = [] {
		RustPoolDescriptor holes{};
		holes.slots = {station_hole_slots, std::size(station_hole_slots), std::size(station_hole_slots)};
		holes.first_unused = std::size(station_hole_slots);
		return holes;
	}();
	static inline const RustPoolDescriptor *const station_holes_address = &station_holes;
	static inline const OpenTTDSharedServices resolver_shared{};
	static inline const OpenTTDVehicleServices resolver_vehicles{};
	static inline const OpenTTDEngineCapabilitiesServices resolver_capabilities = [] {
		OpenTTDEngineCapabilitiesServices capabilities{};
		capabilities.vehicles = &resolver_vehicles;
		capabilities.shared = &resolver_shared;
		return capabilities;
	}();
	static inline const OpenTTDVehicleResolverServices resolver = [] {
		OpenTTDVehicleResolverServices table{};
		table.vehicle = &resolver_vehicles;
		table.shared = &resolver_shared;
		table.capabilities = &resolver_capabilities;
		return table;
	}();
	static void Nothing() noexcept {}
	static void FrameNothing(OpenTTDSessionFrame *) noexcept {}
	SessionFixture()
	{
		active = this;
		_current_company = CompanyID::Begin();
		TimerGameTick::counter = 1;
		_settings_game.construction.limits = {};
		_settings_game.construction.extra_tree_placement = 0;
		_settings_game.difficulty.competitors_interval = 0;
		_settings_game.difficulty.max_no_competitors = 0;
		_settings_game.economy.industry_cargo_scale = 100;
		_settings_game.economy.minutes_per_calendar_year = CalendarTime::FROZEN_MINUTES_PER_YEAR;
		_settings_game.economy.mod_road_rebuild = false;
		_settings_game.economy.timekeeping_units = TKU_WALLCLOCK;
		_settings_game.game_creation.landscape = LandscapeType::Temperate;
		_settings_game.linkgraph.recalc_interval = 4;
		_settings_client.network.max_companies = 15;
		_settings_client.sound.ambient = false;
		shared.map = &map.statics;
		/* Station tiles enter the Rust tile loop, which resolves their station: a hole of the pool. */
		for (uint32_t t = 0; t < map.size; t++) {
			map.base[t].type = MP_STATION << 4;
			map.extended[t].m6 = to_underlying(StationType::End) << 3;
		}
		tiles.shared = &shared;
		shared.station_pool = &station_holes_address;
		station_tiles.shared = &shared;
		tiles.station = &station_tiles;
		group.shared = &shared; stations.shared = &shared; shared.local_company = []() noexcept -> uint8_t { return 0; };
		shared.vehicle_pool = &empty_pool_address;
		commands.finance = &finance; transaction.commands = &commands;
		loop = {{.size_x = 64, .ambient_callback = false}, &tiles};
		scheduler.pool = &empty_pool_address;
		vehicles.newgrf = &resolver;
		scheduler.vehicle = &vehicles;
		scheduler.shared = &shared;
		tables = {};
		tables.scheduler = &scheduler;
		tables.transaction = &transaction;
		tables.group = &group;
		companies.shared = &shared;
		companies.finance = &finance;
		/* No company: the company pool is the empty pool too. */
		finance.pool = &empty_pool_address;
		company_identity.pool = &empty_pool_address;
		companies.identity = &company_identity;
		shared.company_identity = []() noexcept -> const OpenTTDCompanyIdentityServices * { return &active->company_identity; };
		industries.shared = &shared;
		world.industry = &industries;
		clock.shared = &shared;
		services.clock = &clock;
		services.console_exception = [](OpenTTDSessionFrame *) noexcept -> OpenTTDConsoleException * { active->EndAnimation(); return nullptr; };
		services.failed = [] (OpenTTDSessionFrame *) noexcept { return false; };
		services.scripts_enabled = []() noexcept { return false; };
		services.company = &companies;
		services.shared = &shared;
		schedule.shared = &shared;
		services.schedule = &schedule;
		services.world = []() noexcept -> const OpenTTDWorldServices * { return &active->world; };
		_networking = true;
		_network_server = false;
		services.state_frame_begin = [](OpenTTDSessionFrameStorage *p) noexcept { return reinterpret_cast<OpenTTDSessionFrame *>(p); };
		services.state_frame_end = [](OpenTTDSessionFrame *, OpenTTDSessionFrame *) noexcept { return true; };
		services.vehicle_calendar_tables = []() noexcept { return active->tables; }; services.vehicle_tick_begin = [](OpenTTDSessionFrame *) noexcept { return active->tables; };
		services.vehicle_end = FrameNothing;
		services.road_begin = [](OpenTTDSessionFrame *) noexcept -> const OpenTTDRoadCommandContext * { return nullptr; };
		services.road_end = FrameNothing;
		services.town = &towns;
		services.trees = &trees;
		services.station = &stations;
		services.links = &links;
		services.visits = &visits;
		services.news = Nothing;
		world.landscape = &storage;
		storage.shared = &shared;
		storage.begin_loop = [](OpenTTDGenerationLoopStorage *) noexcept -> const OpenTTDGenerationLoop * { active->in_loop = true; return &active->loop; };
		storage.end_loop = [](OpenTTDGenerationLoopStorage *) noexcept {};
	}
	OpenTTDLandscapeGenerationServices storage{};
	/* Around the production animated tiles: Run enters the loop and installs an empty animation
	 * queue for the fixture when animation is skipped, and console_exception, called after them,
	 * restores the queue before the clocks. The desync level is 0 in between: the cache checks
	 * would rebuild the live game's caches over the fixture's empty tables. */
	void BeginAnimation() noexcept
	{
		this->in_loop = true;
		if (!this->saved_desync_level.has_value()) this->saved_desync_level = std::exchange(_debug_desync_level, 0);
		if (this->skip_animation) {
			this->animation_queue.emplace(true);
			openttd_rust_animation_initialize();
			this->animation_scope.emplace(this->animation);
		}
	}
	void EndAnimation() noexcept
	{
		if (this->saved_desync_level.has_value()) _debug_desync_level = *std::exchange(this->saved_desync_level, std::nullopt);
		this->animation_scope.reset();
		this->animation_queue.reset();
		this->skip_animation = false;
	}
	~SessionFixture()
	{
		active = previous;
		_settings_game.difficulty = saved_difficulty;
		_settings_game.game_creation = saved_game_creation;
		_settings_game.construction = saved_construction;
		_settings_game.economy = saved_economy;
		_settings_game.linkgraph = saved_linkgraph;
		_settings_client.network.max_companies = saved_max_companies;
		_networking = saved_networking;
		_network_server = saved_network_server;
		_settings_client.sound.ambient = saved_ambient;
		_in_modal_progress = saved_modal;
		_current_company = outer_company;
		TimerGameTick::counter = outer_tick;
	}
	bool Run(GameMode mode = GM_EDITOR, PauseModes paused = {})
	{
		// Nested tile probes enter a fresh session while their outer fixture is
		// already in storage's game-loop mode. Restore that outer mode on return.
		const bool outer_loop = previous != nullptr && previous->in_loop;
		if (outer_loop) openttd_rust_storage_switch_mode(PSM_LEAVE_GAMELOOP, true);
		skip_animation = !animate && mode != GM_EDITOR;
		const auto clocks = *openttd_rust_clock_storage();
		if (mode != GM_EDITOR) { TimerGameEconomy::date_fract = 0; TimerGameCalendar::date_fract = 0; }
		const auto saved_cursor = *openttd_rust_tile_loop_cursor();
		/* The fixture's own tile loop starts on its map: a cursor another case left
		 * can lie off it. A caller's own landscape table keeps its cursor. */
		if (loop.services == &tiles || saved_cursor == 0) *openttd_rust_tile_loop_cursor() = 1;
		const auto saved_company_tick = *openttd_rust_company_tick();
		const auto saved_mode = _game_mode;
		const auto saved_pause = _pause_mode;
		_game_mode = mode;
		_pause_mode = paused;
		/* The tick clock of a live game adds one before the tile loop, which then sees the counter
		 * the case set. */
		const auto tick = TimerGameTick::counter;
		if (mode != GM_EDITOR) {
			BeginAnimation();
			TimerGameTick::counter--;
		}
		const bool result = openttd_rust_session_state_loop_abi(&services, nullptr);
		EndAnimation();
		TimerGameTick::counter = tick;
		// An injected phase failure intentionally leaves the production storage
		// mode entered; the narrow fixture must not leak it into its next case.
		openttd_rust_storage_switch_mode(PSM_LEAVE_GAMELOOP, true);
		in_loop = false;
		if (outer_loop) openttd_rust_storage_switch_mode(PSM_ENTER_GAMELOOP, false);
		*openttd_rust_clock_storage() = clocks;
		_game_mode = saved_mode;
		_pause_mode = saved_pause;
		if (loop.services == &tiles || saved_cursor == 0) *openttd_rust_tile_loop_cursor() = saved_cursor;
		/* The live-mode company tick advances the process-wide OnTick_Companies cursor even with the empty company table. */
		if (services.company == &companies) *openttd_rust_company_tick() = saved_company_tick;
		return result;
	}
};
extern "C" void openttd_test_station_tick(const OpenTTDStationServices *services, const OpenTTDStationLinks *links, const OpenTTDVehicleVisits *visits);
/** OnTick_Station over the given tables. */
inline void FixtureStationTick(const OpenTTDStationServices &services, const OpenTTDStationLinks &links, const OpenTTDVehicleVisits &visits)
{
	openttd_test_station_tick(&services, &links, &visits);
}
#endif
