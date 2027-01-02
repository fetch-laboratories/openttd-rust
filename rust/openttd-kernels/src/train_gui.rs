/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for trains (`train_gui.cpp`): the callback of its command. What draws is in `train_gui.rs` of
//! `openttd-gui`.

use crate::command::PostedCommand;
use crate::command_type::CommandCost;
use crate::network_command::CommandCallback;
use crate::table::strings::STR_NULL;
use crate::tile_type::TileIndex;
use crate::vehicle_base::is_stopped_in_depot;
use crate::vehicle_func::try_vehicles_on_tile;
use crate::vehicle_transactions::rail::CmdMoveRailVehicle;
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::window_func::invalidate_window_classes_data;
use crate::window_type::WindowClass;
use std::ops::ControlFlow;

/// `CcBuildWagon`: callback for building wagons. `result` is the result of the command, `new_veh_id`
/// the ID of the new vehicle, and `tile` the tile the command was executed on.
pub(crate) fn cc_build_wagon(result: &CommandCost, new_veh_id: VehicleID, tile: TileIndex) {
    if result.failed() {
        return;
    }

    let shared = crate::services_assert::shared();
    let physics = crate::movement::table(shared).train().physics;

    // find a locomotive in the depot.
    let mut found = None;
    // The non-deterministic order returned from VehiclesOnTile() does not matter here as there must
    // only be one locomotive for anything to happen.
    let one = try_vehicles_on_tile(shared.map(), tile, |v| {
        if v.r#type() != VehicleType::VEH_TRAIN {
            return ControlFlow::Continue(());
        }

        if v.is_front_engine() && is_stopped_in_depot(v, physics) {
            if found.is_some() {
                return ControlFlow::Break(()); // must be exactly one.
            }
            found = Some(v);
        }
        ControlFlow::Continue(())
    });
    if one.is_break() {
        return;
    }

    // if we found a loco,
    if let Some(found) = found {
        let last = found.last();
        // put the new wagon at the end of the loco.
        CmdMoveRailVehicle {
            src_veh: new_veh_id,
            dest_veh: last.index(),
            move_chain: false,
        }
        .post_at(last.tile(), STR_NULL, CommandCallback::NONE);
        invalidate_window_classes_data(WindowClass::WC_TRAINS_LIST, 0, false);
    }
}
