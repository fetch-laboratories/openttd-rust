/* OpenTTD-Rust migration evidence, licensed under GPLv2. */
/** @file aircraft-range.cpp Finite NewGRF range gap against unchanged event bodies. */
#include "stdafx.h"
#include <algorithm>
#include "tests/fixture_map.hpp"
#include <array>
#include <bit>
#include <cstdio>
#include <cstdlib>
#include <iterator>
#include <limits>
#include <memory>
#include <optional>
#include "rust/aircraft_ffi.h"
#include "rust/vehicle_record_ffi.h"
#include "rust/movement_ffi.h"
#include "rust/vehicle_maintenance_ffi.h"
#include "rust/newgrf_vehicle_ffi.h"
#include "vehicle-callbacks.hpp"
#include "rust/news_ffi.h"
#include "rust/abi_ffi.h"
#include "rust/company_ffi.h"
#include "rust/company_table.h"
#include "rust/command_post_ffi.h"
#include "rust/company_identity_ffi.h"
#include "rust/script_core_ffi.h"
#include "rust/script_host_ffi.h"
#include "rust/script_instance_table.h"
#include "rust/script_scanner_table.h"
#include "rust/shared_services_table.h"
#include "rust/vehicle_services_table.h"
#include "rust/window_ffi.h"

/* The company record stays opaque here: `company_base.h` needs the game's headers. */
struct OpenTTDCompanyRecord;
extern "C" OpenTTDCompanyRecord *openttd_rust_company_record_new();

static constexpr uint32_t INVALID_TILE = UINT32_MAX;
static constexpr uint8_t ENDTAKEOFF = 12, HELIENDLANDING = 18, VAF_DEST_TOO_FAR = 0, _local_company = 0, _plane_speed = 1;
static constexpr int OT_GOTO_STATION = 1, OT_GOTO_DEPOT = 2, OT_LOADING = 3, OT_LEAVESTATION = 4;
static constexpr int WC_VEHICLE_VIEW = 0, WID_VV_START_STOP = 0, STR_NEWS_AIRCRAFT_DEST_TOO_FAR = 0;
enum class VehState { Stopped = 1, Crashed = 7 };
enum class AdviceType { AircraftDestinationTooFar };
struct Status { uint8_t value = 0; bool Test(VehState bit) const { return (this->value & (1 << static_cast<int>(bit))) != 0; } };
struct Destination { uint16_t value; uint16_t ToStationID() const { return this->value; } };
struct Order { int type = OT_GOTO_STATION; uint16_t destination = 1; bool IsType(int type) const { return this->type == type; } Destination GetDestination() const { return {this->destination}; } };
struct Station { struct { uint32_t tile; } airport; static Station *GetIfValid(uint16_t id); };
struct Aircraft {
	Status vehstatus; Order current_order; struct { uint32_t cached_max_range_sqr; } acache;
	uint16_t targetairport = 0; uint8_t state = 1, flags = 0, owner = 0; uint32_t index = 17;
	void HandleBreakdown() {} void HandleLoading(bool) {}
};
static std::array<Station, 2> stations;
static std::array<bool, 2> valid;
static std::array<unsigned, 4> messages{};
Station *Station::GetIfValid(uint16_t id) { return id < 2 && valid[id] ? &stations[id] : nullptr; }
static uint32_t DistanceSquare(uint32_t a, uint32_t b) { int dx = (a & 63) - (b & 63), dy = (a >> 6) - (b >> 6); return dx * dx + dy * dy; }
static bool HasBit(uint8_t value, uint8_t bit) { return (value & (1 << bit)) != 0; }
static void SetBit(uint8_t &value, uint8_t bit) { value |= 1 << bit; }
static void ClrBit(uint8_t &value, uint8_t bit) { value &= ~(1 << bit); }
static void SetWindowWidgetDirty(int, uint32_t, int) { messages[0]++; }
struct ScriptEventAircraftDestTooFar { explicit ScriptEventAircraftDestTooFar(uint32_t) {} };
struct AI { static void NewEvent(uint8_t, ScriptEventAircraftDestTooFar *event) { delete event; messages[1]++; } };
static int GetEncodedString(int, uint32_t) { return 0; }
static void AddVehicleAdviceNewsItem(AdviceType, int, uint32_t) { messages[2]++; }
static void DeleteVehicleNews(uint32_t, AdviceType) { messages[3]++; }
static bool HandleCrashedAircraft(Aircraft *) { return true; }
static void HandleAircraftSmoke(Aircraft *, bool) {}
static void ProcessOrders(Aircraft *) {}
static void AirportGoToNextPosition(Aircraft *) {}
/* Generated solely from the pinned, unchanged src/aircraft_cmd.cpp. */
#include "aircraft-range-reference.inc"

