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

use crate::company_type::{CompanyID, CompanyManagerFace};
use crate::engine_gui::VehicleCellSize;
use crate::fileio_type::{AbstractFileType, SaveLoadOperation};
use crate::game_state::ServiceSlot;
use crate::geometry_type::Rect;
use crate::gfx_type::Colours;
use crate::group_type::GroupID;
use crate::industry_type::IndustryID;
use crate::network_type::DestType;
use crate::services::ByteSpan;
use crate::station_gui::{StationCoverageType, StationPickerCaptures};
use crate::station_type::StationID;
use crate::strings_func::sink_into;
use crate::tile_type::TileIndex;
use crate::tilehighlight_type::ViewportDragDropSelectionProcess;
use crate::town_type::TownID;
use crate::transport_type::TransportType;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::{EngineImageType, VehicleType};
use crate::window::rust_window::assert_none_borrowed;
use crate::window_gui::WindowRecord;
use std::ffi::c_void;

crate::abi::service_table! {
    fn abi_service_table;
    /// The functions of C++ windows.
    "OpenTTDWindowOpeners" ["window_openers"] => pub struct Openers {
        /// `CheckRedrawRailWaypointCoverage(w)`.
        pub check_redraw_rail_waypoint_coverage: extern "C" fn(*const WindowRecord),
        /// `CheckRedrawRoadWaypointCoverage(w)`.
        pub check_redraw_road_waypoint_coverage: extern "C" fn(*const WindowRecord),
        /// `CheckRedrawStationCoverage(w)`.
        pub check_redraw_station_coverage: extern "C" fn(*const WindowRecord),
        /// `DrawCompanyManagerFace(cmf, colour, r)`.
        pub draw_company_manager_face: extern "C" fn(*const CompanyManagerFace, Colours, *const Rect),
        /// `DrawStationCoverageAreaText(r, sct, rad, supplies)`.
        pub draw_station_coverage_area_text: extern "C" fn(*const Rect, StationCoverageType, i32, bool) -> i32,
        /// `GetStatusbarNews()`.
        pub get_statusbar_news: extern "C" fn() -> *const NewsItem,
        /// `GetVehicleImageCellSize(type, image_type)`, into the last argument.
        pub get_vehicle_image_cell_size: extern "C" fn(VehicleType, EngineImageType, *mut VehicleCellSize),
        /// `GUIPlaceProcDragXY(proc, start_tile, end_tile)`.
        pub gui_place_proc_drag_xy: extern "C" fn(ViewportDragDropSelectionProcess, TileIndex, TileIndex),
        /// `HideActiveNewsMessage()`.
        pub hide_active_news_message: extern "C" fn() -> u8,
        /// `InitDepotWindowBlockSizes()`.
        pub init_depot_window_block_sizes: extern "C" fn(),
        /// `InitNewsItemStructs()`.
        pub init_news_item_structs: extern "C" fn(),
        /// `InitializeMusic()`.
        pub initialize_music: extern "C" fn(),
        /// `InitializeScriptGui()`.
        pub initialize_script_gui: extern "C" fn(),
        /// `IsNewGRFInspectable(feature, index)`.
        pub is_newgrf_inspectable: extern "C" fn(u8, u32) -> u8,
        /// `NetworkInitChatMessage()`.
        pub network_init_chat_message: extern "C" fn(),
        /// `NetworkReInitChatBoxSize()`.
        pub network_reinit_chat_box_size: extern "C" fn(),
        /// `ni->GetStatusText()`, whose bytes the sink gets while the string lives.
        pub news_item_get_status_text: extern "C" fn(*const NewsItem, extern "C" fn(*mut c_void, *const u8, usize), *mut c_void),
        /// The bytes of `ni->headline`, borrowed from the item.
        pub news_item_headline: extern "C" fn(*const NewsItem) -> ByteSpan,
        /// `proc(parent, confirmed)` of a `QueryCallbackProc *`, which a C++ window gave a question.
        pub query_callback: extern "C" fn(*mut c_void, *mut WindowRecord, bool),
        /// `ShowAIConfigWindow()`.
        pub show_ai_config_window: extern "C" fn(),
        /// `ShowBuildBridgeWindow(start, end, transport_type, bridge_type)`.
        pub show_build_bridge_window: extern "C" fn(TileIndex, TileIndex, TransportType, u8),
        /// `ShowBuildIndustryWindow()`.
        pub show_build_industry_window: extern "C" fn(),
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
        /// `ShowCompanyLiveryWindow(company, group)`.
        pub show_company_livery_window: extern "C" fn(CompanyID, GroupID),
        /// `ShowCompanyStations(company)`.
        pub show_company_stations: extern "C" fn(CompanyID),
        /// `ShowDepotWindow(tile, type)`.
        pub show_depot_window: extern "C" fn(TileIndex, VehicleType),
        /// `ShowEditorTerraformToolbar()`.
        pub show_editor_terraform_toolbar: extern "C" fn(),
        /// `ShowFoundTownWindow()`.
        pub show_found_town_window: extern "C" fn(),
        /// `ShowGameOptions()`.
        pub show_game_options: extern "C" fn(),
        /// `ShowGenerateLandscape()`.
        pub show_generate_landscape: extern "C" fn(),
        /// `ShowGSConfigWindow()`.
        pub show_gs_config_window: extern "C" fn(),
        /// `ShowHighscoreTable()`.
        pub show_highscore_table: extern "C" fn(),
        /// `ShowIndustryCargoesWindow()`.
        pub show_industry_cargoes_window: extern "C" fn(),
        /// `ShowIndustryDirectory()`.
        pub show_industry_directory: extern "C" fn(),
        /// `ShowIndustryViewWindow(industry)`.
        pub show_industry_view_window: extern "C" fn(IndustryID),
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
        /// `ShowNetworkChatQueryWindow(type, dest)`.
        pub show_network_chat_query_window: extern "C" fn(DestType, i32),
        /// `ShowNetworkContentListWindow()`.
        pub show_network_content_list_window: extern "C" fn(),
        /// `ShowNetworkGameWindow()`.
        pub show_network_game_window: extern "C" fn(),
        /// `ShowNewGRFInspectWindow(feature, index)`.
        pub show_newgrf_inspect_window: extern "C" fn(u8, u32),
        /// `ShowNewGRFSettings(editable, show_params, exec_changes, _grfconfig)`.
        pub show_newgrf_settings: extern "C" fn(bool, bool, bool),
        /// `ShowOrdersWindow(v)`.
        pub show_orders_window: extern "C" fn(VehicleRef),
        /// `ShowSaveLoadDialog(abstract_filetype, fop)`.
        pub show_save_load_dialog: extern "C" fn(AbstractFileType, SaveLoadOperation),
        /// `ShowScriptDebugWindow(show_company, new_window)`.
        pub show_script_debug_window: extern "C" fn(CompanyID, bool),
        /// `ShowSelectRailWaypointIfNeeded(TileArea(tile, w, h), proc)`, as the next.
        pub show_select_rail_waypoint_if_needed: extern "C" fn(TileIndex, u16, u16, *const StationPickerCaptures, unsafe extern "C" fn(*const StationPickerCaptures, bool, StationID) -> u8),
        /// `ShowSelectRoadWaypointIfNeeded(TileArea(tile, w, h), proc)`, as the next.
        pub show_select_road_waypoint_if_needed: extern "C" fn(TileIndex, u16, u16, *const StationPickerCaptures, unsafe extern "C" fn(*const StationPickerCaptures, bool, StationID) -> u8),
        /// `ShowSelectStationIfNeeded(TileArea(tile, w, h), proc)`, where `proc` holds the captures by
        /// value and calls the last argument with them.
        pub show_select_station_if_needed: extern "C" fn(TileIndex, u16, u16, *const StationPickerCaptures, unsafe extern "C" fn(*const StationPickerCaptures, bool, StationID) -> u8),
        /// `ShowSmallMap()`.
        pub show_small_map: extern "C" fn(),
        /// `ShowSpriteAlignerWindow()`.
        pub show_sprite_aligner_window: extern "C" fn(),
        /// `ShowStationViewWindow(station)`.
        pub show_station_view_window: extern "C" fn(StationID),
        /// `ShowSubsidiesList()`.
        pub show_subsidies_list: extern "C" fn(),
        /// `ShowTerraformToolbar(link)`.
        pub show_terraform_toolbar: extern "C" fn(*mut WindowRecord),
        /// `ShowTownDirectory()`.
        pub show_town_directory: extern "C" fn(),
        /// `ShowTownViewWindow(town)`.
        pub show_town_view_window: extern "C" fn(TownID),
        /// `ShowVehicleViewWindow(v)`.
        pub show_vehicle_view_window: extern "C" fn(VehicleRef),
        /// `SmallMapWindow::SmallMapCenterOnCurrentPos()` of the small map, if it is open.
        pub small_map_center_on_current_pos: extern "C" fn(),
        /// `StartNewGameWithoutGUI(seed)`.
        pub start_new_game_without_gui: extern "C" fn(u32),
        /// `StartScenarioEditor()`.
        pub start_scenario_editor: extern "C" fn(),
        /// `StartStopVehicle(v, texteffect)`.
        pub start_stop_vehicle: extern "C" fn(VehicleRef, bool),
    }
}

