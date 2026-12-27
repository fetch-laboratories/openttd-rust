/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The viewport commands (`viewport_cmd.h`): `CmdScrollViewport` (`viewport.cpp`).

use crate::command::PostedCommand;
use crate::command_type::{DoCommandFlag, DoCommandFlags};
use crate::company_func::current_company;
use crate::company_type::{CompanyID, Owner};
use crate::endian_buffer::command_args;
use crate::network_type::ClientID;
use crate::services::Cost;
use crate::tile_type::TileIndex;
use crate::viewport::movement::scroll_main_window_to_tile;
use crate::viewport::placing::reset_object_to_place;
use crate::viewport_type::ViewportScrollTarget;

/// The arguments of `CmdScrollViewport`: scroll players main viewport.
#[derive(Clone, Copy)]
pub(crate) struct CmdScrollViewport {
    /// Tile to center viewport on.
    pub(crate) tile: TileIndex,
    /// Who will be affected by the request.
    pub(crate) target: ViewportScrollTarget,
    /// Index of the company or client, depending on the scroll target.
    pub(crate) r#ref: u32,
}

command_args!(CMD_SCROLL_VIEWPORT: CmdScrollViewport { tile, target, r#ref });

impl PostedCommand for CmdScrollViewport {
    fn proc(&self, out: Cost<'_>, flags: DoCommandFlags) -> Self::Results {
        out.succeed_if(cmd_scroll_viewport(flags, *self));
    }
}

/// `CmdScrollViewport`: scroll players main viewport. Returns false for `CMD_ERROR`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`(CompanyID)ref` keeps the low byte"
)]
fn cmd_scroll_viewport(flags: DoCommandFlags, args: CmdScrollViewport) -> bool {
    let CmdScrollViewport {
        tile,
        target,
        r#ref,
    } = args;
    if current_company() != Owner::OWNER_DEITY {
        return false;
    }
    match target {
        ViewportScrollTarget::VST_EVERYONE => {}
        ViewportScrollTarget::VST_COMPANY => {
            let shared = crate::command_post::shared();
            if CompanyID::from_base((shared.local_company)()) != CompanyID::from_base(r#ref as u8) {
                return true;
            }
        }
        ViewportScrollTarget::VST_CLIENT => {
            if crate::network_client::own_client_id() != ClientID::from_underlying(r#ref) {
                return true;
            }
        }
        _ => return false,
    }

    if flags.test(DoCommandFlag::Execute) {
        reset_object_to_place();
        scroll_main_window_to_tile(tile, false);
    }
    true
}
