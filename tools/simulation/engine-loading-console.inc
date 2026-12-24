/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** Real FILE-loaded engine definitions, native EIDS reload and construction/refit commands. */
#include "engine-record-fixture.hpp"
#include "newgrf.h"
#include "vehicle-record-fixture.hpp"
#include "newgrf_config.h"
#include "newgrf_engine.h"
#include "newgrf_cargo.h"
#ifdef WITH_RUST
#include "rust/engine_loading_ffi.h"
#endif
#include "newgrf/newgrf_internal_vehicle.h"
#include "change-info-fixture.hpp"
#include "vehicle_cmd.h"
#include "order_cmd.h"
#include "depot-sign-fixture.hpp"
#include "station_base.h"
#include "depot_map.h"
#include "water_map.h"
#include "road_map.h"
#include "core/random_func.hpp"
#include "economy_func.h"
#include "newgrf_spritegroup.h"
#include "grf-file-fixture.hpp"
#include "grf-config-fixture.hpp"
/** `EngineOverrideManager::GetID`, whose candidate callers are Rust. */
static EngineID LoadingEngineID(VehicleType type, uint16_t local_id, uint32_t grfid)
{
#ifdef WITH_RUST
	return EngineID{openttd_rust_engine_mapping_get(type, local_id, grfid)};
#else
	return _engine_mngr.GetID(type, local_id, grfid);
#endif
}
static void LoadingRequire(bool value, const char *name)
{
	fmt::print(stderr, "ENGINE loading-case {} {}\n", name, value);
	if (!value) FixtureAbort(__LINE__);
}
static void LoadingScan()
{
	const char *folder = std::getenv("OPENTTD_ENGINE_LOADING");
	if (folder == nullptr) return;
	for (uint which = 1; which <= (std::getenv("OPENTTD_ENGINE_PROPERTIES") == nullptr ? 5U : 6U); ++which) {
		auto config = FixtureMakeGRFConfig(fmt::format("{}/owner470-{}.grf", folder, which));
		LoadingRequire(FillGRFDetails(*config, which == 4), "file-scan");
		LoadingRequire(config->ident.grfid == 0x4700A000 + which, "file-identity");
		if (which == 4) {
			config->flags.Set(GRFConfigFlag::Static);
			FixtureAppend(_grfconfig_static, FixtureCopyGRFConfig(*config));
		}
		FixtureAppend(_all_grfs, std::move(config));
	}
}
static std::span<const EngineIDMapping> LoadingMappings(VehicleType type)
{
#ifdef WITH_RUST
	const auto view = openttd_rust_engine_mappings(type);
	return {view.data, view.size};
#else
	return _engine_mngr.mappings[type];
#endif
}
static Engine *LoadingEngine(uint file, VehicleType type, uint16_t local)
{
	const auto *grf = GetFileByGRFID(0x4700A000 + file);
	if (grf == nullptr) FixtureAbort(__LINE__);
	EngineID id = GetNewEngineID(grf, type, local);
	if (!Engine::IsValidID(id)) FixtureAbort(__LINE__);
	return Engine::Get(id);
}
static void LoadingInspect()
{
	const CargoType goods = GetCargoTypeByLabel(CT_GOODS), mail = GetCargoTypeByLabel(CT_MAIL), passengers = GetCargoTypeByLabel(CT_PASSENGERS);
	LoadingRequire(IsValidCargoType(goods) && IsValidCargoType(mail) && IsValidCargoType(passengers), "cargo-inputs");
	const bool dynamic = _settings_game.vehicle.dynamic_engines;
	for (VehicleType type = VEH_BEGIN; type != VEH_COMPANY_END; type++) {
		Engine *a = LoadingEngine(1, type, 300), *b = LoadingEngine(2, type, 300), *c = LoadingEngine(3, type, 300);
		LoadingRequire((a->index != b->index) == dynamic && a == c, "scopes-overrides");
		LoadingRequire(EngineFields(a).info.cargo_type == goods && EngineFields(a).info.refit_mask == ((CargoTypes{1} << goods) | (CargoTypes{1} << mail)), "custom-refit-v8");
		LoadingRequire(EngineFields(b).info.cargo_type == (dynamic ? mail : goods), "local-slot-version");
		LoadingRequire(LoadingEngineID(type, 0, dynamic ? INVALID_GRFID : GetFileByGRFID(0x4700A001)->grfid) == EngineID::Invalid(), "reservation");
		fmt::print(stderr, "ENGINE loading-engine {} {} {} {} {} {} {} {} {}\n", type, a->index, b->index, a->GetGRFID(), EngineFields(a).info.cargo_type, EngineFields(a).info.refit_mask, EngineFields(a).info.climates.base(), EngineFields(a).info.variant_id, EngineFields(a).info.callback_mask.base());
		const auto map = LoadingMappings(type);
		LoadingRequire(std::ranges::is_sorted(map, std::less{}, EngineIDMappingKeyProjection{}), "mapping-order");
		uint64_t digest = 14695981039346656037ULL;
		for (const auto &m : map) for (uint64_t field : {uint64_t(m.grfid), uint64_t(m.internal_id), uint64_t(m.type), uint64_t(m.substitute_id), uint64_t(m.engine.base())}) digest = (digest ^ field) * 1099511628211ULL;
		fmt::print(stderr, "ENGINE loading-mapping {} {} {}\n", type, map.size(), digest);
		for (const auto &[slot, expected] : {std::pair{0, uint16_t{1}}, {1, uint16_t{2}}, {2, uint16_t{0}}, {3, uint16_t{CALLBACK_FAILED}}}) {
			uint16_t result = GetVehicleCallback(CBID_VEHICLE_CUSTOM_REFIT, 0, slot, a->index, nullptr);
			LoadingRequire(result == expected, "file-callback");
		}
	}
	for (uint16_t local : {302, 304, 309, 314}) LoadingRequire(EngineFields(LoadingEngine(1, VEH_TRAIN, local)).info.climates.None(), "disabled-cargo-or-label");
	LoadingRequire(EngineFields(LoadingEngine(1, VEH_TRAIN, 301)).info.cargo_type == passengers && EngineFields(LoadingEngine(1, VEH_TRAIN, 301)).info.refit_mask == 0 && LoadingEngine(1, VEH_TRAIN, 301)->IsEnabled(), "empty-refit");
	LoadingRequire(EngineFields(LoadingEngine(1, VEH_TRAIN, 312)).info.cargo_type == passengers && EngineFields(LoadingEngine(1, VEH_TRAIN, 312)).info.refit_mask == _cargo_mask, "unset-refit");
	LoadingRequire(EngineFields(LoadingEngine(1, VEH_TRAIN, 313)).info.cargo_type == mail && EngineFields(LoadingEngine(1, VEH_TRAIN, 313)).info.refit_mask == (CargoTypes{1} << mail), "required-classes");
	LoadingRequire(EngineFields(LoadingEngine(1, VEH_TRAIN, 315)).info.cargo_type == mail, "missing-cargo-label");
	const auto stale = LoadingEngineID(VEH_TRAIN, 450, dynamic ? 0x4700A005 : INVALID_GRFID);
	LoadingRequire(Engine::IsValidID(stale) && GetFileByGRFID(0x4700A005) == nullptr && EngineFields(Engine::Get(stale)).info.string_id == STR_NEWGRF_INVALID_ENGINE, "persistent-mapping");
	fmt::print(stderr, "ENGINE loading-stale {}\n", stale);
	LoadingRequire(LoadingEngine(1, VEH_TRAIN, 303)->VehInfo<RailVehicleInfo>().railtypes == RailTypes{RAILTYPE_RAIL, RAILTYPE_ELECTRIC}, "rail-label-list");
	for (uint16_t local : {305, 306, 310}) LoadingRequire(EngineFields(LoadingEngine(1, VEH_TRAIN, local)).info.variant_id == EngineID::Invalid(), "variant-cycle");
	LoadingRequire(EngineFields(LoadingEngine(1, VEH_TRAIN, 307)).info.variant_id == LoadingEngine(1, VEH_TRAIN, 308)->index && EngineFields(LoadingEngine(1, VEH_TRAIN, 308)).display_flags.Test(EngineDisplayFlag::HasVariants), "variant-parent");
	for (uint16_t local : {302, 303}) LoadingRequire(EngineFields(LoadingEngine(1, VEH_ROAD, local)).info.climates.None(), "road-label-class");
	LoadingRequire(LoadingEngine(1, VEH_ROAD, 301)->VehInfo<RoadVehicleInfo>().roadtype == ROADTYPE_ROAD && LoadingEngine(1, VEH_ROAD, 304)->VehInfo<RoadVehicleInfo>().roadtype == ROADTYPE_TRAM, "road-tram-labels");
	LoadingRequire(LoadingEngine(1, VEH_ROAD, 300)->VehInfo<RoadVehicleInfo>().max_speed == 292, "road-speed");
	const GRFFile *names = GetFileByGRFID(0x4700A004);
	const auto size = Engine::GetNumItems();
	LoadingRequire(names != nullptr && GetNewEngine(names, VEH_TRAIN, 65000, true) == nullptr && Engine::GetNumItems() == size, "static-no-allocation");
	LoadingRequire(LoadingEngineID(VEH_TRAIN, 1, INVALID_GRFID) == EngineID{1}, "static-no-reservation");
	LoadingRequire(GetNewEngineID(names, VEH_TRAIN, 1) == (dynamic ? EngineID::Invalid() : EngineID{1}), "static-lookup");
	fmt::print(stderr, "ENGINE loading-liveries {}\n", _loaded_newgrf_features.used_liveries);
}
struct RuntimeObserver : FixtureNativeSpriteGroup {
	RuntimeObserver() : FixtureNativeSpriteGroup() {}
	mutable uint32_t calls = 0, property = 0;
	const SpriteGroup *result = nullptr;
	ResolverResult Resolve(ResolverObject &object) const override
	{
		if (object.callback != CBID_VEHICLE_MODIFY_PROPERTY) return {};
		++calls; property = object.callback_param1;
		return FixtureResolve(result, object, false);
	}
};
static void RuntimeInspect()
{
	SavedRandomSeeds before, after; SaveRandomSeeds(&before);
	for (VehicleType type = VEH_BEGIN; type != VEH_COMPANY_END; type++) {
		Engine *e = LoadingEngine(1, type, 500);
		Backup<EngineInfo> info(EngineFields(e).info);
		FixtureEngineBackup<FixtureEngineGRFProps> props(EngineBindings(e).grf_prop);
		FixtureGRFFile file; file.grfid = 0x613A0003; file.grf_version = 8;
		EngineBindings(e).grf_prop.grffile = nullptr;
		LoadingRequire(e->GetGRFID() == 0, "runtime-null-grf");
		EngineBindings(e).grf_prop.grffile = &file; EngineBindings(e).grf_prop.grfid = 0xBAD;
		LoadingRequire(e->GetGRFID() == file.grfid, "runtime-action3-grf");
		EngineFields(e).info.climates = {}; LoadingRequire(!e->IsEnabled(), "runtime-climate");
		EngineFields(e).info.climates.Set(); EngineFields(e).info.string_id = STR_NEWGRF_INVALID_ENGINE;
		LoadingRequire(!e->IsEnabled(), "runtime-invalid-engine");
		EngineFields(e).info.string_id = STR_EMPTY; LoadingRequire(e->IsEnabled(), "runtime-enabled");
		if (!FixtureCanAllocateGroups(2)) FixtureAbort(__LINE__);
		auto value = FixtureMakeUnique<CallbackResultSpriteGroup>(32767);
		auto observer = std::make_unique<RuntimeObserver>(); observer->result = FixtureBase(value.get());
		FixtureClearEngineSprites(e); FixtureSetEngineSprite(e, CargoGRFFileProps::SG_DEFAULT, observer.get());
		auto inspect = [&](auto &spec, Price build, Price running, PropertyID cost_prop, PropertyID run_prop) {
			Backup<std::remove_reference_t<decltype(spec)>> saved(spec);
			spec.cost_factor = 53; spec.running_cost = 29;
			if constexpr (requires { spec.running_cost_class; }) spec.running_cost_class = running;
			for (bool dynamic : {false, true}) {
				value->result = dynamic ? 32767 : CALLBACK_FAILED;
				for (int64_t base : {INT64_C(2560), INT64_MAX, INT64_MIN}) {
					Backup<Money> purchase(_price[build], Money{base}), upkeep(_price[running], Money{base});
					file.price_base_multipliers[build] = 2; file.price_base_multipliers[running] = -2;
					observer->calls = 0;
					Money cost = e->GetCost();
					LoadingRequire(cost == GetPrice(build, dynamic ? 32767 : 53, &file, -8) && observer->calls == 1 && observer->property == cost_prop, "runtime-build");
					Money run = e->GetRunningCost();
					LoadingRequire(run == GetPrice(running, dynamic ? 32767 : 29, &file, -8) && observer->calls == 2 && observer->property == run_prop, "runtime-running");
					fmt::print(stderr, "ENGINE properties-runtime {} {} {} {} {} {}\n", type, build, dynamic, base, cost, run);
					purchase.Restore(); upkeep.Restore();
				}
			}
			if constexpr (requires { spec.running_cost_class; }) {
				spec.running_cost_class = INVALID_PRICE; observer->calls = 0;
				LoadingRequire(e->GetRunningCost() == 0 && observer->calls == 0, "runtime-invalid-price");
			}
			saved.Restore();
		};
		switch (type) {
			case VEH_TRAIN: {
				auto &spec = e->VehInfo<RailVehicleInfo>(); Backup<RailVehicleTypes> kind(spec.railveh_type, RAILVEH_SINGLEHEAD);
				inspect(spec, PR_BUILD_VEHICLE_TRAIN, PR_RUNNING_TRAIN_DIESEL, PROP_TRAIN_COST_FACTOR, PROP_TRAIN_RUNNING_COST_FACTOR);
				spec.railveh_type = RAILVEH_WAGON;
				inspect(spec, PR_BUILD_VEHICLE_WAGON, PR_RUNNING_TRAIN_ELECTRIC, PROP_TRAIN_COST_FACTOR, PROP_TRAIN_RUNNING_COST_FACTOR);
				kind.Restore();
				break;
			}
			case VEH_ROAD: inspect(e->VehInfo<RoadVehicleInfo>(), PR_BUILD_VEHICLE_ROAD, PR_RUNNING_ROADVEH, PROP_ROADVEH_COST_FACTOR, PROP_ROADVEH_RUNNING_COST_FACTOR); break;
			case VEH_SHIP: inspect(e->VehInfo<ShipVehicleInfo>(), PR_BUILD_VEHICLE_SHIP, PR_RUNNING_SHIP, PROP_SHIP_COST_FACTOR, PROP_SHIP_RUNNING_COST_FACTOR); break;
			case VEH_AIRCRAFT: {
				inspect(e->VehInfo<AircraftVehicleInfo>(), PR_BUILD_VEHICLE_AIRCRAFT, PR_RUNNING_AIRCRAFT, PROP_AIRCRAFT_COST_FACTOR, PROP_AIRCRAFT_RUNNING_COST_FACTOR);
				Backup<uint16_t> range(e->VehInfo<AircraftVehicleInfo>().max_range, 65535);
				value->result = CALLBACK_FAILED; LoadingRequire(e->GetRange() == 65535, "runtime-range-default");
				value->result = 32767; LoadingRequire(e->GetRange() == 32767 && observer->property == PROP_AIRCRAFT_RANGE, "runtime-range-dynamic");
				range.Restore();
				break;
			}
			default: FixtureAbort(__LINE__);
		}
		for (uint8_t extension : {0, 255}) {
			Backup<uint8_t> setting(_settings_game.vehicle.extend_vehicle_life, extension);
			EngineFields(e).info.lifelength = TimerGameCalendar::Year{65536};
			LoadingRequire(e->GetLifeLengthInDays().base() == (65536 + extension) * CalendarTime::DAYS_IN_LEAP_YEAR, "runtime-life");
			setting.Restore();
		}
		props.Restore(); info.Restore();
	}
	SaveRandomSeeds(&after);
	LoadingRequire(TypeSameRng(before, after), "runtime-rng");
	fmt::print(stderr, "ENGINE properties-runtime-rng {} {} {} {}\n", after.random.state[0], after.random.state[1], after.interactive_random.state[0], after.interactive_random.state[1]);
}
static void PropertiesInspect()
{
	RuntimeInspect();
	LoadingRequire(FixtureHas2CC(), "properties-2cc");
	for (VehicleType type = VEH_BEGIN; type != VEH_COMPANY_END; type++) {
		Engine *e = LoadingEngine(1, type, 500), *b = LoadingEngine(1, type, 501), *c = LoadingEngine(1, type, 502);
		LoadingRequire(EngineFields(e).info.decay_speed == 17 && EngineFields(e).info.lifelength == TimerGameCalendar::Year{60} && EngineFields(e).info.base_life == TimerGameCalendar::Year{90} && EngineFields(e).info.load_amount == 7, "properties-common");
		LoadingRequire(EngineFields(e).info.callback_mask.base() == 0x220 && EngineFields(e).info.misc_flags.base() == 2 && EngineFields(e).info.extra_flags.None(), "properties-masks");
		LoadingRequire(EngineFields(c).list_position < EngineFields(b).list_position && EngineFields(b).list_position < EngineFields(e).list_position, "properties-order");
		fmt::print(stderr, "ENGINE properties-state {} {} {} {} {} {} {} {} {} {}\n", type, e->index, EngineFields(e).info.base_intro, EngineFields(e).info.cargo_type, EngineFields(e).info.refit_mask, EngineFields(e).info.callback_mask.base(), EngineFields(e).info.misc_flags.base(), EngineFields(c).list_position, EngineFields(b).list_position, EngineFields(e).list_position);
	}
	const auto &train = LoadingEngine(1, VEH_TRAIN, 500)->VehInfo<RailVehicleInfo>();
	LoadingRequire(train.railveh_type == RAILVEH_MULTIHEAD && train.power == 700 && train.max_speed == 80 && train.weight == 86 && train.running_cost_class == static_cast<Price>(42) && train.visual_effect == 0xcf && train.curve_speed_mod == -384 && train.cost_factor == 53 && train.running_cost == 29, "properties-train");
	const auto &road = LoadingEngine(1, VEH_ROAD, 500)->VehInfo<RoadVehicleInfo>();
	LoadingRequire(road.roadtype == ROADTYPE_ROAD && road.max_speed == 492 && road.power == 127 && road.weight == 64 && road.running_cost_class == static_cast<Price>(45) && road.visual_effect == 0xcf && road.cost_factor == 53 && road.running_cost == 29, "properties-road");
	const auto &ship = LoadingEngine(1, VEH_SHIP, 500)->VehInfo<ShipVehicleInfo>();
	LoadingRequire(ship.max_speed == 300 && ship.acceleration == 1 && ship.capacity == 200 && ship.ocean_speed_frac == 7 && ship.canal_speed_frac == 9 && ship.visual_effect == 0xcf && ship.cost_factor == 53 && ship.running_cost == 29, "properties-ship");
	const auto &air = LoadingEngine(1, VEH_AIRCRAFT, 500)->VehInfo<AircraftVehicleInfo>();
	LoadingRequire(air.subtype == AIR_CTOL && air.max_speed == 1024 && air.passenger_capacity == 96 && air.mail_capacity == 20 && air.cost_factor == 53 && air.running_cost == 29, "properties-aircraft");
	const auto &traction = LoadingEngine(6, VEH_TRAIN, 500)->VehInfo<RailVehicleInfo>();
	LoadingRequire(traction.engclass == EC_ELECTRIC && traction.railtypes == RailTypes{RAILTYPE_ELECTRIC}, "properties-traction");
	SavedRandomSeeds rng; SaveRandomSeeds(&rng);
	fmt::print(stderr, "ENGINE properties-rng {} {} {} {}\n", rng.random.state[0], rng.random.state[1], rng.interactive_random.state[0], rng.interactive_random.state[1]);
}
static void PropertiesReadFailures()
{
	GRFFile *file = GetFileByGRFID(0x4700A001);
	Backup<GRFFile *> current(_cur_gps.grffile, file);
	auto call = [](VehicleType type, uint first, uint last, int prop, std::span<const uint8_t> bytes) {
		switch (type) {
			case VEH_TRAIN: return ChangeInfoFixture<GSF_TRAINS>(GLS_ACTIVATION, first, last, prop, bytes);
			case VEH_ROAD: return ChangeInfoFixture<GSF_ROADVEHICLES>(GLS_ACTIVATION, first, last, prop, bytes);
			case VEH_SHIP: return ChangeInfoFixture<GSF_SHIPS>(GLS_ACTIVATION, first, last, prop, bytes);
			case VEH_AIRCRAFT: return ChangeInfoFixture<GSF_AIRCRAFT>(GLS_ACTIVATION, first, last, prop, bytes);
			default: FixtureAbort(__LINE__);
		}
	};
	auto failed = [&](VehicleType type, uint last, int prop, std::span<const uint8_t> bytes) {
		const ChangeInfoFixtureResult read = call(type, 500, last, prop, bytes);
		if (!read.bounds) FixtureAbort(__LINE__);
		return read.remaining;
	};
	const BadgeID old_badge = FixtureGetOrCreateBadge("vehicle/old"), new_badge = FixtureGetOrCreateBadge("vehicle/new");
	const std::vector<BadgeID> old_list(file->badge_list.begin(), file->badge_list.end()); FixtureAssign(file->badge_list, {new_badge});
	for (VehicleType type = VEH_BEGIN; type != VEH_COMPANY_END; type++) {
		Engine *e = LoadingEngine(1, type, 500), *next = LoadingEngine(1, type, 501);
		const auto old_mask = EngineFields(e).info.callback_mask, next_mask = EngineFields(next).info.callback_mask;
		FixtureEngineBackup<decltype(EngineBindings(e).badges)> old_badges(EngineBindings(e).badges); FixtureSetEngineBadges(e, std::vector<BadgeID>{old_badge});
		const std::array<uint8_t, 1> one{0xa5};
		const int mask = std::array{0x1e, 0x17, 0x12, 0x14}[type], badges = std::array{0x33, 0x2a, 0x26, 0x24}[type];
		LoadingRequire(failed(type, 502, mask, one) == 0 && EngineFields(e).info.callback_mask.base() == 0x2a5 && EngineFields(next).info.callback_mask == next_mask, "properties-partial-range");
		const std::array<uint8_t, 5> partial_badges{2, 0, 0, 0, 0};
		LoadingRequire(failed(type, 501, badges, partial_badges) == 1 && EngineBindings(e).badges == std::vector<BadgeID>{old_badge} && GetBadge(new_badge)->features.Test(static_cast<GrfSpecFeature>(type)), "properties-partial-badges");
		old_badges.Restore(); EngineFields(e).info.callback_mask = old_mask;
		const std::array<uint8_t, 3> order{0xff, 0xf6, 1};
		const int order_prop = std::array{0x1a, 0x20, 0x1b, 0x1b}[type];
		LoadingRequire(failed(type, 502, order_prop, order) == 0, "properties-partial-order");
	}
	/* RailVehicleChangeInfo maps speed 0xFFFF to 0; the file's later speed property overwrites it. */
	const auto &train = LoadingEngine(1, VEH_TRAIN, 500)->VehInfo<RailVehicleInfo>();
	const bool loaded = train.max_speed == 80;
	const std::array<uint8_t, 2> sentinel{0xff, 0xff};
	const ChangeInfoFixtureResult speed = call(VEH_TRAIN, 500, 501, 0x09, sentinel);
	LoadingRequire(loaded && speed.result == CIR_SUCCESS && speed.remaining == 0 && train.max_speed == 0, "properties-train-speed-sentinel");
	FixtureAssign(file->badge_list, old_list);
	current.Restore();
	ReloadNewGRFData();
}
static void LoadingBuild(uint16_t local = 300)
{
	Company *company = *Company::Iterate().begin();
	Backup<CompanyID> current(_current_company, company->index);
#ifdef WITH_RUST
	company->Finances().money = Money{1000000000};
#else
	company->money = Money{1000000000};
#endif
	for (VehicleType type = VEH_BEGIN; type != VEH_COMPANY_END; type++) {
		TileIndex tile = INVALID_TILE;
		if (type == VEH_AIRCRAFT) {
			for (Station *station : Station::Iterate()) if (FIXTURE_FIELD(station, owner) == company->index && station->airport.GetNumHangars() != 0) { tile = station->airport.GetHangarTile(0); break; }
		} else {
			for (Depot *depot : FixtureDepots()) {
				if (GetTileOwner(depot->xy) != company->index) continue;
				if ((type == VEH_TRAIN && IsRailDepotTile(depot->xy)) || (type == VEH_ROAD && IsRoadDepotTile(depot->xy)) || (type == VEH_SHIP && IsShipDepotTile(depot->xy))) { tile = depot->xy; break; }
			}
		}
		LoadingRequire(tile != INVALID_TILE, "depot");
		Engine *engine = LoadingEngine(1, type, local);
		SavedRandomSeeds before, after;
		SaveRandomSeeds(&before);
		auto tested = Command<CMD_BUILD_VEHICLE>::Do({}, tile, engine->index, false, INVALID_CARGO, INVALID_CLIENT_ID);
		SaveRandomSeeds(&after);
		LoadingRequire(std::get<0>(tested).Succeeded() && TypeSameRng(before, after), "build-test");
		auto [cost, id, capacity, mail_capacity, cargoes] = Command<CMD_BUILD_VEHICLE>::Do(DoCommandFlag::Execute, tile, engine->index, false, INVALID_CARGO, INVALID_CLIENT_ID);
		LoadingRequire(cost.Succeeded() && cost.GetCost() == std::get<0>(tested).GetCost() && capacity == std::get<2>(tested) && mail_capacity == std::get<3>(tested) && FIXTURE_GET(Vehicle::Get(id), EngineType, engine_type) == engine->index, "build-execute");
		LoadingRequire(type == VEH_TRAIN && engine->VehInfo<RailVehicleInfo>().railveh_type == RAILVEH_WAGON ? true : FIXTURE_GET(Vehicle::Get(id), MaxAge, max_age) == engine->GetLifeLengthInDays(), "runtime-built-life");
		fmt::print(stderr, "ENGINE loading-build {} {} {} {} {} {}\n", type, id, engine->index, cost.GetCost(), capacity, mail_capacity);
		const CargoType mail = GetCargoTypeByLabel(CT_MAIL), passengers = GetCargoTypeByLabel(CT_PASSENGERS);
		SaveRandomSeeds(&before);
		const auto original = FIXTURE_FIELD(Vehicle::Get(id), cargo_type);
		auto excluded = Command<CMD_REFIT_VEHICLE>::Do({}, id, passengers, 0, false, false, 0);
		auto refused = Command<CMD_REFIT_VEHICLE>::Do({}, id, NUM_CARGO, 0, false, false, 0);
		auto refit_test = Command<CMD_REFIT_VEHICLE>::Do({}, id, mail, 0, false, false, 0);
		SaveRandomSeeds(&after);
		LoadingRequire(std::get<0>(refused).Failed() && std::get<0>(excluded).Succeeded() && std::get<1>(excluded) == 0 && std::get<0>(refit_test).Succeeded() && FIXTURE_FIELD(Vehicle::Get(id), cargo_type) == original && TypeSameRng(before, after), "refit-tests");
		auto refit = Command<CMD_REFIT_VEHICLE>::Do(DoCommandFlag::Execute, id, mail, 0, false, false, 0);
		LoadingRequire(std::get<0>(refit).Succeeded() && std::get<0>(refit).GetCost() == std::get<0>(refit_test).GetCost() && std::get<1>(refit) == std::get<1>(refit_test) && FIXTURE_FIELD(Vehicle::Get(id), cargo_type) == mail, "refit-execute");
		fmt::print(stderr, "ENGINE loading-refit {} {} {} {} {}\n", type, id, std::get<0>(refit).GetCost(), std::get<1>(refit), FIXTURE_FIELD(Vehicle::Get(id), cargo_cap));
		if (local == 500) {
			bool orders = false;
			for (const Vehicle *source : Vehicle::Iterate()) {
				if (source->index == id || FIXTURE_GET(source, Type, type) != type || FIXTURE_GET(source, Owner, owner) != company->index || !source->IsPrimaryVehicle() || source->GetNumOrders() == 0) continue;
				if (type == VEH_ROAD && (FIXTURE_FIELD(source, cargo_type) == passengers) != (FIXTURE_FIELD(Vehicle::Get(id), cargo_type) == passengers)) continue;
				if (Command<CMD_CLONE_ORDER>::Do({}, CO_COPY, id, source->index).Failed()) continue;
				orders = Command<CMD_CLONE_ORDER>::Do(DoCommandFlag::Execute, CO_COPY, id, source->index).Succeeded();
				break;
			}
			LoadingRequire(orders, "properties-orders");
			LoadingRequire(Command<CMD_START_STOP_VEHICLE>::Do(DoCommandFlag::Execute, id, false).Succeeded(), "properties-start");
			SaveRandomSeeds(&after);
			fmt::print(stderr, "ENGINE properties-built {} {} {} {} {} {}\n", type, id, after.random.state[0], after.random.state[1], after.interactive_random.state[0], after.interactive_random.state[1]);
		}
	}
	current.Restore();
}
static bool LoadingScenario(std::span<std::string_view> args)
{
	const bool properties = args[1].starts_with("properties"), inspect = args[1].ends_with("inspect");
	if (properties) _interactive_random.SetSeed(0x491);
	const uint16_t local = properties ? 500 : 300;
	if (!inspect) {
		_settings_game.vehicle.dynamic_engines = args[1] != "loading-shared";
		ClearGRFConfigList(_grfconfig);
		for (uint which : {1, 2, 3, 5}) {
			const GRFConfig *found = FindGRFConfig(0x4700A000 + which, FGCM_NEWEST);
			if (found == nullptr) FixtureAbort(__LINE__);
			FixtureAppend(_grfconfig, FixtureCopyGRFConfig(*found));
		}
		if (properties) {
			const GRFConfig *found = FindGRFConfig(0x4700A006, FGCM_NEWEST);
			if (found == nullptr) FixtureAbort(__LINE__);
			FixtureAppend(_grfconfig, FixtureCopyGRFConfig(*found));
		}
		AppendStaticGRFConfigs(_grfconfig);
		const auto size = Engine::GetPoolSize();
		SavedRandomSeeds before, expected, after;
		SaveRandomSeeds(&before);
		Random(); Random(); SaveRandomSeeds(&expected); RestoreRandomSeeds(before);
		ReloadNewGRFData();
		FixtureEraseGRFConfigs(_grfconfig, [](const GRFConfig *config) { return config->ident.grfid == 0x4700A005; });
		ReloadNewGRFData();
		SaveRandomSeeds(&after);
		LoadingRequire(TypeSameRng(expected, after), "loading-rng");
		LoadingRequire(Engine::GetPoolSize() > size, "pool-growth");
	}
	LoadingInspect();
	if (properties) { if (!inspect) PropertiesReadFailures(); PropertiesInspect(); }
	uint moving = 0;
	if (inspect) {
		for (VehicleType type = VEH_BEGIN; type != VEH_COMPANY_END; type++) {
			uint count = 0;
			for (const Vehicle *v : Vehicle::Iterate()) {
				if (FIXTURE_GET(v, Type, type) != type || !v->IsPrimaryVehicle() || FIXTURE_GET(v, EngineType, engine_type) != LoadingEngine(1, type, local)->index) continue;
				LoadingRequire(FIXTURE_FIELD(v, cargo_type) == GetCargoTypeByLabel(CT_MAIL) && FIXTURE_FIELD(v, cargo_cap) > 0, "reloaded-vehicle");
				fmt::print(stderr, "ENGINE loading-vehicle {} {} {} {} {}\n", type, v->index, FIXTURE_GET(v, EngineType, engine_type), FIXTURE_FIELD(v, cargo_type), FIXTURE_FIELD(v, cargo_cap));
				if (properties) {
					moving += !v->IsInDepot() && FIXTURE_FIELD(v, cur_speed) != 0;
					fmt::print(stderr, "ENGINE properties-movement {} {} {} {} {}\n", type, FIXTURE_GET(v, Tile, tile), FIXTURE_FIELD(v, x_pos), FIXTURE_FIELD(v, y_pos), FIXTURE_FIELD(v, cur_speed));
				}
				++count;
			}
			LoadingRequire(count == 1, "reloaded-count");
		}
	}
	if (properties && inspect) LoadingRequire(moving > 0, "properties-movement");
	LoadingBuild(local);
	if (args.size() == 3) LoadingRequire(SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false) == SL_OK, "save-eids");
	fmt::print(stderr, "ENGINE loading-complete true\n");
	if (properties) fmt::print(stderr, "ENGINE properties-complete true\n");
	return true;
}