static OPENERS: ServiceSlot<Openers> = ServiceSlot::null();

/// The bound native table, for a function that enters no window.
#[expect(unsafe_code, reason = "reads the bound native table")]
fn table() -> &'static Openers {
    // SAFETY: C++ binds its table before `main`, for the process.
    unsafe { OPENERS.table() }
}

/// The bound native table, for the functions that may enter a window.
pub(crate) fn openers() -> &'static Openers {
    assert_none_borrowed();
    table()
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

/// `GetVehicleImageCellSize` (`vehicle_gui.h`): get the GUI cell size for a vehicle image. It enters
/// no window, so a list may ask while it draws. It goes with #1511.
#[must_use]
pub fn get_vehicle_image_cell_size(
    r#type: VehicleType,
    image_type: EngineImageType,
) -> VehicleCellSize {
    let mut size = VehicleCellSize::default();
    (table().get_vehicle_image_cell_size)(r#type, image_type, &raw mut size);
    size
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

/// `ShowAIConfigWindow` (`ai/ai_gui.hpp`): open the AI config window. It goes with #1518.
pub fn show_ai_config_window() {
    (openers().show_ai_config_window)();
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

/// `ShowBuildIndustryWindow` (`gui.h`): open the window to fund an industry. It goes with #1514.
pub fn show_build_industry_window() {
    (openers().show_build_industry_window)();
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

/// `ShowCompanyLiveryWindow` (`company_gui.h`): open the window with the colours of a company, with a
/// group selected. It goes with #1515.
pub fn show_company_livery_window(company: CompanyID, group: GroupID) {
    (openers().show_company_livery_window)(company, group);
}

/// `ShowOrdersWindow` (`gui.h`): open the window with the orders of a vehicle. It goes with #1512.
pub fn show_orders_window(v: VehicleRef) {
    (openers().show_orders_window)(v);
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

/// `ShowGSConfigWindow` (`game/game_gui.hpp`): open the game script config window. It goes with
/// #1518.
pub fn show_gs_config_window() {
    (openers().show_gs_config_window)();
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

/// `ShowScriptDebugWindow` (`script/script_gui.h`): open the script debug window and select the
/// given company, or open a new window. It goes with #1518.
pub fn show_script_debug_window(show_company: CompanyID, new_window: bool) {
    (openers().show_script_debug_window)(show_company, new_window);
}

/// `ShowSmallMap` (`smallmap_gui.h`): open the small map. It goes with #1516.
pub fn show_small_map() {
    (openers().show_small_map)();
}

/// `ShowSubsidiesList` (`gui.h`): open the list of subsidies. It goes with #1514.
pub fn show_subsidies_list() {
    (openers().show_subsidies_list)();
}

/// `ShowTownDirectory` (`gui.h`): open the town directory. It goes with #1514.
pub fn show_town_directory() {
    (openers().show_town_directory)();
}

/// `InitNewsItemStructs` (`news_func.h`): initialize the news-items data structures. It goes with
/// #1510.
pub(crate) fn init_news_item_structs() {
    (openers().init_news_item_structs)();
}

/// `NewsItem`, which is C++ until #1510 ports the news.
#[repr(C)]
#[derive(Debug)]
pub struct NewsItem {
    _opaque: [u8; 0],
}

/// `GetStatusbarNews` (`news_func.h`): get pointer to the current status bar news item, which lives
/// until the next change of the news. It enters no window, and goes with #1510.
#[expect(unsafe_code, reason = "names what the pointer refers to")]
#[must_use]
pub fn get_statusbar_news<'a>() -> Option<&'a NewsItem> {
    // SAFETY: Null, or an item of the list. The type has no bytes to alias.
    unsafe { (table().get_statusbar_news)().as_ref() }
}

/// `NewsItem::GetStatusText` (`news_type.h`): gets the status bar message string for this news item.
/// It enters no window, and goes with #1510.
#[must_use]
pub fn news_item_get_status_text(ni: &NewsItem) -> Vec<u8> {
    let mut text = Vec::new();
    let (sink, target) = sink_into(&mut text);
    (table().news_item_get_status_text)(ni, sink, target);
    text
}

/// `NewsItem::headline`. It goes with #1510.
#[expect(unsafe_code, reason = "reads the bytes of the item's string")]
#[must_use]
pub fn news_item_headline(ni: &NewsItem) -> &[u8] {
    // SAFETY: The item owns the bytes and lives as long as the borrow.
    unsafe { (table().news_item_headline)(ni).bytes() }
}

/// `HideActiveNewsMessage` (`news_gui.h`): close active news message window. Returns whether there
/// was one. It goes with #1510.
#[expect(
    clippy::must_use_candidate,
    reason = "it closes the window in any case"
)]
pub fn hide_active_news_message() -> bool {
    (openers().hide_active_news_message)() != 0
}

/// `ShowGenerateLandscape` (`gui.h`): start with a normal game. It goes with #1517.
pub fn show_generate_landscape() {
    (openers().show_generate_landscape)();
}

/// `StartScenarioEditor` (`genworld.h`): start with a scenario editor. It goes with #1517.
pub fn start_scenario_editor() {
    (openers().start_scenario_editor)();
}

/// `StartNewGameWithoutGUI` (`genworld.h`): start a normal game without the GUI. It goes with #1517.
pub fn start_new_game_without_gui(seed: u32) {
    (openers().start_new_game_without_gui)(seed);
}

/// `ShowNetworkGameWindow` (`network/network_gui.h`): open the list of network games. It goes with
/// #1519.
pub fn show_network_game_window() {
    (openers().show_network_game_window)();
}

/// `ShowNetworkContentListWindow` (`network/network_content.h`) without a list: show the content
/// list window with all types of content. It goes with #1519.
pub fn show_network_content_list_window() {
    (openers().show_network_content_list_window)();
}

/// `ShowNetworkChatQueryWindow` (`network/network_gui.h`): show the chat window. `dest` is the
/// destination index, i.e. a company or a client, depending on `type`. It goes with #1519.
pub fn show_network_chat_query_window(r#type: DestType, dest: i32) {
    (openers().show_network_chat_query_window)(r#type, dest);
}
