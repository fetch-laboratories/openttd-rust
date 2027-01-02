/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the console hooks (`console_cmds.cpp`): all commands and aliases. The C++
//! `IConsoleStdLibRegister` is empty, and is where the harness adds commands of its own.
//!
//! A command gets no arguments when it is asked for its help, else its own name and what follows
//! it. It returns whether it understood them. It runs under the game-state mutex, also while a map
//! is generated, and holds no borrow of game state over a print, which can reach the network.

use self::network::{
    con_hook_client_only, con_hook_need_network, con_hook_need_non_dedicated_network,
    con_hook_server_only,
};
use crate::byte_strings::{native_str_equals_ignore_case, native_str_starts_with_ignore_case};
use crate::company_type::{CompanyID, MAX_COMPANIES};
use crate::console::IConsoleCmdProc::{Rust, RustCaller};
use crate::console::{
    self, ConsoleHookResult, IConsoleCmdProc, IConsoleHook, Threw, alias_get, cmd_get,
};
use crate::console_func::iconsole_print;
use crate::console_type::{CC_DEBUG, CC_DEFAULT, CC_ERROR, CC_HELP, CC_INFO, CC_WARNING};
use crate::debug::{Bytes, format};
use crate::fontcache;
use crate::gfx_type::{FontSize, FontSizes, TextColour, font_size_to_name};
use crate::network::{network_dedicated, network_server, networking};
use crate::newgrf::{GRFFile, grf_file_at, grf_files_size};
use crate::newgrf_profiling::{self as profiling, Selection, grf_file, printed_grfid};
use crate::openttd::GameMode;
use crate::script_instance::{Raised, ScriptUnwind};
use crate::session::game_mode;
use crate::settings_type::settings_client;
use crate::stdio::FileHandle;
use crate::timer_game_common::ConsoleException;
use crate::window_type::{WindowClass, WindowNumber};
use openttd_core::string_consumer::StringConsumer;

mod ai;
pub(crate) mod content;
mod dump_info;
mod files;
mod game;
mod network;
mod scripts;
#[cfg(test)]
mod tests;

/// Print the help of a command, whose lines are texts of their own. Returns true, as the command
/// then does.
fn help(lines: &[&str]) -> bool {
    for line in lines {
        iconsole_print(CC_HELP, line.as_bytes());
    }
    true
}

/// `ParseCompanyID`: a company as the player counts them, from 1.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`ParseType` casts the uint32_t to a CompanyID"
)]
fn parse_company_id(arg: &[u8]) -> Option<CompanyID> {
    let company_id = crate::integer::parse_integer(arg, 10, 32, false)? as u8;
    Some(CompanyID::from_base(if company_id <= MAX_COMPANIES {
        company_id.wrapping_sub(1)
    } else {
        company_id
    }))
}

/// Run `body`, which can raise a script's exception, with the slot of the command: both are the
/// `std::exception_ptr` of the C++ frame that rethrows.
fn unwinding<T>(
    exception: *mut ConsoleException,
    body: impl FnOnce(*mut ScriptUnwind) -> Result<T, Raised>,
) -> Result<T, Threw> {
    body(exception.cast()).map_err(|Raised| Threw)
}

/****************
 * command hooks
 ****************/

/// `ConHookNoNetwork`: check whether we are in singleplayer mode. Allows when no network is
/// active.
extern "C" fn con_hook_no_network(echo: bool) -> ConsoleHookResult {
    if networking() {
        if echo {
            iconsole_print(CC_ERROR, b"This command is forbidden in multiplayer.");
        }
        return ConsoleHookResult::CHR_DISALLOW;
    }
    ConsoleHookResult::CHR_ALLOW
}

/// `ConHookServerOrNoNetwork`: check if are either in singleplayer or a server. Allows iff we are
/// either in singleplayer or a server.
extern "C" fn con_hook_server_or_no_network(echo: bool) -> ConsoleHookResult {
    if networking() && !network_server() {
        if echo {
            iconsole_print(
                CC_ERROR,
                b"This command is only available to a network server.",
            );
        }
        return ConsoleHookResult::CHR_DISALLOW;
    }
    ConsoleHookResult::CHR_ALLOW
}