struct Fixture {
	OpenTTDVehicle record{}, shadow{};
	Aircraft aircraft;
	std::unique_ptr<OpenTTDAircraftState, decltype(&openttd_rust_aircraft_state_destroy)> state{openttd_rust_aircraft_state_new(), openttd_rust_aircraft_state_destroy};
	uint64_t blocks = 0;
	std::array<unsigned, 4> messages{};
};
#include "aircraft-boundary.hpp"
#include "controller-orders.hpp"
static Fixture *fixture;
static OpenTTDVehicleServices vehicle;
static OpenTTDVehicleMaintenanceServices maintenance;
static OpenTTDSharedServices shared;
static OpenTTDMovementServices movement;
static std::unique_ptr<ControllerOrders> range_orders;
static OpenTTDAircraftLeaves RangeLeaves()
{
	auto leaves = AircraftTestLeaves(vehicle, shared);
	static OpenTTDFixtureMap map{6, 4096};
	shared.map = &map.statics;
	leaves.station = [](uint16_t id) noexcept -> const OpenTTDStation * { return reinterpret_cast<const OpenTTDStation *>(Station::GetIfValid(id)); };
	AircraftTestAirportServices().get_station = [](uint16_t id) noexcept { return reinterpret_cast<Station *>(Station::GetIfValid(id)); };
	leaves.airport_tile = [](const OpenTTDStation *s) noexcept { return reinterpret_cast<const Station *>(s)->airport.tile; };
	vehicle.maintenance = &maintenance;
	range_orders = std::make_unique<ControllerOrders>(&vehicle);
	/* Matching current/list station orders take the ordinary unchanged-order
	 * path. This preserves the range reference's deliberate no-op orders; the
	 * current order equals the reference's (OT_GOTO_STATION to station 1). */
	range_orders->vehicle->current_order = range_orders->OrderAt(0);
	vehicle.orders = []() noexcept -> const OpenTTDOrdersLeaves * { return &range_orders->services; };
	vehicle.visits = []() noexcept -> const OpenTTDVehicleVisits * { return nullptr; };
	/* SetWindowWidgetDirty(WC_VEHICLE_VIEW, v->index, WID_VV_START_STOP) reaches the window
	 * table; this standalone probe binds its own, which counts as the reference's leaf does. */
	/* This file's WC_VEHICLE_VIEW and WID_VV_START_STOP stand in for the reference; the window
	 * table receives the pinned values, 46 (window_type.h) and 2 (vehicle_widget.h). */
	static const OpenTTDWindowServices windows{.set_window_widget_dirty = [](uint16_t cls, int32_t number, int32_t widget) noexcept { if (cls != 46 || number != 17 || widget != 2) std::abort(); fixture->messages[0]++; }};
	openttd_rust_window_bind(&windows);
	static const OpenTTDNewsServices news{
		.add_news_item = [](const OpenTTDAddNewsItemArgs *) noexcept { fixture->messages[2]++; },
		.delete_vehicle_news = [](uint32_t, uint8_t) noexcept { fixture->messages[3]++; },
	};
	/* The reference counts AI::NewEvent. The candidate counts the delivery to a queue: the
	 * owner, company 0, is the only valid company and runs an AI, so AI::NewEvent passes its
	 * guards and references the event once for that AI's queue. */
	static const OpenTTDScriptEventServices events{
		.add_ref = [](ScriptEvent *) noexcept { fixture->messages[1]++; },
		.create_event = [](const OpenTTDScriptEvent *) noexcept { return reinterpret_cast<ScriptEvent *>(&fixture->record); },
		.release_event = [](ScriptEvent *) noexcept {},
	};
	static uint8_t current_company = 0;
	/* Company 0, an AI, alone in the company pool. */
	static OpenTTDCompanyRecord *owner_record = openttd_rust_company_record_new();
	/* `index` is the record's second member and `is_ai` its fifteenth; item 2 + 2n is member n's offset. */
	auto *owner_bytes = reinterpret_cast<std::byte *>(owner_record);
	owner_bytes[openttd_rust_abi_layout_named("OpenTTDCompanyRecord", 2 + 2 * 1)] = std::byte{0};
	owner_bytes[openttd_rust_abi_layout_named("OpenTTDCompanyRecord", 2 + 2 * 14)] = std::byte{1};
	static RustPoolSlot owner_slot{owner_record, owner_record};
	static RustPoolDescriptor owner_pool{};
	owner_pool.slots = {&owner_slot, 1, 0};
	owner_pool.first_unused = owner_pool.items = 1;
	owner_pool.max_size = MAX_COMPANIES;
	static const RustPoolDescriptor *const owner_pool_address = &owner_pool;
	static const OpenTTDCompanyFinanceServices server_finance{
		.set_current_company = [](uint8_t c) noexcept { current_company = c; },
		.networking = []() noexcept { return false; },
		.pool = &owner_pool_address,
	};
	static const OpenTTDCompanyIdentityServices identity{.pool = &owner_pool_address};
	static const OpenTTDSharedServices company_shared{
		.company_identity = []() noexcept { return &identity; },
		.current_company = []() noexcept { return current_company; },
	};
	static const OpenTTDCompanyServices client{.finance = &server_finance, .identity = &identity, .shared = &company_shared, .network_server = []() noexcept { return true; }};
	openttd_rust_ai_core()->companies[0].instance = openttd_rust_script_host_new(nullptr);
	/* The cores reach the company table through the scanner table's shared table, its command
	 * post and the command table. */
	static const OpenTTDCommandServices command{.company = []() noexcept { return &client; }};
	static const OpenTTDCommandPostServices post{.command = []() noexcept -> const OpenTTDCommandServices & { return command; }};
	static const OpenTTDSharedServices scripts_shared{.command_post = []() noexcept -> const OpenTTDCommandPostServices & { return post; }};
	static const OpenTTDScriptScannerServices scanner{.shared = &scripts_shared};
	static const OpenTTDScriptInstanceServices instances{
		.scanner = []() noexcept { return &scanner; },
	};
	openttd_rust_news_bind(&news);
	openttd_rust_script_event_bind(&events);
	openttd_rust_script_instance_bind(&instances);
	AircraftTestAirportFsm(&fixture->blocks);
	leaves.rotation = [](const OpenTTDStation *) noexcept { return uint8_t{0}; };
	leaves.airport_width = leaves.airport_height = [](const OpenTTDStation *) noexcept { return uint8_t{7}; };
	AircraftTestAirportServices().dummy_fta = reinterpret_cast<const AirportFTAClass *>(&fixture->blocks);
	leaves.airport_elements = [](const void *) noexcept { return uint8_t{1}; };
	leaves.moving = [](const void *, uint8_t) noexcept { return OpenTTDAircraftMoving{0, 0, 16, 0}; };
	leaves.node = [](const void *ap, uint8_t) noexcept -> const void * { return ap; };
	leaves.fta_next = [](const void *) noexcept -> const void * { return nullptr; };
	leaves.fta_blocks = [](const void *) noexcept { return uint64_t{1} << 30; };
	leaves.fta_position = leaves.fta_next_position = leaves.fta_heading = [](const void *) noexcept { return uint8_t{0}; };
	leaves.airport_blocks = [](const OpenTTDStation *) noexcept { return &fixture->blocks; };
	/* Part IDs come from the resolver: the aircraft is 17, its shadow 18. */
	static OpenTTDVehicleResolverServices resolver{};
	resolver.index = [](OpenTTDVehicle *v) noexcept -> uint32_t { return v == &fixture->record ? 17 : 18; };
	auto &capabilities = AircraftTestCapabilities(vehicle, shared);
	resolver.capabilities = &capabilities;
	resolver.shared = &shared;
	resolver.vehicle = &vehicle;
	vehicle.newgrf = []() noexcept -> const OpenTTDVehicleResolverServices * { return &resolver; };
	static std::unique_ptr<OpenTTDEngine, decltype(&openttd_rust_engine_destroy)> engine{[] {
			auto *record = openttd_rust_engine_new();
			const OpenTTDEngineDefaults defaults{};
			openttd_rust_engine_construct(record, &defaults, VEH_AIRCRAFT, UINT16_MAX);
			record->vehicle_info.aircraft.max_speed = 100;
			record->info.cargo_age_period = 0;
			return record;
		}(), openttd_rust_engine_destroy};
	vehicle.engine = [](OpenTTDVehicle *) noexcept -> const OpenTTDEngine * { return engine.get(); };
	/* GetVehicleProperty runs the production resolver over the engine's native group; the speed
	 * (0x0C) and cargo age (0x1C) callbacks fail, so both properties take their fallback,
	 * which is 0 here. */
	capabilities.engine = [](uint16_t) noexcept -> const OpenTTDEngine * { return engine.get(); };
	resolver.cargo_type = [](OpenTTDVehicle *) noexcept -> uint8_t { return 0; };
	FixtureVehicleCallbacks<[](const SpriteGroup *, OpenTTDResolverObject *ro) noexcept {
		if (ro->callback != CBID_VEHICLE_MODIFY_PROPERTY || (ro->callback_param1 != 0x0C && ro->callback_param1 != 0x1C)) std::abort();
		return FixtureCallbackResult(CALLBACK_FAILED);
	}>(shared, engine.get());
	shared.map_max_x = shared.map_max_y = []() noexcept { return uint32_t{63}; };
	static const OpenTTDSettingAddresses settings = [] { OpenTTDSettingAddresses s{}; s.plane_speed = &_plane_speed; return s; }();
	shared.settings = &settings;
	shared.local_company = []() noexcept { return _local_company; };

	movement.shared = &shared;
	shared.movement = &movement;
	leaves.airport_entry = [](const void *, uint8_t) noexcept { return uint8_t{0}; };
	leaves.viewport = [](OpenTTDAircraftVehicle) noexcept {};
	vehicle.base_viewport = [](OpenTTDVehicle *) noexcept {};
	leaves.copy_sprite = [](OpenTTDVehicle *, OpenTTDVehicle *) noexcept {};
	leaves.station_owner = [](const OpenTTDStation *) noexcept { return uint8_t{0}; };

	leaves.helipads = [](const void *) noexcept { return uint8_t{0}; };
	leaves.airport_flags = [](const void *) noexcept { return uint8_t{1}; };
	return leaves;
}
int main()
{
	unsigned cases = 0;
	for (uint32_t range : {0U, 1U, 16U, 64U, UINT32_MAX}) for (uint32_t destination : {0U, 1U, 4U, 8U})
	for (uint8_t state : {uint8_t{1}, uint8_t{10}, uint8_t{12}, uint8_t{14}, uint8_t{18}})
	for (uint8_t flag : {uint8_t{0}, uint8_t{1}}) for (unsigned validity = 0; validity < 4; validity++) {
		Fixture f; stations = {{{0}, {destination}}}; valid = {{(validity & 1) != 0, (validity & 2) != 0}};
		f.aircraft.acache.cached_max_range_sqr = range; f.aircraft.state = state; f.aircraft.flags = flag;
		f.state->cached_max_range_sqr = range; f.state->state = state; f.state->flags = flag; f.state->targetairport = 0;
		messages = {}; AircraftEventHandler(&f.aircraft, 0); auto expected = messages;
		fixture = &f;
		f.record.type = 3; f.record.subtype = 2; f.record.z_pos = 1; f.record.cached_max_speed = 100; f.record.vehstatus = f.aircraft.vehstatus.value;
		f.shadow.type = 3; f.shadow.subtype = 4; f.record.next = &f.shadow;
		f.record.first = f.shadow.first = &f.record;
		f.record.shell = reinterpret_cast<OpenTTDVehicleShell *>(&f);
		f.shadow.shell = reinterpret_cast<OpenTTDVehicleShell *>(&f.shadow);
		const auto leaves = RangeLeaves();
		f.record.orders = range_orders->vehicle.get();
		f.record.consist = &range_orders->consist;
		openttd_test_aircraft_event(&leaves, {&f.record, f.state.get(), 17}, false);
		if ((f.state->flags & 1) != (f.aircraft.flags & 1) || f.messages != expected) { std::fprintf(stderr, "range mismatch range=%u dest=%u state=%u flags=%u validity=%u\n", range, destination, state, flag, validity); return 1; }
		openttd_rust_occupancy_update(nullptr, &f.record, true);
		openttd_rust_occupancy_update(nullptr, &fixture->shadow, true);
		cases++;
	}
	std::printf("finite range transition: %u unchanged-reference cases passed\n", cases);
}
