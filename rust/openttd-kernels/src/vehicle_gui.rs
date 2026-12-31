/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions related to the vehicle's GUIs (`vehicle_gui.h`) that the simulation calls. Those that
//! draw, and the windows, are in `vehicle_gui.rs` of `openttd-gui`.

use crate::cargo_type::CargoType;
use crate::command::PostedCommand;
use crate::command_type::Commands;
use crate::company_func::local_company;
use crate::engine_capabilities::can_carry_cargo;
use crate::game_state::GameState;
use crate::landscape::remap_coords;
use crate::network_command::CommandCallback;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, VehicleCallbackMask};
use crate::newgrf_commons::error_unknown_callback_result;
use crate::newgrf_spritegroup::RegisterSpan;
use crate::newgrf_text::get_grf_string_id;
use crate::newgrf_text_type::GRFStringID;
use crate::newgrf_vehicle::{get_vehicle_callback, invalidate_newgrf_cache};
use crate::services::Cost;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::strings_func::get_encoded_string;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_EMPTY, STR_ERROR_CAN_T_STOP_START_AIRCRAFT, STR_ERROR_CAN_T_STOP_START_ROAD_VEHICLE,
    STR_ERROR_CAN_T_STOP_START_SHIP, STR_ERROR_CAN_T_STOP_START_TRAIN, STR_VEHICLE_COMMAND_STARTED,
    STR_VEHICLE_COMMAND_STOPPED,
};
use crate::texteff::add_rising_text;
use crate::tilehighlight_type::HighLightStyle;
use crate::vehicle::{EngineRef, VehicleRef};
use crate::vehicle_base::VehState;
use crate::vehicle_transactions::CmdStartStopVehicle;
use crate::vehicle_type::{VehicleID, VehicleType};
use crate::viewport::movement::{cancel_follow, scroll_main_window_to};
use crate::viewport::placing::{callback_window, place_mode};
use crate::window::installed::show_vehicle_view_window;
use crate::window_func::get_main_window;
#[cfg(test)]
use crate::window_func::testing::{Effect, note};
use crate::window_gui::WindowRef;
use crate::window_type::WindowClass;

/// Special values for vehicle-related windows for the data parameter of
/// `InvalidateWindowData`. These values are used to communicate about order changes so
/// windows can do some smart updates.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VehicleInvalidateWindowData(i32);
crate::enum_type::impl_underlying!(VehicleInvalidateWindowData, i32; to_underlying);

impl VehicleInvalidateWindowData {
    /// Removed / replaced all orders (after deleting / sharing).
    pub const VIWD_REMOVE_ALL_ORDERS: Self = Self(-1);
    /// Other order modifications.
    pub const VIWD_MODIFY_ORDERS: Self = Self(-2);
    /// Vehicle composition was changed.
    pub const VIWD_CONSIST_CHANGED: Self = Self(-3);
    /// Autoreplace replaced the vehicle.
    pub const VIWD_AUTOREPLACE: Self = Self(-4);
}

/// `MAX_REFIT_CYCLE`: maximum number of refit cycles we try, to prevent infinite loops. And we store
/// only a byte anyway.
pub const MAX_REFIT_CYCLE: u32 = 256;

/// `subtypes` of `GetBestFittingSubType`: the subtypes used by the various parts of `v_for`. The
/// original keeps it from call to call, as this does, so that refits at stations allocate nothing.
static SUBTYPES: GameState<Vec<StringID>> = GameState::new(Vec::new());

/// Use [`SUBTYPES`]. `access` makes no call that leaves this module.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_subtypes<R>(access: impl FnOnce(&mut Vec<StringID>) -> R) -> R {
    // SAFETY: The game-state mutex is held, and the borrow ends before anything else runs.
    access(unsafe { &mut *SUBTYPES.get() })
}

/// Whether the engine carries cargo and names the subtypes of it by a callback.
fn has_cargo_suffix(e: EngineRef) -> bool {
    can_carry_cargo(e)
        && e.info()
            .callback_mask()
            .test(VehicleCallbackMask::CargoSuffix)
}

