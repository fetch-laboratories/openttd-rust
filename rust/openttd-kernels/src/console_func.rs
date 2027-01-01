/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Console functions used outside of the console code (`console_func.h`): the console's start and
//! end, its output and its parser. `console.rs` has the state they work on, and its contract.
//!
//! A command can throw in ordinary play, as `reload_newgrfs` does for a script's error. So each
//! run of a command takes the slot of a C++ frame for the exception: `run_command` catches into
//! it, and [`Threw`] returns through every alias to the caller, which gives the frame back to C++.

use crate::console::{self, ConsoleHookResult, IConsoleAlias, Threw};
use crate::console_type::{CC_ERROR, CC_HELP, IConsoleModes};
use crate::debug::{Bytes, debug, get_log_prefix};
use crate::game_state::GameState;
use crate::gfx_type::{Colours, TextColour};
use crate::network_type::{AdminID, ClientID};
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::stdio;
use crate::string_type::StringValidationSettings;
use crate::timer_game_common::ConsoleException;
use crate::window::installed::{iconsole_gui_free, iconsole_gui_init, iconsole_gui_print};
use crate::window::rust_window::assert_none_borrowed;
use openttd_core::string_builder::put_utf8;
use openttd_core::string_consumer::StringConsumer;

/// Maximum number of recursion
const ICON_MAX_RECURSE: u32 = 10;

/// `_iconsole_mode`: whether the console is closed, open, or full screen.
static ICONSOLE_MODE: GameState<IConsoleModes> = GameState::new(IConsoleModes::ICONSOLE_FULL);

/// `_iconsole_mode`.
#[expect(unsafe_code, reason = "one load of the module's static")]
#[must_use]
pub fn iconsole_mode() -> IConsoleModes {
    // SAFETY: The game-state mutex or startup serializes console state.
    unsafe { ICONSOLE_MODE.get().read() }
}

/// `_iconsole_mode = mode`.
#[expect(unsafe_code, reason = "one store of the module's static")]
pub fn set_iconsole_mode(mode: IConsoleModes) {
    // SAFETY: The game-state mutex or startup serializes console state.
    unsafe { ICONSOLE_MODE.get().write(mode) };
}

/// `IConsoleInit`.
pub(crate) fn iconsole_init() {
    console::set_iconsole_output_file(None);
    console::reset_redirects();

    iconsole_gui_init();

    crate::console_cmds::iconsole_std_lib_register();
    (console::services().std_lib_register)();
}

/// `IConsoleFree`.
pub(crate) fn iconsole_free() {
    iconsole_gui_free();
    console::close_console_log_if_active();
}

/// `IsValidConsoleColour`: check whether the given [`TextColour`] is valid for console usage.
pub(crate) fn is_valid_console_colour(c: TextColour) -> bool {
    /* A normal text colour is used. */
    if !c.has_flag(TextColour::TC_IS_PALETTE_COLOUR) {
        return (TextColour::TC_BEGIN..TextColour::TC_END).contains(&c);
    }

    /* A text colour from the palette is used; must be the company
     * colour gradient, so it must be one of those. */
    (Colours::COLOUR_BEGIN.to_underlying()..Colours::COLOUR_END.to_underlying())
        .map(Colours::from_underlying)
        .any(|i| get_colour_gradient(i, ColourShade::SHADE_NORMAL).to_text_colour() == c)
}

/// `IConsoleCmdExec(command_string)` of a command that a player typed. What it throws ends the
/// game. The command may enter windows, close the console and load a game.
pub fn iconsole_exec_typed(command_string: &[u8]) {
    assert_none_borrowed();
    (console::services().cmd_exec)(ByteSpan::of(command_string));
}

