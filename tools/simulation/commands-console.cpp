/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file commands-console.cpp Production command entries with native input and unwind observations. */
#include "stdafx.h"
#include "command_func.h"
#include "landscape_cmd.h"
/* The registered callback of CMD_LANDSCAPE_CLEAR, which nothing here posts with it: its entry holds the observer. */
static void CommandObserve(Commands cmd, const CommandCost &cost, TileIndex tile);
#define CcPlaySound_EXPLOSION CommandObserve
#include "network/network_command.cpp" // Inspect the real server queue; relink replaces this object.
#undef CcPlaySound_EXPLOSION
#include "network/network_internal.h"
#include "ai/ai.hpp"
#include "clear_map.h"
#include "company_base.h"
#include "console_internal.h"
#include "economy_func.h"
#include "genworld.h"
#include "gfx_func.h"
#include "newgrf_storage.h"
#include "object_base.h"
#include "object_map.h"
#include "saveload/saveload.h"
#include "signal_func.h"
#include "console_func.h"
#include "ground_vehicle.hpp"
#include "news_gui.h"
#include "string_func.h"
#include "cargo-pool-fixture.hpp"
#include "command-fixture.hpp"
#include "vehicle-record-fixture.hpp"
#ifdef WITH_RUST
#include "rust/console_ffi.h"
#include "rust/debug_ffi.h"
#endif
#include <charconv>
#include <fstream>
#include <sstream>
/** A company's members: the candidate's record, the reference's company. */
#ifdef WITH_RUST
template <class T> static auto &CompanyMembers(T *c) { return c->Record(); }
#else
template <class T> static auto &CompanyMembers(T *c) { return *c; }
#endif
#ifdef WITH_RUST
extern "C" const OpenTTDCommandQueue *openttd_test_network_wait_queue();
extern "C" void openttd_test_network_run_queued_commands();
static void RunQueuedCommands() { openttd_test_network_run_queued_commands(); }
#else
static void RunQueuedCommands() { NetworkDistributeCommands(); NetworkExecuteLocalCommandQueue(); }
#endif

static bool command_throw = false;
static uint command_diagnostics = 0;
static CompanyID command_allocated = CompanyID::Invalid();
struct CommandStartupFailure {};
/* The throw comes from the AI instance's construction inside AI::StartNew, under its company
 * backup: the native frame both builds reach, since the candidate's AI::StartNew is Rust's. */
extern "C" void __real__ZN10AIInstanceC1Ev(void *);
extern "C" void __wrap__ZN10AIInstanceC1Ev(void *instance)
{
	if (command_throw) { command_allocated = _current_company; throw CommandStartupFailure{}; }
	__real__ZN10AIInstanceC1Ev(instance);
}
/* Source locations differ between the native and Rust-backed templates. Each backup emits its
 * diagnostic before restoring: AI::StartNew's under the new company first, then the command's. */
