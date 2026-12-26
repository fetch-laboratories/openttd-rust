/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The functions of windows that are still C++ and that Rust calls, one table for all. Each entry
//! goes when the window it opens is ported.
//!
//! Every entry is a synchronous call that can run handlers of windows, so no borrow of game or
//! window state lasts over one. The Rust function of each entry stands in the module of its
//! original header, but for that of `smallmap_gui.cpp`, which has no module yet.

use crate::game_state::ServiceSlot;
use crate::services::ByteSpan;
use crate::vehicle::VehicleRef;
use crate::window_gui::WindowRecord;

crate::abi::service_table! {
    fn abi_service_table;
    /// The functions of C++ windows.
    "OpenTTDWindowOpeners" ["window_openers"] => pub struct Openers {
        /// `DoZoomInOutWindow(how, w)`.
        pub do_zoom_in_out_window: extern "C" fn(u8, *mut WindowRecord) -> u8,
        /// `GuiShowTooltips(parent, EncodedString{text}, close_tooltip)`.
        pub gui_show_tooltips: extern "C" fn(*mut WindowRecord, ByteSpan, u8),
        /// `ShowVehicleViewWindow(v)`.
        pub show_vehicle_view_window: extern "C" fn(VehicleRef),
        /// `SmallMapWindow::SmallMapCenterOnCurrentPos()` of the small map, if it is open.
        pub small_map_center_on_current_pos: extern "C" fn(),
        /// `StartStopVehicle(v, texteffect)`.
        pub start_stop_vehicle: extern "C" fn(VehicleRef, bool),
        /// `VehicleClicked(v)`.
        pub vehicle_clicked: extern "C" fn(VehicleRef) -> u8,
    }
}

static OPENERS: ServiceSlot<Openers> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn openers() -> &'static Openers {
    // SAFETY: C++ binds its table before `main`, for the process.
    unsafe { OPENERS.table() }
}

/// Bind the native table.
///
/// # Safety
/// `openers` lives for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_window_openers_bind(openers: *const Openers) {
    OPENERS.exchange(openers);
}

/// `SmallMapWindow::SmallMapCenterOnCurrentPos` (`smallmap_gui.cpp`): center the small map on the
/// current center of the viewport, if it is open.
pub(crate) fn small_map_center_on_current_pos() {
    (openers().small_map_center_on_current_pos)();
}
