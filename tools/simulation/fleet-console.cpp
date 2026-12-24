/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/**
 * @file fleet-console.cpp What the C++ of vehicle resolvers, profilers and company windows does, in both games (#736, phase 5).
 * The commands on vehicles are steps for `command_steps` in commands-console.cpp, which fleet.py lists.
 */
#include "stdafx.h"
#include "engine-record-fixture.hpp"
#include "vehicle-record-fixture.hpp"
#include "console_internal.h"
#include "command_func.h"
#include "company_func.h"
#include "core/backup_type.hpp"
#include "core/random_func.hpp"
#include "group_cmd.h"
#include "autoreplace_cmd.h"
#include "autoreplace_func.h"
#include "vehicle_cmd.h"
#include "articulated_vehicles.h"
#include "vehicle_func.h"
#include "roadveh.h"
#include "train.h"
#include "train_cmd.h"
#include "order_cmd.h"
#include "depot-sign-fixture.hpp"
#include "station_base.h"
#include "newgrf_airport.h"
#include "engine_func.h"
#include "cargotype.h"
#include "rail_map.h"
#include "road_map.h"
#include "water_map.h"
#include "settings_type.h"
#include "vehiclelist.h"
#include "console_func.h"
#include "news_gui.h"
#include "newgrf.h"
#include "newgrf_config.h"
#include "newgrf_engine.h"
#include "newgrf_profiling.h"
#include "newgrf_text.h"
#include "table/strings.h"
#include "newgrf_engine.h"
#include "newgrf.h"
#include "aircraft.h"
#include "ship.h"

#include "effectvehicle_base.h"
#include "effectvehicle_func.h"
#include "bridge_map.h"
#include "tunnel_map.h"
#include "newgrf_sound.h"
#ifdef WITH_RUST
#include "rust/vehicle_effect_ffi.h"
#include "rust/vehicle_services.h"
#endif
#include "grf-file-fixture.hpp"
#include "grf-config-fixture.hpp"
#include "cargo-pool-fixture.hpp"
/** A company's members: the candidate's record, the reference's company. */
#ifdef WITH_RUST
#include "rust/owned_bytes.h"
template <class T> static auto &CompanyMembers(T *c) { return c->Record(); }
#else
template <class T> static auto &CompanyMembers(T *c) { return *c; }
#endif

[[noreturn]] static void FixtureAbort(int line) { fmt::print(stderr, "FLEET setup-failure {}\n", line); std::fflush(stderr); std::abort(); }
static bool SameRandom(const SavedRandomSeeds &a, const SavedRandomSeeds &b)
{
	return std::equal(std::begin(a.random.state), std::end(a.random.state), std::begin(b.random.state)) && std::equal(std::begin(a.interactive_random.state), std::end(a.interactive_random.state), std::begin(b.interactive_random.state));
}
/* The candidate's groups are items of a Rust pool that `_group_pool` views. */
#ifdef WITH_RUST
#define FIXTURE_GROUPS _group_pool.
#else
#define FIXTURE_GROUPS Group::
#endif

/* Public-variable results over live stock shells, compared against the reference. */
static void ResolverVariables(Vehicle *v)
{
	FixtureGRFFile grf;
	grf.grf_version = 8;
	for (uint i = 0; i < NUM_CARGO; ++i) grf.cargo_map[i] = NUM_CARGO - 1 - i;
	VehicleResolverObject ro(FIXTURE_GET(v, EngineType, engine_type), v, VehicleResolverObject::WO_NONE);
	ro.grffile = &grf;
	ro.SetRegister(0x10E, 0); ro.SetRegister(0x10F, 1);
	uint64_t digest = 0;
	uint count = 0;
	auto query = [&](uint8_t variable, uint32_t parameter) {
		bool available = true;
		uint32_t value = ro.self_scope.GetVariable(variable, parameter, available);
		digest = digest * 31337 + value + available;
		++count;
	};
	for (uint8_t variable : {0x25, 0x40, 0x41, 0x42, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49, 0x4A, 0x4B, 0x4C, 0x4D, 0x60, 0x61, 0x62, 0x63, 0x64, 0x65, 0x7A}) query(variable, 0);
	for (uint variable = 0x80; variable <= 0xFF; ++variable) query(variable, 0);
	for (uint32_t parameter : {0x5FU, 0x61U, 0x84U, 0xFFFFU}) query(0x61, parameter);
	VehicleResolverObject purchase(FIXTURE_GET(v, EngineType, engine_type), nullptr, VehicleResolverObject::WO_NONE);
	purchase.grffile = &grf;
	for (uint8_t variable : {0x43, 0x46, 0x47, 0x48, 0x49, 0x4B, 0x7A, 0x92, 0x93, 0xC4, 0xC6, 0xC7, 0xDA, 0xF2, 0xFF}) {
		bool available = true;
		digest = digest * 31337 + purchase.self_scope.GetVariable(variable, 0, available) + available;
		++count;
	}
	fmt::print(stderr, "FLEET resolver-variables {} {} {} {}\n", FIXTURE_GET(v, Type, type), FIXTURE_FIELD(v, subtype), count, digest);
	v->InvalidateNewGRFCacheOfChain();
}

