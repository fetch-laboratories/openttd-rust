/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Class that manipulates the user's viewport (`script/api/script_viewport.cpp`): the scroll
//! commands. `ScriptViewport::ScrollTo` stays native with the window code.

use crate::script_client::{self, ClientID};
use crate::script_company::{self, CompanyID};
use crate::script_error::{enforce_deity_mode, enforce_precondition};
use crate::script_game::is_multiplayer;
use crate::script_host::{self, Services};
use crate::script_map::is_valid_tile;
use crate::script_object::CommandPlan;
use crate::tile_type::TileIndex;
use crate::viewport_cmd::CmdScrollViewport;
use crate::viewport_type::ViewportScrollTarget;

/// `ScriptViewport::ScrollEveryoneTo`: scroll the viewport of all players to the given tile.
pub(crate) fn scroll_everyone_to(s: &Services, tile: TileIndex, plan: &mut CommandPlan) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_tile(&script_host::world(s), tile)) {
        return false;
    }

    plan.write(&CmdScrollViewport {
        tile,
        target: ViewportScrollTarget::VST_EVERYONE,
        r#ref: 0,
    });
    true
}

/// `ScriptViewport::ScrollCompanyClientsTo`: scroll the viewports of all players in the
/// company to the given tile.
pub(crate) fn scroll_company_clients_to(
    s: &Services,
    company: CompanyID,
    tile: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_tile(&script_host::world(s), tile)) {
        return false;
    }

    let company = script_company::resolve_company_id(s.command.shared, company);
    if !enforce_precondition(company != CompanyID::COMPANY_INVALID) {
        return false;
    }

    plan.write(&CmdScrollViewport {
        tile,
        target: ViewportScrollTarget::VST_COMPANY,
        r#ref: u32::from(script_company::from_script_company_id(company).base()),
    });
    true
}

/// `ScriptViewport::ScrollClientTo`: scroll the viewport of the client to the given tile.
pub(crate) fn scroll_client_to(
    s: &Services,
    client: ClientID,
    tile: TileIndex,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_precondition(is_multiplayer(s)) {
        return false;
    }
    if !enforce_deity_mode() {
        return false;
    }
    if !enforce_precondition(is_valid_tile(&script_host::world(s), tile)) {
        return false;
    }

    let client = script_client::resolve_client_id(s, client);
    if !enforce_precondition(client != ClientID::CLIENT_INVALID) {
        return false;
    }

    plan.write(&CmdScrollViewport {
        tile,
        target: ViewportScrollTarget::VST_CLIENT,
        r#ref: client.to_underlying(),
    });
    true
}

/// `ScriptViewport::ScrollEveryoneTo`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_viewport_scroll_everyone_to(
    plan: &mut CommandPlan,
    s: &Services,
    tile: TileIndex,
) -> u8 {
    u8::from(scroll_everyone_to(s, tile, plan))
}

/// `ScriptViewport::ScrollCompanyClientsTo`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_viewport_scroll_company_clients_to(
    plan: &mut CommandPlan,
    s: &Services,
    company: CompanyID,
    tile: TileIndex,
) -> u8 {
    u8::from(scroll_company_clients_to(s, company, tile, plan))
}

/// `ScriptViewport::ScrollClientTo`.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_viewport_scroll_client_to(
    plan: &mut CommandPlan,
    s: &Services,
    client: ClientID,
    tile: TileIndex,
) -> u8 {
    u8::from(scroll_client_to(s, client, tile, plan))
}
