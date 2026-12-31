/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The console commands and hooks of a network game (`console_cmds.cpp`).

use super::{help, parse_company_id};
use crate::backup_type::CompanyBackup;
use crate::byte_strings::{native_str_equals_ignore_case, native_str_starts_with_ignore_case};
use crate::command::PostedCommand;
use crate::command_post::{company, network_frame};
use crate::company::{CmdCompanyAllowListCtrl, CompanyRef};
use crate::company_base::{get_num_items, is_human_id, is_valid_id};
use crate::company_type::{CompanyAllowListCtrlAction, CompanyID, MAX_COMPANIES};
use crate::console::{
    ConsoleHookResult, Threw, redirect_console_to_admin, redirect_console_to_client,
};
use crate::console_func::iconsole_print;
use crate::console_type::{CC_DEFAULT, CC_ERROR, CC_HELP, CC_INFO, CC_WARNING, CC_WHITE};
use crate::debug::Bytes;
use crate::network::{network_available, network_dedicated, network_server, networking};
use crate::network_base::ClientInfoRef;
use crate::network_client::{
    is_connected, network_client_request_move, network_is_valid_client_name, own_client_id,
    send_chat, send_rcon,
};
use crate::network_command::CommandCallback;
use crate::network_coordinator::network_server_invite_code;
use crate::network_internal::{NETWORK_BAN_LIST, StringList, network_spectator_count};
use crate::network_lifecycle::connect_game;
use crate::network_server::{
    network_company_has_clients, network_get_public_key_of_client, network_print_clients,
    network_server_change_client_name, network_server_do_move, network_server_kick_client,
    network_server_kick_or_ban_client_ip, network_server_kick_or_ban_ip, network_server_send_chat,
    network_server_show_status_to_console,
};
use crate::network_type::{
    AdminID, ClientID, DestType, NETWORK_PUBLIC_KEY_LENGTH, NetworkAction, NetworkAuthorizedKeys,
    add_authorized_key, authorized_keys_contain, remove_authorized_key,
};
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::strings_type::StringID;
use crate::timer_game_common::ConsoleException;
use openttd_core::byte_strings::{WHITESPACE_NO_NEWLINE, trim_view};

/// `ParseInteger(arg)`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`ParseInteger` gives a uint32_t"
)]
fn parse_integer(arg: &[u8]) -> Option<u32> {
    crate::integer::parse_integer(arg, 10, 32, false).map(|value| value as u32)
}

/// `ParseType<ClientID>`, whose fault the player is told.
fn parse_client_id(arg: &[u8]) -> Option<ClientID> {
    let client_id = parse_integer(arg).map(ClientID::from_underlying);
    if client_id.is_none() {
        iconsole_print(CC_ERROR, b"The given client-id is not a valid number.");
    }
    client_id
}

/// `ParseCompanyID`, whose fault the player is told.
fn parse_company(arg: &[u8]) -> Option<CompanyID> {
    let company_id = parse_company_id(arg);
    if company_id.is_none() {
        iconsole_print(CC_ERROR, b"The given company-id is not a valid number.");
    }
    company_id
}

/// The entry at a place of a process-wide list, copied, as a print can reach the network.
#[expect(unsafe_code, reason = "borrows a serialized list for the copy")]
fn entry(list: *const StringList, index: usize) -> Option<Vec<u8>> {
    // SAFETY: A live list that the game-state mutex serializes; the borrow ends with the copy.
    unsafe { (&*list).get(index).map(|entry| entry.to_vec()) }
}

/****************
 * command hooks
 ****************/

/// Allow the command if `allowed`, else say why not.
fn hook(echo: bool, allowed: bool, message: &[u8]) -> ConsoleHookResult {
    if allowed {
        return ConsoleHookResult::CHR_ALLOW;
    }
    if echo {
        iconsole_print(CC_ERROR, message);
    }
    ConsoleHookResult::CHR_DISALLOW
}

/// `NetworkAvailable`: check network availability and inform in console about failure of
/// detection.
fn is_network_available(echo: bool) -> bool {
    hook(
        echo,
        network_available(),
        b"You cannot use this command because there is no network available.",
    ) == ConsoleHookResult::CHR_ALLOW
}

