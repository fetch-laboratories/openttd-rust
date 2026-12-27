/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Everything to query and manipulate game settings (`script_gamesettings.cpp`).

use crate::math::clamp;
use crate::script_error::enforce_deity_or_company_mode_valid;
use crate::script_object::CommandPlan;
use crate::script_vehicle::VehicleType;
use crate::services::ByteSpan;
use crate::settings::get_setting_from_name;
use crate::settings_internal::{SettingDesc, SettingFlag};
use crate::settings_table::CmdChangeSetting;
use crate::settings_type::settings_game;

/// The setting of `IsValid`: a setting of the given name whose value is an integer.
fn valid_setting(setting: &[u8]) -> Option<&'static SettingDesc> {
    get_setting_from_name(setting).filter(|sd| sd.int().is_some())
}

/// `ScriptGameSettings::IsValid`: is the given game setting a valid setting for this instance of
/// `OpenTTD`?
fn is_valid(setting: &[u8]) -> bool {
    valid_setting(setting).is_some()
}

/// `ScriptGameSettings::GetValue`: gets the value of the game setting, -1 for one that is not
/// valid.
fn get_value(setting: &[u8]) -> i64 {
    valid_setting(setting).map_or(-1, |sd| {
        let settings = std::ptr::from_ref(settings_game());
        i64::from(sd.read_int(settings.cast_mut().cast()))
    })
}

/// `ScriptGameSettings::SetValue`: sets the value of the game setting. False, with no command
/// planned, for a setting that is not valid or not a game setting.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the clamped value converted to the command's int32_t"
)]
fn set_value(
    shared: &crate::services::Services,
    setting: &[u8],
    value: i64,
    plan: &mut CommandPlan,
) -> bool {
    if !enforce_deity_or_company_mode_valid(shared) {
        return false;
    }
    let Some(sd) = valid_setting(setting) else {
        return false;
    };

    if sd.test(SettingFlag::NoNetworkSync) {
        return false;
    }

    let value = clamp(value, i64::from(i32::MIN), i64::from(i32::MAX)) as i32;

    plan.write(&CmdChangeSetting {
        name: sd.name(),
        value,
    });
    true
}

/// [`is_valid`] for the native `ScriptGameSettings::IsValid` facade.
///
/// # Safety
/// `setting` denotes live bytes for this call.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_game_settings_is_valid(setting: ByteSpan) -> u8 {
    // SAFETY: This function's contract.
    u8::from(is_valid(unsafe { setting.bytes() }))
}

/// [`get_value`] for the native `ScriptGameSettings::GetValue` facade.
///
/// # Safety
/// `setting` denotes live bytes for this call.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_game_settings_get_value(setting: ByteSpan) -> i64 {
    // SAFETY: This function's contract.
    get_value(unsafe { setting.bytes() })
}

/// [`set_value`] for the native `ScriptGameSettings::SetValue` facade.
///
/// # Safety
/// `setting` denotes live bytes for this call.
#[expect(unsafe_code, reason = "the native facade's export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_script_game_settings_set_value(
    plan: &mut CommandPlan,
    s: &crate::script_host::Services,
    setting: ByteSpan,
    value: i64,
) -> u8 {
    // SAFETY: This function's contract.
    let setting = unsafe { setting.bytes() };
    u8::from(set_value(s.command.shared, setting, value, plan))
}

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
