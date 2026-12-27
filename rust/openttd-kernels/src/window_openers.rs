/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The functions of windows that are still C++ and that Rust calls, one table for all. When its
//! window is ported an entry goes, or moves to `RustWindows` (`window/installed.rs`) if the core
//! calls it.
//!
//! Every entry is a synchronous call that can run handlers of windows, so no borrow of game or
//! window state lasts over one. The Rust function of each entry stands in the module of its
//! original header, or here if that has none yet.

use crate::company_type::CompanyID;
use crate::game_state::ServiceSlot;
use crate::industry_type::IndustryID;
use crate::services::ByteSpan;
use crate::station_type::StationID;
use crate::string_type::CharSetFilter;
use crate::strings_type::StringID;
use crate::textbuf_gui::QueryStringFlags;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleType;
use crate::window::rust_window::assert_none_borrowed;
use crate::window_gui::{WindowRecord, WindowRef};
use crate::window_type::WidgetID;

crate::abi::service_table! {
    fn abi_service_table;
    /// The functions of C++ windows.
    "OpenTTDWindowOpeners" ["window_openers"] => pub struct Openers {
        /// `DoZoomInOutWindow(how, w)`.
        pub do_zoom_in_out_window: extern "C" fn(u8, *mut WindowRecord) -> u8,
        /// `GuiShowTooltips(parent, EncodedString{text}, close_tooltip)`.
        pub gui_show_tooltips: extern "C" fn(*mut WindowRecord, ByteSpan, u8),
        /// `IConsoleClose()`.
        pub iconsole_close: extern "C" fn(),
        /// `IConsoleResize(w)`.
        pub iconsole_resize: extern "C" fn(*mut WindowRecord),
        /// `InitDepotWindowBlockSizes()`.
        pub init_depot_window_block_sizes: extern "C" fn(),
        /// `InitNewsItemStructs()`.
        pub init_news_item_structs: extern "C" fn(),
        /// `InitializeAirportGui()`.
        pub initialize_airport_gui: extern "C" fn(),
        /// `InitializeDockGui()`.
        pub initialize_dock_gui: extern "C" fn(),
        /// `InitializeGraphGui()`.
        pub initialize_graph_gui: extern "C" fn(),
        /// `InitializeMusic()`.
        pub initialize_music: extern "C" fn(),
        /// `InitializeObjectGui()`.
        pub initialize_object_gui: extern "C" fn(),
        /// `InitializeRailGui()`.
        pub initialize_rail_gui: extern "C" fn(),
        /// `InitializeRoadGui()`.
        pub initialize_road_gui: extern "C" fn(),
        /// `InitializeScriptGui()`.
        pub initialize_script_gui: extern "C" fn(),
        /// `NetworkInitChatMessage()`.
        pub network_init_chat_message: extern "C" fn(),
        /// `NetworkReInitChatBoxSize()`.
        pub network_reinit_chat_box_size: extern "C" fn(),
        /// `ShowCompany(company)`.
        pub show_company: extern "C" fn(CompanyID),
        /// `ShowDepotWindow(tile, type)`.
        pub show_depot_window: extern "C" fn(TileIndex, VehicleType),
        /// `ShowDropDownMenu(w, strings, selected, button, disabled_mask, hidden_mask, width)`, with
        /// the strings and their number.
        pub show_drop_down_menu: extern "C" fn(*mut WindowRecord, *const StringID, usize, i32, WidgetID, u32, u32, u32),
        /// `ShowFirstError()`.
        pub show_first_error: extern "C" fn(),
        /// `ShowIndustryViewWindow(industry)`.
        pub show_industry_view_window: extern "C" fn(IndustryID),
        /// `ShowQueryString(str, caption, maxsize, parent, afilter, flags)`.
        pub show_query_string: extern "C" fn(ByteSpan, StringID, u32, *mut WindowRecord, CharSetFilter, QueryStringFlags),
        /// `ShowStationViewWindow(station)`.
        pub show_station_view_window: extern "C" fn(StationID),
        /// `ShowTownViewWindow(town)`.
        pub show_town_view_window: extern "C" fn(TownID),
        /// `ShowVehicleViewWindow(v)`.
        pub show_vehicle_view_window: extern "C" fn(VehicleRef),
        /// `ShowWaypointWindow(Waypoint::Get(wp))`.
        pub show_waypoint_window: extern "C" fn(StationID),
        /// `SmallMapWindow::SmallMapCenterOnCurrentPos()` of the small map, if it is open.
        pub small_map_center_on_current_pos: extern "C" fn(),
        /// `StartStopVehicle(v, texteffect)`.
        pub start_stop_vehicle: extern "C" fn(VehicleRef, bool),
        /// `UnshowCriticalError()`.
        pub unshow_critical_error: extern "C" fn(),
        /// `VehicleClicked(v)`.
        pub vehicle_clicked: extern "C" fn(VehicleRef) -> u8,
    }
}

static OPENERS: ServiceSlot<Openers> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn openers() -> &'static Openers {
    assert_none_borrowed();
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

/// `ShowDropDownMenu` (`dropdown_func.h`): show a dropdown menu window near a widget of the window
/// `w`, which gets the choice as `on_dropdown_select(button, index in strings, ..)`.
///
/// `strings` are the items, `selected` the index of the initial selected item, and `button` the
/// widget that wants the menu. An item whose bit is set in `disabled_mask` is displayed, but not
/// selectable; one with its bit in `hidden_mask` is left out. `width` is the minimum width of the
/// menu, 0 by default in the original.
#[expect(dead_code, reason = "#1508 to #1519: the windows with a menu")]
pub(crate) fn show_drop_down_menu(
    w: WindowRef,
    strings: &[StringID],
    selected: i32,
    button: WidgetID,
    disabled_mask: u32,
    hidden_mask: u32,
    width: u32,
) {
    let (data, count) = (strings.as_ptr(), strings.len());
    let w = w.as_ptr();
    let show = openers().show_drop_down_menu;
    show(
        w,
        data,
        count,
        selected,
        button,
        disabled_mask,
        hidden_mask,
        width,
    );
}

/// `ShowStationViewWindow` (`station_func.h`): opens the window of a station.
pub(crate) fn show_station_view_window(station: StationID) {
    (openers().show_station_view_window)(station);
}

/// `ShowTownViewWindow` (`town.h`): opens the window of a town.
pub(crate) fn show_town_view_window(town: TownID) {
    (openers().show_town_view_window)(town);
}

/// `ShowWaypointWindow` (`waypoint_func.h`): show the window for the given waypoint.
pub(crate) fn show_waypoint_window(wp: StationID) {
    (openers().show_waypoint_window)(wp);
}

/// `ShowDepotWindow` (`depot_func.h`): opens the window of a depot or a hangar. It goes with #1511.
pub(crate) fn show_depot_window(tile: TileIndex, r#type: VehicleType) {
    (openers().show_depot_window)(tile, r#type);
}

/// `ShowIndustryViewWindow` (`industry.h`): opens the window of an industry. It goes with #1514.
pub(crate) fn show_industry_view_window(industry: IndustryID) {
    (openers().show_industry_view_window)(industry);
}

/// `ShowCompany` (`company_gui.h`): shows the window with the overview of the company. It goes with
/// #1515.
pub(crate) fn show_company(company: CompanyID) {
    (openers().show_company)(company);
}