static std::optional<std::string_view> CommandDiagnostic(std::string_view category, int level, std::string_view message)
{
	if (!command_throw || category != "misc" || level != 0 || !message.ends_with(": Backed-up value was not restored!")) return std::nullopt;
	if (_current_company != (command_diagnostics == 0 ? command_allocated : COMPANY_SPECTATOR)) std::abort();
	return command_diagnostics++ == 0 ? "AI::StartNew scope: Backed-up value was not restored!" : "command scope: Backed-up value was not restored!";
}
extern "C" void __real__Z10DebugPrintSt17basic_string_viewIcSt11char_traitsIcEEiONSt7__cxx1112basic_stringIcS1_SaIcEEE(std::string_view, int, std::string &&);
#ifdef WITH_RUST
/* Every debug line of the candidate passes Rust's one print function, C++'s lines included. */
extern "C" OpenTTDDebugPrint *openttd_test_debug_print_exchange(OpenTTDDebugPrint *print);
static OpenTTDDebugPrint *command_debug_print = nullptr;
static void CommandDebugPrint(OpenTTDByteSpan category, int level, OpenTTDByteSpan message) noexcept
{
	auto view = [](OpenTTDByteSpan span) { return std::string_view{reinterpret_cast<const char *>(span.data), span.size}; };
	if (auto text = CommandDiagnostic(view(category), level, view(message)); text.has_value()) message = ConsoleSpan(*text);
	command_debug_print(category, level, message);
}
extern "C" void __wrap__Z10DebugPrintSt17basic_string_viewIcSt11char_traitsIcEEiONSt7__cxx1112basic_stringIcS1_SaIcEEE(std::string_view category, int level, std::string &&message)
{
	__real__Z10DebugPrintSt17basic_string_viewIcSt11char_traitsIcEEiONSt7__cxx1112basic_stringIcS1_SaIcEEE(category, level, std::move(message));
}
#else
extern "C" void __wrap__Z10DebugPrintSt17basic_string_viewIcSt11char_traitsIcEEiONSt7__cxx1112basic_stringIcS1_SaIcEEE(std::string_view category, int level, std::string &&message)
{
	if (auto text = CommandDiagnostic(category, level, message); text.has_value()) message = *text;
	__real__Z10DebugPrintSt17basic_string_viewIcSt11char_traitsIcEEiONSt7__cxx1112basic_stringIcS1_SaIcEEE(category, level, std::move(message));
}
#endif
static void CommandNeed(bool value, int line)
{
	if (!value) { fmt::print(stderr, "INVOCATION failed {}\n", line); std::abort(); }
}
static uint command_callbacks = 0;
static void CommandObserve(Commands cmd, const CommandCost &cost, TileIndex tile)
{
	if (cmd == CMD_BUILD_OBJECT && cost.Succeeded()) {
		CommandNeed(IsObjectTypeTile(tile, OBJECT_OWNED_LAND) && CompanyMembers(Company::Get(_current_company)).last_build_coordinate == tile, __LINE__);
	}
	command_callbacks++;
	fmt::print(stderr, "INVOCATION callback {} {} {} {}\n", cost.Succeeded(), cost.GetCost(), cost.GetErrorMessage(), _current_company.base());
}
static bool CommandsScenario([[maybe_unused]] std::span<std::string_view> args)
{
	if (args.size() != 2 && args.size() != 3) return false;
	const CompanyID actor{0};
	AutoRestoreBackup<CompanyID> current(_current_company, actor), local(_local_company, actor);
	AutoRestoreBackup<bool> shift(_shift_pressed, false), network(_networking, false), server(_network_server, true);
	AutoRestoreBackup<PauseModes> pause(_pause_mode, PauseModes{});
	AutoRestoreBackup<CommandPauseLevel> level(_settings_game.construction.command_pause_level, CommandPauseLevel::AllActions);
	AutoRestoreBackup<Randomizer> interactive(_interactive_random, _interactive_random);
	_interactive_random.SetSeed(559);
	Company *company = Company::Get(actor);
#ifdef WITH_RUST
	auto &finance = company->Finances();
#else
	auto &finance = *company;
#endif
	finance.money = 1000000000;
	finance.current_loan = _economy.max_loan;
	TileIndex tile = INVALID_TILE;
	for (TileIndex t : Map::Iterate()) {
		if (TileX(t) < 2 || TileY(t) < 2 || TileX(t) >= Map::MaxX() - 1 || TileY(t) >= Map::MaxY() - 1) continue;
		if (IsTileType(t, MP_CLEAR) && GetTileSlope(t) == SLOPE_FLAT && GetTileZ(t) > 0) { tile = t; break; }
	}
	CommandNeed(tile != INVALID_TILE, __LINE__);
	auto post = [&] { return Command<CMD_BUILD_OBJECT>::Post(0, &CommandObserve, tile, OBJECT_OWNED_LAND, uint8_t{0}); };
	const Money money = finance.money;
	command_callbacks = 0;
	_pause_mode = {PauseMode::Normal};
	_settings_game.construction.command_pause_level = CommandPauseLevel::NoActions;
	CommandNeed(!post() && command_callbacks == 0 && IsTileType(tile, MP_CLEAR), __LINE__);
	fmt::print(stderr, "INVOCATION paused-rejected {}\n", _pause_mode.base());
	_shift_pressed = true;
	CommandNeed(post() && command_callbacks == 0 && IsTileType(tile, MP_CLEAR) && finance.money == money, __LINE__);
	CommandNeed(!_pause_mode.Test(PauseMode::CommandDuringPause), __LINE__);
	fmt::print(stderr, "INVOCATION shift-estimate {}\n", _pause_mode.base());
	_shift_pressed = false;
	_settings_game.construction.command_pause_level = CommandPauseLevel::AllActions;
	CommandNeed(post() && command_callbacks == 1 && IsObjectTypeTile(tile, OBJECT_OWNED_LAND), __LINE__);
	CommandNeed(_pause_mode.Test(PauseMode::CommandDuringPause), __LINE__);
	fmt::print(stderr, "INVOCATION pause-marked {}\n", _pause_mode.base());
	_pause_mode = {};
	CommandNeed(Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, tile).Succeeded(), __LINE__);
	MakeClear(tile, CLEAR_ROUGH, 3);
	/* NoTest must execute even when its test cost exceeds available cash. */
	finance.money = 0;
	auto cash = Command<CMD_CLEAR_AREA>::Unsafe<CommandCallback>(0, nullptr, true, false, tile, std::make_tuple(tile, tile, false));
	CommandNeed(std::get<0>(cash).Failed() && std::get<1>(cash) > 0 && IsTileType(tile, MP_CLEAR) && GetClearGround(tile) == CLEAR_ROUGH, __LINE__);
	fmt::print(stderr, "INVOCATION extra-cash {} {} {}\n", std::get<0>(cash).GetErrorMessage(), std::get<0>(cash).GetCost(), std::get<1>(cash));
	finance.money = money;
	CommandNeed(Command<CMD_LANDSCAPE_CLEAR>::Do(DoCommandFlag::Execute, tile).Succeeded(), __LINE__);
	_networking = true;
	/* The queued command is due in the frame after the last: run it there. */
	auto run_queued = [] {
		AutoRestoreBackup<uint32_t> frame(_frame_counter, _frame_counter_max + 1);
		RunQueuedCommands();
	};
