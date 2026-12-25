/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
/** @file console_services.cpp The console functions of C++ callers, whose bodies are Rust's (console.rs, console_func.rs), and the table Rust's console, debug output and NewGRF profiler call. */
#include "../stdafx.h"
#include "console_ffi.h"
#include "console_table.h"
#include "service_table_check.hpp"
#include "shared_services_table.h"
#include "../console_func.h"
#include "../console_internal.h"
#include "../network/network.h"
#include "../network/network_admin.h"
#include "../network/network_func.h"
#include "../spritecache.h"
#include "../timer/timer.h"
#include "../timer/timer_game_tick.h"
#include <exception>
#include "../safeguards.h"

/** The bytes a span borrows. */
static std::string_view ConsoleView(OpenTTDByteSpan span)
{
	return {reinterpret_cast<const char *>(span.data), span.size};
}

void IConsoleInit() { openttd_rust_console_init(); }
void IConsoleFree() { openttd_rust_console_free(); }
bool CloseConsoleLogIfActive() { return openttd_rust_console_close_log() != 0; }
void IConsolePrint(TextColour colour_code, std::string_view string) { openttd_rust_console_print(colour_code, ConsoleSpan(string)); }

/**
 * Execute a given command passed to us.
 * @param command_string string to be parsed and executed
 */
void IConsoleCmdExec(std::string_view command_string, const uint recurse_count)
{
	std::exception_ptr exception;
	if (openttd_rust_console_cmd_exec(ConsoleSpan(command_string), recurse_count, reinterpret_cast<OpenTTDConsoleException *>(&exception)) == 0) std::rethrow_exception(exception);
}

static_assert(std::is_same_v<std::underlying_type_t<ConsoleHookResult>, uint8_t> && CHR_ALLOW == 0 && CHR_DISALLOW == 1 && CHR_HIDE == 2);

/**
 * Register a new command to be used in the console
 * @param name name of the command that will be used
 * @param proc function that will be called upon execution of command
 * @param hook any special trigger action that needs executing
 */
/* static */ void IConsole::CmdRegister(const std::string &name, IConsoleCmdProc *proc, IConsoleHook *hook)
{
	openttd_rust_console_cmd_register(ConsoleSpan(name), reinterpret_cast<const void *>(proc), reinterpret_cast<uint8_t (*)(bool)>(hook));
}

/**
 * Register a an alias for an already existing command in the console
 * @param name name of the alias that will be used
 * @param cmd name of the command that 'name' will be alias of
 */
/* static */ void IConsole::AliasRegister(const std::string &name, std::string_view cmd)
{
	openttd_rust_console_alias_register(ConsoleSpan(name), ConsoleSpan(cmd));
}

/** Run a C++ command: whether it succeeded, or 2 with its exception in the caller's slot. */
static uint8_t RunConsoleCommand(const void *proc, const OpenTTDByteSpan *argv, size_t count, void *exception) noexcept
{
	try {
		std::vector<std::string_view> views;
		for (const OpenTTDByteSpan &arg : std::span{argv, count}) views.push_back(ConsoleView(arg));
		return reinterpret_cast<IConsoleCmdProc *>(const_cast<void *>(proc))(views) ? 1 : 0;
	} catch (...) {
		*static_cast<std::exception_ptr *>(exception) = std::current_exception();
		return 2;
	}
}

/** Check whether profiling is active and should be finished. */
static TimeoutTimer<TimerGameTick> _profiling_finish_timeout({ TimerGameTick::Priority::NONE, 0 }, []()
{
	openttd_rust_newgrf_profilers_finish_all();
});

static const OpenTTDConsoleServices _rust_console_services{
	.admin_console = [](OpenTTDByteSpan origin, OpenTTDByteSpan string) noexcept { NetworkAdminConsole(ConsoleView(origin), ConsoleView(string)); },
	.admin_console_updates = []() noexcept {
		for (ServerNetworkAdminSocketHandler *as : ServerNetworkAdminSocketHandler::IterateActive()) {
			if (as->update_frequency[ADMIN_UPDATE_CONSOLE].Test(AdminUpdateFrequency::Automatic)) return true;
		}
		return false;
	},
	.gui_free = []() noexcept { IConsoleGUIFree(); },
	.gui_init = []() noexcept { IConsoleGUIInit(); },
	.gui_print = [](uint16_t colour_code, OpenTTDByteSpan string) noexcept { IConsoleGUIPrint(static_cast<TextColour>(colour_code), std::string{ConsoleView(string)}); },
	.is_valid_console_colour = [](uint16_t colour_code) noexcept { return IsValidConsoleColour(static_cast<TextColour>(colour_code)); },
	.network_dedicated = &_network_dedicated,
	.newgrf_developer_tool_hook = [](bool echo) noexcept -> uint8_t { return ConHookNewGRFDeveloperTool(echo); },
	.profiling_timeout_abort = []() noexcept { _profiling_finish_timeout.Abort(); },
	.profiling_timeout_reset = [](uint32_t ticks) noexcept { _profiling_finish_timeout.Reset({ TimerGameTick::Priority::NONE, ticks }); },
	.run_command = RunConsoleCommand,
	.server_send_admin_rcon = [](uint8_t admin_index, uint16_t colour_code, OpenTTDByteSpan string) noexcept { NetworkServerSendAdminRcon(AdminID{admin_index}, static_cast<TextColour>(colour_code), ConsoleView(string)); },
	.server_send_rcon = [](uint32_t client_id, uint16_t colour_code, OpenTTDByteSpan string) noexcept { NetworkServerSendRcon(static_cast<ClientID>(client_id), static_cast<TextColour>(colour_code), ConsoleView(string)); },
	.shared = &_rust_shared_services,
	.sprite_local_id = [](uint32_t sprite) noexcept { return GetSpriteLocalID(sprite); },
	.std_lib_register = []() noexcept { IConsoleStdLibRegister(); },
};
/* Bound before main, so the first message of the start reads the settings. */
[[maybe_unused]] static const bool _rust_console_bound = (openttd_rust_console_bind(&_rust_console_services), true);
#include "abi-visit-OpenTTDConsoleServices.hpp"
bool CheckAbi_console() { return AbiServicesComplete(_rust_console_services); }
