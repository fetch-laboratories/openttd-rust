/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The windows of the game that are Rust, above the window system in `openttd-kernels`, which
//! names none of them. The one archive that the game links is made from this crate and holds both.
//!
//! What a window uses of the core stands in `openttd_kernels::gui_api`. What the core needs of the
//! windows goes the other way through [`WINDOWS`].

mod aircraft_gui;
mod airport_gui;
mod autoreplace_gui;
#[cfg(any(windows, feature = "freetype"))]
mod bootstrap_gui;
mod bridge_gui;
mod build_vehicle_gui;
mod cheat_gui;
mod company_gui;
mod console_gui;
mod date_gui;
mod depot_gui;
#[cfg(test)]
mod desc_text;
mod dock_gui;
mod dropdown;
mod engine_gui;
mod error_gui;
mod fios_gui;
mod framerate_gui;
mod genworld_gui;
mod goal_gui;
mod graph_gui;
mod group_gui;
mod help_gui;
mod highscore_gui;
mod house_picker_gui;
mod industry_gui;
mod intro_gui;
mod league_gui;
mod linkgraph_gui;
mod main_gui;
mod misc_gui;
mod music_gui;
mod network_chat_gui;
mod network_content_gui;
mod network_gui;
mod newgrf_badge_gui;
mod newgrf_debug_gui;
mod newgrf_gui;
mod news_gui;
mod object_gui;
mod order_gui;
mod osk_gui;
mod picker_gui;
mod rail_gui;
mod road_gui;
mod roadveh_gui;
mod screenshot_gui;
mod script_gui;
mod settingentry_gui;
mod settings_gui;
mod ship_gui;
mod signs_gui;
mod smallmap_gui;
mod station_gui;
mod statusbar_gui;
mod story_gui;
mod subsidy_gui;
mod terraform_gui;
mod textfile_gui;
mod timetable_gui;
mod toolbar_gui;
mod town_gui;
mod train_gui;
mod transparency_gui;
mod tree_gui;
mod vehicle_gui;
mod vehicle_gui_base;
mod viewport_gui;
mod waypoint_gui;

use crate::build_vehicle_gui::build_window;
use crate::vehicle_gui::list_window;
use crate::vehicle_gui::refit_window;
use crate::vehicle_gui::view_window;
use openttd_kernels::gui_api::RustWindowDesc;
use openttd_kernels::gui_api::RustWindows;
use openttd_kernels::gui_api::install;

