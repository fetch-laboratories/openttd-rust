/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the console hooks (`console_cmds.cpp`): the commands that work on the
//! console, debug output and the `NewGRF` profiler. The others are C++'s, which
//! `IConsoleStdLibRegister` registers.
//!
//! A command gets no arguments when it is asked for its help, else its own name and what follows
//! it. It returns whether it understood them.

use crate::byte_strings::{native_str_equals_ignore_case, native_str_starts_with_ignore_case};
use crate::console::{
    self, ConsoleHookResult, IConsoleCmdProc, Services, Threw, alias_get, cmd_get,
};
use crate::console_func::iconsole_print;
use crate::console_type::{CC_DEBUG, CC_DEFAULT, CC_ERROR, CC_HELP, CC_INFO, CC_WARNING};
use crate::debug::{Bytes, format};
use crate::gfx_type::TextColour;
use crate::newgrf::{GRFFile, grf_file_at, grf_files_size};
use crate::newgrf_profiling::{self as profiling, Selection, printed_grfid};
use crate::stdio::FileHandle;
use crate::timer_game_common::ConsoleException;
use openttd_core::string_consumer::StringConsumer;

/// `std::string::find(needle) != npos`.
fn contains(name: &[u8], needle: &[u8]) -> bool {
    needle.is_empty() || name.windows(needle.len()).any(|window| window == needle)
}

/// `ConScript`.
fn con_script(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        iconsole_print(
            CC_HELP,
            b"Start or stop logging console output to a file. Usage: 'script <filename>'.",
        );
        iconsole_print(
            CC_HELP,
            b"If filename is omitted, a running log is stopped if it is active.",
        );
        return true;
    }

    if !console::close_console_log_if_active() {
        let &[_, filename, ..] = argv else {
            return false;
        };

        if console::set_iconsole_output_file(FileHandle::open(filename, b"ab")) {
            iconsole_print!(
                CC_INFO,
                "Console log output started to '{}'.",
                Bytes(filename)
            );
        } else {
            iconsole_print!(
                CC_ERROR,
                "Could not open console log file '{}'.",
                Bytes(filename)
            );
        }
    }

    true
}

/// `ConAlias`.
fn con_alias(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        iconsole_print(CC_HELP, b"Add a new alias, or redefine the behaviour of an existing alias . Usage: 'alias <name> <command>'.");
        return true;
    }

    let &[_, name, cmdline, ..] = argv else {
        return false;
    };

    if alias_get(name, |alias| alias.cmdline = cmdline.to_vec()).is_none() {
        console::alias_register(name, cmdline);
    }
    true
}

/// `ConInfoCmd`.
fn con_info_cmd(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        iconsole_print(
            CC_HELP,
            b"Print out debugging information about a command. Usage: 'info_cmd <cmd>'.",
        );
        return true;
    }

    let &[_, name, ..] = argv else {
        return false;
    };

    let Some((name, hook)) = cmd_get(name, |cmd| (cmd.name.clone(), cmd.hook)) else {
        iconsole_print(CC_ERROR, b"The given command was not found.");
        return true;
    };

    iconsole_print!(CC_DEFAULT, "Command name: '{}'", Bytes(&name));

    if hook.is_some() {
        iconsole_print(CC_DEFAULT, b"Command is hooked.");
    }

    true
}

/// `ConDebugLevel`.
fn con_debug_level(argv: &[&[u8]]) -> bool {
    match argv {
        [] => {
            iconsole_print(CC_HELP, b"Get/set the default debugging level for the game. Usage: 'debug_level [<level>]'.");
            iconsole_print(CC_HELP, b"Level can be any combination of names, levels. Eg 'net=5 ms=4'. Remember to enclose it in \"'\"s.");
            true
        }
        [_] => {
            iconsole_print!(
                CC_DEFAULT,
                "Current debug-level: '{}'",
                crate::debug::get_debug_string()
            );
            true
        }
        [_, level] => {
            crate::debug::set_debug_string(level, |err| iconsole_print(CC_ERROR, err));
            true
        }
        _ => false,
    }
}

