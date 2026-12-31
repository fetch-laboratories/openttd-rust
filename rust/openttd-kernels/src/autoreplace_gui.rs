/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `autoreplace_gui.cpp`: what the simulation tells the windows for replacing and for building
//! vehicles. The window itself is in `openttd-gui`.

use crate::company_func::local_company;
use crate::engine_type::EngineID;
use crate::fleet::{GroupServices, get_group_num_engines};
use crate::group_type::GroupID;
use crate::vehicle_type::VehicleType;
use crate::window_func::{invalidate_window_classes_data, invalidate_window_data};
use crate::window_type::{WindowClass, WindowNumber};

/// `InvalidateAutoreplaceWindow`: rebuild the left autoreplace list if an engine is removed or
/// added. `e` is the engine to check if it is removed or added, and `id_g` the group the engine
/// belongs to.
///
/// Note: this function only works if it is called either
/// - when a new vehicle is build, but before it's counted in `num_engines`
/// - when a vehicle is deleted and after it's subtracted from `num_engines`
/// - when not changing the count (used when changing replace orders)
pub(crate) fn invalidate_autoreplace_window(groups: &GroupServices, e: EngineID, id_g: GroupID) {
    let company = local_company(groups.shared());
    if get_group_num_engines(groups, company, id_g, e) == 0
        || get_group_num_engines(groups, company, GroupID::ALL_GROUP, e) == 0
    {
        /* We don't have any of this engine type.
         * Either we just sold the last one, we build a new one or we stopped replacing it.
         * In all cases, we need to update the left list */
        invalidate_window_data(
            WindowClass::WC_REPLACE_VEHICLE,
            WindowNumber::from(groups.engine(e).r#type()),
            1,
            false,
        );
    }
}

/// `AddRemoveEngineFromAutoreplaceAndBuildWindows`: when an engine of the type `type` is made
/// buildable or is removed from being buildable, add/remove it from the build/autoreplace lists.
pub(crate) fn add_remove_engine_from_autoreplace_and_build_windows(r#type: VehicleType) {
    // Update the autoreplace window
    invalidate_window_data(
        WindowClass::WC_REPLACE_VEHICLE,
        WindowNumber::from(r#type),
        0,
        false,
    );
    // The build windows needs updating as well
    invalidate_window_classes_data(WindowClass::WC_BUILD_VEHICLE, 0, false);
}