/// `ConHookServerOnly`: check whether we are a server.
pub(super) extern "C" fn con_hook_server_only(echo: bool) -> ConsoleHookResult {
    if !is_network_available(echo) {
        return ConsoleHookResult::CHR_DISALLOW;
    }

    hook(
        echo,
        network_server(),
        b"This command is only available to a network server.",
    )
}

/// `ConHookClientOnly`: check whether we are a client in a network game.
pub(super) extern "C" fn con_hook_client_only(echo: bool) -> ConsoleHookResult {
    if !is_network_available(echo) {
        return ConsoleHookResult::CHR_DISALLOW;
    }

    hook(
        echo,
        !network_server(),
        b"This command is not available to a network server.",
    )
}

/// `ConHookNeedNetwork`: check whether we are in a multiplayer game.
pub(super) extern "C" fn con_hook_need_network(echo: bool) -> ConsoleHookResult {
    if !is_network_available(echo) {
        return ConsoleHookResult::CHR_DISALLOW;
    }

    hook(
        echo,
        networking() && (network_server() || is_connected()),
        b"Not connected. This command is only available in multiplayer.",
    )
}

/// `ConHookNeedNonDedicatedNetwork`: check whether we are in a multiplayer game and are playing,
/// i.e. we are not the dedicated server.
pub(super) extern "C" fn con_hook_need_non_dedicated_network(echo: bool) -> ConsoleHookResult {
    if !is_network_available(echo) {
        return ConsoleHookResult::CHR_DISALLOW;
    }

    hook(
        echo,
        !network_dedicated(),
        b"This command is not available to a dedicated network server.",
    )
}

/**********************************
 * Network Core Console Commands
 **********************************/

/// `ConKickOrBan`.
fn con_kick_or_ban(arg: &[u8], ban: bool, reason: &[u8]) -> bool {
    let n = if arg.iter().any(|&c| matches!(c, b'.' | b':')) {
        network_server_kick_or_ban_ip(arg, ban, reason)
    } else {
        // banning with ID
        let Some(client_id) = parse_client_id(arg) else {
            return true;
        };

        /* Don't kill the server, or the client doing the rcon. The latter can't be kicked because
         * kicking frees closes and subsequently free the connection related instances, which we
         * would be reading from and writing to after returning. So we would read or write data
         * from freed memory up till the segfault triggers. */
        if client_id == ClientID::CLIENT_ID_SERVER || client_id == redirect_console_to_client() {
            iconsole_print!(
                CC_ERROR,
                "You can not {} yourself!",
                if ban { "ban" } else { "kick" }
            );
            return true;
        }

        if ClientInfoRef::get_by_client_id(client_id).is_none() {
            iconsole_print(CC_ERROR, b"Invalid client-id.");
            return true;
        }

        if !ban {
            /* Kick only this client, not all clients with that IP */
            network_server_kick_client(client_id, reason);
            return true;
        }

        /* When banning, kick+ban all clients with that IP */
        network_server_kick_or_ban_client_ip(client_id, ban, reason)
    };

    if n == 0 {
        iconsole_print(
            CC_DEFAULT,
            if ban {
                b"Client not online, address added to banlist."
            } else {
                b"Client not found."
            },
        );
    } else {
        iconsole_print!(
            CC_DEFAULT,
            "{}ed {} client(s).",
            if ban { "Bann" } else { "Kick" },
            n
        );
    }

    true
}

/// What `kick` and `ban` do with their arguments: the client and maybe a reason.
fn kick_or_ban_with_reason(argv: &[&[u8]], ban: bool) -> bool {
    match *argv {
        /* No reason supplied for kicking */
        [_, client] => con_kick_or_ban(client, ban, b""),

        /* Reason for kicking supplied */
        [_, _, reason] if reason.len() >= 255 => {
            iconsole_print!(
                CC_ERROR,
                "Maximum kick message length is 254 characters. You entered {} characters.",
                reason.len()
            );
            false
        }
        [_, client, reason] => con_kick_or_ban(client, ban, reason),
        _ => false,
    }
}

