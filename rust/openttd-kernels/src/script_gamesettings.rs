/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and manipulate game settings (`script_gamesettings.cpp`): the disabled
//! vehicle types.

use crate::script_host;
use crate::script_vehicle::VehicleType;
use crate::services::Services;

/// `ScriptGameSettings::IsDisabledVehicleType`: checks whether the given vehicle-type is
/// disabled for companies.
pub(crate) fn is_disabled_vehicle_type(shared: &Services, vehicle_type: VehicleType) -> bool {
    let settings = shared.settings();
    match vehicle_type {
        VehicleType::VT_RAIL => settings.ai_disable_veh_train(),
        VehicleType::VT_ROAD => settings.ai_disable_veh_roadveh(),
        VehicleType::VT_WATER => settings.ai_disable_veh_ship(),
        VehicleType::VT_AIR => settings.ai_disable_veh_aircraft(),
        _ => true,
    }
}

/// [`is_disabled_vehicle_type`] for the native `ScriptGameSettings::IsDisabledVehicleType`
/// facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_game_settings_is_disabled_vehicle_type(
    s: &script_host::Services,
    vehicle_type: VehicleType,
) -> u8 {
    u8::from(is_disabled_vehicle_type(s.command.shared, vehicle_type))
}
