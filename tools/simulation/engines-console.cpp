/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file engines-console.cpp Identical typed engine inputs for both game bodies. */
#include "stdafx.h"
#include "engine-record-fixture.hpp"
#include "vehicle-record-fixture.hpp"
#include "console_internal.h"
#include "command_func.h"
#include "company_base.h"
#include "company_func.h"
#include "core/backup_type.hpp"
#include "engine_base.h"
#include "engine_func.h"
#include "vehicle_base.h"
#include "settings_type.h"
#include "timer/timer_game_calendar.h"
#ifdef WITH_RUST
#include "rust/clock_ffi.h"
#endif
#include "saveload/saveload.h"
#include "console_func.h"

void CalendarEnginesMonthlyLoop();
[[noreturn]] static void FixtureAbort(int line) { fmt::print(stderr, "ENGINE setup-failure {}\n", line); std::fflush(stderr); std::abort(); }
static Engine *UnusedEngine(EngineID except = EngineID::Invalid())
{
	for (Engine *e : Engine::IterateType(VEH_TRAIN)) {
		if (e->index == except || e->VehInfo<RailVehicleInfo>().railveh_type == RAILVEH_WAGON || !FixtureEngineEnabled(e)) continue;
		bool used = false;
		for (Vehicle *v : Vehicle::Iterate()) if (FIXTURE_GET(v, EngineType, engine_type) == e->index) used = true;
		if (!used) return e;
	}
	FixtureAbort(__LINE__);
}
#include "cargo-registry-console.inc"
#include "engine-types-console.inc"
#include "engine-loading-console.inc"
static bool EnginesScenario(std::span<std::string_view> args)
{
	if (args.size() < 2) return false;
	if (args[1].starts_with("runtime-invalid-")) {
		Engine *e = *Engine::Iterate().begin(); EngineFields(e).type = VEH_INVALID;
		fmt::print(stderr, "ENGINE runtime-fatal {}\n", args[1]); std::fflush(stderr);
		if (args[1] == "runtime-invalid-cost") (void)FixtureEngineCost(e);
		else if (args[1] == "runtime-invalid-running") (void)e->GetRunningCost();
		else (void)e->GetRange();
		FixtureAbort(__LINE__);
	}
	if (args[1].starts_with("properties")) return LoadingScenario(args);
	if (args[1] == "cargo-registry") return CargoRegistryScenario(args);
	if (args[1].starts_with("types-definitions")) return DefinitionScenario(args);
	if (args[1] != "reliability") return false;
	Company *c = nullptr;
	for (Vehicle *v : Vehicle::Iterate()) if (FIXTURE_GET(v, Type, type) == VEH_TRAIN && FixtureEngineCanCarryCargo(v->GetEngine())) { c = Company::Get(FIXTURE_GET(v, Owner, owner)); break; }
	if (c == nullptr) FixtureAbort(__LINE__);
	Backup<CompanyID> company(_current_company, c->index);
	Engine *e = UnusedEngine();
	Engine *variant = UnusedEngine(e->index);
	_settings_game.vehicle.never_expire_vehicles = false;
	/* Exercise the native Calendar::Year domain beyond byte-sized NewGRF inputs. */
	EngineFields(e).info.base_life = TimerGameCalendar::Year{511};
#ifdef WITH_RUST
	auto ymd = openttd_rust_calendar_date_to_ymd(TimerGameCalendar::date.base());
	StartupOneEngine(e, {TimerGameCalendar::Year{ymd.year}, ymd.month, ymd.day}, 0);
#else
	StartupOneEngine(e, TimerGameCalendar::ConvertDateToYMD(TimerGameCalendar::date), 0);
#endif
	fmt::print(stderr, "ENGINE startup-life {}\n", EngineFields(e).duration_phase_2 > 5000);
	EngineFields(e).age = 60;
	EngineFields(e).duration_phase_1 = 10;
	EngineFields(e).duration_phase_2 = 20;
	EngineFields(e).duration_phase_3 = 10;
	EngineFields(e).reliability_final = 123;
	EngineFields(e).company_avail.Set();
	EngineFields(variant).display_last_variant = e->index;
	CalcEngineReliability(e, false);
	fmt::print(stderr, "ENGINE retired {} {} {}\n", EngineFields(e).company_avail.None(), EngineFields(e).reliability == 123, EngineFields(variant).display_last_variant == EngineID::Invalid());
	_settings_game.vehicle.never_expire_vehicles = true;
	EngineFields(e).company_avail.Set();
	EngineFields(e).reliability_max = 345;
	CalcEngineReliability(e, false);
	fmt::print(stderr, "ENGINE never-expire {} {}\n", EngineFields(e).company_avail.Any(), EngineFields(e).reliability == 345);
	EngineFields(variant).info.variant_id = e->index;
	EngineFields(variant).info.extra_flags.Set(ExtraEngineFlag::SyncReliability);
	EngineFields(variant).duration_phase_1 = EngineFields(e).duration_phase_1;
	EngineFields(variant).duration_phase_2 = EngineFields(e).duration_phase_2;
	EngineFields(variant).duration_phase_3 = EngineFields(e).duration_phase_3;
	EngineFields(variant).reliability_max = EngineFields(e).reliability_max;
	CalcEngineReliability(variant, true);
	fmt::print(stderr, "ENGINE synced {}\n", EngineFields(variant).reliability == EngineFields(e).reliability);
	/* Declared zero-life/1980 specs keep the original default cutoff at 2050. */
	for (Engine *other : Engine::Iterate()) {
		EngineFields(other).info.lifelength = TimerGameCalendar::Year{0};
		EngineFields(other).info.base_intro = TimerGameCalendar::ConvertYMDToDate(TimerGameCalendar::Year{1980}, 0, 1);
	}
	SetYearEngineAgingStops();
#ifdef WITH_RUST
	openttd_rust_calendar_set_date(TimerGameCalendar::ConvertYMDToDate(TimerGameCalendar::Year{2050}, 0, 1).base(), 0);
#else
	TimerGameCalendar::SetDate(TimerGameCalendar::ConvertYMDToDate(TimerGameCalendar::Year{2050}, 0, 1), 0);
#endif
	int32_t age = EngineFields(e).age;
	CalendarEnginesMonthlyLoop();
	fmt::print(stderr, "ENGINE cutoff {}\n", EngineFields(e).age == age);
	company.Restore();
	return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	LoadingScan();
	IConsole::CmdRegister("engines_scenario", EnginesScenario);
}
