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
use crate::engine_gui::VehicleCellSize;
use crate::fileio_type::{AbstractFileType, SaveLoadOperation};
use crate::game_state::ServiceSlot;
use crate::geometry_type::Rect;
use crate::group_type::GroupID;
use crate::industry_type::IndustryID;
use crate::league_type::LeagueTableID;
use crate::road_type::RoadType;
use crate::services::ByteSpan;
use crate::station_gui::{StationCoverageType, StationPickerCaptures};
use crate::station_type::StationID;
use crate::story_type::StoryPageID;
use crate::string_type::CharSetFilter;
use crate::strings_type::StringID;
use crate::textbuf_gui::QueryStringFlags;
use crate::tile_type::TileIndex;
use crate::tilehighlight_type::ViewportDragDropSelectionProcess;
use crate::town_type::TownID;
use crate::transport_type::TransportType;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::{EngineImageType, VehicleType};
use crate::window::rust_window::assert_none_borrowed;
use crate::window_gui::{WindowRecord, WindowRef};
use crate::window_type::WidgetID;

crate::abi::service_table! {
    fn abi_service_table;
    /// The functions of C++ windows.
    "OpenTTDWindowOpeners" ["window_openers"] => pub struct Openers {
        /// `AskExitToGameMenu()`.
        pub ask_exit_to_game_menu: extern "C" fn(),
        /// `CheckRedrawRailWaypointCoverage(w)`.
        pub check_redraw_rail_waypoint_coverage: extern "C" fn(*const WindowRecord),
        /// `CheckRedrawStationCoverage(w)`.
        pub check_redraw_station_coverage: extern "C" fn(*const WindowRecord),
        /// `DoZoomInOutWindow(how, w)`.
        pub do_zoom_in_out_window: extern "C" fn(u8, *mut WindowRecord) -> u8,
        /// `DrawStationCoverageAreaText(r, sct, rad, supplies)`.
        pub draw_station_coverage_area_text: extern "C" fn(*const Rect, StationCoverageType, i32, bool) -> i32,
        /// `GetVehicleImageCellSize(type, image_type)`, into the last argument.
        pub get_vehicle_image_cell_size: extern "C" fn(VehicleType, EngineImageType, *mut VehicleCellSize),
        /// `GUIPlaceProcDragXY(proc, start_tile, end_tile)`.
        pub gui_place_proc_drag_xy: extern "C" fn(ViewportDragDropSelectionProcess, TileIndex, TileIndex),
        /// `GuiShowTooltips(parent, EncodedString{text}, close_tooltip)`.
        pub gui_show_tooltips: extern "C" fn(*mut WindowRecord, ByteSpan, u8),
        /// `InitDepotWindowBlockSizes()`.
        pub init_depot_window_block_sizes: extern "C" fn(),
        /// `InitNewsItemStructs()`.
        pub init_news_item_structs: extern "C" fn(),
        /// `InitializeAirportGui()`.
        pub initialize_airport_gui: extern "C" fn(),
        /// `InitializeDockGui()`.
        pub initialize_dock_gui: extern "C" fn(),
        /// `InitializeMusic()`.
        pub initialize_music: extern "C" fn(),
        /// `InitializeRoadGui()`.
        pub initialize_road_gui: extern "C" fn(),
        /// `InitializeScriptGui()`.
        pub initialize_script_gui: extern "C" fn(),
        /// `IsOSKOpenedFor(w, button)`.
        pub is_osk_opened_for: extern "C" fn(*const WindowRecord, WidgetID) -> u8,
        /// `NetworkInitChatMessage()`.
        pub network_init_chat_message: extern "C" fn(),
        /// `NetworkReInitChatBoxSize()`.
        pub network_reinit_chat_box_size: extern "C" fn(),
        /// `ShowAboutWindow()`.
        pub show_about_window: extern "C" fn(),
        /// `ShowAIConfigWindow()`.
        pub show_ai_config_window: extern "C" fn(),
        /// `ShowBuildAirToolbar()`.
        pub show_build_air_toolbar: extern "C" fn(),
        /// `ShowBuildBridgeWindow(start, end, transport_type, bridge_type)`.
        pub show_build_bridge_window: extern "C" fn(TileIndex, TileIndex, TransportType, u8),
        /// `ShowBuildDocksScenToolbar()`.
        pub show_build_docks_scen_toolbar: extern "C" fn(),
        /// `ShowBuildDocksToolbar()`.
        pub show_build_docks_toolbar: extern "C" fn(),
        /// `ShowBuildIndustryWindow()`.
        pub show_build_industry_window: extern "C" fn(),
        /// `ShowBuildRoadScenToolbar(roadtype)`.
        pub show_build_road_scen_toolbar: extern "C" fn(RoadType),
        /// `ShowBuildRoadToolbar(roadtype)`.
        pub show_build_road_toolbar: extern "C" fn(RoadType),
        /// `ShowBuildTreesToolbar()`.
        pub show_build_trees_toolbar: extern "C" fn(),
        /// `ShowBuildVehicleWindow(tile, type)`.
        pub show_build_vehicle_window: extern "C" fn(TileIndex, VehicleType),
        /// `ShowCheatWindow()`.
        pub show_cheat_window: extern "C" fn(),
        /// `ShowClientList()`.
        pub show_client_list: extern "C" fn(),
        /// `ShowCompany(company)`.
        pub show_company: extern "C" fn(CompanyID),
        /// `ShowCompanyFinances(company)`.
        pub show_company_finances: extern "C" fn(CompanyID),
        /// `ShowCompanyGroup(company, vehicle_type)`.
        pub show_company_group: extern "C" fn(CompanyID, VehicleType),
        /// `ShowCompanyGroupForVehicle(v)`.
        pub show_company_group_for_vehicle: extern "C" fn(VehicleRef),
        /// `ShowCompanyStations(company)`.
        pub show_company_stations: extern "C" fn(CompanyID),
        /// `ShowDepotWindow(tile, type)`.
        pub show_depot_window: extern "C" fn(TileIndex, VehicleType),
        /// `ShowEditorTerraformToolbar()`.
        pub show_editor_terraform_toolbar: extern "C" fn(),
        /// `ShowFirstError()`.
        pub show_first_error: extern "C" fn(),
        /// `ShowFoundTownWindow()`.
        pub show_found_town_window: extern "C" fn(),
        /// `ShowGameOptions()`.
        pub show_game_options: extern "C" fn(),
        /// `ShowGoalsList(company)`.
        pub show_goals_list: extern "C" fn(CompanyID),
        /// `ShowGSConfigWindow()`.
        pub show_gs_config_window: extern "C" fn(),
        /// `ShowHelpWindow()`.
        pub show_help_window: extern "C" fn(),
        /// `ShowHighscoreTable()`.
        pub show_highscore_table: extern "C" fn(),
        /// `ShowIndustryCargoesWindow()`.
        pub show_industry_cargoes_window: extern "C" fn(),
        /// `ShowIndustryDirectory()`.
        pub show_industry_directory: extern "C" fn(),
        /// `ShowIndustryViewWindow(industry)`.
        pub show_industry_view_window: extern "C" fn(IndustryID),
        /// `ShowLandInfo(tile)`.
        pub show_land_info: extern "C" fn(TileIndex),
        /// `ShowLastNewsMessage()`.
        pub show_last_news_message: extern "C" fn(),
        /// `ShowLinkGraphLegend()`.
        pub show_link_graph_legend: extern "C" fn(),
        /// `ShowMessageHistory()`.
        pub show_message_history: extern "C" fn(),
        /// `ShowMusicWindow()`.
        pub show_music_window: extern "C" fn(),
        /// `ShowNetworkAskRelay(server_connection_string, relay_connection_string, token)`.
        pub show_network_ask_relay: extern "C" fn(ByteSpan, ByteSpan, ByteSpan),
        /// `ShowNewGRFSettings(editable, show_params, exec_changes, _grfconfig)`.
        pub show_newgrf_settings: extern "C" fn(bool, bool, bool),
        /// `ShowOnScreenKeyboard(parent, button)`.
        pub show_on_screen_keyboard: extern "C" fn(*mut WindowRecord, WidgetID),
        /// `ShowOrdersWindow(v)`.
        pub show_orders_window: extern "C" fn(VehicleRef),
        /// `ShowPerformanceLeagueTable()`.
        pub show_performance_league_table: extern "C" fn(),
        /// `ShowQueryString(str, caption, maxsize, parent, afilter, flags)`.
        pub show_query_string: extern "C" fn(ByteSpan, StringID, u32, *mut WindowRecord, CharSetFilter, QueryStringFlags),
        /// `ShowReplaceGroupVehicleWindow(group, vehicle_type)`.
        pub show_replace_group_vehicle_window: extern "C" fn(GroupID, VehicleType),
        /// `ShowSaveLoadDialog(abstract_filetype, fop)`.
        pub show_save_load_dialog: extern "C" fn(AbstractFileType, SaveLoadOperation),
        /// `ShowScreenshotWindow()`.
        pub show_screenshot_window: extern "C" fn(),
        /// `ShowScriptDebugWindow(show_company, new_window)`.
        pub show_script_debug_window: extern "C" fn(CompanyID, bool),
        /// `ShowScriptLeagueTable(table)`.
        pub show_script_league_table: extern "C" fn(LeagueTableID),
        /// `ShowSelectRailWaypointIfNeeded(TileArea(tile, w, h), proc)`, as the next.
        pub show_select_rail_waypoint_if_needed: extern "C" fn(TileIndex, u16, u16, *const StationPickerCaptures, unsafe extern "C" fn(*const StationPickerCaptures, bool, StationID) -> u8),
        /// `ShowSelectStationIfNeeded(TileArea(tile, w, h), proc)`, where `proc` holds the captures by
        /// value and calls the last argument with them.
        pub show_select_station_if_needed: extern "C" fn(TileIndex, u16, u16, *const StationPickerCaptures, unsafe extern "C" fn(*const StationPickerCaptures, bool, StationID) -> u8),
        /// `ShowSmallMap()`.
        pub show_small_map: extern "C" fn(),
        /// `ShowSpriteAlignerWindow()`.
        pub show_sprite_aligner_window: extern "C" fn(),
        /// `ShowStationViewWindow(station)`.
        pub show_station_view_window: extern "C" fn(StationID),
        /// `ShowStoryBook(company, page_id, centered)`.
        pub show_story_book: extern "C" fn(CompanyID, StoryPageID, bool),
        /// `ShowSubsidiesList()`.
        pub show_subsidies_list: extern "C" fn(),
        /// `ShowTerraformToolbar(link)`.
        pub show_terraform_toolbar: extern "C" fn(*mut WindowRecord),
        /// `ShowTownDirectory()`.
        pub show_town_directory: extern "C" fn(),
        /// `ShowTownViewWindow(town)`.
        pub show_town_view_window: extern "C" fn(TownID),
        /// `ShowTransparencyToolbar()`.
        pub show_transparency_toolbar: extern "C" fn(),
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

/// `GetVehicleImageCellSize` (`vehicle_gui.h`): get the GUI cell size for a vehicle image. It goes
/// with #1511.
#[must_use]
pub fn get_vehicle_image_cell_size(
    r#type: VehicleType,
    image_type: EngineImageType,
) -> VehicleCellSize {
    let mut size = VehicleCellSize::default();
    (openers().get_vehicle_image_cell_size)(r#type, image_type, &raw mut size);
    size
}

/// `IsOSKOpenedFor` (`querystring_gui.h`): check whether the OSK is opened for a specific editbox:
/// the editbox `button` of the window `w`.
pub(crate) fn is_osk_opened_for(w: WindowRef, button: WidgetID) -> bool {
    (openers().is_osk_opened_for)(w.as_ptr(), button) != 0
}

/// `ShowOnScreenKeyboard` (`querystring_gui.h`): show the on-screen keyboard (osk) associated with a
/// given textbox. `parent` is the window where this keyboard originated from, and `button` the
/// widget number of parent's textbox.
pub(crate) fn show_on_screen_keyboard(parent: WindowRef, button: WidgetID) {
    (openers().show_on_screen_keyboard)(parent.as_ptr(), button);
}

/// `ShowNetworkAskRelay` (`network_gui.h`): show a modal confirmation window with "no" / "yes, once"
/// / "yes, always" buttons. It goes with #1519.
/// - `server_connection_string`: the server we want to connect to.
/// - `relay_connection_string`: the relay server we want to connect to.
/// - `token`: the token for this connection.
pub(crate) fn show_network_ask_relay(
    server_connection_string: &[u8],
    relay_connection_string: &[u8],
    token: &[u8],
) {
    (openers().show_network_ask_relay)(
        ByteSpan::of(server_connection_string),
        ByteSpan::of(relay_connection_string),
        ByteSpan::of(token),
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
pub fn show_company(company: CompanyID) {
    (openers().show_company)(company);
}

/// `ShowAboutWindow` (`gui.h`): open the window about the game. It goes with #1508.
pub fn show_about_window() {
    (openers().show_about_window)();
}

/// `ShowAIConfigWindow` (`ai/ai_gui.hpp`): open the AI config window. It goes with #1518.
pub fn show_ai_config_window() {
    (openers().show_ai_config_window)();
}

/// `ShowBuildAirToolbar` (`gui.h`): open the build airport toolbar window. It goes with #1513.
pub fn show_build_air_toolbar() {
    (openers().show_build_air_toolbar)();
}

/// `ShowBuildBridgeWindow` (`gui.h`): prepare the data for the build a bridge window. If we can't
/// build a bridge under the given conditions show an error message. It goes with #1514.
///
/// `start` and `end` are the start and end tile of the bridge, `transport_type` the transport type,
/// and `road_rail_type` the road/rail type.
pub fn show_build_bridge_window(
    start: TileIndex,
    end: TileIndex,
    transport_type: TransportType,
    road_rail_type: u8,
) {
    (openers().show_build_bridge_window)(start, end, transport_type, road_rail_type);
}

/// `ShowBuildDocksScenToolbar` (`gui.h`): open the build water toolbar for the scenario editor. It
/// goes with #1513.
pub fn show_build_docks_scen_toolbar() {
    (openers().show_build_docks_scen_toolbar)();
}

/// `ShowBuildDocksToolbar` (`gui.h`): open the build water toolbar window. It goes with #1513.
pub fn show_build_docks_toolbar() {
    (openers().show_build_docks_toolbar)();
}

/// `ShowBuildIndustryWindow` (`gui.h`): open the window to fund an industry. It goes with #1514.
pub fn show_build_industry_window() {
    (openers().show_build_industry_window)();
}

/// `ShowBuildRoadScenToolbar` (`road_gui.h`): open the build road toolbar of the scenario editor
/// for a road type. It goes with #1513.
pub fn show_build_road_scen_toolbar(roadtype: RoadType) {
    (openers().show_build_road_scen_toolbar)(roadtype);
}

/// `ShowBuildRoadToolbar` (`road_gui.h`): open the build road toolbar window for a road type. It
/// goes with #1513.
pub fn show_build_road_toolbar(roadtype: RoadType) {
    (openers().show_build_road_toolbar)(roadtype);
}

/// `ShowBuildTreesToolbar` (`gui.h`): open the window to plant trees. It goes with #1514.
pub fn show_build_trees_toolbar() {
    (openers().show_build_trees_toolbar)();
}

/// `ShowBuildVehicleWindow` (`vehicle_gui.h`): open the window to buy vehicles of a type in the depot
/// at `tile`, or to see those that are for sale if it is invalid. It goes with #1512.
pub fn show_build_vehicle_window(tile: TileIndex, r#type: VehicleType) {
    (openers().show_build_vehicle_window)(tile, r#type);
}

/// `ShowCompanyGroup` (`group_gui.h`): show the group window for the given company and vehicle type.
/// It goes with #1511 PR 2b.
pub fn show_company_group(company: CompanyID, vehicle_type: VehicleType) {
    (openers().show_company_group)(company, vehicle_type);
}

/// `ShowCompanyGroupForVehicle` (`group_gui.h`): show the group window for the given vehicle. It goes
/// with #1511 PR 2b.
pub fn show_company_group_for_vehicle(v: VehicleRef) {
    (openers().show_company_group_for_vehicle)(v);
}

/// `ShowOrdersWindow` (`gui.h`): open the window with the orders of a vehicle. It goes with #1512.
pub fn show_orders_window(v: VehicleRef) {
    (openers().show_orders_window)(v);
}

/// `ShowReplaceGroupVehicleWindow` (`autoreplace_gui.h`): show the autoreplace configuration window
/// for a particular group. It goes with #1512.
pub fn show_replace_group_vehicle_window(group: GroupID, vehicle_type: VehicleType) {
    (openers().show_replace_group_vehicle_window)(group, vehicle_type);
}

/// `ShowCheatWindow` (`cheat_func.h`): open the cheat window. It goes with #1510.
pub fn show_cheat_window() {
    (openers().show_cheat_window)();
}

/// `ShowClientList` (`network/network_gui.h`): open the list of clients and companies. It goes with
/// #1519.
pub fn show_client_list() {
    (openers().show_client_list)();
}

/// `ShowEditorTerraformToolbar` (`terraform_gui.h`): open the toolbar for terraforming in the
/// scenario editor. It goes with #1514.
pub fn show_editor_terraform_toolbar() {
    (openers().show_editor_terraform_toolbar)();
}

/// `ShowFoundTownWindow` (`gui.h`): open the window to found a town. It goes with #1514.
pub fn show_found_town_window() {
    (openers().show_found_town_window)();
}

/// `ShowGameOptions` (`gui.h`): open the game options window. It goes with #1517.
pub fn show_game_options() {
    (openers().show_game_options)();
}

/// `ShowGoalsList` (`gui.h`): open the goal list window for a company. It goes with #1515.
pub fn show_goals_list(company: CompanyID) {
    (openers().show_goals_list)(company);
}

/// `ShowGSConfigWindow` (`game/game_gui.hpp`): open the game script config window. It goes with
/// #1518.
pub fn show_gs_config_window() {
    (openers().show_gs_config_window)();
}

/// `ShowHelpWindow` (`help_gui.h`): open the help and manuals window. It goes with #1508.
pub fn show_help_window() {
    (openers().show_help_window)();
}

/// `ShowIndustryCargoesWindow` (`gui.h`): open the window of the industry chains. It goes with
/// #1514.
pub fn show_industry_cargoes_window() {
    (openers().show_industry_cargoes_window)();
}

/// `ShowIndustryDirectory` (`gui.h`): open the industry directory. It goes with #1514.
pub fn show_industry_directory() {
    (openers().show_industry_directory)();
}

/// `ShowLandInfo` (`gui.h`): open the window with land information about a tile. It goes with
/// #1508.
pub fn show_land_info(tile: TileIndex) {
    (openers().show_land_info)(tile);
}

/// `ShowLastNewsMessage` (`news_gui.h`): show the previous news message. It goes with #1510.
pub fn show_last_news_message() {
    (openers().show_last_news_message)();
}

/// `ShowLinkGraphLegend` (`linkgraph/linkgraph_gui.h`): open the legend of the link graph overlay.
/// It goes with #1516.
pub fn show_link_graph_legend() {
    (openers().show_link_graph_legend)();
}

/// `ShowMessageHistory` (`news_gui.h`): open the window with the message history. It goes with
/// #1510.
pub fn show_message_history() {
    (openers().show_message_history)();
}

/// `ShowMusicWindow` (`gui.h`): open the music window. It goes with #1510.
pub fn show_music_window() {
    (openers().show_music_window)();
}

/// `ShowPerformanceLeagueTable` (`league_gui.h`): open the league table of the companies. It goes
/// with #1515.
pub fn show_performance_league_table() {
    (openers().show_performance_league_table)();
}

/// `ShowScreenshotWindow` (`screenshot_gui.h`): open the screenshot window. It goes with #1509.
pub fn show_screenshot_window() {
    (openers().show_screenshot_window)();
}

/// `ShowScriptDebugWindow` (`script/script_gui.h`): open the script debug window and select the
/// given company, or open a new window. It goes with #1518.
pub fn show_script_debug_window(show_company: CompanyID, new_window: bool) {
    (openers().show_script_debug_window)(show_company, new_window);
}

/// `ShowScriptLeagueTable` (`league_gui.h`): open a league table of a script. It goes with #1515.
pub fn show_script_league_table(table: LeagueTableID) {
    (openers().show_script_league_table)(table);
}

/// `ShowSmallMap` (`smallmap_gui.h`): open the small map. It goes with #1516.
pub fn show_small_map() {
    (openers().show_small_map)();
}

/// `ShowStoryBook` (`gui.h`): open the story book window for a company, at a page if it is valid.
/// It goes with #1515.
pub fn show_story_book(company: CompanyID, page_id: StoryPageID, centered: bool) {
    (openers().show_story_book)(company, page_id, centered);
}

/// `ShowSubsidiesList` (`gui.h`): open the list of subsidies. It goes with #1514.
pub fn show_subsidies_list() {
    (openers().show_subsidies_list)();
}

/// `ShowTownDirectory` (`gui.h`): open the town directory. It goes with #1514.
pub fn show_town_directory() {
    (openers().show_town_directory)();
}

/// `ShowTransparencyToolbar` (`transparency_gui.h`): open the transparency toolbar. It goes with
/// #1509.
pub fn show_transparency_toolbar() {
    (openers().show_transparency_toolbar)();
}

/// `InitNewsItemStructs` (`news_func.h`): initialize the news-items data structures. It goes with
/// #1510.
pub(crate) fn init_news_item_structs() {
    (openers().init_news_item_structs)();
}