/// `ConKick`.
pub(super) fn con_kick(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Kick a client from a network game. Usage: 'kick <ip | client-id> [<kick-reason>]'.",
            "For client-id's, see the command 'clients'.",
        ]);
    }

    kick_or_ban_with_reason(argv, false)
}

/// `ConBan`.
pub(super) fn con_ban(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Ban a client from a network game. Usage: 'ban <ip | client-id> [<ban-reason>]'.",
            "For client-id's, see the command 'clients'.",
            "If the client is no longer online, you can still ban their IP.",
        ]);
    }

    kick_or_ban_with_reason(argv, true)
}

/// `ConUnBan`.
#[expect(unsafe_code, reason = "searches and changes the serialized list")]
pub(super) fn con_unban(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Unban a client from a network game. Usage: 'unban <ip | banlist-index>'.",
            "For a list of banned IP's, see the command 'banlist'.",
        ]);
    }

    let &[_, arg] = argv else {
        return false;
    };

    /* Try by IP. */
    // SAFETY: The game-state mutex serializes the list; the borrow ends with the search.
    let found = unsafe {
        (&*NETWORK_BAN_LIST.get())
            .iter()
            .position(|ip| **ip == *arg)
    };

    /* Try by index. */
    let index = found.unwrap_or_else(|| {
        parse_integer(arg).unwrap_or(0).wrapping_sub(1) as usize // let it wrap
    });

    if let Some(ip) = entry(NETWORK_BAN_LIST.get(), index) {
        iconsole_print!(CC_DEFAULT, "Unbanned {}.", Bytes(&ip));
        // SAFETY: As above; a print leaves the list alone.
        unsafe { (&mut *NETWORK_BAN_LIST.get()).edit(|list| list.remove(index)) };
    } else {
        iconsole_print(CC_DEFAULT, b"Invalid list index or IP not in ban-list.");
        iconsole_print(
            CC_DEFAULT,
            b"For a list of banned IP's, see the command 'banlist'.",
        );
    }

    true
}

/// `ConBanList`.
pub(super) fn con_ban_list(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List the IP's of banned clients: Usage 'banlist'."]);
    }

    iconsole_print(CC_DEFAULT, b"Banlist:");

    let mut i = 0;
    while let Some(ip) = entry(NETWORK_BAN_LIST.get(), i) {
        i += 1;
        iconsole_print!(CC_DEFAULT, "  {}) {}", i, Bytes(&ip));
    }

    true
}

/// `ConRcon`.
pub(super) fn con_rcon(argv: &[&[u8]], exception: *mut ConsoleException) -> Result<bool, Threw> {
    if argv.is_empty() {
        return Ok(help(&[
            "Remote control the server from another client. Usage: 'rcon <password> <command>'.",
            "Remember to enclose the command in quotes, otherwise only the first parameter is sent.",
            "When your client's public key is in the 'authorized keys' for 'rcon', the password is not checked and may be '*'.",
        ]));
    }

    let &[_, password, command, ..] = argv else {
        return Ok(false);
    };

    if network_server() {
        crate::console_func::iconsole_cmd_exec(command, 0, exception)?;
    } else {
        send_rcon(password, command);
    }
    Ok(true)
}

/// `ConStatus`.
pub(super) fn con_status(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&["List the status of all clients connected to the server. Usage 'status'."]);
    }

    network_server_show_status_to_console();
    true
}

/// `ConServerInfo`.
pub(super) fn con_server_info(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "List current and maximum client/company limits. Usage 'server_info'.",
            "You can change these values by modifying settings 'network.max_clients' and 'network.max_companies'.",
        ]);
    }

    let network = &settings_client().network;
    iconsole_print!(
        CC_DEFAULT,
        "Invite code:                {}",
        Bytes(&network_server_invite_code())
    );
    iconsole_print!(
        CC_DEFAULT,
        "Current/maximum clients:    {:3}/{:3}",
        crate::network_game_info::clients_on(),
        network.max_clients.get()
    );
    iconsole_print!(
        CC_DEFAULT,
        "Current/maximum companies:  {:3}/{:3}",
        get_num_items(company()),
        network.max_companies.get()
    );
    iconsole_print!(
        CC_DEFAULT,
        "Current spectators:         {:3}",
        network_spectator_count()
    );

    true
}