/* Actual airport movement flags at every position, all byte states and both
 * loading/depot order branches, through the original vehicle variable API. */
static void ResolverAircraft(Aircraft *v)
{
#ifdef WITH_RUST
	const Station *st = Station::GetIfValid(v->Record().aircraft->targetairport);
	if (st == nullptr || st->Record().airport.tile == INVALID_TILE) FixtureAbort(__LINE__);
#else
	const Station *st = GetTargetAirportIfValid(v);
	if (st == nullptr) FixtureAbort(__LINE__);
#endif
	const AirportFTAClass *airport = FIXTURE_AIRPORT_SPEC(st)->fsm;
#ifdef WITH_RUST
	Backup<uint8_t> state(v->Record().aircraft->state), pos(v->Record().aircraft->pos);
#else
	Backup<uint8_t> state(v->state), pos(v->pos);
#endif
	Backup<Order> order(FIXTURE_GET(v, CurrentOrder, current_order));
	VehicleResolverObject ro(FIXTURE_GET(v, EngineType, engine_type), v, VehicleResolverObject::WO_NONE);
	uint64_t digest = 0;
	uint count = 0;
	for (bool loading : {false, true}) {
		if (loading) FIXTURE_GET(v, CurrentOrder, current_order).MakeLoading(false); else FIXTURE_GET(v, CurrentOrder, current_order).MakeGoToDepot(DepotID(0), OrderDepotTypeFlags{});
		for (uint p = 0; p < airport->nofelements; ++p) for (uint s = 0; s < 256; ++s) {
			state.Change(s); pos.Change(p);
			bool available = true;
			digest = digest * 31337 + ro.self_scope.GetVariable(0xE2, 0, available);
			digest = digest * 31337 + ro.self_scope.GetVariable(0xE6, 0, available);
			if (!available) FixtureAbort(__LINE__);
			++count;
		}
	}
	order.Restore(); pos.Restore(); state.Restore();
	fmt::print(stderr, "FLEET resolver-aircraft {} {}\n", count, digest);
}

/* The relative scopes of every selector at the bounds of the register that counts, which the native object keeps. */
static void ResolverRelative(const Train *v)
{
	VehicleResolverObject ro(FIXTURE_GET(v, EngineType, engine_type), v, VehicleResolverObject::WO_NONE);
	uint64_t digest = 0;
	uint count = 0;
	for (int32_t reg : {INT32_MIN, -1, 0, 1, INT32_MAX}) for (uint8_t selector : {0, 1, 0x40, 0x41, 0x80, 0x81, 0xC0, 0xC1}) {
		ro.SetRegister(0x100, reg);
		bool valid = true;
		uint32_t value = ro.GetScope(VSG_SCOPE_RELATIVE, selector)->GetVariable(0x84, 0, valid);
		digest = digest * 31337 + value + valid;
		++count;
	}
	fmt::print(stderr, "FLEET resolver-relative-matrix {} {}\n", count, digest);
}

static Train *ResolverTrain()
{
	for (Train *t : Train::Iterate()) if (t->IsFrontEngine() && t->Next() != nullptr) return t;
	FixtureAbort(__LINE__);
}

/** A group that returns variable 42, for the callbacks of the engine. */
static DeterministicSpriteGroup *ResolverGroup(Engine *e)
{
	if (!FixtureCanAllocateGroups()) FixtureAbort(__LINE__);
	auto *det = FixtureNew<DeterministicSpriteGroup>();
	det->size = DSG_SIZE_DWORD;
	det->var_scope = VSG_SCOPE_SELF;
	det->default_result.calculated_result = true;
	FixtureAssign(det->adjusts, {{.operation = DSGA_OP_RST, .variable = 0x42, .and_mask = UINT32_MAX}});
	FixtureClearEngineSprites(e);
	FixtureSetEngineSprite(e, CargoGRFFileProps::SG_DEFAULT, FixtureBase(det));
	return det;
}