/// `IConsolePrint(colour_code, string)`: handle the printing of text entered into the console
/// or redirected there by any other means.
///
/// Text can be redirected to other clients in a
/// network game as well as to a logfile. If the network server is a dedicated server, all
/// activities are also logged. All lines to print are added to a temporary buffer which can be
/// used as a history to print them onscreen.
pub fn iconsole_print(colour_code: TextColour, string: &[u8]) {
    native_assert!(is_valid_console_colour(colour_code));

    let client = console::redirect_console_to_client();
    if client != ClientID::INVALID_CLIENT_ID {
        /* Redirect the string to the client */
        crate::network_server::network_server_send_rcon(client, colour_code, string);
        return;
    }

    let admin = console::redirect_console_to_admin();
    if admin != AdminID::Invalid {
        crate::network_admin::network_server_send_admin_rcon(admin, colour_code, string);
        return;
    }

    /* Create a copy of the string, strip it of colours and invalid
     * characters and (when applicable) assign it to the console buffer */
    let str = crate::string_validation::make_valid(string, StringValidationSettings::EMPTY);

    if crate::network::network_dedicated() {
        crate::network_admin::network_admin_console(b"console", &str);
        let mut line = get_log_prefix(false).into_bytes();
        line.extend_from_slice(&str);
        line.push(b'\n');
        stdio::print(stdio::stdout(), &line);
        stdio::flush_file(stdio::stdout());
        console::iconsole_write_to_log_file(&str);
        return;
    }

    console::iconsole_write_to_log_file(&str);
    iconsole_gui_print(colour_code, &str);
}

/// `IConsolePrint(colour_code, format, args...)`: the formatting overload, which formats its
/// arguments as `fmt::format` does and prints the result. Native strings are formatted through
/// [`crate::debug::Bytes`].
macro_rules! iconsole_print_format {
    ($colour_code:expr, $($arg:tt)+) => {
        $crate::console_func::iconsole_print(
            $colour_code,
            &$crate::debug::format(format_args!($($arg)+)),
        )
    };
}
pub(crate) use iconsole_print_format as iconsole_print;

/// `IConsoleAliasExec`: an alias is just another name for a command, or for more commands.
/// Execute it as well. `alias` is the alias of the command, `tokens` are the parameters given to
/// the original command (0 is the first param), and `recurse_count` the number of re-entrant
/// calls to this function.
fn iconsole_alias_exec(
    alias: &IConsoleAlias,
    tokens: &[Vec<u8>],
    recurse_count: u32,
    exception: *mut ConsoleException,
) -> Result<(), Threw> {
    debug!(console, 6, "Requested command is an alias; parsing...");

    if recurse_count > ICON_MAX_RECURSE {
        iconsole_print(
            CC_ERROR,
            b"Too many alias expansions, recursion limit reached.",
        );
        return Ok(());
    }

    let mut builder = Vec::new();

    let mut consumer = StringConsumer::new(&alias.cmdline);
    while consumer.any_bytes_left() {
        let Some(c) = consumer.try_read_utf8() else {
            iconsole_print!(
                CC_ERROR,
                "Alias '{}' ('{}') contains malformed characters.",
                Bytes(&alias.name),
                Bytes(&alias.cmdline)
            );
            return Ok(());
        };

        match u8::try_from(c) {
            // ' will double for ""
            Ok(b'\'') => builder.push(b'"'),

            // Cmd separator; execute previous and start new command
            Ok(b';') => {
                iconsole_cmd_exec(&builder, recurse_count, exception)?;

                builder.clear();
            }

            // Some or all parameters
            Ok(b'%') => {
                let c = consumer.read_utf8(|error| debug!(misc, 0, "{}", error));
                match u8::try_from(c) {
                    // All parameters separated: "[param 1]" "[param 2]"
                    Ok(b'+') => {
                        for (i, token) in tokens.iter().enumerate() {
                            if i != 0 {
                                builder.push(b' ');
                            }
                            builder.push(b'"');
                            builder.extend_from_slice(token);
                            builder.push(b'"');
                        }
                    }

                    // Merge the parameters to one: "[param 1] [param 2] [param 3...]"
                    Ok(b'!') => {
                        builder.push(b'"');
                        for (i, token) in tokens.iter().enumerate() {
                            if i != 0 {
                                builder.push(b' ');
                            }
                            builder.extend_from_slice(token);
                        }
                        builder.push(b'"');
                    }

                    // One specific parameter: %A = [param 1] %B = [param 2] ...
                    _ => {
                        let param = c.wrapping_sub(u32::from(b'A')) as usize;

                        let Some(token) = tokens.get(param) else {
                            iconsole_print(
                                CC_ERROR,
                                b"Too many or wrong amount of parameters passed to alias.",
                            );
                            iconsole_print!(
                                CC_HELP,
                                "Usage of alias '{}': '{}'.",
                                Bytes(&alias.name),
                                Bytes(&alias.cmdline)
                            );
                            return Ok(());
                        };

                        builder.push(b'"');
                        builder.extend_from_slice(token);
                        builder.push(b'"');
                    }
                }
            }

            _ => put_utf8(&mut builder, c),
        }
    }

    iconsole_cmd_exec(&builder, recurse_count, exception)
}