/// `ConClientNickChange`.
pub(super) fn con_client_nick_change(argv: &[&[u8]]) -> bool {
    let &[_, client, new_name] = argv else {
        return help(&[
            "Change the nickname of a connected client. Usage: 'client_name <client-id> <new-name>'.",
            "For client-id's, see the command 'clients'.",
        ]);
    };

    let Some(client_id) = parse_client_id(client) else {
        return true;
    };

    if client_id == ClientID::CLIENT_ID_SERVER {
        iconsole_print(
            CC_ERROR,
            b"Please use the command 'name' to change your own name!",
        );
        return true;
    }

    if ClientInfoRef::get_by_client_id(client_id).is_none() {
        iconsole_print(CC_ERROR, b"Invalid client-id.");
        return true;
    }

    let client_name = trim_view(new_name, WHITESPACE_NO_NEWLINE);
    if !network_is_valid_client_name(client_name) {
        iconsole_print(CC_ERROR, b"Cannot give a client an empty name.");
        return true;
    }

    if !network_server_change_client_name(client_id, client_name) {
        iconsole_print(CC_ERROR, b"Cannot give a client a duplicate name.");
    }

    true
}

/// Whether a player can play as the company: one that exists, or the spectators. Else the player
/// is told.
fn can_play_as(company_id: CompanyID) -> bool {
    if !is_valid_id(company(), company_id) && company_id != CompanyID::COMPANY_SPECTATOR {
        iconsole_print!(
            CC_ERROR,
            "Company does not exist. Company-id must be between 1 and {}.",
            MAX_COMPANIES
        );
        return false;
    }
    true
}

/// `ConJoinCompany`.
pub(super) fn con_join_company(argv: &[&[u8]]) -> bool {
    let &[_, arg, ..] = argv else {
        return help(&[
            "Request joining another company. Usage: 'join <company-id>'.",
            "For valid company-id see company list, use 255 for spectator.",
        ]);
    };

    let Some(company_id) = parse_company(arg) else {
        return true;
    };

    let Some(info) = ClientInfoRef::get_by_client_id(own_client_id()) else {
        iconsole_print(CC_ERROR, b"You have not joined the game yet!");
        return true;
    };

    /* Check we have a valid company id! */
    if !can_play_as(company_id) {
        return true;
    }

    if info.client_playas() == company_id {
        iconsole_print(CC_ERROR, b"You are already there!");
        return true;
    }

    if company_id != CompanyID::COMPANY_SPECTATOR && !is_human_id(company(), company_id) {
        iconsole_print(CC_ERROR, b"Cannot join AI company.");
        return true;
    }

    if !info.can_join_company(company_id) {
        iconsole_print(CC_ERROR, b"You are not allowed to join this company.");
        return true;
    }

    /* non-dedicated server may just do the move! */
    if network_server() {
        network_server_do_move(ClientID::CLIENT_ID_SERVER, company_id);
    } else {
        network_client_request_move(company_id);
    }

    true
}

/// `ConMoveClient`.
pub(super) fn con_move_client(argv: &[&[u8]]) -> bool {
    let &[_, client, arg, ..] = argv else {
        return help(&[
            "Move a client to another company. Usage: 'move <client-id> <company-id>'.",
            "For valid client-id see 'clients', for valid company-id see 'companies', use 255 for moving to spectators.",
        ]);
    };

    let Some(client_id) = parse_client_id(client) else {
        return true;
    };
    let ci = ClientInfoRef::get_by_client_id(client_id);

    let Some(company_id) = parse_company(arg) else {
        return true;
    };

    /* check the client exists */
    let Some(ci) = ci else {
        iconsole_print(
            CC_ERROR,
            b"Invalid client-id, check the command 'clients' for valid client-id's.",
        );
        return true;
    };

    if !can_play_as(company_id) {
        return true;
    }

    if company_id != CompanyID::COMPANY_SPECTATOR && !is_human_id(company(), company_id) {
        iconsole_print(CC_ERROR, b"You cannot move clients to AI companies.");
        return true;
    }

    if ci.client_id() == ClientID::CLIENT_ID_SERVER && network_dedicated() {
        iconsole_print(CC_ERROR, b"You cannot move the server!");
        return true;
    }

    if ci.client_playas() == company_id {
        iconsole_print(
            CC_ERROR,
            b"You cannot move someone to where they already are!",
        );
        return true;
    }

    /* we are the server, so force the update */
    network_server_do_move(ci.client_id(), company_id);

    true
}

