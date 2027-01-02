/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the core needs of the windows that are Rust. They stand in the crate above this one,
//! `openttd-gui`, which installs a [`RustWindows`] before `main`. Nothing in the core names a
//! window's type, description or module.
//!
//! A function of a window that the core calls is a field here, and a function with the original's
//! name beside it, for the callers. One that is still C++ is a row of `window_openers.rs` instead.

use super::desc::RustWindowDesc;
use crate::company_type::CompanyID;
use crate::engine_type::EngineID;
use crate::error::{ErrorMessageData, WarningLevel};
use crate::geometry_type::{Dimension, Point};
use crate::gfx_type::TextColour;
use crate::goal_type::GoalQuestionType;
use crate::group_type::GroupID;
use crate::industry_type::IndustryID;
use crate::news_gui::NewsId;
use crate::news_type::NewsStyle;
use crate::signs_base::SignRef;
use crate::signs_type::SignID;
use crate::station_type::StationID;
use crate::story_type::StoryPageID;
use crate::strings_type::EncodedString;
use crate::textbuf_gui::QueryCallback;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::VehicleType;
use crate::window_gui::{TooltipCloseCondition, WindowRef};
use crate::window_type::WidgetID;
use std::sync::OnceLock;

/// The windows that are Rust, as the core sees them.
#[derive(Debug)]
pub struct RustWindows {
    /// The descriptions, sorted: the original's source file, the number of the description among
    /// those of that file, from 0, and the description.
    pub descs: &'static [(&'static str, u32, &'static RustWindowDesc)],
    /// `AskExitGame`.
    pub ask_exit_game: fn(),
    /// Retire `NewGRF` window references to `_all_grfs` before a scan frees the list.
    pub before_newgrf_scan: fn(),
    /// `BuildContentTypeStringList`.
    pub build_content_type_string_list: fn(),
    /// `CcCreateGroup(gid, veh_type)`.
    pub cc_create_group: fn(GroupID, VehicleType),
    /// `CenterSmallMapOnCurrentPos`.
    pub center_small_map_on_current_pos: fn(),
    /// `ClearErrorMessages`.
    pub clear_error_messages: fn(),
    /// `DeleteDepotHighlightOfVehicle`.
    pub delete_depot_highlight_of_vehicle: fn(VehicleRef),
    /// `DeleteGroupHighlightOfVehicle`.
    pub delete_group_highlight_of_vehicle: fn(VehicleRef),
    /// `DeleteRenameSignWindow`.
    pub delete_rename_sign_window: fn(SignID),
    /// `GetSmallMapStationMiddle`.
    pub get_small_map_station_middle: fn(WindowRef, i32, i32) -> Point,
    /// `GetToolbarMaximalImageSize`.
    pub get_toolbar_maximal_image_size: fn() -> Dimension,
    /// `GuiShowTooltips`.
    pub gui_show_tooltips: fn(Option<WindowRef>, &EncodedString, TooltipCloseCondition),
    /// `HandleClickOnSign`.
    pub handle_click_on_sign: fn(SignRef),
    /// `IConsoleClearBuffer`.
    pub iconsole_clear_buffer: fn(),
    /// `IConsoleClose`.
    pub iconsole_close: fn(),
    /// `IConsoleGUIFree`.
    pub iconsole_gui_free: fn(),
    /// `IConsoleGUIInit`.
    pub iconsole_gui_init: fn(),
    /// `IConsoleGUIPrint`.
    pub iconsole_gui_print: fn(TextColour, &[u8]),
    /// `IConsoleResize`.
    pub iconsole_resize: fn(WindowRef),
    /// `InitDepotWindowBlockSizes`.
    pub init_depot_window_block_sizes: fn(),
    /// `InitializeAirportGui`.
    pub initialize_airport_gui: fn(),
    /// `InitializeDockGui`.
    pub initialize_dock_gui: fn(),
    /// `InitializeGraphGui`.
    pub initialize_graph_gui: fn(),
    /// `InitializeGUI`.
    pub initialize_gui: fn(),
    /// `InitializeObjectGui`.
    pub initialize_object_gui: fn(),
    /// `IsNewsTickerShown`.
    pub is_news_ticker_shown: fn() -> bool,
    /// `IsOSKOpenedFor`.
    pub is_osk_opened_for: fn(WindowRef, WidgetID) -> bool,
    /// `InitializeRailGui`.
    pub initialize_rail_gui: fn(),
    /// `InitializeRoadGui`.
    pub initialize_road_gui: fn(),
    /// Open a `NewsWindow` for a news item (`ShowNewspaper`).
    pub open_news_window: fn(NewsId, NewsStyle),
    /// `ReinitGuiAfterToggleElrail`.
    pub reinit_gui_after_toggle_elrail: fn(bool),
    /// `InitializeRailGUI`.
    pub reset_rail_gui: fn(),
    /// `InitializeRoadGUI`.
    pub reset_road_toolbar: fn(),
    /// `ResetSignalVariant`.
    pub reset_signal_variant: fn(),
    /// `ScheduleErrorMessage`.
    pub schedule_error_message: fn(ErrorMessageData),
    /// `SetScreenshotWindowVisibility`.
    pub set_screenshot_window_visibility: fn(bool),
    /// `SetupColoursAndInitialWindow`.
    pub setup_colours_and_initial_window: fn(),
    /// Open `BootstrapBackground` and `BootstrapAskForDownloadWindow`.
    pub show_bootstrap_windows: fn(),
    /// `ShowBuyCompanyDialog`.
    pub show_buy_company_dialog: fn(CompanyID, bool),
    /// `ShowClientList`.
    pub show_client_list: fn(),
    /// `ShowCompany`.
    pub show_company: fn(CompanyID),
    /// `ShowCompanyFinances`.
    pub show_company_finances: fn(CompanyID),
    /// `ShowDepotWindow`.
    pub show_depot_window: fn(TileIndex, VehicleType),
    /// `ShowEndGameChart`.
    pub show_end_game_chart: fn(),
    /// `ShowEnginePreviewWindow`.
    pub show_engine_preview_window: fn(EngineID),
    /// `ShowErrorMessage`.
    pub show_error_message: fn(WarningLevel, ErrorMessageData),
    /// `ShowFirstError`.
    pub show_first_error: fn(),
    /// `ShowFramerateWindow`.
    pub show_framerate_window: fn(),
    /// `ShowGenerateWorldProgress`.
    pub show_generate_world_progress: fn(),
    /// `ShowGoalQuestion`.
    pub show_goal_question: fn(u16, GoalQuestionType, u32, EncodedString),
    /// `ShowIndustryViewWindow`.
    pub show_industry_view_window: fn(IndustryID),
    /// `ShowJoinStatusWindow`.
    pub show_join_status_window: fn(),
    /// `ShowNetworkAskRelay`.
    pub show_network_ask_relay: fn(Vec<u8>, Vec<u8>, Vec<u8>),
    /// `ShowNetworkAskSurvey`.
    pub show_network_ask_survey: fn(),
    /// `ShowNetworkNeedPassword`.
    pub show_network_need_password: fn(),
    /// `ShowNewGRFError`.
    pub show_newgrf_error: fn(),
    /// `ShowOnScreenKeyboard`.
    pub show_on_screen_keyboard: fn(WindowRef, WidgetID),
    /// `ShowQuery`.
    pub show_query:
        fn(EncodedString, EncodedString, Option<WindowRef>, Option<&'static QueryCallback>, bool),
    /// `ShowRenameSignWindow`.
    pub show_rename_sign_window: fn(SignRef),
    /// `ShowStoryBook`.
    pub show_story_book: fn(CompanyID, StoryPageID, bool),
    /// `ShowStationViewWindow`.
    pub show_station_view_window: fn(StationID),
    /// `ShowTownViewWindow`.
    pub show_town_view_window: fn(TownID),
    /// `ShowVehicleViewWindow`.
    pub show_vehicle_view_window: fn(VehicleRef),
    /// `ShowVitalWindows`.
    pub show_vital_windows: fn(),
    /// `ShowWaypointWindow`.
    pub show_waypoint_window: fn(StationID),
    /// `UnshowCriticalError`.
    pub unshow_critical_error: fn(),
    /// `UpdateNewGRFScanStatus`.
    pub update_newgrf_scan_status: fn(u32, Vec<u8>),
}

static WINDOWS: OnceLock<&'static RustWindows> = OnceLock::new();

/// Give the core the windows, before anything reads them. The first call counts.
pub fn install(windows: &'static RustWindows) {
    WINDOWS.get_or_init(|| windows);
}

/// The installed windows.
pub(crate) fn rust_windows() -> &'static RustWindows {
    let windows = WINDOWS.get();
    windows.expect("openttd_rust_gui_bind runs before main")
}