/// `ConHelp`.
fn con_help(argv: &[&[u8]], exception: *mut ConsoleException) -> Result<bool, Threw> {
    if let &[_, name] = argv {
        if let Some(proc) = cmd_get(name, |cmd| cmd.proc) {
            proc.call(&[], exception)?;
            return Ok(true);
        }

        if let Some(cmdline) = alias_get(name, |alias| alias.cmdline.clone()) {
            if let Some(proc) = cmd_get(&cmdline, |cmd| cmd.proc) {
                proc.call(&[], exception)?;
                return Ok(true);
            }
            iconsole_print!(
                CC_ERROR,
                "Alias is of special type, please see its execution-line: '{}'.",
                Bytes(&cmdline)
            );
            return Ok(true);
        }

        iconsole_print(CC_ERROR, b"Command not found.");
        return Ok(true);
    }

    iconsole_print(
        TextColour::TC_LIGHT_BLUE,
        b" ---- OpenTTD Console Help ---- ",
    );
    iconsole_print(
        CC_DEFAULT,
        b" - commands: the command to list all commands is 'list_cmds'.",
    );
    iconsole_print(
        CC_DEFAULT,
        b" call commands with '<command> <arg2> <arg3>...'",
    );
    iconsole_print(
        CC_DEFAULT,
        b" - to assign strings, or use them as arguments, enclose it within quotes.",
    );
    iconsole_print(
        CC_DEFAULT,
        b" like this: '<command> \"string argument with spaces\"'.",
    );
    iconsole_print(
        CC_DEFAULT,
        b" - use 'help <command>' to get specific information.",
    );
    iconsole_print(
        CC_DEFAULT,
        b" - scroll console output with shift + (up | down | pageup | pagedown).",
    );
    iconsole_print(
        CC_DEFAULT,
        b" - scroll console input history with the up or down arrows.",
    );
    iconsole_print(CC_DEFAULT, b"");
    Ok(true)
}

/// `ConListCommands`.
fn con_list_commands(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        iconsole_print(
            CC_HELP,
            b"List all registered commands. Usage: 'list_cmds [<pre-filter>]'.",
        );
        return true;
    }

    for cmd in console::commands() {
        if argv.get(1).is_none_or(|filter| contains(&cmd.name, filter))
            && cmd
                .hook
                .is_none_or(|hook| hook(false) != ConsoleHookResult::CHR_HIDE)
        {
            iconsole_print(CC_DEFAULT, &cmd.name);
        }
    }

    true
}

/// `ConListAliases`.
fn con_list_aliases(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        iconsole_print(
            CC_HELP,
            b"List all registered aliases. Usage: 'list_aliases [<pre-filter>]'.",
        );
        return true;
    }

    for alias in console::aliases() {
        if argv
            .get(1)
            .is_none_or(|filter| contains(&alias.name, filter))
        {
            iconsole_print!(
                CC_DEFAULT,
                "{} => {}",
                Bytes(&alias.name),
                Bytes(&alias.cmdline)
            );
        }
    }

    true
}

/// `ParseInteger(arg)` of a GRF number: the number, and its file if there is one. The original
/// prints an unset value for a number that does not parse; this prints 0.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the parser returns the 32 bits of a uint32_t"
)]
fn parse_grfnum(arg: &[u8]) -> (u32, Option<*const GRFFile>) {
    let Some(grfnum) = crate::integer::parse_integer(arg, 10, 32, false) else {
        return (0, None);
    };
    let index = (grfnum as usize).checked_sub(1);
    let grf = index
        .filter(|&index| index < grf_files_size())
        .map(|index| grf_file_at(index).cast_const());
    (grfnum as u32, grf)
}

/// `ConNewGRFProfile`.
fn con_newgrf_profile(argv: &[&[u8]]) -> bool {
    let Some((_, arguments)) = argv.split_first() else {
        iconsole_print(CC_HELP, b"Collect performance data about NewGRF sprite requests and callbacks. Sub-commands can be abbreviated.");
        iconsole_print(CC_HELP, b"Usage: 'newgrf_profile [list]':");
        iconsole_print(
            CC_HELP,
            b"  List all NewGRFs that can be profiled, and their status.",
        );
        iconsole_print(CC_HELP, b"Usage: 'newgrf_profile select <grf-num>...':");
        iconsole_print(CC_HELP, b"  Select one or more GRFs for profiling.");
        iconsole_print(CC_HELP, b"Usage: 'newgrf_profile unselect <grf-num>...':");
        iconsole_print(CC_HELP, b"  Unselect one or more GRFs from profiling. Use the keyword \"all\" instead of a GRF number to unselect all. Removing an active profiler aborts data collection.");
        iconsole_print(CC_HELP, b"Usage: 'newgrf_profile start [<num-ticks>]':");
        iconsole_print(CC_HELP, b"  Begin profiling all selected GRFs. If a number of ticks is provided, profiling stops after that many game ticks. There are 74 ticks in a calendar day.");
        iconsole_print(CC_HELP, b"Usage: 'newgrf_profile stop':");
        iconsole_print(
            CC_HELP,
            b"  End profiling and write the collected data to CSV files.",
        );
        iconsole_print(CC_HELP, b"Usage: 'newgrf_profile abort':");
        iconsole_print(CC_HELP, b"  End profiling and discard all collected data.");
        return true;
    };

    let Some((&subcommand, arguments)) = arguments.split_first() else {
        list_profilers();
        return true;
    };
    let is = |prefix: &[u8]| native_str_starts_with_ignore_case(subcommand, prefix);

    /* "list" sub-command */
    if is(b"lis") {
        list_profilers();
        return true;
    }

    /* "select" sub-command */
    if is(b"sel") && !arguments.is_empty() {
        for arg in arguments {
            let (grfnum, grf) = parse_grfnum(arg);
            let Some(grf) = grf else {
                iconsole_print!(CC_WARNING, "GRF number {} out of range, not added.", grfnum);
                continue;
            };
            if profiling::selection(grf) != Selection::Unselected {
                iconsole_print!(
                    CC_WARNING,
                    "GRF number {} [{:08X}] is already selected for profiling.",
                    grfnum,
                    printed_grfid(grf)
                );
                continue;
            }
            profiling::select(grf);
        }
        return true;
    }

    /* "unselect" sub-command */
    if is(b"uns") && !arguments.is_empty() {
        for arg in arguments {
            if native_str_equals_ignore_case(arg, b"all") {
                profiling::clear();
                break;
            }
            let (grfnum, grf) = parse_grfnum(arg);
            let Some(grf) = grf else {
                iconsole_print!(
                    CC_WARNING,
                    "GRF number {} out of range, not removing.",
                    grfnum
                );
                continue;
            };
            profiling::unselect(grf);
        }
        return true;
    }

    /* "start" sub-command */
    if is(b"sta") {
        start_profilers(arguments.first().copied());
        return true;
    }

    /* "stop" sub-command */
    if is(b"sto") {
        profiling::finish_all();
        return true;
    }

    /* "abort" sub-command */
    if is(b"abo") {
        profiling::abort_all();
        profiling::abort_timer();
        return true;
    }

    false
}