/// `ConResetCompany`.
pub(super) fn con_reset_company(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Remove an idle company from the game. Usage: 'reset_company <company-id>'.",
            "For company-id's, see the list of companies from the dropdown menu. Company 1 is 1, etc.",
        ]);
    }

    let &[_, arg] = argv else {
        return false;
    };

    let Some(index) = parse_company(arg) else {
        return true;
    };

    /* Check valid range */
    if !is_valid_id(company(), index) {
        iconsole_print!(
            CC_ERROR,
            "Company does not exist. company-id must be between 1 and {}.",
            MAX_COMPANIES
        );
        return true;
    }

    if !is_human_id(company(), index) {
        iconsole_print(CC_ERROR, b"Company is owned by an AI.");
        return true;
    }

    if network_company_has_clients(index) {
        iconsole_print(
            CC_ERROR,
            b"Cannot remove company: a client is connected to that company.",
        );
        return false;
    }
    let ci = ClientInfoRef::get_by_client_id(ClientID::CLIENT_ID_SERVER);
    native_assert!(ci.is_some());
    if ci.is_some_and(|ci| ci.client_playas() == index) {
        iconsole_print(
            CC_ERROR,
            b"Cannot remove company: the server is connected to that company.",
        );
        return true;
    }

    /* It is safe to remove this company */
    super::ai::post_delete(index);
    iconsole_print(CC_DEFAULT, b"Company deleted.");

    true
}

/// `ConNetworkClients`.
pub(super) fn con_network_clients(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Get a list of connected clients including their ID, name, company-id, and IP. Usage: 'clients'.",
        ]);
    }

    network_print_clients();

    true
}

/// `NetworkClientConnectGame`, with the default empty password.
fn network_client_connect_game(connection_string: &[u8], default_company: CompanyID) -> bool {
    let f = network_frame();
    connect_game(f, connection_string, default_company, b"")
}

/// `ConNetworkReconnect`.
#[expect(unsafe_code, reason = "borrows a live setting for its copy")]
pub(super) fn con_network_reconnect(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Reconnect to server to which you were connected last time. Usage: 'reconnect [<company-id>]'.",
            "Company 255 is spectator (default, if not specified), 254 means creating new company.",
            "All others are a certain company with Company 1 being #1.",
        ]);
    }

    let mut playas = CompanyID::COMPANY_SPECTATOR;
    if let Some(arg) = argv.get(1) {
        let Some(company_id) = parse_company(arg) else {
            return true;
        };
        if company_id.base() >= MAX_COMPANIES
            && company_id != CompanyID::COMPANY_NEW_COMPANY
            && company_id != CompanyID::COMPANY_SPECTATOR
        {
            return false;
        }
        playas = company_id;
    }

    // A copy: the join stores the setting anew.
    // SAFETY: The live setting, which nothing changes before the copy ends.
    let last_joined =
        unsafe { crate::owned_bytes::span(&settings_client().network.last_joined).bytes() }
            .to_vec();
    if last_joined.is_empty() {
        iconsole_print(CC_DEFAULT, b"No server for reconnecting.");
        return true;
    }

    /* Don't resolve the address first, just print it directly as it comes from the config file. */
    iconsole_print!(CC_DEFAULT, "Reconnecting to {} ...", Bytes(&last_joined));

    network_client_connect_game(&last_joined, playas)
}