/// `AskExitGame` (`openttd.h`): ask whether to leave the game for the system.
pub(crate) fn ask_exit_game() {
    (rust_windows().ask_exit_game)();
}

/// Retire `NewGRF` window references to `_all_grfs` before a scan frees the list.
pub(crate) fn before_newgrf_scan() {
    (rust_windows().before_newgrf_scan)();
}

/// `BuildContentTypeStringList` (`network_content_gui.h`): rebuild the cached content-type strings
/// after a language change.
pub(crate) fn build_content_type_string_list() {
    (rust_windows().build_content_type_string_list)();
}

/// `CcCreateGroup(gid, veh_type)` (`group_gui.cpp`): opens a 'Rename group' window for newly created
/// group.
pub(crate) fn cc_create_group(gid: GroupID, veh_type: VehicleType) {
    (rust_windows().cc_create_group)(gid, veh_type);
}

/// `CenterSmallMapOnCurrentPos` (`smallmap_gui.h`): center the small map on the current center
/// of the viewport, if it is open.
pub(crate) fn center_small_map_on_current_pos() {
    (rust_windows().center_small_map_on_current_pos)();
}

/// `ClearErrorMessages` (`error.h`): clear all errors from the queue.
pub(crate) fn clear_error_messages() {
    (rust_windows().clear_error_messages)();
}