/// The parts from `v` on that belong to the same articulated engine.
fn articulated_parts(v: VehicleRef) -> impl Iterator<Item = VehicleRef> {
    std::iter::successors(Some(v), |v| {
        v.has_articulated_part()
            .then(|| v.get_next_articulated_part())
            .flatten()
    })
}

/// `GetBestFittingSubType`: get the best fitting subtype when 'cloning'/'replacing' `v_from` with
/// `v_for`. All articulated parts of both vehicles are tested to find a possibly shared subtype.
/// For `v_for` only vehicle refittable to `dest_cargo_type` are considered.
///
/// It changes and restores the cargo type and the subtype of the parts of `v_for`, invalidates their
/// `NewGRF` caches and runs callbacks.
#[expect(
    clippy::cast_possible_truncation,
    reason = "`GetBestFittingSubType` stores the cycle, which is below `MAX_REFIT_CYCLE`, in a byte"
)]
pub(crate) fn get_best_fitting_sub_type(
    v_from: VehicleRef,
    v_for: VehicleRef,
    dest_cargo_type: CargoType,
) -> u8 {
    let vs = crate::services_assert::shared().vehicles();
    let v_from = v_from.first_engine_part();
    let v_for = v_for.first_engine_part();

    // Create a list of subtypes used by the various parts of v_for
    with_subtypes(Vec::clear);
    for part in articulated_parts(v_from) {
        if !has_cargo_suffix(part.get_engine(vs)) {
            continue;
        }
        let subtype = get_cargo_subtype_text(part);
        with_subtypes(|subtypes| {
            if !subtypes.contains(&subtype) {
                subtypes.push(subtype);
            }
        });
    }

    if with_subtypes(|subtypes| subtypes.is_empty()) {
        return 0;
    }

    // Check whether any articulated part is refittable to 'dest_cargo_type' with a subtype listed in
    // 'subtypes'
    for v in articulated_parts(v_for) {
        let e = v.get_engine(vs);
        if !has_cargo_suffix(e) {
            continue;
        }
        if !e.info().refit_mask().has_bit(dest_cargo_type) && v.cargo_type() != dest_cargo_type {
            continue;
        }

        let old_cargo_type = v.cargo_type();
        let old_cargo_subtype = v.cargo_subtype();

        // Set the 'destination' cargo
        v.set_cargo_type(dest_cargo_type);

        // Cycle through the refits
        let mut found = None;
        for refit_cyc in 0..MAX_REFIT_CYCLE {
            v.set_cargo_subtype(refit_cyc as u8);

            // Make sure we don't pick up anything cached.
            invalidate_newgrf_cache(v.first());
            invalidate_newgrf_cache(v);

            let text = get_cargo_subtype_text(v);
            if text == STR_EMPTY {
                break;
            }

            if !with_subtypes(|subtypes| subtypes.contains(&text)) {
                continue;
            }

            // We found something matching.
            found = Some(refit_cyc as u8);
            break;
        }

        // Reset the vehicle's cargo type
        v.set_cargo_type(old_cargo_type);
        v.set_cargo_subtype(old_cargo_subtype);

        // Make sure we don't taint the vehicle.
        invalidate_newgrf_cache(v.first());
        invalidate_newgrf_cache(v);

        if let Some(subtype) = found {
            return subtype;
        }
    }

    0
}

