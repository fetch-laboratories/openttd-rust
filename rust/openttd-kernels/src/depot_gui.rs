/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The GUI for depots (`depot_gui.cpp`): the callback of the command that clones a vehicle. The
//! window is C++ until #1511 PR 4.

use crate::command_type::Commands;
use crate::services::Cost;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleID;
use crate::window::installed::show_vehicle_view_window;

/// `CcCloneVehicle`: the callback after a vehicle is cloned. `result` is the result of the cloning
/// command, and `veh_id` the cloned vehicle.
pub(crate) fn cc_clone_vehicle(_cmd: Commands, result: Cost<'_>, veh_id: VehicleID) {
    if result.failed() {
        return;
    }

    show_vehicle_view_window(VehicleRef::get(veh_id));
}