/// `DeleteDepotHighlightOfVehicle` (`depot_gui.cpp`): removes the highlight of a vehicle in a
/// depot window.
pub(crate) fn delete_depot_highlight_of_vehicle(v: VehicleRef) {
    (rust_windows().delete_depot_highlight_of_vehicle)(v);
}

/// `DeleteGroupHighlightOfVehicle` (`group_gui.h`): removes the highlight of a vehicle in a group
/// window.
pub(crate) fn delete_group_highlight_of_vehicle(v: VehicleRef) {
    (rust_windows().delete_group_highlight_of_vehicle)(v);
}

/// `DeleteRenameSignWindow` (`signs_func.h`): close the sign window associated with the given sign.
pub(crate) fn delete_rename_sign_window(sign: SignID) {
    (rust_windows().delete_rename_sign_window)(sign);
}

/// `GetSmallMapStationMiddle` (`smallmap_gui.h`): remap a Rust-computed station tile centre
/// `(x, y)` into smallmap screen coordinates.
pub(crate) fn get_small_map_station_middle(w: WindowRef, x: i32, y: i32) -> Point {
    (rust_windows().get_small_map_station_middle)(w, x, y)
}

/// `GetToolbarMaximalImageSize` (`toolbar_gui.cpp`): get maximal square size of a toolbar image.
pub(crate) fn get_toolbar_maximal_image_size() -> Dimension {
    (rust_windows().get_toolbar_maximal_image_size)()
}

/// `HandleClickOnSign` (`signs_func.h`): handle clicking on a sign.
pub(crate) fn handle_click_on_sign(si: SignRef) {
    (rust_windows().handle_click_on_sign)(si);
}

/// `IConsoleClearBuffer` (`console_internal.h`): forget the lines that the console shows.
pub(crate) fn iconsole_clear_buffer() {
    (rust_windows().iconsole_clear_buffer)();
}

/// `IConsoleClose` (`console_func.h`): close the in-game console.
pub(crate) fn iconsole_close() {
    (rust_windows().iconsole_close)();
}

/// `IConsoleGUIFree` (`console_internal.h`): free what the console shows.
pub(crate) fn iconsole_gui_free() {
    (rust_windows().iconsole_gui_free)();
}

/// `IConsoleGUIInit` (`console_internal.h`): start the console, with its first lines.
pub(crate) fn iconsole_gui_init() {
    (rust_windows().iconsole_gui_init)();
}

/// `IConsoleGUIPrint` (`console_internal.h`): show a line in the console.
pub(crate) fn iconsole_gui_print(colour_code: TextColour, str: &[u8]) {
    (rust_windows().iconsole_gui_print)(colour_code, str);
}

/// `IConsoleResize` (`console_gui.h`): change the size of the in-game console window after the
/// screen size changed, or the window state changed.
pub(crate) fn iconsole_resize(w: WindowRef) {
    (rust_windows().iconsole_resize)(w);
}

/// `InitDepotWindowBlockSizes` (`depot_gui.cpp`): set the size of the blocks in the depot window
/// so they are big enough for the vehicle sprites in the current game.
pub(crate) fn init_depot_window_block_sizes() {
    (rust_windows().init_depot_window_block_sizes)();
}

/// `InitializeAirportGui`: forget the airport that was chosen.
pub(crate) fn initialize_airport_gui() {
    (rust_windows().initialize_airport_gui)();
}