/// The "list" sub-command of `newgrf_profile`.
#[expect(unsafe_code, reason = "the live files' names")]
fn list_profilers() {
    iconsole_print(CC_INFO, b"Loaded GRF files:");
    for index in 0..grf_files_size() {
        let grf = grf_file_at(index).cast_const();
        let (tc, statustext) = match profiling::selection(grf) {
            Selection::Active => (TextColour::TC_LIGHT_BLUE, " (active)"),
            Selection::Selected => (TextColour::TC_GREEN, " (selected)"),
            Selection::Unselected => (CC_INFO, ""),
        };
        iconsole_print!(
            tc,
            "{}: [{:08X}] {}{}",
            index + 1,
            printed_grfid(grf),
            // SAFETY: The file is live, and printing its name changes no file.
            Bytes(unsafe { &(*grf).filename }),
            statustext
        );
    }
}

/// The "start" sub-command of `newgrf_profile`, with the number of ticks it was given.
fn start_profilers(ticks: Option<&[u8]>) {
    let started = profiling::start_all();
    if !started.is_empty() {
        let grfids: Vec<Vec<u8>> = started
            .iter()
            .map(|&grf| format(format_args!("[{:08X}]", printed_grfid(grf))))
            .collect();
        iconsole_print!(
            CC_DEBUG,
            "Started profiling for GRFID{} {}.",
            if started.len() > 1 { "s" } else { "" },
            Bytes(&grfids.join(&b", "[..]))
        );

        if let Some(ticks) = ticks {
            let ticks = StringConsumer::new(ticks).try_read_integer_base::<u64>(0);
            if let Some(ticks) = ticks {
                profiling::start_timer(ticks);
                iconsole_print!(
                    CC_DEBUG,
                    "Profiling will automatically stop after {} ticks.",
                    ticks
                );
            } else {
                iconsole_print(
                    CC_ERROR,
                    b"No valid amount of ticks was given, profiling will not stop automatically.",
                );
            }
        }
    } else if profiling::is_empty() {
        iconsole_print(CC_ERROR, b"No GRFs selected for profiling, did not start.");
    } else {
        iconsole_print(
            CC_ERROR,
            b"Did not start profiling for any GRFs, all selected GRFs are already profiling.",
        );
    }
}

/// The part of `IConsoleStdLibRegister` that registers this module's commands.
pub(crate) fn iconsole_std_lib_register(services: &Services) {
    let register = |name: &[u8], proc, hook| {
        console::cmd_register(name, IConsoleCmdProc::Rust(proc), hook);
    };
    console::cmd_register(b"help", IConsoleCmdProc::RustCaller(con_help), None);
    register(b"debug_level", con_debug_level, None);
    register(b"info_cmd", con_info_cmd, None);
    register(b"list_cmds", con_list_commands, None);
    register(b"list_aliases", con_list_aliases, None);
    register(b"script", con_script, None);
    register(b"alias", con_alias, None);

    /* NewGRF development stuff */
    register(
        b"newgrf_profile",
        con_newgrf_profile,
        Some(services.newgrf_developer_tool_hook),
    );
}
