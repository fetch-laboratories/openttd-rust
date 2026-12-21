#include "controller-orders.hpp"
#pragma once
#include "ground_vehicle.hpp"
#include "rust/road_stop_ffi.h"
#include "rust/news_ffi.h"
#include "newgrf_config.h"
#include "rust/road_ffi.h"
#include "rust/engine_capabilities_ffi.h"
#include "rust/engine_loading_ffi.h"
#include "rust/clock_ffi.h"
#include "rust/clock_state.h"
#include "timer/timer_game_calendar.h"
#include "timer/timer_game_economy.h"
#include "rust/company_ffi.h"
#include "rust/company_identity_ffi.h"
#include "rust/fleet_ffi.h"
#include "rust/settings_table_ffi.h"
#include "rust/movement_ffi.h"
#include "rust/road_yapf_ffi.h"
#include "tests/effect_protocol.hpp"
#include "rust/airport_resolver_ffi.h"
#include "rust/linkgraph_table.h"
#include "vehicle-callbacks.hpp"

#include "vehicle_tables.inc"
#include "rust/shared_services_table.h"
#include "rust/vehicle_services_table.h"
#include "abi-record-setting_addresses.h"

static OpenTTDVehicle road_abi_vehicle{};
struct RoadAbiProbe {
	OpenTTDRoadState *state = openttd_rust_road_new();
	GroundStateOwner ground, tail_ground;
	uint16_t &speed = road_abi_vehicle.cur_speed;
	std::unique_ptr<OpenTTDRoadStopState, decltype(&openttd_rust_road_stop_destroy)> stop{openttd_rust_road_stop_new(), openttd_rust_road_stop_destroy};
	OpenTTDRoadStopEntries entries{};
	const OpenTTDRoadLeaves *leaves = nullptr;
	/* The settings Rust reads through the catalog. */
	uint8_t acceleration_model = 0, road_side = 0;
	bool queue = false;
	/* 2 where visual_eligible is set, 0 where it is cleared. */
	uint8_t smoke_amount = 2;
	OpenTTDSettingAddresses settings = [this] { OpenTTDSettingAddresses s{}; s.road_side = &road_side; s.roadveh_acceleration_model = &acceleration_model; s.roadveh_queue = &queue; s.smoke_amount = &smoke_amount; return s; }();
	uint32_t &dest = road_abi_vehicle.dest_tile;
	uint8_t &progress = road_abi_vehicle.progress;
	uint32_t nested = 0, destroyed = 0;
	uint8_t &tick = road_abi_vehicle.tick_counter, &running = road_abi_vehicle.running_ticks, &status = road_abi_vehicle.vehstatus;
	uint32_t cache_properties = 0, cargo_ages = 0, length_changes = 0, viewports = 0, turns = 0;
	uint32_t visual_stage = 0;
	uint16_t post_effect_max = 80;
	bool visual_eligible = true, reset_status = false;
	bool fallback_cache = false, engine_replaced = false;
	bool hidden_viewport_tail = false;
	OpenTTDConsistState consist{};
	OpenTTDVehicleOrderState orders{};
	int32_t &order_time = consist.current_order_time;
};
static RoadAbiProbe *road_abi_probe;
static OpenTTDVehicle road_abi_second{}, road_abi_hidden{};
static OpenTTDEngine *road_abi_engine, *road_abi_new_engine;
static GRFFile road_abi_grf{}, road_abi_new_grf{};
static uint32_t road_abi_unknown_results = 0;
static std::string road_abi_unknown_file;
static OpenTTDVehicle *RoadAbiHandle() { road_abi_vehicle.shell = reinterpret_cast<OpenTTDVehicleShell *>(&road_abi_vehicle); return &road_abi_vehicle; }
static int road_abi_stop; ///< Its address is the opaque road stop shell.
/* The road controller calls the Rust road stop owner directly; these native
 * shell services resolve the probe's single stop at tile 100. */