/// `ConHookNewGRFDeveloperTool`.
extern "C" fn con_hook_newgrf_developer_tool(echo: bool) -> ConsoleHookResult {
    if settings_client().gui.newgrf_developer_tools.get() {
        if game_mode() == GameMode::GM_MENU {
            if echo {
                iconsole_print(
                    CC_ERROR,
                    b"This command is only available in-game and in the editor.",
                );
            }
            return ConsoleHookResult::CHR_DISALLOW;
        }
        return con_hook_no_network(echo);
    }
    ConsoleHookResult::CHR_HIDE
}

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
            Bytes(grf_file(grf).filename()),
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

/// `ConClearBuffer`.
fn con_clear_buffer(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Clear the console buffer. Usage: 'clear'."]);
    }

    crate::window::installed::iconsole_clear_buffer();
    crate::window_func::set_window_dirty(WindowClass::WC_CONSOLE, WindowNumber::from_base(0));
    true
}

/// `ConEcho`.
fn con_echo(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Print back the first argument to the console. Usage: 'echo <arg>'."]);
    }

    let &[_, text, ..] = argv else {
        return false;
    };
    iconsole_print(CC_DEFAULT, text);
    true
}

/// `ConEchoC`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a colour below `TC_END` fits the uint16_t of a TextColour"
)]
fn con_echo_c(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Print back the first argument to the console in a given colour. Usage: 'echoc <colour> <arg2>'.",
        ]);
    }

    let &[_, colour, text, ..] = argv else {
        return false;
    };

    let begin = u32::from(TextColour::TC_BEGIN.to_underlying());
    let end = u32::from(TextColour::TC_END.to_underlying());
    let colour = game::parse_uint(colour, 10).filter(|colour| (begin..end).contains(colour));
    let Some(colour) = colour else {
        iconsole_print!(
            CC_ERROR,
            "The colour must be a number between {} and {}.",
            begin,
            end - 1
        );
        return true;
    };

    iconsole_print(TextColour::from_underlying(colour as u16), text);
    true
}

/// `SetFont`: change the font of a size: `font` is the name of the font, or path to the font, and
/// `size` the (requested) size of the font.
fn set_font(fontsize: FontSize, font: &[u8], size: u32) {
    if !fontcache::set_font(fontsize, font, size) {
        return;
    }

    crate::afterload::sequence::update_all_virt_coords(crate::services_assert::shared());
    crate::settings_table::reinit_all_windows(true);

    if crate::openttd::save_config() {
        crate::settings::config::save_to_config();
    }
}

/// The name and the size that `GetFontCacheSubSetting(fs)` requests.
#[expect(unsafe_code, reason = "a copy of the serialized settings")]
pub(crate) fn font_setting(fs: FontSize) -> (Vec<u8>, u32) {
    let setting = fontcache::get_font_cache_sub_setting(fs);
    // SAFETY: The settings are a static under the game-state mutex; the borrow ends with the copy.
    unsafe { ((*setting).font.to_vec(), (*setting).size) }
}

/// Resolve `[<font name>] [<size>]` arguments for `ConFont`, keeping any omitted field from the
/// current setting of `argfs`.
pub(crate) fn parse_font_args(argfs: FontSize, mut arguments: &[&[u8]]) -> (Vec<u8>, u32) {
    let (setting_font, mut size) = font_setting(argfs);
    let mut font = setting_font.as_slice();

    /* For <name> we want a string. */
    if let Some(&first) = arguments.first()
        && game::parse_uint(first, 10).is_none()
    {
        font = first;
        arguments = &arguments[1..];
    }

    /* For <size> we want a number. */
    if let Some(v) = arguments.first().and_then(|arg| game::parse_uint(arg, 10)) {
        size = v;
    }

    (font.to_vec(), size)
}

/// Retry loading a configured non-sprite font for `fs` if it currently fell back to the built-in
/// sprite font, as `ConFont` does when inspecting each size.
pub(crate) fn reload_fallback_font(fs: FontSize) {
    if !font_setting(fs).0.is_empty() && fontcache::is_built_in_font(fs) {
        fontcache::load_font_caches(FontSizes::from_element(fs));
    }
}

