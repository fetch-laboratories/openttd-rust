/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The console commands that list, start, stop and rescan AIs and Game Scripts
//! (`console_cmds.cpp`).

use super::{help, unwinding};
use crate::ai_config::get_config;
use crate::command::PostedCommand;
use crate::command_post::{company, network_server, networking, shared};
use crate::company::{CmdCompanyCtrl, CompanyRef};
use crate::company_type::{CompanyCtrlAction, CompanyID, CompanyRemoveReason, MAX_COMPANIES};
use crate::console::Threw;
use crate::console_func::iconsole_print;
use crate::console_type::{CC_DEFAULT, CC_ERROR};
use crate::network_command::CommandCallback;
use crate::network_type::ClientID;
use crate::openttd::GameMode;
use crate::script_config::{ScriptConfig, ScriptSettingSource};
use crate::script_info::ScriptInfoKind;
use crate::script_scanner::console_list;
use crate::session::game_mode;
use crate::settings_type::settings_game;
use crate::strings_type::StringID;
use crate::timer_game_common::ConsoleException;
use openttd_core::string_consumer::{SeparatorUsage, StringConsumer};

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

/// `PrintList`: print the list of a scanner's scripts line by line to the console
/// (`PrintLineByLine`).
fn print_list(kind: ScriptInfoKind, newest_only: bool) -> bool {
    let output = console_list(kind, newest_only);
    for line in output.split_inclusive(|&c| c == b'\n') {
        iconsole_print(CC_DEFAULT, line.strip_suffix(b"\n").unwrap_or(line));
    }
    true
}

/// `ConListAILibs`.
pub(super) fn con_list_ai_libs(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List installed AI libraries. Usage: 'list_ai_libs'."]);
    }

    print_list(ScriptInfoKind::AI_LIBRARY, true)
}

/// `ConListAI`.
pub(super) fn con_list_ai(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List installed AIs. Usage: 'list_ai'."]);
    }

    print_list(ScriptInfoKind::AI_INFO, false)
}

/// `ConListGameLibs`.
pub(super) fn con_list_game_libs(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List installed Game Script libraries. Usage: 'list_game_libs'."]);
    }

    print_list(ScriptInfoKind::GAME_LIBRARY, true)
}

/// `ConListGame`.
pub(super) fn con_list_game(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List installed Game Scripts. Usage: 'list_game'."]);
    }

    print_list(ScriptInfoKind::GAME_INFO, false)
}

/// Set the AI of `config` to the one `name` names, whose version may follow a dot, with its
/// settings if there are any; the message for the player where that fails.
fn choose_ai(
    config: &mut ScriptConfig,
    name: &[u8],
    settings: Option<&&[u8]>,
) -> Result<(), &'static [u8]> {
    config.change(Some(name.to_vec()), -1, false);

    /* If the name is not found, and there is a dot in the name,
     * try again with the assumption everything right of the dot is
     * the version the user wants to load. */
    if !config.has_script() {
        let mut consumer = StringConsumer::new(name);
        let name = consumer.read_until_char(b'.', SeparatorUsage::SKIP_ONE_SEPARATOR);
        if consumer.any_bytes_left() {
            let Some(version) = consumer.try_read_integer_base::<u32>(10) else {
                return Err(b"The version is not a valid number.");
            };
            config.change(Some(name.to_vec()), version.cast_signed(), true);
        }
    }

    if !config.has_script() {
        return Err(b"Failed to load the specified AI.");
    }
    if let Some(settings) = settings {
        config.string_to_settings(settings);
    }
    Ok(())
}

/// `ConStartAI`.
#[expect(
    unsafe_code,
    reason = "a borrow of the configuration the process-wide slots own"
)]
pub(super) fn con_start_ai(
    argv: &[&[u8]],
    exception: *mut ConsoleException,
) -> Result<bool, Threw> {
    if argv.is_empty() || argv.len() > 3 {
        return Ok(help(&[
            "Start a new AI. Usage: 'start_ai [<AI>] [<settings>]'.",
            "Start a new AI. If <AI> is given, it starts that specific AI (if found).",
            "If <settings> is given, it is parsed and the AI settings are set to that.",
        ]));
    }

    if game_mode() != GameMode::GM_NORMAL {
        iconsole_print(CC_ERROR, b"AIs can only be managed in a game.");
        return Ok(true);
    }

    let companies = company();
    if crate::company_base::get_num_items(companies) == usize::from(MAX_COMPANIES) {
        iconsole_print(CC_ERROR, b"Can't start a new AI (no more free slots).");
        return Ok(true);
    }
    if networking() && !network_server() {
        iconsole_print(CC_ERROR, b"Only the server can start a new AI.");
        return Ok(true);
    }
    if networking() && !settings_game().ai.ai_in_multiplayer.get() {
        iconsole_print(
            CC_ERROR,
            b"AIs are not allowed in multiplayer by configuration.",
        );
        iconsole_print(CC_ERROR, b"Switch AI -> AI in multiplayer to True.");
        return Ok(true);
    }
    if !crate::ai::can_start_new(companies) {
        iconsole_print(CC_ERROR, b"Can't start a new AI.");
        return Ok(true);
    }

    /* Find the next free slot */
    let mut n = CompanyID::Begin;
    for c in CompanyRef::iterate(companies) {
        if c.index() != n {
            break;
        }
        n.increment();
    }

    let config = get_config(n, ScriptSettingSource::SSS_DEFAULT);
    if let Some(name) = argv.get(1) {
        // SAFETY: `GetConfig` returns the live configuration of the slot, which only commands
        // and the script windows change, under the game-state mutex; the borrow ends with the
        // call, which reaches the scanner and no slot.
        let chosen = choose_ai(unsafe { &mut *config }, name, argv.get(2));
        if let Err(message) = chosen {
            iconsole_print(CC_ERROR, message);
            return Ok(true);
        }
    }

    /* Start a new AI company */
    post_new_ai(CompanyID::Invalid, exception)?;

    Ok(true)
}