/// The descriptions that are Rust, sorted: the original's source file, the number of the
/// description among those of that file, from 0, and the description. Whoever ports a window adds
/// its row. `desc_text.rs` compares each with the original's.
static RUST_WINDOW_DESCS: &[(&str, u32, &RustWindowDesc)] = &[
    ("airport_gui.cpp", 0, &airport_gui::AIR_TOOLBAR_DESC),
    ("airport_gui.cpp", 1, &airport_gui::BUILD_AIRPORT_DESC),
    (
        "autoreplace_gui.cpp",
        0,
        &autoreplace_gui::REPLACE_RAIL_VEHICLE_DESC,
    ),
    (
        "autoreplace_gui.cpp",
        1,
        &autoreplace_gui::REPLACE_ROAD_VEHICLE_DESC,
    ),
    (
        "autoreplace_gui.cpp",
        2,
        &autoreplace_gui::REPLACE_VEHICLE_DESC,
    ),
    #[cfg(any(windows, feature = "freetype"))]
    ("bootstrap_gui.cpp", 0, &bootstrap_gui::BACKGROUND_DESC),
    #[cfg(any(windows, feature = "freetype"))]
    (
        "bootstrap_gui.cpp",
        1,
        &bootstrap_gui::BOOTSTRAP_ERRMSG_DESC,
    ),
    #[cfg(any(windows, feature = "freetype"))]
    (
        "bootstrap_gui.cpp",
        2,
        &bootstrap_gui::BOOTSTRAP_DOWNLOAD_STATUS_WINDOW_DESC,
    ),
    #[cfg(any(windows, feature = "freetype"))]
    ("bootstrap_gui.cpp", 3, &bootstrap_gui::BOOTSTRAP_QUERY_DESC),
    ("bridge_gui.cpp", 0, &bridge_gui::BUILD_BRIDGE_DESC),
    (
        "build_vehicle_gui.cpp",
        0,
        &build_window::BUILD_VEHICLE_DESC,
    ),
    ("cheat_gui.cpp", 0, &cheat_gui::CHEATS_DESC),
    (
        "company_gui.cpp",
        0,
        &company_gui::finances::COMPANY_FINANCES_DESC,
    ),
    (
        "company_gui.cpp",
        1,
        &company_gui::SELECT_COMPANY_LIVERY_DESC,
    ),
    (
        "company_gui.cpp",
        2,
        &company_gui::SELECT_COMPANY_MANAGER_FACE_DESC,
    ),
    (
        "company_gui.cpp",
        3,
        &company_gui::infrastructure::COMPANY_INFRASTRUCTURE_DESC,
    ),
    (
        "company_gui.cpp",
        4,
        &company_gui::company_view::COMPANY_DESC,
    ),
    (
        "company_gui.cpp",
        5,
        &company_gui::buy_company::BUY_COMPANY_DESC,
    ),
    ("console_gui.cpp", 0, &console_gui::CONSOLE_WINDOW_DESC),
    ("date_gui.cpp", 0, &date_gui::SET_DATE_DESC),
    ("depot_gui.cpp", 0, &depot_gui::TRAIN_DEPOT_DESC),
    ("depot_gui.cpp", 1, &depot_gui::ROAD_DEPOT_DESC),
    ("depot_gui.cpp", 2, &depot_gui::SHIP_DEPOT_DESC),
    ("depot_gui.cpp", 3, &depot_gui::AIRCRAFT_DEPOT_DESC),
    ("dock_gui.cpp", 0, &dock_gui::BUILD_DOCKS_TOOLBAR_DESC),
    ("dock_gui.cpp", 1, &dock_gui::BUILD_DOCKS_SCEN_TOOLBAR_DESC),
    ("dock_gui.cpp", 2, &dock_gui::BUILD_DOCK_STATION_DESC),
    ("dock_gui.cpp", 3, &dock_gui::BUILD_DOCKS_DEPOT_DESC),
    ("dropdown.cpp", 0, &dropdown::DROPDOWN_DESC),
    ("engine_gui.cpp", 0, &engine_gui::ENGINE_PREVIEW_DESC),
    ("error_gui.cpp", 0, &error_gui::ERRMSG_DESC),
    ("error_gui.cpp", 1, &error_gui::ERRMSG_FACE_DESC),
    ("fios_gui.cpp", 0, &fios_gui::LOAD_DIALOG_DESC),
    ("fios_gui.cpp", 1, &fios_gui::LOAD_HEIGHTMAP_DIALOG_DESC),
    ("fios_gui.cpp", 2, &fios_gui::LOAD_TOWN_DATA_DIALOG_DESC),
    ("fios_gui.cpp", 3, &fios_gui::SAVE_DIALOG_DESC),
    (
        "framerate_gui.cpp",
        0,
        &framerate_gui::FRAMERATE_DISPLAY_DESC,
    ),
    (
        "framerate_gui.cpp",
        1,
        &framerate_gui::FRAMETIME_GRAPH_WINDOW_DESC,
    ),
    (
        "genworld_gui.cpp",
        0,
        &genworld_gui::GENERATE_LANDSCAPE_DESC,
    ),
    ("genworld_gui.cpp", 1, &genworld_gui::HEIGHTMAP_LOAD_DESC),
    ("genworld_gui.cpp", 2, &genworld_gui::CREATE_SCENARIO_DESC),
    ("genworld_gui.cpp", 3, &genworld_gui::GENERATE_PROGRESS_DESC),
    ("goal_gui.cpp", 0, &goal_gui::GOALS_LIST_DESC),
    ("goal_gui.cpp", 1, &goal_gui::GOAL_QUESTION_LIST_DESC[0]),
    ("goal_gui.cpp", 2, &goal_gui::GOAL_QUESTION_LIST_DESC[1]),
    ("goal_gui.cpp", 3, &goal_gui::GOAL_QUESTION_LIST_DESC[2]),
    ("goal_gui.cpp", 4, &goal_gui::GOAL_QUESTION_LIST_DESC[3]),
    ("graph_gui.cpp", 0, &graph_gui::GRAPH_LEGEND_DESC),
    ("graph_gui.cpp", 1, &graph_gui::OPERATING_PROFIT_DESC),
    ("graph_gui.cpp", 2, &graph_gui::INCOME_GRAPH_DESC),
    ("graph_gui.cpp", 3, &graph_gui::DELIVERED_CARGO_GRAPH_DESC),
    ("graph_gui.cpp", 4, &graph_gui::PERFORMANCE_HISTORY_DESC),
    ("graph_gui.cpp", 5, &graph_gui::COMPANY_VALUE_GRAPH_DESC),
    ("graph_gui.cpp", 6, &graph_gui::CARGO_PAYMENT_RATES_DESC),
    ("graph_gui.cpp", 7, &graph_gui::INDUSTRY_PRODUCTION_DESC),
    ("graph_gui.cpp", 8, &graph_gui::TOWN_CARGO_GRAPH_DESC),
    (
        "graph_gui.cpp",
        9,
        &graph_gui::PERFORMANCE_RATING_DETAIL_DESC,
    ),
    ("group_gui.cpp", 0, &group_gui::VEHICLE_GROUP_DESC[0]),
    ("group_gui.cpp", 1, &group_gui::VEHICLE_GROUP_DESC[1]),
    ("group_gui.cpp", 2, &group_gui::VEHICLE_GROUP_DESC[2]),
    ("group_gui.cpp", 3, &group_gui::VEHICLE_GROUP_DESC[3]),
    ("help_gui.cpp", 0, &help_gui::HELPWIN_DESC),
    ("highscore_gui.cpp", 0, &highscore_gui::HIGHSCORE_DESC),
    ("highscore_gui.cpp", 1, &highscore_gui::ENDSCREEN_DESC),
    ("industry_gui.cpp", 0, &industry_gui::BUILD_INDUSTRY_DESC),
    ("industry_gui.cpp", 1, &industry_gui::INDUSTRY_VIEW_DESC),
    (
        "industry_gui.cpp",
        2,
        &industry_gui::INDUSTRY_DIRECTORY_DESC,
    ),
    ("industry_gui.cpp", 3, &industry_gui::INDUSTRY_CARGOES_DESC),
    ("intro_gui.cpp", 0, &intro_gui::SELECT_GAME_DESC),
    ("league_gui.cpp", 0, &league_gui::PERFORMANCE_LEAGUE_DESC),
    ("league_gui.cpp", 1, &league_gui::SCRIPT_LEAGUE_DESC),
    (
        "linkgraph/linkgraph_gui.cpp",
        0,
        &linkgraph_gui::LINKGRAPH_LEGEND_DESC,
    ),
    ("main_gui.cpp", 0, &main_gui::MAIN_WINDOW_DESC),
    ("misc_gui.cpp", 0, &misc_gui::LAND_INFO_DESC),
    ("misc_gui.cpp", 1, &misc_gui::ABOUT_DESC),
    ("misc_gui.cpp", 2, &misc_gui::TOOL_TIPS_DESC),
    ("misc_gui.cpp", 3, &misc_gui::QUERY_STRING_DESC),
    ("misc_gui.cpp", 4, &misc_gui::QUERY_DESC),
    ("music_gui.cpp", 0, &music_gui::MUSIC_TRACK_SELECTION_DESC),
    ("music_gui.cpp", 1, &music_gui::MUSIC_WINDOW_DESC),
    (
        "network/network_chat_gui.cpp",
        0,
        &network_chat_gui::CHAT_WINDOW_DESC,
    ),
    (
        "network/network_content_gui.cpp",
        0,
        &network_content_gui::download::NETWORK_CONTENT_DOWNLOAD_STATUS_WINDOW_DESC,
    ),
    (
        "network/network_content_gui.cpp",
        1,
        &network_content_gui::NETWORK_CONTENT_LIST_DESC,
    ),
    (
        "network/network_gui.cpp",
        0,
        &network_gui::server_list::NETWORK_GAME_WINDOW_DESC,
    ),
    (
        "network/network_gui.cpp",
        1,
        &network_gui::NETWORK_START_SERVER_WINDOW_DESC,
    ),
    (
        "network/network_gui.cpp",
        2,
        &network_gui::client_list::CLIENT_LIST_DESC,
    ),
    (
        "network/network_gui.cpp",
        3,
        &network_gui::NETWORK_JOIN_STATUS_WINDOW_DESC,
    ),
    (
        "network/network_gui.cpp",
        4,
        &network_gui::NETWORK_ASK_RELAY_DESC,
    ),
    (
        "network/network_gui.cpp",
        5,
        &network_gui::NETWORK_ASK_SURVEY_DESC,
    ),
    (
        "newgrf_debug_gui.cpp",
        0,
        &newgrf_debug_gui::NEWGRF_INSPECT_CHAIN_DESC,
    ),
    (
        "newgrf_debug_gui.cpp",
        1,
        &newgrf_debug_gui::NEWGRF_INSPECT_DESC,
    ),
    (
        "newgrf_debug_gui.cpp",
        2,
        &newgrf_debug_gui::SPRITE_ALIGNER_DESC,
    ),
    (
        "newgrf_gui.cpp",
        0,
        &newgrf_gui::parameters::NEWGRF_PARAMETERS_DESC,
    ),
    ("newgrf_gui.cpp", 1, &newgrf_gui::settings::NEWGRF_DESC),
    ("newgrf_gui.cpp", 2, &newgrf_gui::preset::SAVE_PRESET_DESC),
    ("newgrf_gui.cpp", 3, &newgrf_gui::scan::SCAN_PROGRESS_DESC),
    ("news_gui.cpp", 0, &news_gui::NORMAL_NEWS_DESC),
    ("news_gui.cpp", 1, &news_gui::VEHICLE_NEWS_DESC),
    ("news_gui.cpp", 2, &news_gui::COMPANY_NEWS_DESC),
    ("news_gui.cpp", 3, &news_gui::THIN_NEWS_DESC),
    ("news_gui.cpp", 4, &news_gui::SMALL_NEWS_DESC),
    ("news_gui.cpp", 5, &news_gui::MESSAGE_HISTORY_DESC),
    ("object_gui.cpp", 0, &object_gui::BUILD_OBJECT_DESC),
    ("order_gui.cpp", 0, &order_gui::ORDERS_TRAIN_DESC),
    ("order_gui.cpp", 1, &order_gui::ORDERS_DESC),
    ("order_gui.cpp", 2, &order_gui::OTHER_ORDERS_DESC),
    ("osk_gui.cpp", 0, &osk_gui::OSK_DESC),
    ("rail_gui.cpp", 0, &rail_gui::BUILD_RAIL_DESC),
    ("rail_gui.cpp", 1, &rail_gui::STATION_BUILDER_DESC),
    ("rail_gui.cpp", 2, &rail_gui::SIGNAL_BUILDER_DESC),
    ("rail_gui.cpp", 3, &rail_gui::BUILD_DEPOT_DESC),
    ("rail_gui.cpp", 4, &rail_gui::BUILD_WAYPOINT_DESC),
    ("road_gui.cpp", 0, &road_gui::BUILD_ROAD_DESC),
    ("road_gui.cpp", 1, &road_gui::BUILD_TRAMWAY_DESC),
    ("road_gui.cpp", 2, &road_gui::BUILD_ROAD_SCEN_DESC),
    ("road_gui.cpp", 3, &road_gui::BUILD_TRAMWAY_SCEN_DESC),
    ("road_gui.cpp", 4, &road_gui::BUILD_ROAD_DEPOT_DESC),
    ("road_gui.cpp", 5, &road_gui::ROAD_STATION_PICKER_DESC),
    ("road_gui.cpp", 6, &road_gui::TRAM_STATION_PICKER_DESC),
    ("road_gui.cpp", 7, &road_gui::BUILD_ROAD_WAYPOINT_DESC),
    (
        "screenshot_gui.cpp",
        0,
        &screenshot_gui::SCREENSHOT_WINDOW_DESC,
    ),
    ("settings_gui.cpp", 0, &settings_gui::GAME_OPTIONS_DESC),
    (
        "settings_gui.cpp",
        1,
        &settings_gui::custom_currency::CUST_CURRENCY_DESC,
    ),
    ("signs_gui.cpp", 0, &signs_gui::SIGN_LIST_DESC),
    ("signs_gui.cpp", 1, &signs_gui::QUERY_SIGN_EDIT_DESC),
    ("smallmap_gui.cpp", 0, &smallmap_gui::SMALLMAP_DESC),
    ("station_gui.cpp", 0, &station_gui::COMPANY_STATIONS_DESC),
    ("station_gui.cpp", 1, &station_gui::STATION_VIEW_DESC),
    ("station_gui.cpp", 2, &station_gui::SELECT_STATION_DESC),
    ("statusbar_gui.cpp", 0, &statusbar_gui::MAIN_STATUS_DESC),
    ("story_gui.cpp", 0, &story_gui::STORY_BOOK_DESC),
    ("story_gui.cpp", 1, &story_gui::STORY_BOOK_GS_DESC),
    ("subsidy_gui.cpp", 0, &subsidy_gui::SUBSIDIES_LIST_DESC),
    ("terraform_gui.cpp", 0, &terraform_gui::TERRAFORM_DESC),
    (
        "terraform_gui.cpp",
        1,
        &terraform_gui::SCEN_EDIT_LAND_GEN_DESC,
    ),
    ("textfile_gui.cpp", 0, &textfile_gui::TEXTFILE_DESC),
    ("timetable_gui.cpp", 0, &timetable_gui::TIMETABLE_DESC),
    ("toolbar_gui.cpp", 0, &toolbar_gui::TOOLB_NORMAL_DESC),
    ("toolbar_gui.cpp", 1, &toolbar_gui::TOOLB_SCEN_DESC),
    ("town_gui.cpp", 0, &town_gui::TOWN_AUTHORITY_DESC),
    ("town_gui.cpp", 1, &town_gui::TOWN_GAME_VIEW_DESC),
    ("town_gui.cpp", 2, &town_gui::TOWN_EDITOR_VIEW_DESC),
    ("town_gui.cpp", 3, &town_gui::TOWN_DIRECTORY_DESC),
    ("town_gui.cpp", 4, &town_gui::FOUND_TOWN_DESC),
    ("town_gui.cpp", 5, &house_picker_gui::BUILD_HOUSE_DESC),
    (
        "transparency_gui.cpp",
        0,
        &transparency_gui::TRANSPARENCY_DESC,
    ),
    ("tree_gui.cpp", 0, &tree_gui::BUILD_TREES_DESC),
    ("vehicle_gui.cpp", 0, &refit_window::VEHICLE_REFIT_DESC),
    ("vehicle_gui.cpp", 1, &list_window::VEHICLE_LIST_DESC[0]),
    ("vehicle_gui.cpp", 2, &list_window::VEHICLE_LIST_DESC[1]),
    ("vehicle_gui.cpp", 3, &list_window::VEHICLE_LIST_DESC[2]),
    ("vehicle_gui.cpp", 4, &list_window::VEHICLE_LIST_DESC[3]),
    (
        "vehicle_gui.cpp",
        5,
        &vehicle_gui::TRAIN_VEHICLE_DETAILS_DESC,
    ),
    (
        "vehicle_gui.cpp",
        6,
        &vehicle_gui::NONTRAIN_VEHICLE_DETAILS_DESC,
    ),
    ("vehicle_gui.cpp", 7, &view_window::VEHICLE_VIEW_DESC),
    ("vehicle_gui.cpp", 8, &view_window::TRAIN_VIEW_DESC),
    ("viewport_gui.cpp", 0, &viewport_gui::EXTRA_VIEWPORT_DESC),
    ("waypoint_gui.cpp", 0, &waypoint_gui::WAYPOINT_VIEW_DESC),
];

