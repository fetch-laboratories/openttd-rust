/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file commands-console.cpp Commands with fixed inputs, run as steps in both games. */
#include "stdafx.h"
#include "command_func.h"
#include "company_func.h"
#include "console_func.h"
#include "console_internal.h"
#include "core/backup_type.hpp"
#include "core/random_func.hpp"
#include "ground_vehicle.hpp"
#include "news_gui.h"
#include "signal_func.h"
#include "string_func.h"
#include "cargo-pool-fixture.hpp"
#include "vehicle-record-fixture.hpp"
/* The traits of every command. */
#include "airport_cmd.h"
#include "autoreplace_cmd.h"
#include "company_cmd.h"
#include "depot_cmd.h"
#include "dock_cmd.h"
#include "economy_cmd.h"
#include "engine_cmd.h"
#include "goal_cmd.h"
#include "group_cmd.h"
#include "industry_cmd.h"
#include "landscape_cmd.h"
#include "league_cmd.h"
#include "misc_cmd.h"
#include "news_cmd.h"
#include "object_cmd.h"
#include "order_cmd.h"
#include "rail_cmd.h"
#include "road_cmd.h"
#include "roadveh_cmd.h"
#include "settings_cmd.h"
#include "signs_cmd.h"
#include "station_cmd.h"
#include "story_cmd.h"
#include "subsidy_cmd.h"
#include "terraform_cmd.h"
#include "timetable_cmd.h"
#include "town_cmd.h"
#include "train_cmd.h"
#include "tree_cmd.h"
#include "tunnelbridge_cmd.h"
#include "vehicle_cmd.h"
#include "viewport_cmd.h"
#include "water_cmd.h"
#include "waypoint_cmd.h"
#include "script/script_cmd.h"
#include <charconv>
#include <fstream>
#include <sstream>

static void CommandNeed(bool value, int line)
{
	if (!value) { fmt::print(stderr, "STEPS failed {}\n", line); std::abort(); }
}
/* Command steps (#736): a scenario module lists commands with fixed inputs, and both games run them
 * through Command<>::Do. A step is one line of a file in the run's folder:
 *   do COMMAND FLAGS COMPANY ARGUMENTS   the arguments in hexadecimal, as the network serializes them
 *   chain VEHICLE                        print the vehicle's whole chain
 *   age VEHICLE                          make it a year older than its maximum age
 *   cargo VEHICLE AMOUNT STATION         load a packet and make the amount its refit capacity
 *   news                                 print the advice news of failed renewals
 *   console LINE                         run a console line
 */
template <Commands Cmd>
static void StepCommand(DoCommandFlags flags, std::span<const uint8_t> data)
{
	auto result = std::apply([flags](const auto &...args) { return Command<Cmd>::Do(flags, args...); }, EndianBufferReader::ToValue<typename CommandTraits<Cmd>::Args>(data));
	const CommandCost *cost;
	std::vector<uint8_t> rest;
	if constexpr (std::is_same_v<decltype(result), CommandCost>) {
		cost = &result;
	} else {
		cost = &std::get<0>(result);
		rest = std::apply([](const auto &, const auto &...values) { return EndianBufferWriter<>::FromValue(std::tie(values...)); }, result);
	}
	if (flags.Test(DoCommandFlag::Execute)) UpdateSignalsInBuffer(); // As a posted command does.
	fmt::print(stderr, "STEP {} {} {} {} {} {} rng {} {} {} {}\n", GetCommandName(Cmd), flags.base(), cost->Succeeded(), cost->GetCost(), cost->GetErrorMessage(), rest.empty() ? "-" : FormatArrayAsHex(rest),
		_random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]);
}
static constexpr auto _step_commands = []<size_t... Tindices>(std::index_sequence<Tindices...>) {
	return std::array{&StepCommand<static_cast<Commands>(Tindices)>...};
}(std::make_index_sequence<CMD_END>{});

