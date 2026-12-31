/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file console_internal.h Internally used functions for the console. */

#ifndef CONSOLE_INTERNAL_H
#define CONSOLE_INTERNAL_H

#include "gfx_type.h"
#include "rust/console_ffi.h"

/** Return values of console hooks (#IConsoleHook). */
enum ConsoleHookResult : uint8_t {
	CHR_ALLOW,    ///< Allow command execution.
	CHR_DISALLOW, ///< Disallow command execution.
	CHR_HIDE,     ///< Hide the existence of the command.
};

/**
 * --Commands--
 * Commands are commands, or functions. They get executed once and any
 * effect they produce are carried out. The arguments to the commands
 * are given to them, each input word separated by a double-quote (") is an argument
 * If you want to handle multiple words as one, enclose them in double-quotes
 * eg. 'say "hello everybody"'
 */
using IConsoleCmdProc = bool(std::span<std::string_view>);
using IConsoleHook = ConsoleHookResult(bool);

/**
 * --Aliases--
 * Aliases are like shortcuts for complex functions, variable assignments,
 * etc. You can use a simple alias to rename a longer command (eg 'set' for
 * 'setting' for example), or concatenate more commands into one
 * (eg. 'ng' for 'load %A; unpause; debug_level 5'). Aliases can parse the arguments
 * given to them in the command line.
 * - "%A - %Z" substitute arguments 1 t/m 26
 * - "%+" lists all parameters keeping them separated
 * - "%!" also lists all parameters but presenting them to the aliased command as one argument
 * - ";" allows for combining commands (see example 'ng')
 */

/** The registry of commands and aliases, which is Rust's (console.rs). */
struct IConsole
{
	/**
	 * Register a new command to be used in the console
	 * @param name name of the command that will be used
	 * @param proc function that will be called upon execution of command
	 * @param hook any special trigger action that needs executing
	 */
	static void CmdRegister(const std::string &name, IConsoleCmdProc *proc, IConsoleHook *hook = nullptr)
	{
		openttd_rust_console_cmd_register(ConsoleSpan(name), reinterpret_cast<const void *>(proc), reinterpret_cast<uint8_t (*)(bool)>(hook));
	}
};

/* console std lib (register the ingame commands of the harness; all others are Rust's) */
void IConsoleStdLibRegister();

#endif /* CONSOLE_INTERNAL_H */
