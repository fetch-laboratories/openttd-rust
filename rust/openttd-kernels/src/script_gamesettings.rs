/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and manipulate game settings (`script_gamesettings.cpp`): the disabled
//! vehicle types.

use crate::script_vehicle::VehicleType;
use crate::settings_type::settings_game;

/// `ScriptGameSettings::IsDisabledVehicleType`: checks whether the given vehicle-type is
/// disabled for companies.
pub(crate) fn is_disabled_vehicle_type(vehicle_type: VehicleType) -> bool {
    let settings = settings_game();
    match vehicle_type {
        VehicleType::VT_RAIL => settings.ai.ai_disable_veh_train.get(),
        VehicleType::VT_ROAD => settings.ai.ai_disable_veh_roadveh.get(),
        VehicleType::VT_WATER => settings.ai.ai_disable_veh_ship.get(),
        VehicleType::VT_AIR => settings.ai.ai_disable_veh_aircraft.get(),
        _ => true,
    }
}

/// [`is_disabled_vehicle_type`] for the native `ScriptGameSettings::IsDisabledVehicleType`
/// facade.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_script_game_settings_is_disabled_vehicle_type(
    vehicle_type: VehicleType,
) -> u8 {
    u8::from(is_disabled_vehicle_type(vehicle_type))
}