/// `InitializeDockGui`: forget the direction that was chosen for ship depots.
pub(crate) fn initialize_dock_gui() {
    (rust_windows().initialize_dock_gui)();
}

/// `InitializeGraphGui` (`graph_gui.cpp`): show every company and cargo in the graphs of a new
/// game.
pub(crate) fn initialize_graph_gui() {
    (rust_windows().initialize_graph_gui)();
}

/// `InitializeGUI` (`gui.h`): forget the orders and the grouping of the lists of vehicles.
pub(crate) fn initialize_gui() {
    (rust_windows().initialize_gui)();
}

/// `InitializeObjectGui`: reset all data of the object GUI.
pub(crate) fn initialize_object_gui() {
    (rust_windows().initialize_object_gui)();
}

/// `IsNewsTickerShown` (`statusbar_gui.h`): checks whether the news ticker is currently being used.
pub(crate) fn is_news_ticker_shown() -> bool {
    (rust_windows().is_news_ticker_shown)()
}

/// `IsOSKOpenedFor` (`querystring_gui.h`): check whether the OSK is opened for a specific editbox:
/// the editbox `button` of the window `w`.
pub(crate) fn is_osk_opened_for(w: WindowRef, button: WidgetID) -> bool {
    (rust_windows().is_osk_opened_for)(w, button)
}

/// `InitializeRailGui`: initialize rail building GUI settings.
pub(crate) fn initialize_rail_gui() {
    (rust_windows().initialize_rail_gui)();
}

/// `InitializeRoadGui`: initialize the settings of the pickers for roads.
pub(crate) fn initialize_road_gui() {
    (rust_windows().initialize_road_gui)();
}

/// Open a `NewsWindow` for the news item `id` with `style` (`ShowNewspaper`).
pub(crate) fn open_news_window(id: NewsId, style: NewsStyle) {
    (rust_windows().open_news_window)(id, style);
}

/// `ReinitGuiAfterToggleElrail` (`rail_gui.h`): re-initialize rail-build toolbar after toggling
/// support for electric trains.
pub(crate) fn reinit_gui_after_toggle_elrail(disable: bool) {
    (rust_windows().reinit_gui_after_toggle_elrail)(disable);
}

/// `InitializeRailGUI` (`rail_gui.h`): resets the rail GUI - sets default railtype to build and
/// resets the signal GUI.
pub(crate) fn reset_rail_gui() {
    (rust_windows().reset_rail_gui)();
}

/// `InitializeRoadGUI` (`road_gui.h`): give an open toolbar for roads the current road type.
pub(crate) fn reset_road_toolbar() {
    (rust_windows().reset_road_toolbar)();
}

/// `ResetSignalVariant` (`rail_gui.h`): updates the current signal variant used in the signal GUI
/// to the one adequate to current year.
pub(crate) fn reset_signal_variant() {
    (rust_windows().reset_signal_variant)();
}

/// `SetScreenshotWindowVisibility` (`screenshot_gui.h`): set the visibility of the screenshot
/// window when taking a screenshot. `hide` is whether we are hiding the window or showing it again
/// after the screenshot is taken.
pub(crate) fn set_screenshot_window_visibility(hide: bool) {
    (rust_windows().set_screenshot_window_visibility)(hide);
}

/// `SetupColoursAndInitialWindow` (`window_func.h`): initialise the default colours (remaps and the
/// likes), and load the main windows.
pub(crate) fn setup_colours_and_initial_window() {
    (rust_windows().setup_colours_and_initial_window)();
}

/// `ShowFirstError` (`error.h`): show the first error of the queue.
pub(crate) fn show_first_error() {
    (rust_windows().show_first_error)();
}

/// `ShowGenerateWorldProgress` (`genworld.h`): show the window where a user can follow the
/// process of the map generation.
pub(crate) fn show_generate_world_progress() {
    (rust_windows().show_generate_world_progress)();
}