/// `Command<CMD_COMPANY_CTRL>::Post(CCA_NEW_AI, company_id, CRR_NONE, INVALID_CLIENT_ID)`, whose
/// AI can throw.
fn post_new_ai(company_id: CompanyID, exception: *mut ConsoleException) -> Result<(), Threw> {
    let command = CmdCompanyCtrl {
        cca: CompanyCtrlAction::CCA_NEW_AI,
        company_id,
        reason: CompanyRemoveReason::CRR_NONE,
        client_id: ClientID::INVALID_CLIENT_ID,
    };
    unwinding(exception, |unwind| {
        command.post_unwinding(StringID::from_base(0), CommandCallback::NONE, unwind)
    })?;
    Ok(())
}

/// `Command<CMD_COMPANY_CTRL>::Post(CCA_DELETE, company_id, CRR_MANUAL, INVALID_CLIENT_ID)`.
fn post_delete(company_id: CompanyID) {
    CmdCompanyCtrl {
        cca: CompanyCtrlAction::CCA_DELETE,
        company_id,
        reason: CompanyRemoveReason::CRR_MANUAL,
        client_id: ClientID::INVALID_CLIENT_ID,
    }
    .post(StringID::from_base(0), CommandCallback::NONE);
}

/// The company of an AI that `reload_ai` and `stop_ai` act on, by its number `arg`; `None` when
/// the player was told why there is none. `client` is the message for a network client.
fn ai_company(arg: &[u8], client: &[u8]) -> Option<CompanyID> {
    if game_mode() != GameMode::GM_NORMAL {
        iconsole_print(CC_ERROR, b"AIs can only be managed in a game.");
        return None;
    }

    if networking() && !network_server() {
        iconsole_print(CC_ERROR, client);
        return None;
    }

    let Some(company_id) = parse_company_id(arg) else {
        iconsole_print(CC_ERROR, b"The given company-id is not a valid number.");
        return None;
    };

    if !crate::company_base::is_valid_id(company(), company_id) {
        iconsole_print!(
            CC_ERROR,
            "Unknown company. Company range is between 1 and {}.",
            MAX_COMPANIES
        );
        return None;
    }

    /* In singleplayer mode the player can be in an AI company, after cheating or loading network save with an AI in first slot. */
    if crate::company_base::is_human_id(company(), company_id)
        || company_id.base() == (shared().local_company)()
    {
        iconsole_print(CC_ERROR, b"Company is not controlled by an AI.");
        return None;
    }

    Some(company_id)
}

/// `ConReloadAI`.
pub(super) fn con_reload_ai(
    argv: &[&[u8]],
    exception: *mut ConsoleException,
) -> Result<bool, Threw> {
    let &[_, arg] = argv else {
        return Ok(help(&[
            "Reload an AI. Usage: 'reload_ai <company-id>'.",
            "Reload the AI with the given company id. For company-id's, see the list of companies from the dropdown menu. Company 1 is 1, etc.",
        ]));
    };

    let Some(company_id) = ai_company(arg, b"Only the server can reload an AI.") else {
        return Ok(true);
    };

    /* First kill the company of the AI, then start a new one. This should start the current AI again */
    post_delete(company_id);
    post_new_ai(company_id, exception)?;
    iconsole_print(CC_DEFAULT, b"AI reloaded.");

    Ok(true)
}

/// `ConStopAI`.
pub(super) fn con_stop_ai(argv: &[&[u8]]) -> bool {
    let &[_, arg] = argv else {
        return help(&[
            "Stop an AI. Usage: 'stop_ai <company-id>'.",
            "Stop the AI with the given company id. For company-id's, see the list of companies from the dropdown menu. Company 1 is 1, etc.",
        ]);
    };

    let Some(company_id) = ai_company(arg, b"Only the server can stop an AI.") else {
        return true;
    };

    /* Now kill the company of the AI. */
    post_delete(company_id);
    iconsole_print(CC_DEFAULT, b"AI stopped, company deleted.");

    true
}

/// `ConRescanAI`.
pub(super) fn con_rescan_ai(
    argv: &[&[u8]],
    exception: *mut ConsoleException,
) -> Result<bool, Threw> {
    if argv.is_empty() {
        return Ok(help(&[
            "Rescan the AI dir for scripts. Usage: 'rescan_ai'.",
        ]));
    }

    if networking() && !network_server() {
        iconsole_print(
            CC_ERROR,
            b"Only the server can rescan the AI dir for scripts.",
        );
        return Ok(true);
    }

    unwinding(exception, crate::ai::rescan)?;

    Ok(true)
}

/// `ConRescanGame`.
pub(super) fn con_rescan_game(
    argv: &[&[u8]],
    exception: *mut ConsoleException,
) -> Result<bool, Threw> {
    if argv.is_empty() {
        return Ok(help(&[
            "Rescan the Game Script dir for scripts. Usage: 'rescan_game'.",
        ]));
    }

    if networking() && !network_server() {
        iconsole_print(
            CC_ERROR,
            b"Only the server can rescan the Game Script dir for scripts.",
        );
        return Ok(true);
    }

    unwinding(exception, crate::game::rescan)?;

    Ok(true)
}
