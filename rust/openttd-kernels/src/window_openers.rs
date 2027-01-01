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
use crate::company_type::CompanyManagerFace;
use crate::engine_gui::VehicleCellSize;
use crate::fileio_type::AbstractFileType;
use crate::fileio_type::SaveLoadOperation;
use crate::game_state::ServiceSlot;
use crate::geometry_type::Point;
use crate::geometry_type::Rect;
use crate::gfx_type::Colours;
use crate::group_type::GroupID;
use crate::industry_type::IndustryType;
use crate::news_type::NewsItem;
use crate::services::ByteSpan;
use crate::station_gui::StationCoverageType;
use crate::station_gui::StationPickerCaptures;
use crate::station_type::StationID;
use crate::strings_func::sink_into;
use crate::tcp_content_type::ContentInfo;
use crate::tcp_content_type::ContentType;
use crate::tile_type::TileIndex;
use crate::town_type::TownID;
use crate::vehicle::VehicleRef;
use crate::vehicle_type::EngineImageType;
use crate::vehicle_type::VehicleType;
use crate::window::rust_window::assert_none_borrowed;
use crate::window_gui::WindowRecord;
use crate::window_gui::WindowRef;
use std::ffi::c_void;

crate::abi::service_table! {
    fn abi_service_table;
    /// The functions of C++ windows.
    "OpenTTDWindowOpeners" ["window_openers"] => pub struct Openers {
        /// `BuildContentTypeStringList()`.
        pub build_content_type_string_list: extern "C" fn(),
        /// `BuildIndustriesLegend()`.
        pub build_industries_legend: extern "C" fn(),
        /// `ChangeMusicSet(index)`.
        pub change_music_set: extern "C" fn(i32),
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
        /// `GetSmallMapStationMiddle(w, x, y)`, writing `x` and `y` into the last two arguments.
        pub get_small_map_station_middle: extern "C" fn(*const WindowRecord, i32, i32, *mut i32, *mut i32),
        /// `GetStatusbarNews()`.
        pub get_statusbar_news: extern "C" fn() -> *const NewsItem,
        /// `GetVehicleImageCellSize(type, image_type)`, into the last argument.
        pub get_vehicle_image_cell_size: extern "C" fn(VehicleType, EngineImageType, *mut VehicleCellSize),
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
        /// `ni->GetStatusText()`, whose bytes the sink gets while the string lives.
        pub news_item_get_status_text: extern "C" fn(*const NewsItem, extern "C" fn(*mut c_void, *const u8, usize), *mut c_void),
        /// The bytes of `ni->headline`, borrowed from the item.
        pub news_item_headline: extern "C" fn(*const NewsItem) -> ByteSpan,
        /// `proc(parent, confirmed)` of a `QueryCallbackProc *`, which a C++ window gave a question.
        pub query_callback: extern "C" fn(*mut c_void, *mut WindowRecord, bool),
        /// `ShowAIConfigWindow()`.
        pub show_ai_config_window: extern "C" fn(),
        /// `ShowCheatWindow()`.
        pub show_cheat_window: extern "C" fn(),
        /// `ShowCompany(company)`.
        pub show_company: extern "C" fn(CompanyID),
        /// `ShowCompanyFinances(company)`.
        pub show_company_finances: extern "C" fn(CompanyID),
        /// `ShowCompanyLiveryWindow(company, group)`.
        pub show_company_livery_window: extern "C" fn(CompanyID, GroupID),
        /// `ShowCreateScenario()`.
        pub show_create_scenario: extern "C" fn(),
        /// `ShowDepotWindow(tile, type)`.
        pub show_depot_window: extern "C" fn(TileIndex, VehicleType),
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
        /// `ShowIndustryCargoesWindow(id)`.
        pub show_industry_cargoes_window: extern "C" fn(IndustryType),
        /// `ShowLastNewsMessage()`.
        pub show_last_news_message: extern "C" fn(),
        /// `ShowMessageHistory()`.
        pub show_message_history: extern "C" fn(),
        /// `ShowMusicWindow()`.
        pub show_music_window: extern "C" fn(),
        /// `ShowNetworkContentListWindow(cv, type1, type2)`. Each pointer in `infos[..count]` came
        /// from `Box::into_raw(Box::new(ContentInfo))` and is adopted into a `ContentVector` (or
        /// `nullptr` when `count == 0`).
        pub show_network_content_list_window: extern "C" fn(*const *mut ContentInfo, usize, ContentType, ContentType),
        /// `ShowNewGRFInspectWindow(feature, index)`.
        pub show_newgrf_inspect_window: extern "C" fn(u8, u32),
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
        /// `ShowSubsidiesList()`.
        pub show_subsidies_list: extern "C" fn(),
        /// `ShowSurveyResultTextfileWindow(parent)`.
        pub show_survey_result_textfile_window: extern "C" fn(*mut WindowRecord),
        /// `ShowTimetableWindow(v)`.
        pub show_timetable_window: extern "C" fn(VehicleRef),
        /// `ShowTownDirectory()`.
        pub show_town_directory: extern "C" fn(),
        /// `ShowTownViewWindow(town)`.
        pub show_town_view_window: extern "C" fn(TownID),
        /// `SmallMapWindow::SmallMapCenterOnCurrentPos()` of the small map, if it is open.
        pub small_map_center_on_current_pos: extern "C" fn(),
        /// `StartNewGameWithoutGUI(seed)`.
        pub start_new_game_without_gui: extern "C" fn(u32),
        /// `StartScenarioEditor()`.
        pub start_scenario_editor: extern "C" fn(),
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

/// `GetSmallMapStationMiddle` (`smallmap_gui.h`): remap a Rust-computed station tile centre
/// `(x, y)` into smallmap screen coordinates. It enters no window, so `LinkGraphOverlay` may call
/// it while drawing or rebuilding its cache. It goes with `#1516` PR 3.
#[must_use]
pub(crate) fn get_small_map_station_middle(w: WindowRef, x: i32, y: i32) -> Point {
    let (mut out_x, mut out_y) = (0, 0);
    (table().get_small_map_station_middle)(w.as_ptr(), x, y, &raw mut out_x, &raw mut out_y);
    Point { x: out_x, y: out_y }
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

/// `ShowTownViewWindow` (`town.h`): opens the window of a town.
pub(crate) fn show_town_view_window(town: TownID) {
    (openers().show_town_view_window)(town);
}

/// `ShowDepotWindow` (`depot_func.h`): opens the window of a depot or a hangar. It goes with #1511.
pub(crate) fn show_depot_window(tile: TileIndex, r#type: VehicleType) {
    (openers().show_depot_window)(tile, r#type);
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

/// `ShowCreateScenario` (`genworld.h`): show the window to create a scenario. It goes with #1517.
pub fn show_create_scenario() {
    (openers().show_create_scenario)();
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

/// `ShowIndustryCargoesWindow` (`gui.h`): open the window of the industry chains, with the chain of a
/// type, or for `NUM_INDUSTRYTYPES` with the one it chooses itself. It goes with #1514.
pub fn show_industry_cargoes_window(id: IndustryType) {
    (openers().show_industry_cargoes_window)(id);
}

/// `ShowLastNewsMessage` (`news_gui.h`): show the previous news message. It goes with #1510.
pub fn show_last_news_message() {
    (openers().show_last_news_message)();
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

/// `ShowTimetableWindow` (`gui.h`): open the window with the timetable of a vehicle. It goes with
/// #1512.
pub fn show_timetable_window(v: VehicleRef) {
    (openers().show_timetable_window)(v);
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

/// `const NewsItem *` of the C++ list: live until the next change of the news.
#[derive(Clone, Copy, Debug)]
pub struct NewsItemRef(*const NewsItem);

/// `GetStatusbarNews` (`news_func.h`): get the current status bar news item. It enters no window,
/// and goes with #1510.
#[must_use]
pub fn get_statusbar_news() -> Option<NewsItemRef> {
    let ni = (table().get_statusbar_news)();
    (!ni.is_null()).then_some(NewsItemRef(ni))
}

impl NewsItemRef {
    /// `NewsItem::GetStatusText` (`news_type.h`): gets the status bar message string for this news
    /// item. It enters no window, and goes with #1510.
    #[must_use]
    pub fn get_status_text(self) -> Vec<u8> {
        let mut text = Vec::new();
        let (sink, target) = sink_into(&mut text);
        (table().news_item_get_status_text)(self.0, sink, target);
        text
    }

    /// `NewsItem::headline`, whose bytes live as long as the item. It goes with #1510.
    #[must_use]
    pub fn headline(self) -> ByteSpan {
        (table().news_item_headline)(self.0)
    }
}

/// `HideActiveNewsMessage` (`news_gui.h`): close active news message window. Returns whether there
/// was one. It goes with #1510.
#[must_use]
pub fn hide_active_news_message() -> bool {
    (openers().hide_active_news_message)() != 0
}

/// `StartScenarioEditor` (`genworld.h`): start with a scenario editor. It goes with #1517.
pub fn start_scenario_editor() {
    (openers().start_scenario_editor)();
}

/// `ShowNetworkContentListWindow` (`network/network_content.h`): show the content list window
/// with the given records (empty to search by `type1` and `type2` instead). It goes with #1519.
pub fn show_network_content_list_window(
    content: Vec<Box<ContentInfo>>,
    type1: ContentType,
    type2: ContentType,
) {
    let infos: Vec<*mut ContentInfo> = content.into_iter().map(Box::into_raw).collect();
    (openers().show_network_content_list_window)(infos.as_ptr(), infos.len(), type1, type2);
}

/// `BuildContentTypeStringList` (`network/network_content_gui.h`): update the content-type string
/// list after a language change. It goes with #1519 PR 3.
pub(crate) fn build_content_type_string_list() {
    (openers().build_content_type_string_list)();
}

/// `BuildIndustriesLegend` (`smallmap_gui.h`): update the industry legend for the small map. It
/// goes with #1516 PR 3.
pub(crate) fn build_industries_legend() {
    (openers().build_industries_legend)();
}

/// `ChangeMusicSet` (`settings_gui.h`): switch to the music set at `index`. It goes with #1510
/// PR 2.
pub fn change_music_set(index: i32) {
    (openers().change_music_set)(index);
}

/// `ShowSurveyResultTextfileWindow` (`network/network_gui.h`): show the preview of the survey
/// result. It goes with #1519 PR 3.
pub fn show_survey_result_textfile_window(parent: WindowRef) {
    (openers().show_survey_result_textfile_window)(parent.as_ptr());
}