/// `ConNetworkConnect`.
pub(super) fn con_network_connect(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Connect to a remote OTTD server and join the game. Usage: 'connect <ip>'.",
            "IP can contain port and company: 'IP[:Port][#Company]', eg: 'server.ottd.org:443#2'.",
            "Company #255 is spectator all others are a certain company with Company 1 being #1.",
        ]);
    }

    let &[_, connection_string, ..] = argv else {
        return false;
    };

    network_client_connect_game(connection_string, CompanyID::COMPANY_NEW_COMPANY)
}

/// Say `msg` as the server or as a client. The original gives whether an admin asked for it in the
/// place of the message's data, and leaves `from_admin` false.
fn say(action: NetworkAction, desttype: DestType, dest: u32, msg: &[u8]) {
    let dest = dest.cast_signed();
    if network_server() {
        let from_admin = redirect_console_to_admin() < AdminID::Invalid;
        network_server_send_chat(
            action,
            desttype,
            dest,
            msg,
            ClientID::CLIENT_ID_SERVER,
            i64::from(from_admin),
            false,
        );
    } else {
        send_chat(action, desttype, dest, msg, 0);
    }
}

/// `ConSay`.
pub(super) fn con_say(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Chat to your fellow players in a multiplayer game. Usage: 'say \"<msg>\"'.",
        ]);
    }

    let &[_, msg] = argv else {
        return false;
    };

    /* param does not matter */
    say(
        NetworkAction::NETWORK_ACTION_CHAT,
        DestType::DESTTYPE_BROADCAST,
        0,
        msg,
    );

    true
}

/// `ConSayCompany`.
pub(super) fn con_say_company(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Chat to a certain company in a multiplayer game. Usage: 'say_company <company-no> \"<msg>\"'.",
            "CompanyNo is the company that plays as company <companyno>, 1 through max_companies.",
        ]);
    }

    let &[_, arg, msg] = argv else {
        return false;
    };

    let Some(company_id) = parse_company(arg) else {
        return true;
    };

    if !is_valid_id(company(), company_id) {
        iconsole_print!(
            CC_DEFAULT,
            "Unknown company. Company range is between 1 and {}.",
            MAX_COMPANIES
        );
        return true;
    }

    say(
        NetworkAction::NETWORK_ACTION_CHAT_COMPANY,
        DestType::DESTTYPE_TEAM,
        u32::from(company_id.base()),
        msg,
    );

    true
}

/// `ConSayClient`.
pub(super) fn con_say_client(argv: &[&[u8]]) -> bool {
    if argv.is_empty() {
        return help(&[
            "Chat to a certain client in a multiplayer game. Usage: 'say_client <client-id> \"<msg>\"'.",
            "For client-id's, see the command 'clients'.",
        ]);
    }

    let &[_, arg, msg] = argv else {
        return false;
    };

    let Some(client_id) = parse_client_id(arg) else {
        return true;
    };

    say(
        NetworkAction::NETWORK_ACTION_CHAT_CLIENT,
        DestType::DESTTYPE_CLIENT,
        client_id.to_underlying(),
        msg,
    );

    true
}