/// `ShowGoalQuestion` (`gui.h`): display a goal question. `id` is the window number to use, `type`
/// the type of question, and `button_mask` the buttons to display.
pub(crate) fn show_goal_question(
    id: u16,
    r#type: GoalQuestionType,
    button_mask: u32,
    question: EncodedString,
) {
    (rust_windows().show_goal_question)(id, r#type, button_mask, question);
}

/// `ShowIndustryViewWindow` (`industry.h`): open the window of an industry.
pub(crate) fn show_industry_view_window(industry: IndustryID) {
    (rust_windows().show_industry_view_window)(industry);
}

/// `ShowJoinStatusWindow` (`network_gui.h`): show the progress of joining a server.
pub(crate) fn show_join_status_window() {
    (rust_windows().show_join_status_window)();
}

/// `ShowNetworkAskRelay` (`network_gui.h`): show a modal confirmation window with "no" / "yes, once"
/// / "yes, always" buttons.
/// - `server_connection_string`: the server we want to connect to.
/// - `relay_connection_string`: the relay server we want to connect to.
/// - `token`: the token for this connection.
pub(crate) fn show_network_ask_relay(
    server_connection_string: Vec<u8>,
    relay_connection_string: Vec<u8>,
    token: Vec<u8>,
) {
    (rust_windows().show_network_ask_relay)(
        server_connection_string,
        relay_connection_string,
        token,
    );
}

/// `ShowNetworkAskSurvey` (`network_gui.h`): show a modal confirmation window with "no" /
/// "preview" / "yes" buttons.
pub(crate) fn show_network_ask_survey() {
    (rust_windows().show_network_ask_survey)();
}

/// `ShowNetworkNeedPassword` (`network_gui.h`): ask for the password of the server, over the window
/// of the join.
pub(crate) fn show_network_need_password() {
    (rust_windows().show_network_need_password)();
}

/// `ShowNewGRFError` (`newgrf.h`): show the first `NewGRF` error we can find.
pub(crate) fn show_newgrf_error() {
    (rust_windows().show_newgrf_error)();
}

/// `ShowOnScreenKeyboard` (`querystring_gui.h`): show the on-screen keyboard (osk) associated with a
/// given textbox. `parent` is the window where this keyboard originated from, and `button` the
/// widget number of parent's textbox.
pub(crate) fn show_on_screen_keyboard(parent: WindowRef, button: WidgetID) {
    (rust_windows().show_on_screen_keyboard)(parent, button);
}

/// `ShowRenameSignWindow` (`signs_func.h`): show the window to change the text of a sign.
pub(crate) fn show_rename_sign_window(si: SignRef) {
    (rust_windows().show_rename_sign_window)(si);
}

/// `ShowStoryBook` (`gui.h`): raise or create the story book window for a company, at a page.
pub(crate) fn show_story_book(company: CompanyID, page_id: StoryPageID, centered: bool) {
    (rust_windows().show_story_book)(company, page_id, centered);
}

/// `ShowStationViewWindow` (`station_gui.h`): opens the window of the given station.
pub(crate) fn show_station_view_window(station: StationID) {
    (rust_windows().show_station_view_window)(station);
}

/// `ShowTownViewWindow` (`town.h`): opens the window of a town.
pub(crate) fn show_town_view_window(town: TownID) {
    (rust_windows().show_town_view_window)(town);
}

/// `ShowVehicleViewWindow` (`vehicle_gui.h`): shows the vehicle view window of the given vehicle.
pub(crate) fn show_vehicle_view_window(v: VehicleRef) {
    (rust_windows().show_vehicle_view_window)(v);
}

/// `ShowVitalWindows` (`window_func.h`): show the vital in-game windows.
pub(crate) fn show_vital_windows() {
    (rust_windows().show_vital_windows)();
}

/// `ShowWaypointWindow` (`waypoint_func.h`): show the window for the given waypoint.
pub(crate) fn show_waypoint_window(wp: StationID) {
    (rust_windows().show_waypoint_window)(wp);
}

/// `UnshowCriticalError` (`error.h`): unshow the critical error. This has to happen when a critical
/// error is shown and we uninitialise the window system, i.e. remove all the windows.
pub(crate) fn unshow_critical_error() {
    (rust_windows().unshow_critical_error)();
}

/// Open `BootstrapBackground` and `BootstrapAskForDownloadWindow` (`bootstrap_gui.cpp`).
#[cfg(any(windows, all(feature = "freetype", feature = "fontconfig")))]
pub(crate) fn show_bootstrap_windows() {
    (rust_windows().show_bootstrap_windows)();
}

/// `ShowClientList` (`network/network_gui.h`): open the list of clients and companies.
pub(crate) fn show_client_list() {
    (rust_windows().show_client_list)();
}

/// `ShowBuyCompanyDialog` (`company_func.h`): open the dialog to buy a company.
pub(crate) fn show_buy_company_dialog(company: CompanyID, hostile_takeover: bool) {
    (rust_windows().show_buy_company_dialog)(company, hostile_takeover);
}

/// `ShowCompany` (`company_gui.h`): open the overview window of a company.
pub(crate) fn show_company(company: CompanyID) {
    (rust_windows().show_company)(company);
}

/// `ShowCompanyFinances` (`company_gui.h`): open the finances window of a company.
pub(crate) fn show_company_finances(company: CompanyID) {
    (rust_windows().show_company_finances)(company);
}

/// `ShowDepotWindow` (`depot_gui.cpp`): opens a depot window.
pub(crate) fn show_depot_window(tile: TileIndex, r#type: VehicleType) {
    (rust_windows().show_depot_window)(tile, r#type);
}

/// `UpdateNewGRFScanStatus` (`newgrf_config.h`): update the `NewGRF` scan status. `num` is the
/// number of `NewGRF`s scanned so far and `name` is the name of the last scanned `NewGRF`.
pub(crate) fn update_newgrf_scan_status(num: u32, name: Vec<u8>) {
    (rust_windows().update_newgrf_scan_status)(num, name);
}

/// `ShowEndGameChart` (`highscore_gui.cpp`): show the endgame victory screen.
pub(crate) fn show_end_game_chart() {
    (rust_windows().show_end_game_chart)();
}

/// `ShowEnginePreviewWindow`: offer an engine to the local company.
pub(crate) fn show_engine_preview_window(engine: EngineID) {
    (rust_windows().show_engine_preview_window)(engine);
}

/// `ShowFramerateWindow` (`framerate_gui.cpp`): open the general framerate window.
pub(crate) fn show_framerate_window() {
    (rust_windows().show_framerate_window)();
}

/// No windows, for the tests of the core.
#[cfg(test)]
pub(crate) const NO_WINDOWS: RustWindows = RustWindows {
    descs: &[],
    ask_exit_game: || {},
    before_newgrf_scan: || {},
    build_content_type_string_list: || {},
    cc_create_group: |_, _| {},
    center_small_map_on_current_pos: || {},
    clear_error_messages: || {},
    delete_depot_highlight_of_vehicle: |_| {},
    delete_group_highlight_of_vehicle: |_| {},
    delete_rename_sign_window: |_| {},
    get_small_map_station_middle: |_, _, _| Point { x: 0, y: 0 },
    get_toolbar_maximal_image_size: Dimension::default,
    gui_show_tooltips: |_, _, _| {},
    handle_click_on_sign: |_| {},
    iconsole_clear_buffer: || {},
    iconsole_close: || {},
    iconsole_gui_free: || {},
    iconsole_gui_init: || {},
    iconsole_gui_print: |_, _| {},
    iconsole_resize: |_| {},
    init_depot_window_block_sizes: || {},
    initialize_airport_gui: || {},
    initialize_dock_gui: || {},
    initialize_graph_gui: || {},
    initialize_gui: || {},
    initialize_object_gui: || {},
    is_news_ticker_shown: || false,
    is_osk_opened_for: |_, _| false,
    initialize_rail_gui: || {},
    initialize_road_gui: || {},
    open_news_window: |_, _| {},
    reinit_gui_after_toggle_elrail: |_| {},
    reset_rail_gui: || {},
    reset_road_toolbar: || {},
    reset_signal_variant: || {},
    schedule_error_message: |_| {},
    set_screenshot_window_visibility: |_| {},
    setup_colours_and_initial_window: || {},
    show_bootstrap_windows: || {},
    show_buy_company_dialog: |_, _| {},
    show_client_list: || {},
    show_company: |_| {},
    show_company_finances: |_| {},
    show_depot_window: |_, _| {},
    show_end_game_chart: || {},
    show_engine_preview_window: |_| {},
    show_error_message: |_, _| {},
    show_first_error: || {},
    show_framerate_window: || {},
    show_generate_world_progress: || {},
    show_goal_question: |_, _, _, _| {},
    show_industry_view_window: |_| {},
    show_join_status_window: || {},
    show_network_ask_relay: |_, _, _| {},
    show_network_ask_survey: || {},
    show_network_need_password: || {},
    show_newgrf_error: || {},
    show_on_screen_keyboard: |_, _| {},
    show_query: |_, _, _, _, _| {},
    show_rename_sign_window: |_| {},
    show_story_book: |_, _, _| {},
    show_station_view_window: |_| {},
    show_town_view_window: |_| {},
    show_vehicle_view_window: |_| {},
    show_vital_windows: || {},
    show_waypoint_window: |_| {},
    unshow_critical_error: || {},
    update_newgrf_scan_status: |_, _| {},
};