static void ResolverProbe()
{
	for (VehicleType type : {VEH_TRAIN, VEH_ROAD, VEH_SHIP, VEH_AIRCRAFT}) {
		Vehicle *v = nullptr;
		for (Vehicle *u : Vehicle::Iterate()) if (FIXTURE_GET(u, Type, type) == type && u->IsPrimaryVehicle()) { v = u; break; }
		if (v == nullptr) FixtureAbort(__LINE__);
		ResolverVariables(v);
		if (type == VEH_AIRCRAFT) ResolverAircraft(Aircraft::From(v));
	}
	Train *v = ResolverTrain();
	ResolverRelative(v);
	Engine *e = Engine::Get(FIXTURE_GET(v, EngineType, engine_type));
	FixtureEngineBackup<decltype(EngineBindings(e).grf_prop.spritegroups)> sprites(EngineBindings(e).grf_prop.spritegroups);
	Backup<const GRFFile *> file(EngineBindings(e).grf_prop.grffile);
	FixtureGRFFile grf;
	grf.grf_version = 8;
	for (uint i = 0; i < NUM_CARGO; ++i) grf.cargo_map[i] = NUM_CARGO - 1 - i;
	file.Change(&grf);
	ResolverGroup(e);
	v->InvalidateNewGRFCacheOfChain();
	/* A started profiler records the callback object's feature and its engine's local ID. */
	_newgrf_profilers.emplace_back(&grf); _newgrf_profilers.back().Start();
	GetVehicleCallback(CBID_VEHICLE_MODIFY_PROPERTY, 0, 0, FIXTURE_GET(v, EngineType, engine_type), v);
	const auto &profile = _newgrf_profilers.back();
	fmt::print(stderr, "FLEET resolver-profile {} {} {}\n", profile.calls.size() == 1, !profile.calls.empty() && profile.calls[0].feat == GSF_TRAINS, !profile.calls.empty() && profile.calls[0].item == EngineBindings(e).grf_prop.local_id);
	_newgrf_profilers.back().Abort(); _newgrf_profilers.pop_back();
	FIXTURE_SET(v, WaitingRandomTriggers, waiting_random_triggers, VehicleRandomTriggers(0x10));
	FillNewGRFVehicleCache(v);
	NewGRFCache cache = FIXTURE_FIELD(v, grf_cache);
	VehicleID id = v->index;
	uint8_t waiting = FIXTURE_GET(v, WaitingRandomTriggers, waiting_random_triggers).base();
	uint16_t bits = FIXTURE_FIELD(v, random_bits);
	/* Native reload destroys these synthetic pooled groups and resets engine specs.
	 * No group survives: reinstall fresh deterministic data afterwards. Shell random
	 * bits/waiting triggers survive; the transient cache is rebuilt, never restored. */
	sprites.Trash(); file.Trash();
	ReloadNewGRFData();
	v = Train::Get(id); e = Engine::Get(FIXTURE_GET(v, EngineType, engine_type));
	fmt::print(stderr, "FLEET resolver-grf-reload {} {} {} {}\n", cache.cache_valid == 31, bits == FIXTURE_FIELD(v, random_bits), waiting == FIXTURE_GET(v, WaitingRandomTriggers, waiting_random_triggers).base(), FIXTURE_FIELD(v, grf_cache).cache_valid);
	FixtureEngineBackup<decltype(EngineBindings(e).grf_prop.spritegroups)> reinstalled(EngineBindings(e).grf_prop.spritegroups);
	Backup<const GRFFile *> refile(EngineBindings(e).grf_prop.grffile, &grf);
	auto *det = ResolverGroup(e);
	v->InvalidateNewGRFCacheOfChain();
	{
		VehicleResolverObject ro(FIXTURE_GET(v, EngineType, engine_type), v, VehicleResolverObject::WO_NONE);
		bool available = true;
		uint32_t value = ro.self_scope.GetVariable(0x42, 0, available);
		fmt::print(stderr, "FLEET resolver-reinstalled {} {}\n", available, GetVehicleCallback(CBID_VEHICLE_MODIFY_PROPERTY, 0, 0, FIXTURE_GET(v, EngineType, engine_type), v) == (value & 0x7FFF));
	}
	reinstalled.Restore(); refile.Restore(); FixtureDelete(det);
	v->InvalidateNewGRFCacheOfChain();
	fmt::print(stderr, "FLEET resolver-persist {} {} {}\n", id.base(), FIXTURE_FIELD(v, random_bits), FIXTURE_GET(v, WaitingRandomTriggers, waiting_random_triggers).base());

	fmt::print(stderr, "FLEET resolver-checkpoint complete\n");
}

#include "company-control-console.inc"
#include "company-identity-console.inc"
static bool FleetScenario(std::span<std::string_view> args)
{
	if (args.size() == 4 && args[1] == "company-resume") {
		auto first = ParseInteger<uint32_t>(args[2]), second = ParseInteger<uint32_t>(args[3]);
		if (!first.has_value() || !second.has_value()) FixtureAbort(__LINE__);
		CompanyIdentityResume(*first, *second);
		return true;
	}
	if (args.size() != 2) return false;
	if (args[1] == "company-identity") { CompanyControlProbe(); CompanyIdentityProbe(); return true; }
	if (args[1] == "company-control-observe") { _company_control_transfer = true; return true; }
	if (args[1] == "company-inspect") { CompanyIdentityInspect(); return true; }
	if (args[1] == "resolver") { ResolverProbe(); return true; }
	if (args[1] != "resolver-inspect") return false;
	Train *v = ResolverTrain();
	fmt::print(stderr, "FLEET resolver-saved {} {} {}\n", v->index.base(), FIXTURE_FIELD(v, random_bits), FIXTURE_GET(v, WaitingRandomTriggers, waiting_random_triggers).base());
	ResolverVariables(v);
	return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("fleet_scenario", FleetScenario);
}
