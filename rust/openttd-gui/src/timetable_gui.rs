/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the window of a timetable (`timetable_gui.cpp`), which is C++ until #1512 ports it, needs of
//! a window of Rust.

use crate::date_gui::show_set_date_window;
use openttd_kernels::gui_api::{
    CmdSetTimetableStart, CommandCallback, EconomyYear, PostedCommand, VehicleID, WindowNumber,
    WindowRecord, WindowRef, economy_date, economy_year, get_start_tick_from_date,
};
use openttd_kernels::table::strings::STR_ERROR_CAN_T_TIMETABLE_VEHICLE;

/// `MAX_TIMETABLE_START_YEARS` (`timetable.h`): the maximum start date offset, in economy years.
const MAX_TIMETABLE_START_YEARS: i32 = 15;

/// Let the player choose the date at which the timetable of a vehicle starts, or those of all that
/// share its orders if `ctrl` is set. `parent` is the window of the timetable.
fn show_timetable_start_window(parent: WindowRef, v: VehicleID, ctrl: bool) {
    let year = economy_year();
    show_set_date_window(
        parent,
        WindowNumber::from(v),
        economy_date(),
        (
            year,
            year + EconomyYear::from_base(MAX_TIMETABLE_START_YEARS),
        ),
        Box::new(move |w, date| {
            CmdSetTimetableStart {
                veh_id: VehicleID::from_base(w.window_number().base().cast_unsigned()),
                timetable_all: ctrl,
                start_tick: get_start_tick_from_date(date),
            }
            .post(STR_ERROR_CAN_T_TIMETABLE_VEHICLE, CommandCallback::NONE);
        }),
    );
}

/// `ShowTimetableStartWindow`. It goes with #1512.
///
/// # Safety
/// `parent` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_timetable_start_window(
    parent: *mut WindowRecord,
    v: VehicleID,
    ctrl: bool,
) {
    let parent = WindowRef::from_ptr(parent).expect("a live window");
    show_timetable_start_window(parent, v, ctrl);
}