static void StepChain(uint32_t id)
{
	const Vehicle *v = Vehicle::GetIfValid(id);
	if (v == nullptr) { fmt::print(stderr, "STEP chain {} gone\n", id); return; }
	v = v->First();
	fmt::print(stderr, "STEP chain {} head {} unit {} group {} orders {} shared {} length {} age {}\n", id, v->index, FIXTURE_FIELD(v, unitnumber), FIXTURE_GET(v, GroupID, group_id), v->GetNumOrders(), v->IsOrderListShared(),
		v->IsGroundVehicle() ? v->GetGroundVehicleCache()->cached_total_length : 0, FIXTURE_GET(v, Age, age).base());
	for (; v != nullptr; v = v->Next()) {
		fmt::print(stderr, "STEP part {} subtype {} engine {} cargo {} {} {} capacity {} {} sprite {} z {} bits {} status {}\n", v->index, FIXTURE_FIELD(v, subtype), FIXTURE_GET(v, EngineType, engine_type), FIXTURE_FIELD(v, cargo_type), FIXTURE_FIELD(v, cargo_subtype), FIXTURE_GET(v, Cargo, cargo).TotalCount(),
			FIXTURE_FIELD(v, cargo_cap), FIXTURE_FIELD(v, refit_cap), FIXTURE_FIELD(v, spritenum), FIXTURE_FIELD(v, z_pos), FIXTURE_FIELD(v, random_bits), FIXTURE_GET(v, VehStatus, vehstatus).base());
	}
}

static void StepNews()
{
	for (const NewsItem &item : GetNews()) {
		if (item.advice_type != AdviceType::AutorenewFailed) continue;
		std::string text = item.headline.GetDecodedString();
		std::erase_if(text, [](char c) { return c != '\n' && (c < ' ' || c > '~'); });
		std::ranges::replace(text, '\n', ' ');
		fmt::print(stderr, "STEP news {} {}\n", std::get<VehicleID>(item.ref1), text);
	}
}

static bool CommandSteps(std::span<std::string_view> args)
{
	if (args.size() != 2) return false;
	std::ifstream steps(fmt::format("{}/{}", std::getenv("HOME"), args[1]));
	CommandNeed(steps.good(), __LINE__);
	_interactive_random.SetSeed(12345); // The clock seeds it, and each step prints it.
	for (std::string line; std::getline(steps, line);) {
		std::istringstream in(line);
		std::string step;
		uint32_t id = 0;
		in >> step;
		if (step == "console") { IConsoleCmdExec(line.substr(step.size() + 1)); continue; }
		if (step == "news") { StepNews(); continue; }
		in >> id;
		CommandNeed(!in.fail(), __LINE__);
		if (step == "chain") { StepChain(id); continue; }
		if (step == "do") {
			uint flags, company;
			std::string text;
			in >> flags >> company >> text;
			CommandNeed(id < CMD_END && company < MAX_COMPANIES && text.size() % 2 == 0, __LINE__);
			std::vector<uint8_t> data(text.size() / 2);
			for (size_t i = 0; i < data.size(); ++i) CommandNeed(std::from_chars(&text[i * 2], &text[i * 2] + 2, data[i], 16).ptr == &text[i * 2] + 2, __LINE__);
			AutoRestoreBackup<CompanyID> current(_current_company, CompanyID(company));
			_step_commands[id](DoCommandFlags(flags), data);
			continue;
		}
		Vehicle *v = Vehicle::Get(VehicleID(id));
		if (step == "age") { FIXTURE_FIELD(v, age) = FIXTURE_FIELD(v, max_age) + 366; continue; }
		uint amount, station;
		in >> amount >> station;
		CommandNeed(step == "cargo" && !in.fail() && FixtureCanAllocatePackets(), __LINE__);
		FIXTURE_GET(v, Cargo, cargo).Append(FixtureNewPacket(amount, 3, StationID(station), FIXTURE_GET(v, Tile, tile), Money(133)));
		FIXTURE_FIELD(v, refit_cap) = amount;
	}
	std::fflush(stderr);
	return true;
}
extern "C" void __real__Z22IConsoleStdLibRegisterv();
extern "C" void __wrap__Z22IConsoleStdLibRegisterv()
{
	__real__Z22IConsoleStdLibRegisterv();
	IConsole::CmdRegister("command_steps", CommandSteps);
}