/// `ConFont`.
fn con_font(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Manage the fonts configuration.",
            "Usage 'font'.",
            "  Print out the fonts configuration.",
            "  The \"Currently active\" configuration is the one actually in effect (after interface scaling and replacing unavailable fonts).",
            "  The \"Requested\" configuration is the one requested via console command or config file.",
            "Usage 'font [medium|small|large|mono] [<font name>] [<size>]'.",
            "  Change the configuration for a font.",
            "  Omitting an argument will keep the current value.",
            "  Set <font name> to \"\" for the default font. Note that <size> has no effect if the default font is in use, and fixed defaults are used instead.",
            "  If the sprite font is enabled in Game Options, it is used instead of the default font.",
            "  The <size> is automatically multiplied by the current interface scaling.",
        ]);
    }

    /* First argument must be a FontSize. */
    let argfs = match argv.get(1) {
        Some(name) => {
            let named = |fs: &FontSize| {
                native_str_equals_ignore_case(name, font_size_to_name(*fs).as_bytes())
            };
            let Some(argfs) = FontSizes::ALL.iter().find(named) else {
                return false;
            };
            Some(argfs)
        }
        None => None,
    };

    if let (Some(argfs), Some(arguments @ [_, ..])) = (argfs, argv.get(2..)) {
        let (font, size) = parse_font_args(argfs, arguments);
        set_font(argfs, &font, size);
    }

    for fs in FontSizes::ALL.iter() {
        /* Make sure all non sprite fonts are loaded. */
        reload_fallback_font(fs);
        iconsole_print!(CC_DEFAULT, "{} font:", font_size_to_name(fs));
        iconsole_print!(
            CC_DEFAULT,
            "Currently active: \"{}\", size {}",
            Bytes(&fontcache::get_font_name(fs)),
            fontcache::get_font_size(fs)
        );
        let (font, size) = font_setting(fs);
        iconsole_print!(CC_DEFAULT, "Requested: \"{}\", size {}", Bytes(&font), size);
    }

    true
}

/// `ConSetting`.
fn con_setting(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Change setting for all clients. Usage: 'setting <name> [<value>]'.",
            "Omitting <value> will print out the current value of the setting.",
        ]);
    }

    get_or_set_setting(argv, false)
}

/// `ConSettingNewgame`.
fn con_setting_newgame(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Change setting for the next game. Usage: 'setting_newgame <name> [<value>]'.",
            "Omitting <value> will print out the current value of the setting.",
        ]);
    }

    get_or_set_setting(argv, true)
}

/// Print the setting that `argv` names, or give it the value that follows the name.
/// `force_newgame` forces the newgame settings.
fn get_or_set_setting(argv: &[&[u8]], force_newgame: bool) -> bool {
    match argv {
        [_, name] => crate::settings::iconsole_get_setting(name, force_newgame),
        [_, name, value] => crate::settings::iconsole_set_setting(name, value, force_newgame),
        _ => return false,
    }

    true
}

/// `ConListSettings`.
fn con_list_settings(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List settings. Usage: 'list_settings [<pre-filter>]'."]);
    }

    if argv.len() > 2 {
        return false;
    }

    crate::settings::iconsole_list_settings(argv.get(1).copied().unwrap_or_default());
    true
}

/// `ConGamelogPrint`.
fn con_gamelog_print(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Print logged fundamental changes to the game since the start. Usage: 'gamelog'.",
        ]);
    }

    crate::gamelog::print_console();
    true
}

/// `ConFramerate`.
fn con_framerate(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Show frame rate and game speed information."]);
    }

    crate::framerate_type::con_print_framerate();
    true
}

/// `ConFramerateWindow`.
fn con_framerate_window(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["Open the frame rate window."]);
    }

    if network_dedicated() {
        iconsole_print(
            CC_ERROR,
            b"Can not open frame rate window on a dedicated server.",
        );
        return false;
    }

    crate::window::installed::show_framerate_window();
    true
}

/*******************************
 * console command registration
 *******************************/