/// What the core gets of this crate.
static WINDOWS: RustWindows = RustWindows {
    descs: RUST_WINDOW_DESCS,
    ask_exit_game: intro_gui::ask_exit_game,
    before_newgrf_scan: newgrf_gui::settings::before_newgrf_scan,
    build_content_type_string_list: network_content_gui::build_content_type_string_list,
    cc_create_group: group_gui::cc_create_group,
    center_small_map_on_current_pos: smallmap_gui::center_small_map_on_current_pos,
    clear_error_messages: error_gui::clear_error_messages,
    delete_depot_highlight_of_vehicle: depot_gui::delete_depot_highlight_of_vehicle,
    delete_group_highlight_of_vehicle: group_gui::delete_group_highlight_of_vehicle,
    delete_rename_sign_window: signs_gui::delete_rename_sign_window,
    get_small_map_station_middle: smallmap_gui::get_small_map_station_middle,
    get_toolbar_maximal_image_size: toolbar_gui::get_toolbar_maximal_image_size,
    gui_show_tooltips: misc_gui::gui_show_tooltips,
    handle_click_on_sign: signs_gui::handle_click_on_sign,
    iconsole_clear_buffer: console_gui::iconsole_clear_buffer,
    iconsole_close: console_gui::iconsole_close,
    iconsole_gui_free: console_gui::iconsole_gui_free,
    iconsole_gui_init: console_gui::iconsole_gui_init,
    iconsole_gui_print: console_gui::iconsole_gui_print,
    iconsole_resize: console_gui::iconsole_resize,
    init_depot_window_block_sizes: depot_gui::init_depot_window_block_sizes,
    initialize_airport_gui: airport_gui::initialize_airport_gui,
    initialize_dock_gui: dock_gui::initialize_dock_gui,
    initialize_graph_gui: graph_gui::initialize_graph_gui,
    initialize_gui: vehicle_gui_base::initialize_gui,
    initialize_object_gui: object_gui::initialize_object_gui,
    is_news_ticker_shown: statusbar_gui::is_news_ticker_shown,
    is_osk_opened_for: osk_gui::is_osk_opened_for,
    initialize_rail_gui: rail_gui::initialize_rail_gui,
    initialize_road_gui: road_gui::initialize_road_gui,
    open_news_window: news_gui::open_news_window,
    reinit_gui_after_toggle_elrail: rail_gui::reinit_gui_after_toggle_elrail,
    reset_rail_gui: rail_gui::reset_rail_gui,
    reset_road_toolbar: road_gui::reset_road_toolbar,
    reset_signal_variant: rail_gui::reset_signal_variant,
    schedule_error_message: error_gui::schedule_error_message,
    set_screenshot_window_visibility: screenshot_gui::set_screenshot_window_visibility,
    setup_colours_and_initial_window: main_gui::setup_colours_and_initial_window,
    #[cfg(any(windows, feature = "freetype"))]
    show_bootstrap_windows: bootstrap_gui::show_bootstrap_windows,
    #[cfg(not(any(windows, feature = "freetype")))]
    show_bootstrap_windows: || openttd_kernels::services_assert::not_reached(),
    show_buy_company_dialog: company_gui::show_buy_company_dialog,
    show_client_list: network_gui::client_list::show_client_list,
    show_company: company_gui::show_company,
    show_company_finances: company_gui::show_company_finances,
    show_depot_window: depot_gui::show_depot_window,
    show_end_game_chart: highscore_gui::show_end_game_chart,
    show_engine_preview_window: engine_gui::show_engine_preview_window,
    show_error_message: error_gui::show_error_message,
    show_first_error: error_gui::show_first_error,
    show_framerate_window: framerate_gui::show_framerate_window,
    show_generate_world_progress: genworld_gui::show_generate_world_progress,
    show_goal_question: goal_gui::show_goal_question,
    show_industry_view_window: industry_gui::show_industry_view_window,
    show_join_status_window: network_gui::show_join_status_window,
    show_network_ask_relay: network_gui::show_network_ask_relay,
    show_network_ask_survey: network_gui::show_network_ask_survey,
    show_network_need_password: network_gui::show_network_need_password,
    show_newgrf_error: newgrf_gui::show_newgrf_error,
    show_on_screen_keyboard: osk_gui::show_on_screen_keyboard,
    show_query: misc_gui::show_query,
    show_rename_sign_window: signs_gui::show_rename_sign_window,
    show_story_book: story_gui::show_story_book,
    show_station_view_window: station_gui::show_station_view_window,
    show_town_view_window: town_gui::show_town_view_window,
    show_vehicle_view_window: view_window::show_vehicle_view_window,
    show_vital_windows: main_gui::show_vital_windows,
    show_waypoint_window: waypoint_gui::show_waypoint_window,
    unshow_critical_error: error_gui::unshow_critical_error,
    update_newgrf_scan_status: newgrf_gui::scan::update_newgrf_scan_status,
};

/// Give the core the windows. `src/rust/rust_window.cpp` calls it before `main`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_gui_bind() {
    console_gui::make_console();
    install(&WINDOWS);
}