static const OpenTTDRoadStopServices road_abi_stops{
	.primary = [](uint32_t tile, RoadStopType) noexcept { CHECK(tile == 100); return reinterpret_cast<RoadStop *>(&road_abi_stop); },
	.tile = [](const RoadStop *) noexcept -> uint32_t { return 100; },
	.state = [](const RoadStop *) noexcept { return road_abi_probe->stop.get(); },
};
static void RoadBoundary()
{
	BindVehicleWindows();
	RoadAbiProbe probe;
	const OpenTTDEngineDefaults defaults{};
	road_abi_engine = openttd_rust_engine_new();
	road_abi_new_engine = openttd_rust_engine_new();
	openttd_rust_engine_construct(road_abi_engine, &defaults, VEH_ROAD, UINT16_MAX);
	openttd_rust_engine_construct(road_abi_new_engine, &defaults, VEH_ROAD, UINT16_MAX);
	road_abi_vehicle = {}; road_abi_vehicle.progress = 255; road_abi_vehicle.tile = 100; road_abi_vehicle.direction = 1; road_abi_vehicle.type = VEH_ROAD; road_abi_vehicle.subtype = 1;
	road_abi_second.shell = reinterpret_cast<OpenTTDVehicleShell *>(&road_abi_second); road_abi_second.type = VEH_ROAD; road_abi_second.subtype = 1;
	road_abi_hidden.shell = reinterpret_cast<OpenTTDVehicleShell *>(&road_abi_hidden); road_abi_hidden.type = VEH_ROAD; road_abi_hidden.subtype = 1;
	road_abi_probe = &probe;
	road_abi_vehicle.road = probe.state; road_abi_vehicle.ground = probe.ground.state;
	road_abi_vehicle.orders = &probe.orders; road_abi_vehicle.consist = &probe.consist;
	road_abi_vehicle.first = &road_abi_vehicle;
	probe.orders.current_order.max_speed = UINT16_MAX;
	probe.ground.state->cache.cached_max_track_speed = 80;
	probe.ground.state->cache.cached_veh_length = 8;
	road_abi_second.road = probe.state; road_abi_second.ground = probe.tail_ground.state; road_abi_second.orders = &probe.orders; road_abi_second.first = &road_abi_vehicle;
	road_abi_hidden.road = probe.state; road_abi_hidden.ground = probe.ground.state;
	EffectTestWorld world;
	effect_test_world = &world;
	const OpenTTDSharedServices services = OpenTTDFixtureSharedServices(&world, EffectTestRandom);
	RoadTestTables t(&services);
	t.shared.settings = &probe.settings;
	road_abi_engine->info.cargo_age_period = road_abi_new_engine->info.cargo_age_period = 0;
	road_abi_engine->bindings.grf_prop.grffile = &road_abi_grf;
	road_abi_new_engine->bindings.grf_prop.grffile = &road_abi_new_grf;
	road_abi_grf.grf_version = road_abi_new_grf.grf_version = 8;
	road_abi_engine->vehicle_info.road.visual_effect = road_abi_new_engine->vehicle_info.road.visual_effect = 0x40;
	t.vehicle.engine = [](OpenTTDVehicle *) noexcept -> const OpenTTDEngine * {
		return road_abi_probe->engine_replaced ? road_abi_new_engine : road_abi_engine;
	};
	static uint8_t cache_visual_byte = 0;
	road_abi_vehicle.visual = road_abi_second.visual = road_abi_hidden.visual = &cache_visual_byte;
	probe.leaves = &t.leaves;
	OpenTTDVehicle *v = RoadAbiHandle();

	/* An articulated part only stores its counters. */

	road_abi_vehicle.subtype = 0; road_abi_vehicle.tick_counter = 255;
	CHECK(openttd_rust_road_tick(v, probe.state, &t.leaves, nullptr));
	CHECK(probe.tick == 0 && probe.running == 0 && probe.order_time == 0 && world.draws == 0);
	road_abi_vehicle.subtype = 1;

	/* A direct callback changes canonical state before Rust reobserves it. */
	probe.ground.state->flags = 3;
	t.physics.base_crash = [](OpenTTDVehicle *u, bool flooded) noexcept -> uint32_t {
		CHECK(u == RoadAbiHandle() && !flooded);
		road_abi_probe->state->state = 64;
		CHECK(road_abi_probe->ground.state->flags == 0);
		return 7;
	};
	/* Tile 100 is a drive-through bus stop: station type Bus in m6, gfx 4 in m5. */
	static OpenTTDFixtureMap stop_map{6, 4096};
	stop_map.base[100].type = 5 << 4; // MP_STATION
	stop_map.base[100].m5 = 4;
	stop_map.extended[100].m6 = 3 << 3;
	t.shared.map = &stop_map.statics;
	t.shared.road_stops = []() noexcept { return &road_abi_stops; };
	probe.stop->entries = &probe.entries;
	probe.entries.east.occupied = 8;
	/* Leaving reads the record's direction and the ground total length. */
	probe.ground.state->cache.cached_total_length = 8;
	CHECK(openttd_rust_road_crash(v, probe.state, false, &t.leaves) == 8);
	CHECK(probe.state->crashed_ctr == 1 && probe.entries.east.occupied == 0);

	/* Entries nested in a NewGRF property callback see and change the same owner. */


	t.vehicle.length_changed = [](OpenTTDVehicle *) noexcept { ++road_abi_probe->length_changes; };
	static OpenTTDEngineCapabilitiesServices capabilities{};
	static OpenTTDVehicleResolverServices resolver{};
	static OpenTTDEngineLoadingServices loading{};
	resolver.capabilities = &capabilities;
	resolver.roadtype = [](OpenTTDVehicle *) noexcept { return RoadType{0}; }; // A road, not a tram.
	resolver.index = [](OpenTTDVehicle *) noexcept -> uint32_t { return 0; }; // The view window's number.
	capabilities.shared = &t.shared;
	loading.shared = &t.shared;
	static NewGRFCache grf_cache{};
	road_abi_vehicle.grf_cache = road_abi_second.grf_cache = &grf_cache;
	capabilities.loading = []() noexcept -> const OpenTTDEngineLoadingServices * { return &loading; };
	/* ErrorUnknownCallbackResult runs in Rust: it finds the engine's config by its file's GRF ID
	 * in _grfconfig, and formats its two debug lines through the news table's GetString, which
	 * records the file's name and the callback with its result. The disaster probe binds the
	 * process-wide news table, which forwards GetString here. */
	AbiNewsGetString = [](uint32_t string, const OpenTTDRustEncodedParameter *args, OpenTTDStringParameterSlot *, size_t count, OpenTTDRustStringSink sink, void *target) noexcept {
		if (string == STR_NEWGRF_BUGGY) {
			CHECK(count == 1 && args[0].kind == 2);
			road_abi_unknown_file.assign(reinterpret_cast<const char *>(args[0].bytes), args[0].length);
		} else {
			/* The report names the engine the length was read for: the replacement, which every lookup returns once a property callback has replaced it. */
			CHECK(string == STR_NEWGRF_BUGGY_UNKNOWN_CALLBACK_RESULT && count == 3 && args[0].kind == 0 && args[1].value == 0x11 && args[2].value == 9 && road_abi_unknown_file == "road-abi-new");
			++road_abi_unknown_results;
		}
		sink(target, nullptr, 0);
	};
	/* Each engine's file has its own GRF ID and config, so the report's file shows which engine it names. */
	road_abi_engine->bindings.grf_prop.grfid = road_abi_grf.grfid = 0x52414231;
	road_abi_new_engine->bindings.grf_prop.grfid = road_abi_new_grf.grfid = 0x52414232;
	for (auto [name, grfid] : {std::pair<std::string_view, uint32_t>{"road-abi", 0x52414231}, {"road-abi-new", 0x52414232}}) {
		GRFConfig *config = openttd_rust_grf_config_new({reinterpret_cast<const uint8_t *>(name.data()), name.size()});
		config->ident.grfid = grfid;
		openttd_rust_grf_config_list_insert(openttd_rust_grfconfig(), openttd_rust_grfconfig()->size(), config);
	}
	t.vehicle.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	/* GetVehicleProperty runs the production resolver, which reads the parts' engines and
	 * cargo before its callback service. A failed callback takes the property's fallback. */
	resolver.shared = &t.shared;
	capabilities.engine = [](uint16_t id) noexcept -> const OpenTTDEngine * { return id == 9 ? road_abi_new_engine : road_abi_engine; };
	resolver.cargo_type = [](OpenTTDVehicle *) noexcept -> uint8_t { return 0; };
	static constexpr auto answer = [](uint16_t property, OpenTTDVehicle *u) noexcept -> uint16_t {
		auto &p = *road_abi_probe;
		if (property == 0x22) { ++p.cargo_ages; return CALLBACK_FAILED; }
		if (property == 0x23) CHECK(p.cache_properties == p.cargo_ages);
		++p.cache_properties;
		if (p.fallback_cache) {
			/* A late read must use the captured Engine for length, then the replaced Engine for speed. */
			if (property == 0x23 && u == RoadAbiHandle()) { CHECK(p.cache_properties == 1); road_abi_engine->vehicle_info.road.shorten_factor = 2; }
			if (property == 0x15) { CHECK(p.cache_properties == 3); road_abi_new_engine->vehicle_info.road.max_speed = 99; }
			p.engine_replaced = true;
			RoadAbiHandle()->engine_type = 9;
			return property == 0x23 ? (u == RoadAbiHandle() ? CALLBACK_FAILED : 9) : 0;
		}
		CHECK(openttd_rust_road_max_speed(u, p.state, p.leaves) == 80);
		CHECK(openttd_rust_road_trackdir(u, p.state, p.leaves) == 0);
		++p.nested;
		openttd_rust_road_set_dest(u, p.state, 142 + p.nested);
		CHECK(openttd_rust_road_path_size(p.state) == 0);
		openttd_rust_road_path_push(p.state, {10, 10815});
		return property == 0x23 ? 0 : property == 0x15 ? 20 : CALLBACK_FAILED;
	};
	constexpr auto cache_callbacks = [](const SpriteGroup *, OpenTTDResolverObject *ro) noexcept {
		CHECK(ro->callback == CBID_VEHICLE_MODIFY_PROPERTY);
		return FixtureCallbackResult(answer(ro->callback_param1, const_cast<OpenTTDVehicle *>(static_cast<const OpenTTDVehicleScopeResolver *>(ro->scopes.self_scope.data)->v)));
	};
	FixtureVehicleCallbacks<cache_callbacks>(t.shared, road_abi_engine);
	FixtureVehicleCallbacks<cache_callbacks>(t.shared, road_abi_new_engine);
	/* The failed cargo-age callback stores the engine's period, its fallback. */
	road_abi_engine->info.cargo_age_period = 29;
	openttd_rust_road_update_cache(v, probe.state, false, &t.leaves);
	CHECK(road_abi_vehicle.cached_cargo_age_period == 29);
	road_abi_engine->info.cargo_age_period = 0;
	CHECK(road_abi_vehicle.cached_max_speed == 80);
	CHECK(probe.ground.state->cache.cached_veh_length == 8 && probe.ground.state->cache.cached_total_length == 8 && probe.ground.state->cache.first_engine == UINT16_MAX);
	CHECK(probe.nested == 2 && probe.dest == 144 && openttd_rust_road_path_size(probe.state) != 0);
	OpenTTDRoadPathElement element{};
	openttd_rust_road_path_get(probe.state, 0, &element);
	CHECK(element.tile == 10815);

	/* Failed/invalid properties consume late fallback reads and the post-callback link.
	 * The first, !same_length run rejects conditional reads; a changed engine
	 * still leaves fallback/error reads attached to the captured engine context. */
	probe.fallback_cache = true;
	road_abi_vehicle.next = &road_abi_second;
	probe.cache_properties = probe.cargo_ages = 0;
	openttd_rust_road_update_cache(v, probe.state, true, &t.leaves);
	CHECK(probe.cargo_ages == 2 && probe.length_changes == 2 && road_abi_vehicle.cached_max_speed == 99 && road_abi_unknown_results != 0);
	CHECK(probe.ground.state->cache.cached_veh_length == 6 && probe.ground.state->cache.cached_total_length == 7 && probe.tail_ground.state->cache.cached_veh_length == 1 && probe.tail_ground.state->cache.first_engine == 9);

	road_abi_vehicle.next = nullptr;
	/* Running-cost property callbacks can replace the vehicle's engine. Price retains the original engine. */
	probe.engine_replaced = false;
	t.vehicle.engine = [](OpenTTDVehicle *u) noexcept -> const OpenTTDEngine * {
		CHECK(u == RoadAbiHandle() && !road_abi_probe->engine_replaced);
		return road_abi_engine;
	};
	t.vehicle.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	static uint16_t running_answer;
	running_answer = 4;
	FixtureVehicleCallbacks<[](const SpriteGroup *, OpenTTDResolverObject *ro) noexcept {
		CHECK(ro->callback == CBID_VEHICLE_MODIFY_PROPERTY && static_cast<const OpenTTDVehicleScopeResolver *>(ro->scopes.self_scope.data)->v == RoadAbiHandle() && ro->callback_param1 == 9);
		road_abi_probe->engine_replaced = true;
		road_abi_grf.price_base_multipliers[1] = -2; // Read only after the callback has run.
		return FixtureCallbackResult(running_answer);
	}>(t.shared, road_abi_engine);
	road_abi_engine->vehicle_info.road.running_cost_class = static_cast<Price>(1);
	road_abi_engine->vehicle_info.road.running_cost = 3;
	road_abi_engine->bindings.grf_prop.grffile = &road_abi_grf;
	/* The callback replaces the engine and publishes the multiplier -2; a read before it sees 5. */
	road_abi_grf.price_base_multipliers[1] = 5;
	const int64_t old_price = openttd_rust_economy_prices()[1];
	openttd_rust_economy_prices()[1] = 123;
	CHECK(openttd_rust_road_running_cost(v, probe.state, &t.leaves) == 123);
	/* A failed callback takes the engine's running cost, 3, as the factor: the cost of a
	 * callback answering 3, which a zero factor would not give. */
	int64_t answered_three = 0;
	for (uint16_t answer : {uint16_t{3}, uint16_t{CALLBACK_FAILED}}) {
		running_answer = answer;
		probe.engine_replaced = false;
		const int64_t cost = openttd_rust_road_running_cost(v, probe.state, &t.leaves);
		if (answer == 3) answered_three = cost;
		else CHECK(cost == answered_three && cost != 0);
	}
	openttd_rust_economy_prices()[1] = old_price;

	/* A non-station order must not read its destination at the bay stopping frame. */
	probe.state->state = 32;
	probe.state->frame = 20;
	probe.state->reverse_ctr = 1; // Skip nearby-vehicle traversal.
	road_abi_vehicle.subtype = 1;
	const uint16_t rd = 5 | (7 << 8); // Pinned original road state 32, frame 21.
	CHECK((rd & 0xC0) == 0 && (rd & 15) < 15);
	road_abi_vehicle.x_pos = (rd & 15) + 1; road_abi_vehicle.y_pos = (rd >> 8) & 15;

	probe.stop->status = 0xFF; // Entering the bay frees its entrance, then the bay tile marks it busy again.
	t.vehicle.play_vehicle_sound = [](OpenTTDVehicle *, VehicleSoundEvent event) noexcept { CHECK(event == 1); return true; };
	_vehicle_start_stop_dirty = [](int32_t number) noexcept { CHECK(number == 0); };
	static OpenTTDFixtureMap map{6, 4096};
	/* Movement sees every tile, the bay included, as a tunnel/bridge in its own
	 * map; VehicleEnterTile reads the bay's type from the other. */
	static OpenTTDFixtureMap movement_map{6, 4096};
	for (uint32_t tile = 0; tile < map.size; ++tile) map.base[tile].type = movement_map.base[tile].type = 9 << 4;
	map.base[100].type = 5 << 4; // The bus bay stop above.
	map.extended[100].m6 = 3 << 3;
	map.base[100].m2 = 55; // Its station index.
	static OpenTTDSharedServices movement_world{};
	movement_world.map = &movement_map.statics;
	static OpenTTDMovementServices movement{};
	movement.shared = &movement_world;
	movement.road_kind = [](OpenTTDVehicle *) noexcept { return RTT_ROAD; };
	movement.resolve = [](OpenTTDVehicle *) noexcept -> OpenTTDMovementVehicle { return {.train = {}, .road = road_abi_probe->state, .kind = static_cast<VehicleType>(1)}; };
	road_abi_vehicle.z_pos = 10; road_abi_vehicle.direction = 1;
	t.shared.movement = &movement;
	t.shared.map = &map.statics;
	/* At the stopping frame Station::GetByTile resolves the bay's station 55 once; the station table's link-graph binding gives its index. */
	static OpenTTDLiveGraphServices bay_graphs{};
	bay_graphs.station_id = [](const BaseStation *st) noexcept { CHECK(st == reinterpret_cast<BaseStation *>(&road_abi_stop)); return uint16_t{55}; };
	static OpenTTDStationServices bay_station_table{};
	bay_station_table.graphs = &bay_graphs;
	static OpenTTDStationCommandServices bay_commands{};
	bay_commands.station = &bay_station_table;
	static OpenTTDSharedServices bay_shared{};
	bay_shared.station_commands = []() noexcept -> const OpenTTDStationCommandServices * { return &bay_commands; };
	static OpenTTDAirportResolverServices bay_stations{};
	bay_stations.by_tile = [](uint32_t tile) noexcept { CHECK(tile == 100); return reinterpret_cast<Station *>(&road_abi_stop); };
	bay_stations.shared = &bay_shared;
	auto previous_stations = openttd_rust_airport_exchange(&bay_stations);

	CHECK(!openttd_rust_road_individual(v, probe.state, nullptr, nullptr, &t.leaves, nullptr));
	CHECK(probe.state->state == 36 && probe.stop->status == 0xFF);
	openttd_rust_airport_exchange(previous_stations);
	probe.stop->entries = nullptr;
	probe.state->state = 0;
	probe.state->reverse_ctr = 0;

	/* Visual eligibility precedes lookup; effect reentry changes the later speed inputs. */
	static std::unique_ptr<ControllerOrders> road_orders;
	road_orders = std::make_unique<ControllerOrders>(&t.vehicle);
	t.vehicle.orders = []() noexcept -> const OpenTTDOrdersLeaves * { return &road_orders->services; };
	RoadAbiHandle()->orders = road_orders->vehicle.get();
	road_orders->commands.order_station_location = [](OpenTTDVehicle *u, uint16_t) noexcept { CHECK(u == RoadAbiHandle()); return uint32_t{100}; };
	t.vehicle.visits = []() noexcept -> const OpenTTDVehicleVisits * { return nullptr; };
	const OpenTTDVehicleServices emission_effects = EffectTestVehicles();
	auto *emission_owner = openttd_rust_effect_new();
	static OpenTTDEffectState *current_emission_owner;
	current_emission_owner = emission_owner;
	OpenTTDEffectCreationServices creation{
		/* Emission's effect allocation is its last call before the sound: it marks the stage. */
		.allocate = []() noexcept -> OpenTTDEffectAllocation { road_abi_probe->visual_stage = 1; return {&effect_test_world->record, current_emission_owner}; },
		.shared = &t.shared, .vehicles = &emission_effects,
	};
	auto previous_creation = openttd_rust_effect_bind(&creation);
	t.vehicle.play_vehicle_sound = [](OpenTTDVehicle *u, VehicleSoundEvent event) noexcept {
		auto &p = *road_abi_probe;
		CHECK(p.visual_stage == 1 && p.visual_eligible && event == VSE_VISUAL_EFFECT); p.visual_stage = 3;
		p.state->overtaking = 1;
		openttd_rust_road_set_dest(u, p.state, 100);
		p.speed = 0; road_abi_vehicle.subspeed = 0;
		p.post_effect_max = 40; p.ground.state->cache.cached_max_track_speed = 40; ++p.nested; return false;
	};
	/* Tile 100 is a station tile, so IsDepotTile reaches IsHangarTile, which reads the
	 * map in place: the bus stop is no airport. The tunnel and bridge tests read false
	 * from the map. */
	static OpenTTDAirportResolverServices emission_airports{};
	emission_airports.shared = &t.shared;
	auto previous_airports = openttd_rust_airport_exchange(&emission_airports);
	static uint8_t emission_cache = 0x11;
	road_abi_vehicle.visual = &emission_cache;




	// Ground speed now executes instead of being stubbed: original model gives
	// speed 2/distance 1; realistic kickoff gives speed 4/distance 3.
	static OpenTTDVehicleResolverServices physics_resolver{};
	physics_resolver.roadtype = [](OpenTTDVehicle *) noexcept { return RoadType{0}; };
	physics_resolver.index = [](OpenTTDVehicle *) noexcept -> uint32_t { return 0; }; // The view window's number.
	t.physics_vehicle.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &physics_resolver; };
	probe.ground.state->cache.cached_weight = 1;
	t.physics.viewport = [](OpenTTDVehicle *part, bool force, bool delta) noexcept {
		auto *front = RoadAbiHandle();
		CHECK(part == RoadAbiHandle() && front == part && !force && !delta);
		++road_abi_probe->viewports;
		road_abi_probe->progress = 7;
		part->next = nullptr;
	};


	/* Emission reads the record's speed: at least 2 passes the visual gate. */
	probe.speed = 2;
	// Fresh scalar loads and the post-write crashed-bit reset precede controller entry.
	probe.order_time = INT32_MAX;
	probe.running = UINT8_MAX;
	probe.status = 0;
	road_abi_vehicle.tick_counter = 255;
	probe.progress = 0;
	CHECK(openttd_rust_road_tick(v, probe.state, &t.leaves, nullptr));
	probe.reset_status = false;
	CHECK(probe.tick == 0 && probe.status == 0);
	CHECK(probe.speed == 2);
	CHECK(probe.nested == 3 && probe.dest == 100 && probe.order_time == INT32_MIN && probe.running == 0 && probe.progress == 7 && world.draws == 0);

	/* Stopped parts preserve running ticks; later status resets must survive the entry. */
	const auto last_speed_dirty = _vehicle_start_stop_dirty;
	probe.ground.state->cache.last_speed = UINT16_MAX;
	_vehicle_start_stop_dirty = [](int32_t number) noexcept {
		CHECK(number == 0); road_abi_probe->status = 0;
	};
	probe.status = 2;
	probe.running = UINT8_MAX;
	probe.order_time = INT32_MAX;
	probe.progress = 0;
	CHECK(openttd_rust_road_tick(v, probe.state, &t.leaves, nullptr));
	CHECK(probe.running == UINT8_MAX && probe.order_time == INT32_MIN && probe.status == 0);
	_vehicle_start_stop_dirty = last_speed_dirty;

	/* Skip effects with no lookup; realistic UpdateSpeed still observes post-effect inputs. */
	probe.visual_eligible = false; probe.smoke_amount = 0; probe.acceleration_model = 1;
	probe.speed = 0; road_abi_vehicle.subspeed = 0;
	/* Hidden vehicles skip viewport callbacks, then use the direct canonical link. */
	probe.status = 1;
	probe.progress = 0;
	CHECK(openttd_rust_road_tick(v, probe.state, &t.leaves, nullptr));
	CHECK(probe.viewports == 1 && probe.progress == 3);
	probe.visual_eligible = true; probe.smoke_amount = 2; probe.acceleration_model = 0;

	/* Viewport reentry can add a later visible part. Its progress mutation is
	 * observed only after that viewport and any hidden final part's Next read. */

	t.physics.viewport = [](OpenTTDVehicle *part, bool force, bool delta) noexcept {
		auto *front = RoadAbiHandle();
		auto &p = *road_abi_probe;
		CHECK(!force && !delta);
		CHECK((p.viewports == 0 && part == front) || (p.viewports == 1 && part == reinterpret_cast<OpenTTDVehicle *>(&road_abi_second)));
		++p.viewports;
		p.progress = part == front ? 7 : 0;
		openttd_rust_road_set_dest(front, p.state, 200 + p.viewports);
		part->next = part == front ? &road_abi_second : p.hidden_viewport_tail ? &road_abi_hidden : nullptr;
	};
	for (bool hidden : {false, true}) {
		probe.hidden_viewport_tail = hidden;
		probe.viewports = 0;
		probe.status = 0; road_abi_hidden.vehstatus = 1;
		probe.progress = 0;
		/* The emission chance reads the record tick; zero after the increment emits. */
		road_abi_vehicle.tick_counter = 255;
		CHECK(openttd_rust_road_tick(v, probe.state, &t.leaves, nullptr));
		CHECK(probe.viewports == 2 && probe.progress == 1 && probe.dest == 202);
	}

	road_abi_vehicle.next = nullptr; road_abi_second.next = nullptr;
	/* Crash animation reads the next link after the turn/viewport callback. */
	probe.state->crashed_ctr = 0;
	probe.status = 128;
	t.physics.viewport = [](OpenTTDVehicle *u, bool force, bool delta) noexcept { CHECK(u == RoadAbiHandle() && u->direction < 8 && force && delta); ++road_abi_probe->turns; };
	road_abi_vehicle.tick_counter = 7;
	CHECK(openttd_rust_road_tick(v, probe.state, &t.leaves, nullptr));
	CHECK(probe.turns == 1 && world.draws == 1);

	/* The final-part deletion returns its copied alive result only. */
	probe.state->state = 0;
	probe.state->crashed_ctr = 2219;


	static OpenTTDVehicle crash_record{};
	crash_record.first = &crash_record;
	crash_record.last_station_visited = 5;
	t.vehicle.record_from_shell = [](void *shell) noexcept -> OpenTTDVehicle * {
		if (shell == nullptr) return nullptr;
		CHECK(shell == RoadAbiHandle());
		return &crash_record;
	};
	t.vehicle.destroy = [](OpenTTDVehicle *u) noexcept {
		CHECK(u == RoadAbiHandle());
		openttd_rust_road_destroy(road_abi_probe->state);
		road_abi_probe->state = nullptr;
		++road_abi_probe->destroyed;
	};
	probe.status = 128;
	road_abi_vehicle.tick_counter = 31;
	CHECK(!openttd_rust_road_tick(v, probe.state, &t.leaves, nullptr));
	CHECK(probe.state == nullptr && probe.destroyed == 1 && world.draws == 1);
	openttd_rust_airport_exchange(previous_airports);
	openttd_rust_effect_bind(previous_creation);
	openttd_rust_effect_destroy(emission_owner);
	std::printf("road_native_typed_reentry_path_and_owner_destruction passed\n"); _vehicle_start_stop_dirty = nullptr;
	t.vehicle.engine = nullptr;
	openttd_rust_engine_destroy(std::exchange(road_abi_new_engine, nullptr));
	openttd_rust_engine_destroy(std::exchange(road_abi_engine, nullptr));
}