/// A command: its name, its process and its hook.
type CommandRow = (&'static [u8], IConsoleCmdProc, Option<IConsoleHook>);

/// The commands of `IConsoleStdLibRegister`.
const COMMANDS: [CommandRow; 82] = [
    (b"help", RustCaller(con_help), None),
    (b"debug_level", Rust(con_debug_level), None),
    (b"info_cmd", Rust(con_info_cmd), None),
    (b"list_cmds", Rust(con_list_commands), None),
    (b"list_aliases", Rust(con_list_aliases), None),
    (b"script", Rust(con_script), None),
    (b"alias", Rust(con_alias), None),
    (
        b"newgrf_profile",
        Rust(con_newgrf_profile),
        Some(con_hook_newgrf_developer_tool),
    ),
    (b"echo", Rust(con_echo), None),
    (b"echoc", Rust(con_echo_c), None),
    (b"exec", RustCaller(scripts::con_exec), None),
    (b"schedule", Rust(scripts::con_schedule), None),
    (b"exit", Rust(game::con_exit), None),
    (b"part", Rust(game::con_part), None),
    (b"newgame", Rust(game::con_new_game), None),
    (b"restart", Rust(game::con_restart), None),
    (b"reload", Rust(game::con_reload), None),
    (b"getseed", Rust(game::con_get_seed), None),
    (b"getdate", Rust(game::con_get_date), None),
    (b"getsysdate", Rust(game::con_get_sys_date), None),
    (b"quit", Rust(game::con_exit), None),
    (
        b"resetengines",
        Rust(game::con_reset_engines),
        Some(con_hook_no_network),
    ),
    (
        b"reset_enginepool",
        Rust(game::con_reset_engine_pool),
        Some(con_hook_no_network),
    ),
    (b"return", Rust(scripts::con_return), None),
    (b"screenshot", Rust(game::con_screen_shot), None),
    (b"zoomto", Rust(game::con_zoom_to_level), None),
    (b"scrollto", Rust(game::con_scroll_to_tile), None),
    (b"load", Rust(files::con_load), None),
    (b"load_save", Rust(files::con_load), None),
    (b"load_scenario", Rust(files::con_load_scenario), None),
    (b"load_heightmap", Rust(files::con_load_heightmap), None),
    (b"rm", Rust(files::con_remove), None),
    (b"save", Rust(files::con_save), None),
    (b"saveconfig", Rust(files::con_save_config), None),
    (b"ls", Rust(files::con_list_files), None),
    (b"list_saves", Rust(files::con_list_files), None),
    (b"list_scenarios", Rust(files::con_list_scenarios), None),
    (b"list_heightmaps", Rust(files::con_list_heightmaps), None),
    (b"cd", Rust(files::con_change_directory), None),
    (b"pwd", Rust(files::con_print_working_directory), None),
    (b"clear", Rust(con_clear_buffer), None),
    (b"font", Rust(con_font), None),
    (b"setting", Rust(con_setting), None),
    (b"setting_newgame", Rust(con_setting_newgame), None),
    (b"list_settings", Rust(con_list_settings), None),
    (b"gamelog", Rust(con_gamelog_print), None),
    (b"rescan_newgrf", Rust(game::con_rescan_newgrf), None),
    (b"list_dirs", Rust(files::con_list_dirs), None),
    (b"list_ai_libs", Rust(ai::con_list_ai_libs), None),
    (b"list_ai", Rust(ai::con_list_ai), None),
    (b"reload_ai", RustCaller(ai::con_reload_ai), None),
    (b"rescan_ai", RustCaller(ai::con_rescan_ai), None),
    (b"start_ai", RustCaller(ai::con_start_ai), None),
    (b"stop_ai", Rust(ai::con_stop_ai), None),
    (b"list_game", Rust(ai::con_list_game), None),
    (b"list_game_libs", Rust(ai::con_list_game_libs), None),
    (b"rescan_game", RustCaller(ai::con_rescan_game), None),
    (b"companies", Rust(game::con_companies), None),
    /* networking functions */
    /*** Networking commands ***/
    (b"say", Rust(network::con_say), Some(con_hook_need_network)),
    (
        b"say_company",
        Rust(network::con_say_company),
        Some(con_hook_need_network),
    ),
    (
        b"say_client",
        Rust(network::con_say_client),
        Some(con_hook_need_network),
    ),
    (
        b"connect",
        Rust(network::con_network_connect),
        Some(con_hook_client_only),
    ),
    (
        b"clients",
        Rust(network::con_network_clients),
        Some(con_hook_need_network),
    ),
    (
        b"status",
        Rust(network::con_status),
        Some(con_hook_server_only),
    ),
    (
        b"server_info",
        Rust(network::con_server_info),
        Some(con_hook_server_only),
    ),
    (
        b"reconnect",
        Rust(network::con_network_reconnect),
        Some(con_hook_client_only),
    ),
    (
        b"rcon",
        RustCaller(network::con_rcon),
        Some(con_hook_need_network),
    ),
    (
        b"join",
        Rust(network::con_join_company),
        Some(con_hook_need_non_dedicated_network),
    ),
    (
        b"move",
        Rust(network::con_move_client),
        Some(con_hook_server_only),
    ),
    (
        b"reset_company",
        Rust(network::con_reset_company),
        Some(con_hook_server_only),
    ),
    (
        b"client_name",
        Rust(network::con_client_nick_change),
        Some(con_hook_server_only),
    ),
    (b"kick", Rust(network::con_kick), Some(con_hook_server_only)),
    (b"ban", Rust(network::con_ban), Some(con_hook_server_only)),
    (
        b"unban",
        Rust(network::con_unban),
        Some(con_hook_server_only),
    ),
    (
        b"banlist",
        Rust(network::con_ban_list),
        Some(con_hook_server_only),
    ),
    (
        b"pause",
        Rust(game::con_pause_game),
        Some(con_hook_server_or_no_network),
    ),
    (
        b"unpause",
        Rust(game::con_unpause_game),
        Some(con_hook_server_or_no_network),
    ),
    (
        b"authorized_key",
        Rust(network::con_network_authorized_key),
        Some(con_hook_server_only),
    ),
    /* debugging stuff */
    (b"fps", Rust(con_framerate), None),
    (b"fps_wnd", Rust(con_framerate_window), None),
    /* NewGRF development stuff */
    (
        b"reload_newgrfs",
        RustCaller(game::con_newgrf_reload),
        Some(con_hook_newgrf_developer_tool),
    ),
    (b"dump_info", Rust(dump_info::con_dump_info), None),
];

/// The aliases of `IConsoleStdLibRegister`, and the command lines they stand for.
const ALIASES: [(&[u8], &[u8]); 32] = [
    (b"dir", b"ls"),
    (b"del", b"rm %+"),
    (b"newmap", b"newgame"),
    (b"patch", b"setting %+"),
    (b"set", b"setting %+"),
    (b"set_newgame", b"setting_newgame %+"),
    (b"list_patches", b"list_settings %+"),
    (b"developer", b"setting developer %+"),
    (b"players", b"companies"),
    /*** Networking commands ***/
    (b"say_player", b"say_company %+"),
    (b"info", b"server_info"),
    (b"spectate", b"join 255"),
    (b"clean_company", b"reset_company %A"),
    (b"ak", b"authorized_key %+"),
    (b"net_frame_freq", b"setting frame_freq %+"),
    (b"net_sync_freq", b"setting sync_freq %+"),
    (b"server_pw", b"setting server_password %+"),
    (b"server_password", b"setting server_password %+"),
    (b"rcon_pw", b"setting rcon_password %+"),
    (b"rcon_password", b"setting rcon_password %+"),
    (b"name", b"setting client_name %+"),
    (b"server_name", b"setting server_name %+"),
    (b"server_port", b"setting server_port %+"),
    (b"max_clients", b"setting max_clients %+"),
    (b"max_companies", b"setting max_companies %+"),
    (b"max_join_time", b"setting max_join_time %+"),
    (b"pause_on_join", b"setting pause_on_join %+"),
    (b"autoclean_companies", b"setting autoclean_companies %+"),
    (b"autoclean_protected", b"setting autoclean_protected %+"),
    (b"restart_game_year", b"setting restart_game_year %+"),
    (b"min_players", b"setting min_active_clients %+"),
    (b"reload_cfg", b"setting reload_cfg %+"),
];

/// `IConsoleStdLibRegister`: register the commands and aliases, and the timer of `schedule`.
pub(crate) fn iconsole_std_lib_register() {
    for (name, proc, hook) in COMMANDS {
        console::cmd_register(name, proc, hook);
    }
    content::register();
    for (name, cmd) in ALIASES {
        console::alias_register(name, cmd);
    }

    /* debugging stuff */
    #[cfg(feature = "native-debug")]
    {
        console::cmd_register(b"resettile", Rust(game::con_reset_tile), None);
        console::alias_register(b"dbg_echo", b"echo %A; echo %B");
        console::alias_register(b"dbg_echo2", b"echo %!");
    }

    /* Register `dumpsmf` at startup on Windows, where static driver `MidiFile`s did so before `main`. */
    crate::music_driver::register_startup_console_commands();

    scripts::SCHEDULED_MONTHLY_TIMER.register_calendar();
}