/// `IConsoleCmdExec`: execute a given command passed to us. First chop it up into individual
/// tokens (separated by spaces), then execute it if possible. `command_string` is the string to
/// be parsed and executed; `exception` takes what a command throws.
pub(crate) fn iconsole_cmd_exec(
    command_string: &[u8],
    recurse_count: u32,
    exception: *mut ConsoleException,
) -> Result<(), Threw> {
    if command_string.first() == Some(&b'#') {
        return Ok(()); // comments
    }

    debug!(console, 4, "Executing cmdline: '{}'", Bytes(command_string));

    let mut builder = Vec::new();
    let mut consumer = StringConsumer::new(command_string);

    let mut tokens: Vec<Vec<u8>> = Vec::new();
    let mut found_token = false;
    let mut in_quotes = false;

    /* 1. Split up commandline into tokens, separated by spaces, commands
     * enclosed in "" are taken as one token. We can only go as far as the amount
     * of characters in our stream or the max amount of tokens we can handle */
    while consumer.any_bytes_left() {
        let Some(c) = consumer.try_read_utf8() else {
            iconsole_print!(
                CC_ERROR,
                "Command '{}' contains malformed characters.",
                Bytes(command_string)
            );
            return Ok(());
        };

        match u8::try_from(c) {
            // Token separator
            Ok(b' ') => {
                if !found_token {
                    continue;
                }

                if in_quotes {
                    put_utf8(&mut builder, c);
                    continue;
                }

                tokens.push(std::mem::take(&mut builder));
                found_token = false;
            }

            // Tokens enclosed in "" are one token
            Ok(b'"') => {
                in_quotes = !in_quotes;
                found_token = true;
            }

            // Escape character for ""
            Ok(b'\\') if consumer.read_utf8_if(u32::from(b'"')) => {
                put_utf8(&mut builder, u32::from(b'"'));
            }

            // Normal character
            _ => {
                put_utf8(&mut builder, c);
                found_token = true;
            }
        }
    }

    if found_token {
        tokens.push(builder);
    }

    for (i, token) in tokens.iter().enumerate() {
        debug!(console, 8, "Token {} is: '{}'", i, Bytes(token));
    }

    let Some(name) = tokens.first().filter(|name| !name.is_empty()) else {
        return Ok(()); // don't execute empty commands
    };
    /* 2. Determine type of command (cmd or alias) and execute
     * First try commands, then aliases. Execute
     * the found action taking into account its hooking code
     */
    /* The command may change the registry, so what runs is copied out of it first. */
    if let Some((proc, hook)) = console::cmd_get(name, |cmd| (cmd.proc, cmd.hook)) {
        match hook.map_or(ConsoleHookResult::CHR_ALLOW, |hook| hook(true)) {
            ConsoleHookResult::CHR_ALLOW => {
                let views: Vec<&[u8]> = tokens.iter().map(Vec::as_slice).collect();
                if !proc.call(&views, exception)? {
                    // index started with 0
                    proc.call(&[], exception)?; // if command failed, give help
                }
                return Ok(());
            }

            ConsoleHookResult::CHR_DISALLOW => return Ok(()),
            _ => {}
        }
    }

    if let Some(alias) = console::alias_get(name, |alias| alias.clone()) {
        return iconsole_alias_exec(&alias, &tokens[1..], recurse_count + 1, exception);
    }

    iconsole_print!(CC_ERROR, "Command '{}' not found.", Bytes(name));
    Ok(())
}

/* Exports for the C++ functions of console_func.h. */

/// `IConsolePrint`.
///
/// # Safety
/// `string` views live bytes.
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_console_print(colour_code: TextColour, string: ByteSpan) {
    // SAFETY: This function's contract.
    iconsole_print(colour_code, unsafe { string.bytes() });
}

/// `IConsoleCmdExec`: 0 when a command threw, with its exception in `exception`.
///
/// # Safety
/// `command_string` views live bytes, and `exception` is a live slot.
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_console_cmd_exec(
    command_string: ByteSpan,
    recurse_count: u32,
    exception: *mut ConsoleException,
) -> u8 {
    // SAFETY: This function's contract.
    let command_string = unsafe { command_string.bytes() };
    u8::from(iconsole_cmd_exec(command_string, recurse_count, exception).is_ok())
}