/// `GetCargoSubtypeText`: get the cargo subtype text from `NewGRF` for the vehicle details window.
///
/// # Panics
/// The vehicle's engine has the callback, but no `NewGRF`.
#[must_use]
pub fn get_cargo_subtype_text(v: VehicleRef) -> StringID {
    let shared = crate::services_assert::shared();
    let vs = shared.vehicles();
    let e = v.get_engine(vs);
    if !e
        .info()
        .callback_mask()
        .test(VehicleCallbackMask::CargoSuffix)
    {
        return STR_EMPTY;
    }
    let mut regs100 = [0_i32; 1];
    let cb = get_vehicle_callback(
        vs.newgrf(),
        CallbackID::CBID_VEHICLE_CARGO_SUFFIX,
        0,
        0,
        v.engine_type(),
        Some(v),
        RegisterSpan::from(&mut regs100[..]),
    );
    let grf = e
        .get_grf(shared)
        .expect("the callback mask comes from the engine's NewGRF");
    if grf.grf_version() < 8 && cb == 0xFF {
        return STR_EMPTY;
    }
    if cb == CALLBACK_FAILED || cb == 0x400 {
        return STR_EMPTY;
    }
    if cb == 0x40F {
        return get_grf_string_id(
            grf.grfid(),
            GRFStringID::from_base(regs100[0].cast_unsigned()),
        );
    }
    if cb > 0x400 {
        error_unknown_callback_result(grf.grfid(), CallbackID::CBID_VEHICLE_CARGO_SUFFIX, cb);
        return STR_EMPTY;
    }
    get_grf_string_id(
        grf.grfid(),
        GRFStringID::GRFSTR_MISC_GRF_TEXT + u32::from(cb),
    )
}

/// `SetWindowWidgetDirty(WC_VEHICLE_VIEW, v->index, WID_VV_START_STOP)`.
pub(crate) fn set_start_stop_dirty(v: crate::vehicle::VehicleRef) {
    crate::window_func::set_window_widget_dirty(
        WindowClass::WC_VEHICLE_VIEW,
        crate::window_type::WindowNumber::from(v.index()),
        crate::widgets::WID_VV_START_STOP,
    );
}

/// `CcStartStopVehicle`: the callback after attempting to start/stop a vehicle. `result` is the
/// result of the start/stop command, and `veh_id` the vehicle.
pub(crate) fn cc_start_stop_vehicle(
    _cmd: Commands,
    result: Cost<'_>,
    veh_id: VehicleID,
    _evaluate_startstop_cb: bool,
) {
    if result.failed() {
        return;
    }

    let Some(v) = VehicleRef::get_if_valid(veh_id) else {
        return;
    };
    if !v.is_primary_vehicle() || v.owner() != local_company(shared()) {
        return;
    }

    let msg = if v.vehstatus().test(VehState::Stopped) {
        STR_VEHICLE_COMMAND_STOPPED
    } else {
        STR_VEHICLE_COMMAND_STARTED
    };
    let pt = remap_coords(v.x_pos(), v.y_pos(), v.z_pos());
    add_rising_text(get_encoded_string(msg, &[]), pt);
}

/// `StartStopVehicle`: executes `CMD_START_STOP_VEHICLE` for given vehicle. `texteffect` is
/// whether a texteffect should be shown.
pub fn start_stop_vehicle(v: VehicleRef, texteffect: bool) {
    native_assert!(v.is_primary_vehicle());
    // The row `VCT_CMD_START_STOP` of `_vehicle_msg_translation_table`.
    let message = match v.r#type() {
        VehicleType::VEH_TRAIN => STR_ERROR_CAN_T_STOP_START_TRAIN,
        VehicleType::VEH_ROAD => STR_ERROR_CAN_T_STOP_START_ROAD_VEHICLE,
        VehicleType::VEH_SHIP => STR_ERROR_CAN_T_STOP_START_SHIP,
        VehicleType::VEH_AIRCRAFT => STR_ERROR_CAN_T_STOP_START_AIRCRAFT,
        _ => not_reached(),
    };
    let callback = if texteffect {
        CommandCallback::CcStartStopVehicle
    } else {
        CommandCallback::NONE
    };
    CmdStartStopVehicle {
        veh_id: v.index(),
        evaluate_startstop_cb: false,
    }
    .post_at(v.tile(), message, callback);
}

/// `StartStopVehicle`, for the C++ depot window. It goes with #1511 PR 4.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_start_stop_vehicle(v: VehicleRef, texteffect: bool) {
    start_stop_vehicle(v, texteffect);
}