/* Moving and partly entered consists cannot use IsChainInDepot's service path,
 * but FindClosestRoadDepot still selects their current depot at distance zero.
 * Tile 3091 is a road depot in the fixture map. */
struct RoadServiceProbe {
	OpenTTDRoadState *head = openttd_rust_road_new();
	OpenTTDRoadState *tail = openttd_rust_road_new();
	uint32_t tile = 3091;
	uint16_t speed = 5;
	uint32_t depot_orders = 0, services = 0;
};
static RoadServiceProbe *road_service_probe;
static OpenTTDVehicle road_service_vehicles[2]{};
static OpenTTDGroundState road_service_ground[2]{};
static OpenTTDVehicleOrderState road_service_orders[2]{};
static OpenTTDConsistState road_service_consist[2]{};
static OpenTTDVehicle *RoadServiceHandle(int part) { auto *record = &road_service_vehicles[part]; record->shell = reinterpret_cast<OpenTTDVehicleShell *>(record); return record; }
static void RoadServiceBoundary()
{
	_vehicle_start_stop_dirty = nullptr; // RoadBoundary's expectation ends with it.
	RoadServiceProbe probe;
	road_service_probe = &probe;
	EffectTestWorld world;
	effect_test_world = &world;
	const OpenTTDSharedServices services = OpenTTDFixtureSharedServices(&world, EffectTestRandom);
	RoadTestTables t(&services);
	static OpenTTDEngine *service_engine;
	service_engine = openttd_rust_engine_new();
	const OpenTTDEngineDefaults engine_defaults{};
	openttd_rust_engine_construct(service_engine, &engine_defaults, VEH_ROAD, UINT16_MAX);
	service_engine->reliability = 0x9876;
	t.vehicle.engine = [](OpenTTDVehicle *) noexcept -> const OpenTTDEngine * { return service_engine; };
	static const uint32_t depot_penalty = 300;
	static OpenTTDSettingAddresses catalog{};
	catalog.maximum_go_to_depot_penalty = &depot_penalty;
	t.shared.settings = &catalog;
	/* Company 0 alone in the company pool, its road vehicles serviced every day. */
	static OpenTTDCompanyRecord *owner_record = openttd_rust_company_record_new();
	owner_record->index = CompanyID(0);
	owner_record->settings.vehicle.servint_roadveh = 1;
	static RustPoolSlot owner_slot{owner_record, owner_record};
	static RustPoolDescriptor owner_pool{};
	owner_pool.slots = {&owner_slot, 1, 0};
	owner_pool.first_unused = owner_pool.items = 1;
	owner_pool.max_size = MAX_COMPANIES;
	static const RustPoolDescriptor *const owner_pool_address = &owner_pool;
	static OpenTTDCompanyIdentityServices companies{};
	companies.pool = &owner_pool_address;
	static OpenTTDCompanyServices company{};
	company.identity = &companies;
	static OpenTTDCommandServices commands{};
	commands.company = []() noexcept -> const OpenTTDCompanyServices * { return &company; };
	static OpenTTDFleetTransactionServices transactions{}; transactions.commands = &commands;
	_vehicle_maintenance_probe.transaction = &transactions;
	/* Direct maintenance of one consistent state: aged out, no reliability decay, broken down
	 * so no new breakdown, and due for service. */
	auto &maintenance = _vehicle_maintenance_probe;
	maintenance.economy_age = [](OpenTTDVehicle *) noexcept { return EconomyTime::MAX_DATE.base(); };
	static const bool no_servicing_if_no_breakdowns = false;
	static const uint8_t vehicle_breakdowns = 2;
	catalog.no_servicing_if_no_breakdowns = &no_servicing_if_no_breakdowns;
	catalog.vehicle_breakdowns = &vehicle_breakdowns;
	static OpenTTDVehicleResolverServices resolver{};
	resolver.reliability = [](OpenTTDVehicle *) noexcept -> uint16_t { return 0x9876; };
	resolver.reliability_spd_dec = [](OpenTTDVehicle *) noexcept -> uint16_t { return 0; };
	resolver.get_service_interval = [](OpenTTDVehicle *) noexcept -> uint16_t { return 0; };
	resolver.breakdown_chance = [](OpenTTDVehicle *) noexcept -> uint8_t { return 12; };
	resolver.index = [](OpenTTDVehicle *) noexcept -> uint32_t { return 0; };
	t.vehicle.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	static OpenTTDClockServices clock{};
	clock.using_wallclock_units = [](bool) noexcept { return false; };
	maintenance.clock = &clock;
	maintenance.company = &companies;
	resolver.date_of_last_service = [](OpenTTDVehicle *) noexcept -> int32_t { return 0; };
	/* The dates the service stores, written in place: the calendar date is before year 0. */
	GetRustClockState().economy_date = TimerGameEconomy::Date{0x1020304};
	GetRustClockState().calendar_date = TimerGameCalendar::Date{-0x12345};
	/* The tail record's type has no engine type, so only the head is serviced. */
	t.vehicle.write_economy_service = [](OpenTTDVehicle *, int32_t date) noexcept { CHECK(date == 0x1020304); };
	t.vehicle.write_calendar_service = [](OpenTTDVehicle *, int32_t date) noexcept { CHECK(date == -0x12345); };
	t.vehicle.write_breakdowns = [](OpenTTDVehicle *, uint8_t since) noexcept { CHECK(since == 0); ++road_service_probe->services; };
	t.vehicle.write_reliability = [](OpenTTDVehicle *, uint16_t reliability) noexcept { CHECK(reliability == 0x9876); };
	maintenance.set_breakdown_chance = [](OpenTTDVehicle *, uint8_t chance) noexcept { CHECK(chance == 3); };


	static OpenTTDFixtureMap service_map{6, 4096};
	service_map.base[probe.tile].type = MP_ROAD << 4;
	service_map.base[probe.tile].m5 = 2 << 6; // ROAD_TILE_DEPOT
	t.shared.map = &service_map.statics;
	static OpenTTDEngineCapabilitiesServices service_capabilities{};
	service_capabilities.shared = &t.shared;
	t.physics.capabilities = &service_capabilities;
	t.shared.depot_index = [](uint32_t tile) noexcept -> uint16_t { CHECK(tile == road_service_probe->tile); return 55; };
	_vehicle_start_stop_dirty = [](int32_t number) noexcept {
		const OpenTTDVehicle *v = RoadServiceHandle(0);
		CHECK(number == 0 && (v->ground->flags & (1 << GVF_SUPPRESS_IMPLICIT_ORDERS)) != 0);
		CHECK((v->orders->current_order.type & 15) == OT_GOTO_DEPOT && v->orders->current_order.dest == 55 && v->orders->current_order.refit_cargo == CARGO_NO_REFIT);
		++road_service_probe->depot_orders;
	};
	/* CheckOrders runs through the production orders owner; the default review
	 * setting (off) returns before any order or owner read. */
	static const uint8_t order_review = 0;
	catalog.order_review_system = &order_review;
	_vehicle_maintenance_probe.shared = &t.shared;
	static std::unique_ptr<ControllerOrders> check_orders;
	check_orders = std::make_unique<ControllerOrders>(&t.vehicle);
	t.vehicle.orders = []() noexcept -> const OpenTTDOrdersLeaves * { return &check_orders->services; };
	auto day = [&]() {
		for (int i : {0, 1}) { auto *record = RoadServiceHandle(i); record->ground = &road_service_ground[i]; record->orders = &road_service_orders[i]; record->consist = &road_service_consist[i]; record->type = i == 0 ? VEH_ROAD : VEH_EFFECT; record->breakdown_ctr = i == 0 ? 1 : 0; record->subtype = i == 0 ? 1 << GVSF_FRONT : 0; record->first = RoadServiceHandle(0); record->tile = probe.tile; record->cur_speed = probe.speed; record->road = i == 0 ? probe.head : probe.tail; record->next = i == 0 ? RoadServiceHandle(1) : nullptr; }
		road_service_orders[0].current_order = {};
		openttd_rust_road_economy_day(RoadServiceHandle(0), probe.head, &t.leaves); };
	for (bool moving : {true, false}) {
		probe.speed = moving ? 5 : 0;
		RoadServiceHandle(0)->dest_tile = 42;
		probe.head->state = 254;
		probe.tail->state = moving ? 254 : 1;
		openttd_rust_road_path_push(probe.head, {10, 10815});
		day();
		CHECK(RoadServiceHandle(0)->dest_tile == probe.tile && openttd_rust_road_path_size(probe.head) == 0);
	}
	CHECK(probe.depot_orders == 2 && probe.services == 0 && world.draws == 0);
	probe.tail->state = 254;
	day();
	CHECK(probe.services == 1 && probe.depot_orders == 2);
	openttd_rust_road_destroy(probe.head);
	openttd_rust_road_destroy(probe.tail);
	t.vehicle.engine = nullptr;
	openttd_rust_engine_destroy(std::exchange(service_engine, nullptr));
	std::printf("road_service_moving_partial_and_parked_branches passed\n"); _vehicle_start_stop_dirty = nullptr;
}
ABI_PROBE(RoadBoundary);
ABI_PROBE(RoadServiceBoundary);