/// `_console_cmd_authorized_keys`: all the known authorized keys with their name.
fn console_cmd_authorized_keys() -> [(&'static [u8], *mut NetworkAuthorizedKeys); 3] {
    let network = &settings_client().network;
    [
        (b"admin", network.admin_authorized_keys.as_ptr()),
        (b"rcon", network.rcon_authorized_keys.as_ptr()),
        (b"server", network.server_authorized_keys.as_ptr()),
    ]
}

/// `ConNetworkAuthorizedKeyAction`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct ConNetworkAuthorizedKeyAction(u8);

impl ConNetworkAuthorizedKeyAction {
    const CNAKA_LIST: Self = Self(0);
    const CNAKA_ADD: Self = Self(1);
    const CNAKA_REMOVE: Self = Self(2);
}

/// Whose keys an action is for.
#[derive(Clone, Copy)]
enum KeyOwner {
    /// Those of a setting.
    Setting(*mut NetworkAuthorizedKeys),
    /// A company's allow list, which only its command changes.
    Company(CompanyRef),
}

#[expect(unsafe_code, reason = "borrows of the serialized lists")]
impl KeyOwner {
    /// `authorized_keys->Contains(authorized_key)`.
    fn contains(self, key: &[u8]) -> bool {
        match self {
            // SAFETY: The live setting, serialized; the borrow ends with the search.
            Self::Setting(keys) => authorized_keys_contain(unsafe { &*keys }, key),
            Self::Company(c) => c.allow_list_contains(key),
        }
    }

    /// The key at a place of the list, copied.
    fn key(self, index: usize) -> Option<Vec<u8>> {
        match self {
            Self::Setting(keys) => entry(keys, index),
            Self::Company(c) => (index < c.allow_list_len()).then(|| {
                let mut key = Vec::new();
                c.copy_allow_list_key(index, &mut key);
                key
            }),
        }
    }

    /// `authorized_keys->Add(authorized_key)`.
    fn add(self, key: &[u8]) {
        match self {
            Self::Setting(keys) => {
                // SAFETY: As for the search; the key is a copy of the command's own.
                add_authorized_key(unsafe { &mut *keys }, key);
            }
            Self::Company(c) => post_allow_list(c, CompanyAllowListCtrlAction::CALCA_ADD, key),
        }
    }

    /// `authorized_keys->Remove(authorized_key)`.
    fn remove(self, key: &[u8]) {
        match self {
            Self::Setting(keys) => {
                // SAFETY: As for the addition.
                remove_authorized_key(unsafe { &mut *keys }, key);
            }
            Self::Company(c) => post_allow_list(c, CompanyAllowListCtrlAction::CALCA_REMOVE, key),
        }
    }
}

/// `Command<CMD_COMPANY_ALLOW_LIST_CTRL>::Post(action, authorized_key)` as the company.
fn post_allow_list(c: CompanyRef, action: CompanyAllowListCtrlAction, key: &[u8]) {
    let backup = CompanyBackup::with(c.index());
    CmdCompanyAllowListCtrl {
        action,
        public_key: key,
    }
    .post(StringID::from_base(0), CommandCallback::NONE);
    backup.restore();
}

/// `PerformNetworkAuthorizedKeyAction`.
fn perform_network_authorized_key_action(
    name: &[u8],
    keys: KeyOwner,
    action: ConNetworkAuthorizedKeyAction,
    authorized_key: &[u8],
) {
    let (key, name) = (Bytes(authorized_key), Bytes(name));
    match action {
        ConNetworkAuthorizedKeyAction::CNAKA_LIST => {
            iconsole_print!(CC_WHITE, "The authorized keys for {} are:", name);
            let mut i = 0;
            while let Some(ak) = keys.key(i) {
                i += 1;
                iconsole_print!(CC_INFO, "  {}", Bytes(&ak));
            }
        }

        ConNetworkAuthorizedKeyAction::CNAKA_ADD => {
            if keys.contains(authorized_key) {
                iconsole_print!(
                    CC_WARNING,
                    "Not added {} to {} as it already exists.",
                    key,
                    name
                );
                return;
            }

            keys.add(authorized_key);
            iconsole_print!(CC_INFO, "Added {} to {}.", key, name);
        }

        ConNetworkAuthorizedKeyAction::CNAKA_REMOVE => {
            if !keys.contains(authorized_key) {
                iconsole_print!(
                    CC_WARNING,
                    "Not removed {} from {} as it does not exist.",
                    key,
                    name
                );
                return;
            }

            keys.remove(authorized_key);
            iconsole_print!(CC_INFO, "Removed {} from {}.", key, name);
        }

        _ => {}
    }
}

/// The key that the player gave, which may be that of a client; `None` once they were told what is
/// wrong with it.
fn parse_authorized_key(arg: Option<&&[u8]>) -> Option<Vec<u8>> {
    let Some(&arg) = arg else {
        iconsole_print(CC_ERROR, b"You must enter the key.");
        return None;
    };

    let mut authorized_key = arg.to_vec();
    if native_str_starts_with_ignore_case(arg, b"client:") {
        authorized_key = parse_integer(&arg[7..])
            .map(|id| network_get_public_key_of_client(ClientID::from_underlying(id)))
            .unwrap_or_default();
        if authorized_key.is_empty() {
            iconsole_print(
                CC_ERROR,
                b"You must enter a valid client id; see 'clients'.",
            );
            return None;
        }
    }

    if authorized_key.len() != NETWORK_PUBLIC_KEY_LENGTH - 1 {
        iconsole_print(CC_ERROR, b"You must enter a valid authorized key.");
        return None;
    }
    Some(authorized_key)
}

/// `ConNetworkAuthorizedKey`.
pub(super) fn con_network_authorized_key(argv: &[&[u8]]) -> bool {
    let &[_, action_string, r#type, ref rest @ ..] = argv else {
        help(&[
            "List and update authorized keys. Usage: 'authorized_key list [type]|add [type] [key]|remove [type] [key]'.",
            "  list: list all the authorized keys of the given type.",
            "  add: add the given key to the authorized keys of the given type.",
            "  remove: remove the given key from the authorized keys of the given type; use 'all' to remove all authorized keys.",
            "Instead of a key, use 'client:<id>' to add/remove the key of that given client.",
        ]);

        let mut buffer = Vec::new();
        for (name, _) in console_cmd_authorized_keys() {
            buffer.extend_from_slice(b", ");
            buffer.extend_from_slice(name);
        }
        iconsole_print!(
            CC_HELP,
            "The supported types are: all{} and company:<id>.",
            Bytes(&buffer)
        );
        return true;
    };

    let is_action = |name: &[u8]| native_str_equals_ignore_case(action_string, name);
    let action = if is_action(b"list") {
        ConNetworkAuthorizedKeyAction::CNAKA_LIST
    } else if is_action(b"add") {
        ConNetworkAuthorizedKeyAction::CNAKA_ADD
    } else if is_action(b"remove") || is_action(b"delete") {
        ConNetworkAuthorizedKeyAction::CNAKA_REMOVE
    } else {
        iconsole_print(CC_WARNING, b"No valid action was given.");
        return false;
    };

    let authorized_key = if action == ConNetworkAuthorizedKeyAction::CNAKA_LIST {
        Vec::new()
    } else {
        match parse_authorized_key(rest.first()) {
            Some(authorized_key) => authorized_key,
            None => return false,
        }
    };

    if native_str_equals_ignore_case(r#type, b"all") {
        for (name, keys) in console_cmd_authorized_keys() {
            let keys = KeyOwner::Setting(keys);
            perform_network_authorized_key_action(name, keys, action, &authorized_key);
        }
        for c in CompanyRef::iterate(company()) {
            let name = format!("company:{}", u32::from(c.index().base()) + 1);
            perform_network_authorized_key_action(
                name.as_bytes(),
                KeyOwner::Company(c),
                action,
                &authorized_key,
            );
        }
        return true;
    }

    if native_str_starts_with_ignore_case(r#type, b"company:") {
        // `GetIfValid` takes the whole number, which wraps for 0.
        let c = parse_integer(&r#type[8..])
            .and_then(|value| u8::try_from(value.wrapping_sub(1)).ok())
            .and_then(|index| CompanyRef::get_if_valid(company(), CompanyID::from_base(index)));
        let Some(c) = c else {
            iconsole_print(
                CC_ERROR,
                b"You must enter a valid company id; see 'companies'.",
            );
            return false;
        };

        perform_network_authorized_key_action(
            r#type,
            KeyOwner::Company(c),
            action,
            &authorized_key,
        );
        return true;
    }

    for (name, keys) in console_cmd_authorized_keys() {
        if !native_str_equals_ignore_case(r#type, name) {
            continue;
        }

        let keys = KeyOwner::Setting(keys);
        perform_network_authorized_key_action(name, keys, action, &authorized_key);
        return true;
    }

    iconsole_print(CC_WARNING, b"No valid type was given.");
    false
}
