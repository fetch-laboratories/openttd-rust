/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
#ifndef SIMULATION_SESSION_FIXTURE_HPP
#define SIMULATION_SESSION_FIXTURE_HPP
#include "../../src/rust/session_ffi.h"
#include "../../src/tests/fixture_map.hpp"
#include "../../src/rust/fleet_table.h"
#include "../../src/rust/company_identity_ffi.h"
#include "../../src/rust/station_lifecycle_ffi.h"
#include "../../src/rust/animation_save.hpp"
#include "../../src/rust/newgrf_storage_ffi.h"
#include "../../src/rust/engine_capabilities_ffi.h"
#include "../../src/rust/newgrf_vehicle_table.h"
#include "../../src/rust/linkgraph_schedule_table.h"
#include "../../src/rust/shared_services_table.h"
#include "../../src/rust/vehicle_services_table.h"
#include "../../src/rust/company_table.h"
#include "../../src/rust/industry_table.h"
#include "../../src/rust/station_service_table.h"
#include "../../src/rust/town_table.h"
#include "abi-record-setting_addresses.h"
#include "../../src/newgrf_storage.h"
/* Narrow owner fixtures enter the production state loop. Unrelated phases use
 * empty typed worlds; each fixture replaces only its observed native services. */
struct SessionFixture {
	static inline SessionFixture *active = nullptr;
	SessionFixture *previous = active;
	/* A 64 by 64 map of station tiles whose station type is End. */
	OpenTTDFixtureMap map{6, 4096};
	OpenTTDConstructionLimits limits{};
	OpenTTDSettingAddresses settings{};
	uint8_t climate = 0, extra_tree_placement = 0, max_competitors = 0, max_companies = 15;
	uint16_t competitor_interval = 0, minutes_per_calendar_year = CalendarTime::FROZEN_MINUTES_PER_YEAR;
	uint16_t recalc_interval = 4, industry_cargo_scale = 100;
	bool ambient = false;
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
	OpenTTDIndustryBuilder *builder = openttd_rust_industry_builder_new();
	bool animate = false;
	bool in_loop = false;
	bool skip_animation = false;
	OpenTTDAnimationServices animation{};
	std::optional<RustAnimationScope> animation_scope;
	std::optional<RustAnimationSave> animation_queue;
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
		settings.limits = &limits;
		settings.landscape = &climate;
		settings.max_companies = &max_companies;
		settings.max_no_competitors = &max_competitors;
		settings.competitors_interval = &competitor_interval;
		settings.ambient = &ambient;
		settings.industry_cargo_scale = &industry_cargo_scale;
		settings.recalc_interval = &recalc_interval;
		settings.extra_tree_placement = &extra_tree_placement;
		settings.minutes_per_calendar_year = &minutes_per_calendar_year;
		shared.settings = &settings;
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
		group.shared = &shared; shared.current_company = shared.local_company = []() noexcept -> uint8_t { return 0; };
		finance.set_current_company = [](uint8_t) noexcept {}; commands.finance = &finance; transaction.commands = &commands;
		shared.tick_counter = []() noexcept -> uint64_t { return 1; };
		loop = {{.size_x = 64, .climate = 0, .extra = 0, .ambient = false, .ambient_callback = false}, &tiles};
		scheduler.pool = &empty_pool_address;
		vehicles.newgrf = []() noexcept { return &resolver; };
		scheduler.vehicle = &vehicles;
		scheduler.shared = &shared;
		tables = {};
		tables.scheduler = &scheduler;
		tables.transaction = &transaction;
		tables.group = &group;
		towns.environment.editor = []() noexcept { return true; };
		stations.environment.editor = []() noexcept { return true; };
		companies.shared = &shared;
		companies.finance = &finance;
		companies.new_competitor_timeout_has_fired = []() noexcept { return false; };
		/* No company: the company pool is the empty pool too. */
		finance.pool = &empty_pool_address;
		company_identity.pool = &empty_pool_address;
		companies.identity = &company_identity;
		shared.company_identity = []() noexcept -> const OpenTTDCompanyIdentityServices * { return &active->company_identity; };
		industries.shared = &shared;
		world.industry = &industries;
		clock.shared = &shared;
		clock.using_wallclock_units = [](bool) noexcept { return true; };
		services.clock = &clock;
		services.check_caches = Nothing;
		services.company_begin = [](OpenTTDSessionFrame *) noexcept { active->BeginAnimation(); };
		services.company_restore = FrameNothing;
		services.console_exception = [](OpenTTDSessionFrame *) noexcept -> OpenTTDConsoleException * { active->EndAnimation(); return nullptr; };
		services.failed = [] (OpenTTDSessionFrame *) noexcept { return false; };
		services.tick_timer = [] (OpenTTDSessionFrame *) noexcept { return true; };
		services.scripts_enabled = []() noexcept { return false; };
		services.company = &companies;
		services.shared = &shared;
		schedule.shared = &shared;
		services.schedule = &schedule;
		services.world = []() noexcept -> const OpenTTDWorldServices * { return &active->world; };
		finance.networking = []() noexcept { return true; };
		companies.network_server = []() noexcept { return false; };
		world.modal = []() noexcept { return false; };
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
		services.industry_builder = builder;
		services.window_tick = Nothing;
		services.news = Nothing;
		world.landscape = &storage;
		storage.shared = &shared;
		storage.begin_loop = [](OpenTTDGenerationLoopStorage *) noexcept -> const OpenTTDGenerationLoop * { active->in_loop = true; return &active->loop; };
		storage.end_loop = [](OpenTTDGenerationLoopStorage *) noexcept {};
	}
	OpenTTDLandscapeGenerationServices storage{};
	/* Around the production animated tiles: the calls before and after them, company_begin
	 * and console_exception, enter the loop and install an empty animation queue for the
	 * fixture when animation is skipped, then restore the queue before the clocks. */
	void BeginAnimation() noexcept
	{
		this->in_loop = true;
		if (this->skip_animation) {
			this->animation_queue.emplace(true);
			openttd_rust_animation_initialize();
			this->animation_scope.emplace(this->animation);
		}
	}
	void EndAnimation() noexcept
	{
		this->animation_scope.reset();
		this->animation_queue.reset();
		this->skip_animation = false;
	}
	~SessionFixture() { openttd_rust_industry_builder_destroy(builder); active = previous; }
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
		const bool result = openttd_rust_session_state_loop(&services, nullptr);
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