/// `StopGlobalFollowVehicle`: the main view no longer follows a vehicle that goes.
pub(crate) fn stop_global_follow_vehicle(v: VehicleRef) {
    #[cfg(test)]
    note(Effect::StopGlobalFollowVehicle(v.index()));
    let viewport = get_main_window().viewport_data();
    if viewport.follow_vehicle() == v.index() {
        // lock the main view on the vehicle's last position
        scroll_main_window_to(v.x_pos(), v.y_pos(), v.z_pos(), true);
        cancel_follow(viewport, WindowClass::WC_MAIN_WINDOW);
    }
}

/// `CcBuildPrimaryVehicle`: the callback after the construction attempt of a primary vehicle.
/// `result` indicates completion (or not) of the operation, and `new_veh_id` is the new vehicle.
pub(crate) fn cc_build_primary_vehicle(result: Cost<'_>, new_veh_id: VehicleID) {
    if result.failed() {
        return;
    }

    show_vehicle_view_window(VehicleRef::get(new_veh_id));
}

/// `_thd.GetCallbackWnd()`, which has the tool that selects a vehicle: closing it ends the tool.
fn callback_wnd() -> WindowRef {
    callback_window().expect("the window with the tool is open")
}

/// `VehicleClicked(v)`: dispatch a "vehicle selected" event if any window waits for it. Returns
/// whether any window accepted the vehicle.
#[must_use]
pub fn vehicle_clicked(v: VehicleRef) -> bool {
    if !place_mode().any(HighLightStyle::HT_VEHICLE) {
        return false;
    }

    let v = v.first();
    if !v.is_primary_vehicle() {
        return false;
    }

    callback_wnd().on_vehicle_select(v.index())
}

/// `VehicleClicked(begin, end)`: dispatch a "vehicle group selected" event if any window waits for
/// it. `vehicles` are live, and at least one. Returns whether any window accepted the vehicle group.
#[must_use]
pub fn vehicles_clicked(vehicles: &[VehicleID]) -> bool {
    native_assert!(!vehicles.is_empty());
    if !place_mode().any(HighLightStyle::HT_VEHICLE) {
        return false;
    }

    // If there is only one vehicle in the group, act as if we clicked a single vehicle
    if let &[v] = vehicles {
        return callback_wnd().on_vehicle_select(v);
    }

    callback_wnd().on_vehicles_select(vehicles)
}

/// `VehicleClicked(v)`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_vehicle_clicked(v: VehicleRef) -> u8 {
    vehicle_clicked(v).into()
}

/// `GetWindowClassForVehicleType`: get the window class for the vehicle list of the given
/// vehicle type. Works only for company buildable vehicle types.
#[must_use]
pub fn get_window_class_for_vehicle_type(vt: VehicleType) -> WindowClass {
    match vt {
        VehicleType::VEH_TRAIN => WindowClass::WC_TRAINS_LIST,
        VehicleType::VEH_ROAD => WindowClass::WC_ROADVEH_LIST,
        VehicleType::VEH_SHIP => WindowClass::WC_SHIPS_LIST,
        VehicleType::VEH_AIRCRAFT => WindowClass::WC_AIRCRAFT_LIST,
        _ => crate::services_assert::not_reached(),
    }
}

#[cfg(test)]
mod tests {
    use super::get_window_class_for_vehicle_type;
    use crate::vehicle_type::VehicleType;
    use crate::window_type::WindowClass;

    #[test]
    fn each_buildable_type_has_its_list_class() {
        for (vt, class) in [
            (VehicleType::VEH_TRAIN, WindowClass::WC_TRAINS_LIST),
            (VehicleType::VEH_ROAD, WindowClass::WC_ROADVEH_LIST),
            (VehicleType::VEH_SHIP, WindowClass::WC_SHIPS_LIST),
            (VehicleType::VEH_AIRCRAFT, WindowClass::WC_AIRCRAFT_LIST),
        ] {
            assert_eq!(get_window_class_for_vehicle_type(vt), class);
        }
    }
}