#[cfg(test)]
mod tests {
    use crate::console::{IConsoleCmdProc, Threw, alias_get, alias_register, cmd_register};
    use crate::console_type::{CC_DEFAULT, CC_WARNING};
    use crate::debug::Bytes;
    use crate::news_func::testing::{Effect, take};
    use crate::timer_game_common::ConsoleException;
    use std::cell::RefCell;

    thread_local! {
        static EXECUTED: RefCell<Vec<Vec<Vec<u8>>>> = const { RefCell::new(Vec::new()) };
    }

    /// Records its arguments; with the argument `fail` it throws.
    fn record(argv: &[&[u8]], _: *mut ConsoleException) -> Result<bool, Threw> {
        EXECUTED.with(|executed| {
            executed
                .borrow_mut()
                .push(argv.iter().map(|arg| arg.to_vec()).collect());
        });
        if argv.last() == Some(&&b"fail"[..]) {
            return Err(Threw);
        }
        Ok(true)
    }

    fn exec(command: &[u8]) -> (Result<(), Threw>, Vec<Vec<Vec<u8>>>) {
        let result = super::iconsole_cmd_exec(command, 0, std::ptr::null_mut());
        (result, EXECUTED.with(RefCell::take))
    }

    /// A command that throws ends the whole line it is in: what follows it in its alias and in
    /// the alias around that does not run, and the caller learns of the exception.
    #[test]
    fn a_throwing_command_ends_every_alias_around_it() {
        take();
        cmd_register(b"record", IConsoleCmdProc::RustCaller(record), None);
        alias_register(b"inner", b"record %A; record after");
        alias_register(b"outer", b"inner %A; record last");
        let line = |arg: &[u8]| vec![b"record".to_vec(), arg.to_vec()];
        assert_eq!(
            exec(b"outer one"),
            (Ok(()), vec![line(b"one"), line(b"after"), line(b"last")])
        );
        assert_eq!(exec(b"outer fail"), (Err(Threw), vec![line(b"fail")]));
        assert_eq!(take(), []);
    }

    /// An alias stops at a malformed character, before the command that holds it.
    #[test]
    fn a_malformed_alias_stops_where_it_is_malformed() {
        take();
        cmd_register(b"record", IConsoleCmdProc::RustCaller(record), None);
        alias_register(b"bad", b"record good; record \xFF");
        let line = vec![b"record".to_vec(), b"good".to_vec()];
        assert_eq!(exec(b"bad"), (Ok(()), vec![line]));
        assert_eq!(
            take(),
            [Effect::IConsolePrint(
                0x03,
                b"Alias 'bad' ('record good; record ') contains malformed characters.".to_vec()
            )]
        );
    }

    /// An alias whose own command replaces it finishes with the text it started with, and the
    /// next run has the new one.
    #[test]
    fn a_replaced_alias_finishes_with_its_old_text() {
        fn replace(_: &[&[u8]]) -> bool {
            alias_get(b"self", |alias| alias.cmdline = b"record new".to_vec()).is_some()
        }
        take();
        cmd_register(b"record", IConsoleCmdProc::RustCaller(record), None);
        cmd_register(b"replace", IConsoleCmdProc::Rust(replace), None);
        alias_register(b"self", b"replace; record old");
        let line = |arg: &[u8]| vec![vec![b"record".to_vec(), arg.to_vec()]];
        assert_eq!(exec(b"self"), (Ok(()), line(b"old")));
        assert_eq!(exec(b"self"), (Ok(()), line(b"new")));
    }

    /// The formatting overload prints the bytes `fmt::format` produces, and passes the colour
    /// through; both overloads drop the bytes `StrMakeValid` finds malformed.
    #[test]
    fn prints_formatted_bytes_in_the_given_colour() {
        take();
        let ip = b"h\xF6st";
        super::iconsole_print!(
            CC_WARNING,
            "Client #{} (IP: {}) is dropped because it fails to send valid acks.",
            7_u32,
            Bytes(ip)
        );
        super::iconsole_print(CC_DEFAULT, b"plain \xFF");
        assert_eq!(
            take(),
            [
                Effect::IConsolePrint(
                    0x0D,
                    b"Client #7 (IP: hst) is dropped because it fails to send valid acks.".to_vec()
                ),
                Effect::IConsolePrint(0x01, b"plain ".to_vec()),
            ]
        );
    }
}