#ifdef WITH_RUST
	/* #628 owns the local wait queue in Rust; each check reads its records afresh, in the reference order. */
	CommandNeed(openttd_test_network_wait_queue()->size == 0, __LINE__);
	const Money before_send = finance.money;
	CommandNeed(post() && command_callbacks == 1 && IsTileType(tile, MP_CLEAR) && finance.money == before_send, __LINE__);
	CommandNeed(openttd_test_network_wait_queue()->size == 1, __LINE__);
	const OpenTTDCommandPacket &packet = openttd_test_network_wait_queue()->data[0];
	CommandNeed(packet.cmd == CMD_BUILD_OBJECT && packet.company == actor.base() && packet.callback == 13, __LINE__);
	CommandNeed(std::ranges::equal(std::span<const uint8_t>(packet.data.data, packet.data.size), EndianBufferWriter<CommandDataBuffer>::FromValue(std::make_tuple(tile, OBJECT_OWNED_LAND, uint8_t{0}))), __LINE__);
	fmt::print(stderr, "INVOCATION network-send {} {} {}\n", static_cast<Commands>(packet.cmd), packet.company, packet.frame == _frame_counter_max + 1);
	run_queued();
	CommandNeed(command_callbacks == 2 && IsObjectTypeTile(tile, OBJECT_OWNED_LAND) && openttd_test_network_wait_queue()->size == 0, __LINE__);
#else
	CommandNeed(_local_wait_queue.empty(), __LINE__);
	const Money before_send = finance.money;
	CommandNeed(post() && command_callbacks == 1 && IsTileType(tile, MP_CLEAR) && finance.money == before_send, __LINE__);
	CommandNeed(_local_wait_queue.size() == 1, __LINE__);
	const auto packet = _local_wait_queue.front();
	CommandNeed(packet.cmd == CMD_BUILD_OBJECT && packet.company == actor && packet.callback == reinterpret_cast<CommandCallback *>(&CommandObserve), __LINE__);
	CommandNeed(packet.data == EndianBufferWriter<CommandDataBuffer>::FromValue(std::make_tuple(tile, OBJECT_OWNED_LAND, uint8_t{0})), __LINE__);
	fmt::print(stderr, "INVOCATION network-send {} {} {}\n", packet.cmd, packet.company.base(), packet.frame == _frame_counter_max + 1);
	run_queued();
	CommandNeed(command_callbacks == 2 && IsObjectTypeTile(tile, OBJECT_OWNED_LAND) && _local_wait_queue.empty(), __LINE__);
#endif
	_networking = false;
	/* Throw at the native AI startup boundary after the real company allocation. */
	const auto count = Company::GetNumItems();
	command_throw = true;
	bool caught = false;
	try {
		Command<CMD_COMPANY_CTRL>::Post(0, &CommandObserve, CCA_NEW_AI, CompanyID::Invalid(), CompanyRemoveReason{}, ClientID{1});
	} catch (const CommandStartupFailure &) { caught = true; }
	command_throw = false;
	CommandNeed(caught && command_diagnostics == 2 && command_callbacks == 2 && _current_company == actor && Company::GetNumItems() == count + 1, __LINE__);
	CommandNeed(Company::IsValidID(command_allocated) && CompanyMembers(Company::Get(command_allocated)).is_ai, __LINE__);
	{ RecursiveCommandCounter counter; CommandNeed(counter.IsTopLevel(), __LINE__); }
	/* The original leaves command storage mode active on this exception. */
	BasePersistentStorageArray::SwitchMode(PSM_LEAVE_COMMAND);
	fmt::print(stderr, "INVOCATION unwind {} {} {}\n", caught, _current_company.base(), command_allocated.base());
	fmt::print(stderr, "INVOCATION rng {} {} {} {}\n", _random.state[0], _random.state[1], _interactive_random.state[0], _interactive_random.state[1]);
	if (args.size() == 3) SaveOrLoad(std::string(args[2]), SLO_SAVE, DFT_GAME_FILE, NO_DIRECTORY, false);
	std::fflush(stderr);
	return true;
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
#ifdef WITH_RUST
	command_debug_print = openttd_test_debug_print_exchange(CommandDebugPrint);
#endif
	IConsole::CmdRegister("command_scenario", CommandsScenario);
	IConsole::CmdRegister("command_steps", CommandSteps);
}
