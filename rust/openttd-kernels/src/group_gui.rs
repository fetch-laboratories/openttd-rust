/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for the group window (`group_gui.cpp`): the callbacks of its commands. The window is in
//! `group_gui.rs` of `openttd-gui`.

use crate::command_type::Commands;
use crate::group::GroupRef;
use crate::group_type::GroupID;
use crate::services::Cost;
use crate::services_assert::native_assert;
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::vehiclelist::VehicleListIdentifier;
use crate::window::installed;

/// `CcCreateGroup`: opens a 'Rename group' window for newly created group. `result` tells whether
/// the command succeeded, `new_group` is the ID of the created group, and `vt` the vehicle type.
pub(crate) fn cc_create_group(
    _: Commands,
    result: Cost<'_>,
    new_group: GroupID,
    vt: VehicleType,
    _: GroupID,
) {
    if result.failed() {
        return;
    }

    native_assert!(vt <= VehicleType::VEH_AIRCRAFT);
    installed::cc_create_group(new_group, vt);
}

/// `CcAddVehicleNewGroup`: open rename window after adding a vehicle to a new group via drag and
/// drop. `result` tells whether the command succeeded, and `new_group` is the ID of the created
/// group.
pub(crate) fn cc_add_vehicle_new_group(
    _: Commands,
    result: Cost<'_>,
    new_group: GroupID,
    _: GroupID,
    _: VehicleID,
    _: bool,
    _: VehicleListIdentifier,
) {
    if result.failed() {
        return;
    }

    let g = GroupRef::get(new_group);
    installed::cc_create_group(new_group, g.vehicle_type());
}
