/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Code related to the (main) toolbar (`toolbar_gui.cpp`): the main toolbar, that of the scenario
//! editor, and the menus of both. The widget that lays the buttons out is in `arrangement.rs`, and
//! what the menus change in the game in the core's `toolbar_gui.rs`.
//!
//! The statics of this module follow the contract of `GameState`: the game-state mutex serializes
//! their use, and each access is one load or store that leaves no reference. They outlive the
//! window, as the original's do.

mod arrangement;

use crate::console_gui::iconsole_switch;
use crate::dropdown::show_drop_down_list;
use crate::rail_gui::get_rail_type_drop_down_list;
use crate::road_gui::{get_road_type_drop_down_list, get_scen_road_type_drop_down_list};
use crate::signs_gui::show_sign_list;
use crate::viewport_gui::{
    show_extra_viewport_window, show_extra_viewport_window_for_tile_under_cursor,
};
use CallBackFunction as Cbf;
use arrangement::{make_main_container, make_scenario_container};
use openttd_kernels::company_type::{CompanyID, CompanyMask};
use openttd_kernels::gfx_type::{
    Colours, CursorID, FontSize, SpriteID, StringAlignment, TextColour, WindowKeyCodes as Key,
};
use openttd_kernels::gui_api::{
    AbstractFileType, CalendarTime, CalendarYear, CmdPause, CommandCallback, CompanyRef, Dimension,
    DropDownIcon, DropDownList, DropDownListIconItem, DropDownListItem, DropDownListItemBase,
    DropDownListStringItem, DropDownOption, DropDownOptions, DropDownString, EventState, GameState,
    HighLightStyle, Hotkey, HotkeyList, IntervalTimer, NWidgetPart, PAL_NONE, PlaceHouses, Point,
    PostedCommand, QueryStringFlag, QueryStringFlags, Rect, RustWindowDesc, SPR_ARROW_DOWN,
    SPR_ARROW_UP, SPR_COMPANY_ICON, SPR_CURSOR_QUERY, SPR_CURSOR_SIGN, SPR_EMPTY,
    SPR_IMG_AIRPLANESLIST, SPR_IMG_AIRPORT, SPR_IMG_BUILD_CANAL, SPR_IMG_BUILDAIR,
    SPR_IMG_BUILDRAIL, SPR_IMG_BUILDROAD, SPR_IMG_BUILDTRAMS, SPR_IMG_BUILDWATER,
    SPR_IMG_COMPANY_FINANCE, SPR_IMG_COMPANY_GENERAL, SPR_IMG_COMPANY_LEAGUE, SPR_IMG_COMPANY_LIST,
    SPR_IMG_FASTFORWARD, SPR_IMG_GOAL, SPR_IMG_GRAPHS, SPR_IMG_INDUSTRY, SPR_IMG_LANDSCAPING,
    SPR_IMG_MESSAGES, SPR_IMG_MUSIC, SPR_IMG_PAUSE, SPR_IMG_PLANTTREES, SPR_IMG_QUERY,
    SPR_IMG_SAVE, SPR_IMG_SETTINGS, SPR_IMG_SHIPLIST, SPR_IMG_SIGN, SPR_IMG_SMALLMAP,
    SPR_IMG_STORY_BOOK, SPR_IMG_SUBSIDIES, SPR_IMG_SWITCH_TOOLBAR, SPR_IMG_TOWN, SPR_IMG_TRAINLIST,
    SPR_IMG_TRUCKLIST, SPR_IMG_ZOOMIN, SPR_IMG_ZOOMOUT, SPR_LOCK, SaveLoadOperation,
    ScreenshotType, TextStyle, TransparencyOption, VehicleType, WidgetData, WidgetID, WidgetRef,
    WidgetSize, WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowFlag,
    WindowHandler, WindowNumber, WindowPosition, WindowRef, ZoomStateChange, ask_exit_to_game_menu,
    change_game_speed, check_blitter, convert_ymd_to_date, ctrl_pressed, delete_all_messages,
    do_zoom_in_out_window, draw_string, facility_display_opt, game_mode, game_speed,
    get_company_palette, get_height, get_main_window, get_mask_for_road_tram_type, get_road_types,
    get_square_scaled_sprite_size, get_string, get_string_bounding_box, handle_exit_game_request,
    handle_zoom_message, invalidate_window_classes_data, is_displayed, is_transparency_set,
    league_table_titles, league_table_with_number, local_company, make_drop_down_list_checked_item,
    make_drop_down_list_divider_item, make_drop_down_list_icon_item,
    make_drop_down_list_string_item, make_leaf, make_nwidgets, make_screenshot_with_confirm,
    make_spacer, mark_whole_screen_dirty, maxdim, network_can_join_company,
    network_client_request_move, network_server, network_server_do_move, networking, new_window,
    num_goals, num_story_pages, parse_integer_clamped, pause_mode, place_proc_sign,
    position_main_toolbar, reset_object_to_place, set_facility_display_opt,
    set_left_button_clicked, set_object_to_place, set_starting_year, settings_client,
    settings_game, show_about_window, show_ai_config_window, show_build_air_toolbar,
    show_build_docks_scen_toolbar, show_build_docks_toolbar, show_build_house_picker,
    show_build_industry_window, show_build_rail_toolbar, show_build_road_scen_toolbar,
    show_build_road_toolbar, show_build_trees_toolbar, show_cargo_payment_rates, show_cheat_window,
    show_client_list, show_company, show_company_finances, show_company_stations,
    show_company_value_graph, show_delivered_cargo_graph, show_editor_terraform_toolbar,
    show_first_league_table, show_found_town_window, show_framerate_window, show_game_options,
    show_goals_list, show_gs_config_window, show_help_window, show_highscore_table,
    show_income_graph, show_industry_cargoes_window, show_industry_directory, show_land_info,
    show_last_news_message, show_link_graph_legend, show_message_history, show_music_window,
    show_newgrf_settings, show_operating_profit_graph, show_performance_history_graph,
    show_performance_league_table, show_performance_rating_detail, show_query_string,
    show_save_load_dialog, show_screenshot_window, show_script_debug_window,
    show_script_league_table, show_small_map, show_sprite_aligner_window, show_story_book,
    show_subsidies_list, show_terraform_toolbar, show_town_directory, show_transparency_toolbar,
    show_vehicle_list_window, snd_click_beep, snd_confirm_beep, sprite_exists,
    toggle_bounding_boxes, toggle_dirty_blocks, toggle_display_opt, toggle_transparency,
    toggle_widget_outlines, toolbar_width, type_availability, user_is_allowed_to_change_newgrfs,
};
use openttd_kernels::network_type::ClientID;
use openttd_kernels::openttd::{DisplayOptions, GameMode, PauseMode};
use openttd_kernels::rail_type::RailType;
use openttd_kernels::road_type::{RoadTramType, RoadTramTypes, RoadType};
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::station_type::{STATION_FACILITY_GHOST, StationFacility};
use openttd_kernels::story_type::StoryPageID;
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_ABOUT_MENU_ABOUT_OPENTTD, STR_ABOUT_MENU_AI_DEBUG, STR_ABOUT_MENU_HELP,
    STR_ABOUT_MENU_LAND_BLOCK_INFO, STR_ABOUT_MENU_SCREENSHOT, STR_ABOUT_MENU_SHOW_FRAMERATE,
    STR_ABOUT_MENU_SPRITE_ALIGNER, STR_ABOUT_MENU_TOGGLE_BOUNDING_BOXES,
    STR_ABOUT_MENU_TOGGLE_CONSOLE, STR_ABOUT_MENU_TOGGLE_DIRTY_BLOCKS,
    STR_ABOUT_MENU_TOGGLE_WIDGET_OUTLINES, STR_AIRCRAFT_MENU_AIRPORT_CONSTRUCTION,
    STR_COMPANY_NAME_COMPANY_NUM, STR_FILE_MENU_EXIT, STR_FILE_MENU_LOAD_GAME,
    STR_FILE_MENU_QUIT_GAME, STR_FILE_MENU_SAVE_GAME, STR_GOALS_SPECTATOR,
    STR_GRAPH_MENU_CARGO_PAYMENT_RATES, STR_GRAPH_MENU_COMPANY_LEAGUE_TABLE,
    STR_GRAPH_MENU_COMPANY_VALUE_GRAPH, STR_GRAPH_MENU_DELIVERED_CARGO_GRAPH,
    STR_GRAPH_MENU_DETAILED_PERFORMANCE_RATING, STR_GRAPH_MENU_HIGHSCORE,
    STR_GRAPH_MENU_INCOME_GRAPH, STR_GRAPH_MENU_OPERATING_PROFIT_GRAPH,
    STR_GRAPH_MENU_PERFORMANCE_HISTORY_GRAPH, STR_INDUSTRY_MENU_FUND_NEW_INDUSTRY,
    STR_INDUSTRY_MENU_INDUSTRY_CHAIN, STR_INDUSTRY_MENU_INDUSTRY_DIRECTORY, STR_JUST_DATE_LONG,
    STR_JUST_INT, STR_LANDSCAPING_MENU_LANDSCAPING, STR_LANDSCAPING_MENU_PLACE_SIGN,
    STR_LANDSCAPING_MENU_PLANT_TREES, STR_MAP_MENU_EXTRA_VIEWPORT, STR_MAP_MENU_LINGRAPH_LEGEND,
    STR_MAP_MENU_MAP_OF_WORLD, STR_MAP_MENU_SIGN_LIST, STR_MAPGEN_START_DATE_QUERY_CAPT,
    STR_NETWORK_COMPANY_LIST_CLIENT_LIST, STR_NETWORK_COMPANY_LIST_SPECTATE,
    STR_NEWS_MENU_DELETE_ALL_MESSAGES, STR_NEWS_MENU_LAST_MESSAGE_NEWS_REPORT,
    STR_NEWS_MENU_MESSAGE_HISTORY_MENU, STR_NULL, STR_SCENEDIT_FILE_MENU_LOAD_HEIGHTMAP,
    STR_SCENEDIT_FILE_MENU_LOAD_SCENARIO, STR_SCENEDIT_FILE_MENU_QUIT,
    STR_SCENEDIT_FILE_MENU_QUIT_EDITOR, STR_SCENEDIT_FILE_MENU_SAVE_HEIGHTMAP,
    STR_SCENEDIT_FILE_MENU_SAVE_SCENARIO, STR_SCENEDIT_TOOLBAR_DISPLAY_MAP_TOWN_DIRECTORY_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_INDUSTRY_GENERATION_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_LANDSCAPE_GENERATION_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_BACKWARD_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_FORWARD_TOOLTIP, STR_SCENEDIT_TOOLBAR_OPENTTD,
    STR_SCENEDIT_TOOLBAR_PLACE_SIGN_TOOLTIP, STR_SCENEDIT_TOOLBAR_PLANT_TREES_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_ROAD_CONSTRUCTION_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_SAVE_SCENARIO_LOAD_SCENARIO_TOOLTIP, STR_SCENEDIT_TOOLBAR_SCENARIO_EDITOR,
    STR_SCENEDIT_TOOLBAR_SET_DATE_TOOLTIP, STR_SCENEDIT_TOOLBAR_TOWN_GENERATION_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_TRAM_CONSTRUCTION_TOOLTIP, STR_SCENEDIT_TOWN_MENU_BUILD_TOWN,
    STR_SCENEDIT_TOWN_MENU_PACE_HOUSE, STR_SETTINGS_MENU_AI_SETTINGS,
    STR_SETTINGS_MENU_FULL_ANIMATION, STR_SETTINGS_MENU_FULL_DETAIL,
    STR_SETTINGS_MENU_GAME_OPTIONS, STR_SETTINGS_MENU_GAMESCRIPT_SETTINGS,
    STR_SETTINGS_MENU_NEWGRF_SETTINGS, STR_SETTINGS_MENU_SANDBOX_OPTIONS,
    STR_SETTINGS_MENU_SHOW_COMPETITOR_SIGNS, STR_SETTINGS_MENU_SIGNS_DISPLAYED,
    STR_SETTINGS_MENU_STATION_NAMES_BUS, STR_SETTINGS_MENU_STATION_NAMES_DISPLAYED,
    STR_SETTINGS_MENU_STATION_NAMES_GHOST, STR_SETTINGS_MENU_STATION_NAMES_LORRY,
    STR_SETTINGS_MENU_STATION_NAMES_PLANE, STR_SETTINGS_MENU_STATION_NAMES_SHIP,
    STR_SETTINGS_MENU_STATION_NAMES_TRAIN, STR_SETTINGS_MENU_TOWN_NAMES_DISPLAYED,
    STR_SETTINGS_MENU_TRANSPARENCY_OPTIONS, STR_SETTINGS_MENU_TRANSPARENT_BUILDINGS,
    STR_SETTINGS_MENU_TRANSPARENT_SIGNS, STR_SETTINGS_MENU_WAYPOINTS_DISPLAYED,
    STR_STORY_BOOK_SPECTATOR, STR_SUBSIDIES_MENU_SUBSIDIES, STR_TOOLBAR_SOUND_MUSIC,
    STR_TOOLBAR_TOOLTIP_BUILD_SHIP_DOCKS, STR_TOOLBAR_TOOLTIP_FORWARD,
    STR_TOOLBAR_TOOLTIP_LAND_BLOCK_INFORMATION, STR_TOOLBAR_TOOLTIP_OPTIONS,
    STR_TOOLBAR_TOOLTIP_PAUSE_GAME, STR_TOOLBAR_TOOLTIP_SHOW_SOUND_MUSIC_WINDOW,
    STR_TOOLBAR_TOOLTIP_SWITCH_TOOLBAR, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_IN,
    STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_OUT, STR_TOWN_MENU_FOUND_TOWN, STR_TOWN_MENU_TOWN_DIRECTORY,
    STR_WATERWAYS_MENU_WATERWAYS_CONSTRUCTION,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::town_type::TownFounding;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget_function, nwidget_id, set_alignment, set_fill,
    set_padding_all, set_pip, set_sprite_tip, set_text_style, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_TE_DATE, WID_TE_DATE_BACKWARD, WID_TE_DATE_FORWARD, WID_TE_DATE_PANEL, WID_TE_FAST_FORWARD,
    WID_TE_HELP, WID_TE_INDUSTRY, WID_TE_LAND_GENERATE, WID_TE_MUSIC_SOUND, WID_TE_PAUSE,
    WID_TE_ROADS, WID_TE_SAVE, WID_TE_SETTINGS, WID_TE_SIGNS, WID_TE_SMALL_MAP, WID_TE_SPACER,
    WID_TE_SWITCH_BAR, WID_TE_TOWN_GENERATE, WID_TE_TRAMS, WID_TE_TREES, WID_TE_WATER,
    WID_TE_ZOOM_IN, WID_TE_ZOOM_OUT, WID_TN_AIR, WID_TN_AIRCRAFT, WID_TN_BUILDING_TOOLS_START,
    WID_TN_COMPANIES, WID_TN_FAST_FORWARD, WID_TN_FINANCES, WID_TN_GOAL, WID_TN_GRAPHS,
    WID_TN_HELP, WID_TN_INDUSTRIES, WID_TN_LANDSCAPE, WID_TN_LEAGUE, WID_TN_MESSAGES,
    WID_TN_MUSIC_SOUND, WID_TN_PAUSE, WID_TN_RAILS, WID_TN_ROADS, WID_TN_ROADVEHS, WID_TN_SAVE,
    WID_TN_SETTINGS, WID_TN_SHIPS, WID_TN_SMALL_MAP, WID_TN_STATIONS, WID_TN_STORY,
    WID_TN_SUBSIDIES, WID_TN_SWITCH_BAR, WID_TN_TOWNS, WID_TN_TRAINS, WID_TN_TRAMS,
    WID_TN_VEHICLE_START, WID_TN_WATER, WID_TN_ZOOM_IN, WID_TN_ZOOM_OUT,
};

/// `_last_built_railtype`.
#[expect(
    unsafe_code,
    reason = "a static that the C++ rail toolbar reaches by its symbol"
)]
#[unsafe(export_name = "_last_built_railtype")]
static LAST_BUILT_RAILTYPE: GameState<RailType> = GameState::new(RailType::RAILTYPE_RAIL);
/// `_last_built_roadtype`.
#[expect(
    unsafe_code,
    reason = "a static that the C++ road toolbar reaches by its symbol"
)]
#[unsafe(export_name = "_last_built_roadtype")]
static LAST_BUILT_ROADTYPE: GameState<RoadType> = GameState::new(RoadType::ROADTYPE_ROAD);
/// `_last_built_tramtype`.
#[expect(
    unsafe_code,
    reason = "a static that the C++ road toolbar reaches by its symbol"
)]
#[unsafe(export_name = "_last_built_tramtype")]
static LAST_BUILT_TRAMTYPE: GameState<RoadType> = GameState::new(RoadType::ROADTYPE_ROAD);

/// `ToolbarMode`: toolbar modes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ToolbarMode(u8);

impl ToolbarMode {
    /// One row with all buttons, or the upper of two before the player has switched.
    const TB_NORMAL: Self = Self(0);
    /// The upper of two rows.
    const TB_UPPER: Self = Self(1);
    /// The lower of two rows.
    const TB_LOWER: Self = Self(2);
}

/// `CallBackFunction`: callback functions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CallBackFunction(u8);

impl CallBackFunction {
    const CBF_NONE: Self = Self(0);
    const CBF_PLACE_SIGN: Self = Self(1);
    const CBF_PLACE_LANDINFO: Self = Self(2);
}

/// `_last_started_action`: last started user action.
static LAST_STARTED_ACTION: GameState<CallBackFunction> = GameState::new(Cbf::CBF_NONE);
/// `_toolbar_mode`.
static TOOLBAR_MODE: GameState<ToolbarMode> = GameState::new(ToolbarMode::TB_NORMAL);

/// One load of a static of this module.
#[expect(unsafe_code, reason = "loads the module's static")]
fn load<T: Copy>(variable: &GameState<T>) -> T {
    // SAFETY: The module's contract; the load takes no reference.
    unsafe { variable.get().read() }
}

/// One store to a static of this module.
#[expect(unsafe_code, reason = "stores to the module's static")]
fn store<T: Copy>(variable: &GameState<T>, value: T) {
    // SAFETY: The module's contract; the store takes no reference.
    unsafe { variable.get().write(value) };
}

/// `_toolbar_mode`.
fn toolbar_mode() -> ToolbarMode {
    load(&TOOLBAR_MODE)
}

/// Remember the action that a button or a menu entry started, if it started one.
fn remember_action(cbf: CallBackFunction) {
    if cbf != Cbf::CBF_NONE {
        store(&LAST_STARTED_ACTION, cbf);
    }
}

/// Whether this is the scenario editor.
fn in_editor() -> bool {
    game_mode() == GameMode::GM_EDITOR
}

/// The widget of a button that both toolbars have: `_game_mode == GM_EDITOR ? editor : normal`.
fn widget_of_mode(editor: WidgetID, normal: WidgetID) -> WidgetID {
    if in_editor() { editor } else { normal }
}

/// A number as a parameter of a text.
fn number(value: impl Into<i64>) -> StringParameterData<'static> {
    StringParameterData::Integer(value.into().cast_unsigned())
}

/// `(CompanyID)index` and the like: the ID that a menu entry stands for.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the menus' callbacks cast the int index to IDs of uint8_t (toolbar_gui.cpp)"
)]
const fn id_of(index: i32) -> u8 {
    index as u8
}

/// `DropDownListCompanyItem`: company name list item, with company-colour icon, name, and lock
/// components.
type DropDownListCompanyItem =
    DropDownIcon<DropDownIcon<DropDownString<DropDownListItemBase>, true>>;

/// The constructor of `DropDownListCompanyItem`.
fn make_drop_down_list_company_item(company: CompanyID, shaded: bool) -> DropDownListCompanyItem {
    let lock = if network_can_join_company(company) {
        SPR_EMPTY
    } else {
        SPR_LOCK
    };
    let index = company.base();
    let name = get_string(STR_COMPANY_NAME_COMPANY_NUM, [number(index), number(index)]);
    let item = DropDownListItemBase::new(index.into(), false, shaded);
    DropDownIcon::new(
        SPR_COMPANY_ICON,
        get_company_palette(company),
        DropDownIcon::new(lock, PAL_NONE, DropDownString::new(name, item)),
    )
}

/// `MakeDropDownListStringItem(string, value)`.
fn string_item(string: StringID, value: i32) -> DropDownListStringItem {
    make_drop_down_list_string_item(get_string(string, []), value, false, false)
}

/// `MakeDropDownListIconItem(sprite, PAL_NONE, string, value)`.
fn icon_item(sprite: SpriteID, string: StringID, value: i32) -> DropDownListIconItem {
    let text = get_string(string, []);
    make_drop_down_list_icon_item(None, (sprite, PAL_NONE), text, value, false, false)
}

/// `GetToolbarDropDownOptions`.
fn get_toolbar_drop_down_options() -> DropDownOptions {
    if settings_client().gui.toolbar_dropdown_autoselect.get() {
        return DropDownOptions::from_element(DropDownOption::InstantClose);
    }
    DropDownOptions::EMPTY
}

/// `ShowDropDownList(w, list, selected, widget, width, GetToolbarDropDownOptions())`.
fn show_toolbar_list(
    w: WindowRef,
    widget: WidgetID,
    list: DropDownList,
    selected: i32,
    width: u32,
) {
    let options = get_toolbar_drop_down_options();
    show_drop_down_list(w, list, selected, widget, width, options);
}

/// `PopupMainToolbarMenu(w, widget, list, def)`: pop up a generic text only menu under the button
/// `widget` of the toolbar `w`, with the default item `def`.
fn popup_main_toolbar_menu(w: WindowRef, widget: WidgetID, list: DropDownList, def: i32) {
    show_toolbar_list(w, widget, list, def, 0);
}

/// `PopupMainToolbarMenu(w, widget, strings)`: pop up a generic text only menu. The items are
/// numbered from 0; `STR_NULL` is a divider, which takes no number.
fn popup_main_toolbar_strings(w: WindowRef, widget: WidgetID, strings: &[StringID]) {
    let mut list = DropDownList::new();
    let mut i = 0;
    for &string in strings {
        if string == STR_NULL {
            list.push(make_drop_down_list_divider_item());
        } else {
            list.push(string_item(string, i));
            i += 1;
        }
    }
    popup_main_toolbar_menu(w, widget, list, 0);
}

// Enum for the Company Toolbar's network related buttons
/// Show the client list
const CTMN_CLIENT_LIST: i32 = -1;
/// Become spectator
const CTMN_SPECTATE: i32 = -2;
/// Show a company window as spectator
const CTMN_SPECTATOR: i32 = -3;

/// `PopupMainCompanyToolbMenu`: pop up a generic company list menu. `widget` is the button widget
/// id, and `grey` a bitmask of which companies to mark as disabled.
fn popup_main_company_toolb_menu(w: WindowRef, widget: WidgetID, grey: CompanyMask) {
    let mut list = DropDownList::new();
    let local_company = || local_company(shared());

    match widget {
        WID_TN_COMPANIES => {
            if networking() {
                // Add the client list button for the companies menu
                list.push(string_item(
                    STR_NETWORK_COMPANY_LIST_CLIENT_LIST,
                    CTMN_CLIENT_LIST,
                ));

                if local_company() != CompanyID::COMPANY_SPECTATOR {
                    list.push(string_item(
                        STR_NETWORK_COMPANY_LIST_SPECTATE,
                        CTMN_SPECTATE,
                    ));
                }
            }
        }
        WID_TN_STORY => list.push(string_item(STR_STORY_BOOK_SPECTATOR, CTMN_SPECTATOR)),
        WID_TN_GOAL => list.push(string_item(STR_GOALS_SPECTATOR, CTMN_SPECTATOR)),
        _ => {}
    }

    for c in CompanyRef::iterate_all().map(CompanyRef::index) {
        list.push(make_drop_down_list_company_item(c, grey.test(c)));
    }

    let def = if local_company() == CompanyID::COMPANY_SPECTATOR {
        if widget == WID_TN_COMPANIES {
            CTMN_CLIENT_LIST
        } else {
            CTMN_SPECTATOR
        }
    } else {
        local_company().base().into()
    };
    popup_main_toolbar_menu(w, widget, list, def);
}

/// `SetObjectToPlace(cursor, PAL_NONE, HT_RECT, WC_MAIN_TOOLBAR, 0)`, or `ResetObjectToPlace()` if
/// the action `cbf` was started already. Returns the action that runs then.
fn toggle_tool(cbf: CallBackFunction, cursor: CursorID) -> CallBackFunction {
    if load(&LAST_STARTED_ACTION) == cbf {
        reset_object_to_place();
        Cbf::CBF_NONE
    } else {
        set_object_to_place(
            cursor,
            PAL_NONE,
            HighLightStyle::HT_RECT,
            WindowClass::WC_MAIN_TOOLBAR,
            WindowNumber::from_base(0),
        );
        cbf
    }
}

/// `SelectSignTool`.
fn select_sign_tool() -> CallBackFunction {
    toggle_tool(Cbf::CBF_PLACE_SIGN, SPR_CURSOR_SIGN)
}

// --- Pausing ---

/// `ToolbarPauseClick`.
fn toolbar_pause_click(_w: WindowRef) -> CallBackFunction {
    if networking() && !network_server() {
        return Cbf::CBF_NONE; // only server can pause the game
    }

    let command = CmdPause {
        mode: PauseMode::Normal,
        pause: pause_mode().none(),
    };
    if command.post(StringID::from_base(0), CommandCallback::NONE) {
        snd_confirm_beep();
    }
    Cbf::CBF_NONE
}

/// `ToolbarFastForwardClick`: toggle fast forward mode.
fn toolbar_fast_forward_click(_w: WindowRef) -> CallBackFunction {
    if networking() {
        return Cbf::CBF_NONE; // no fast forward in network game
    }

    change_game_speed(game_speed() == 100);

    snd_click_beep();
    Cbf::CBF_NONE
}

// `OptionMenuEntries`: game Option button menu entries.
const OME_GAMEOPTIONS: i32 = 0;
const OME_AI_SETTINGS: i32 = 1;
const OME_GAMESCRIPT_SETTINGS: i32 = 2;
const OME_NEWGRFSETTINGS: i32 = 3;
const OME_SANDBOX: i32 = 4;
const OME_TRANSPARENCIES: i32 = 5;
const OME_SHOW_TOWNNAMES: i32 = 6;
const OME_SHOW_STATIONNAMES: i32 = 7;
const OME_SHOW_STATIONNAMES_TRAIN: i32 = 8;
const OME_SHOW_STATIONNAMES_LORRY: i32 = 9;
const OME_SHOW_STATIONNAMES_BUS: i32 = 10;
const OME_SHOW_STATIONNAMES_SHIP: i32 = 11;
const OME_SHOW_STATIONNAMES_PLANE: i32 = 12;
const OME_SHOW_STATIONNAMES_GHOST: i32 = 13;
const OME_SHOW_WAYPOINTNAMES: i32 = 14;
const OME_SHOW_SIGNS: i32 = 15;
const OME_SHOW_COMPETITOR_SIGNS: i32 = 16;
const OME_FULL_ANIMATION: i32 = 17;
const OME_FULL_DETAILS: i32 = 18;
const OME_TRANSPARENTBUILDINGS: i32 = 19;
const OME_SHOW_STATIONSIGNS: i32 = 20;

/// The entries of the Options menu with a tick, for what is drawn.
fn add_display_options(list: &mut DropDownList) {
    let mut checked = |checked: bool, string: StringID, value: i32, indent: u32| {
        let text = get_string(string, []);
        list.push(make_drop_down_list_checked_item(
            checked, text, value, false, false, indent,
        ));
    };
    let facility = |facility: StationFacility| facility_display_opt().test(facility);
    checked(
        is_displayed(DisplayOptions::DO_SHOW_TOWN_NAMES),
        STR_SETTINGS_MENU_TOWN_NAMES_DISPLAYED,
        OME_SHOW_TOWNNAMES,
        0,
    );
    checked(
        is_displayed(DisplayOptions::DO_SHOW_STATION_NAMES),
        STR_SETTINGS_MENU_STATION_NAMES_DISPLAYED,
        OME_SHOW_STATIONNAMES,
        0,
    );
    checked(
        facility(StationFacility::Train),
        STR_SETTINGS_MENU_STATION_NAMES_TRAIN,
        OME_SHOW_STATIONNAMES_TRAIN,
        1,
    );
    checked(
        facility(StationFacility::TruckStop),
        STR_SETTINGS_MENU_STATION_NAMES_LORRY,
        OME_SHOW_STATIONNAMES_LORRY,
        1,
    );
    checked(
        facility(StationFacility::BusStop),
        STR_SETTINGS_MENU_STATION_NAMES_BUS,
        OME_SHOW_STATIONNAMES_BUS,
        1,
    );
    checked(
        facility(StationFacility::Dock),
        STR_SETTINGS_MENU_STATION_NAMES_SHIP,
        OME_SHOW_STATIONNAMES_SHIP,
        1,
    );
    checked(
        facility(StationFacility::Airport),
        STR_SETTINGS_MENU_STATION_NAMES_PLANE,
        OME_SHOW_STATIONNAMES_PLANE,
        1,
    );
    checked(
        facility(STATION_FACILITY_GHOST),
        STR_SETTINGS_MENU_STATION_NAMES_GHOST,
        OME_SHOW_STATIONNAMES_GHOST,
        1,
    );
    checked(
        is_displayed(DisplayOptions::DO_SHOW_WAYPOINT_NAMES),
        STR_SETTINGS_MENU_WAYPOINTS_DISPLAYED,
        OME_SHOW_WAYPOINTNAMES,
        0,
    );
    checked(
        is_displayed(DisplayOptions::DO_SHOW_SIGNS),
        STR_SETTINGS_MENU_SIGNS_DISPLAYED,
        OME_SHOW_SIGNS,
        0,
    );
    checked(
        is_displayed(DisplayOptions::DO_SHOW_COMPETITOR_SIGNS),
        STR_SETTINGS_MENU_SHOW_COMPETITOR_SIGNS,
        OME_SHOW_COMPETITOR_SIGNS,
        0,
    );
    checked(
        is_displayed(DisplayOptions::DO_FULL_ANIMATION),
        STR_SETTINGS_MENU_FULL_ANIMATION,
        OME_FULL_ANIMATION,
        0,
    );
    checked(
        is_displayed(DisplayOptions::DO_FULL_DETAIL),
        STR_SETTINGS_MENU_FULL_DETAIL,
        OME_FULL_DETAILS,
        0,
    );
    checked(
        is_transparency_set(TransparencyOption::TO_HOUSES),
        STR_SETTINGS_MENU_TRANSPARENT_BUILDINGS,
        OME_TRANSPARENTBUILDINGS,
        0,
    );
    checked(
        is_transparency_set(TransparencyOption::TO_SIGNS),
        STR_SETTINGS_MENU_TRANSPARENT_SIGNS,
        OME_SHOW_STATIONSIGNS,
        0,
    );
}

/// `ToolbarOptionsClick`: handle click on Options button in toolbar.
fn toolbar_options_click(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();
    list.push(string_item(STR_SETTINGS_MENU_GAME_OPTIONS, OME_GAMEOPTIONS));
    // Changes to the per-AI settings don't get send from the server to the clients. Clients get
    // the settings once they join but never update it. As such don't show the window at all
    // to network clients.
    if !networking() || network_server() {
        list.push(string_item(STR_SETTINGS_MENU_AI_SETTINGS, OME_AI_SETTINGS));
        list.push(string_item(
            STR_SETTINGS_MENU_GAMESCRIPT_SETTINGS,
            OME_GAMESCRIPT_SETTINGS,
        ));
    }
    list.push(string_item(
        STR_SETTINGS_MENU_NEWGRF_SETTINGS,
        OME_NEWGRFSETTINGS,
    ));
    if !in_editor() && !networking() {
        list.push(string_item(STR_SETTINGS_MENU_SANDBOX_OPTIONS, OME_SANDBOX));
    }
    list.push(string_item(
        STR_SETTINGS_MENU_TRANSPARENCY_OPTIONS,
        OME_TRANSPARENCIES,
    ));
    list.push(make_drop_down_list_divider_item());
    add_display_options(&mut list);

    show_toolbar_list(w, WID_TN_SETTINGS, list, 0, 140);
    Cbf::CBF_NONE
}

/// `MenuClickSettings`: handle click on one of the entries in the Options button menu.
fn menu_click_settings(index: i32) -> CallBackFunction {
    let toggle_facility = |facility: StationFacility| {
        set_facility_display_opt(facility_display_opt().flip(facility));
    };
    match index {
        OME_GAMEOPTIONS => {
            show_game_options();
            return Cbf::CBF_NONE;
        }
        OME_AI_SETTINGS => {
            show_ai_config_window();
            return Cbf::CBF_NONE;
        }
        OME_GAMESCRIPT_SETTINGS => {
            show_gs_config_window();
            return Cbf::CBF_NONE;
        }
        OME_NEWGRFSETTINGS => {
            let editable =
                !networking() && user_is_allowed_to_change_newgrfs(&settings_client().gui);
            show_newgrf_settings(editable, true, true);
            return Cbf::CBF_NONE;
        }
        OME_SANDBOX => show_cheat_window(),
        OME_TRANSPARENCIES => show_transparency_toolbar(),

        OME_SHOW_TOWNNAMES => toggle_display_opt(DisplayOptions::DO_SHOW_TOWN_NAMES),
        OME_SHOW_STATIONNAMES => toggle_display_opt(DisplayOptions::DO_SHOW_STATION_NAMES),
        OME_SHOW_STATIONNAMES_TRAIN => toggle_facility(StationFacility::Train),
        OME_SHOW_STATIONNAMES_LORRY => toggle_facility(StationFacility::TruckStop),
        OME_SHOW_STATIONNAMES_BUS => toggle_facility(StationFacility::BusStop),
        OME_SHOW_STATIONNAMES_SHIP => toggle_facility(StationFacility::Dock),
        OME_SHOW_STATIONNAMES_PLANE => toggle_facility(StationFacility::Airport),
        OME_SHOW_STATIONNAMES_GHOST => toggle_facility(STATION_FACILITY_GHOST),
        OME_SHOW_WAYPOINTNAMES => toggle_display_opt(DisplayOptions::DO_SHOW_WAYPOINT_NAMES),
        OME_SHOW_SIGNS => toggle_display_opt(DisplayOptions::DO_SHOW_SIGNS),
        OME_SHOW_COMPETITOR_SIGNS => {
            toggle_display_opt(DisplayOptions::DO_SHOW_COMPETITOR_SIGNS);
            invalidate_window_classes_data(WindowClass::WC_SIGN_LIST, -1, false);
        }
        OME_FULL_ANIMATION => {
            toggle_display_opt(DisplayOptions::DO_FULL_ANIMATION);
            check_blitter();
        }
        OME_FULL_DETAILS => toggle_display_opt(DisplayOptions::DO_FULL_DETAIL),
        OME_TRANSPARENTBUILDINGS => toggle_transparency(TransparencyOption::TO_HOUSES),
        OME_SHOW_STATIONSIGNS => toggle_transparency(TransparencyOption::TO_SIGNS),
        _ => {}
    }
    mark_whole_screen_dirty();
    Cbf::CBF_NONE
}

// `SaveLoadEditorMenuEntries`: `SaveLoad` entries in scenario editor mode.
const SLEME_SAVE_SCENARIO: i32 = 0;
const SLEME_LOAD_SCENARIO: i32 = 1;
const SLEME_SAVE_HEIGHTMAP: i32 = 2;
const SLEME_LOAD_HEIGHTMAP: i32 = 3;
const SLEME_EXIT_TOINTRO: i32 = 4;
const SLEME_EXIT_GAME: i32 = 5;

// `SaveLoadNormalMenuEntries`: `SaveLoad` entries in normal game mode.
const SLNME_SAVE_GAME: i32 = 0;
const SLNME_LOAD_GAME: i32 = 1;
const SLNME_EXIT_TOINTRO: i32 = 2;
const SLNME_EXIT_GAME: i32 = 3;

/// `ToolbarSaveClick`: handle click on Save button in toolbar in normal game mode.
fn toolbar_save_click(w: WindowRef) -> CallBackFunction {
    popup_main_toolbar_strings(
        w,
        WID_TN_SAVE,
        &[
            STR_FILE_MENU_SAVE_GAME,
            STR_FILE_MENU_LOAD_GAME,
            STR_FILE_MENU_QUIT_GAME,
            STR_NULL,
            STR_FILE_MENU_EXIT,
        ],
    );
    Cbf::CBF_NONE
}

/// `ToolbarScenSaveOrLoad`: handle click on `SaveLoad` button in toolbar in the scenario editor.
fn toolbar_scen_save_or_load(w: WindowRef) -> CallBackFunction {
    popup_main_toolbar_strings(
        w,
        WID_TE_SAVE,
        &[
            STR_SCENEDIT_FILE_MENU_SAVE_SCENARIO,
            STR_SCENEDIT_FILE_MENU_LOAD_SCENARIO,
            STR_SCENEDIT_FILE_MENU_SAVE_HEIGHTMAP,
            STR_SCENEDIT_FILE_MENU_LOAD_HEIGHTMAP,
            STR_SCENEDIT_FILE_MENU_QUIT_EDITOR,
            STR_NULL,
            STR_SCENEDIT_FILE_MENU_QUIT,
        ],
    );
    Cbf::CBF_NONE
}

/// `MenuClickSaveLoad`: handle click on one of the entries in the `SaveLoad` menu. The original's
/// hotkeys leave `index` out, which is 0 then.
fn menu_click_save_load(index: i32) -> CallBackFunction {
    use AbstractFileType as Type;
    use SaveLoadOperation as Operation;
    if in_editor() {
        match index {
            SLEME_SAVE_SCENARIO => show_save_load_dialog(Type::FT_SCENARIO, Operation::SLO_SAVE),
            SLEME_LOAD_SCENARIO => show_save_load_dialog(Type::FT_SCENARIO, Operation::SLO_LOAD),
            SLEME_SAVE_HEIGHTMAP => show_save_load_dialog(Type::FT_HEIGHTMAP, Operation::SLO_SAVE),
            SLEME_LOAD_HEIGHTMAP => show_save_load_dialog(Type::FT_HEIGHTMAP, Operation::SLO_LOAD),
            SLEME_EXIT_TOINTRO => ask_exit_to_game_menu(),
            SLEME_EXIT_GAME => handle_exit_game_request(),
            _ => {}
        }
    } else {
        match index {
            SLNME_SAVE_GAME => show_save_load_dialog(Type::FT_SAVEGAME, Operation::SLO_SAVE),
            SLNME_LOAD_GAME => show_save_load_dialog(Type::FT_SAVEGAME, Operation::SLO_LOAD),
            SLNME_EXIT_TOINTRO => ask_exit_to_game_menu(),
            SLNME_EXIT_GAME => handle_exit_game_request(),
            _ => {}
        }
    }
    Cbf::CBF_NONE
}

// --- Map button menu ---

// `MapMenuEntries`.
const MME_SHOW_SMALLMAP: i32 = 0;
const MME_SHOW_EXTRAVIEWPORTS: i32 = 1;
const MME_SHOW_LINKGRAPH: i32 = 2;
const MME_SHOW_SIGNLISTS: i32 = 3;
const MME_SHOW_TOWNDIRECTORY: i32 = 4;
const MME_SHOW_INDUSTRYDIRECTORY: i32 = 5;

/// `ToolbarMapClick`.
fn toolbar_map_click(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();
    list.push(string_item(STR_MAP_MENU_MAP_OF_WORLD, MME_SHOW_SMALLMAP));
    list.push(string_item(
        STR_MAP_MENU_EXTRA_VIEWPORT,
        MME_SHOW_EXTRAVIEWPORTS,
    ));
    list.push(string_item(
        STR_MAP_MENU_LINGRAPH_LEGEND,
        MME_SHOW_LINKGRAPH,
    ));
    list.push(string_item(STR_MAP_MENU_SIGN_LIST, MME_SHOW_SIGNLISTS));
    popup_main_toolbar_menu(w, WID_TN_SMALL_MAP, list, 0);
    Cbf::CBF_NONE
}

/// `ToolbarScenMapTownDir`.
fn toolbar_scen_map_town_dir(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();
    list.push(string_item(STR_MAP_MENU_MAP_OF_WORLD, MME_SHOW_SMALLMAP));
    list.push(string_item(
        STR_MAP_MENU_EXTRA_VIEWPORT,
        MME_SHOW_EXTRAVIEWPORTS,
    ));
    list.push(string_item(STR_MAP_MENU_SIGN_LIST, MME_SHOW_SIGNLISTS));
    list.push(string_item(
        STR_TOWN_MENU_TOWN_DIRECTORY,
        MME_SHOW_TOWNDIRECTORY,
    ));
    list.push(string_item(
        STR_INDUSTRY_MENU_INDUSTRY_DIRECTORY,
        MME_SHOW_INDUSTRYDIRECTORY,
    ));
    popup_main_toolbar_menu(w, WID_TE_SMALL_MAP, list, 0);
    Cbf::CBF_NONE
}

/// `MenuClickMap`: handle click on one of the entries in the Map menu.
fn menu_click_map(index: i32) -> CallBackFunction {
    match index {
        MME_SHOW_SMALLMAP => show_small_map(),
        MME_SHOW_EXTRAVIEWPORTS => show_extra_viewport_window(TileIndex::INVALID_TILE),
        MME_SHOW_LINKGRAPH => show_link_graph_legend(),
        MME_SHOW_SIGNLISTS => {
            show_sign_list();
        }
        MME_SHOW_TOWNDIRECTORY => show_town_directory(),
        MME_SHOW_INDUSTRYDIRECTORY => show_industry_directory(),
        _ => {}
    }
    Cbf::CBF_NONE
}

// --- Town button menu ---

// `TownMenuEntries`.
const TME_SHOW_DIRECTORY: i32 = 0;
const TME_SHOW_FOUND_TOWN: i32 = 1;
const TME_SHOW_PLACE_HOUSES: i32 = 2;

/// Whether the game's settings let a player found towns.
fn may_found_town() -> bool {
    settings_game().economy.found_town.get() != TownFounding::TF_FORBIDDEN
}

/// Whether the game's settings let a player place houses.
fn may_place_houses() -> bool {
    settings_game().economy.place_houses.get() != PlaceHouses::PH_FORBIDDEN
}

/// `ToolbarTownClick`.
fn toolbar_town_click(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();
    list.push(string_item(
        STR_TOWN_MENU_TOWN_DIRECTORY,
        TME_SHOW_DIRECTORY,
    ));
    if may_found_town() {
        list.push(string_item(STR_TOWN_MENU_FOUND_TOWN, TME_SHOW_FOUND_TOWN));
    }
    if may_place_houses() {
        list.push(string_item(
            STR_SCENEDIT_TOWN_MENU_PACE_HOUSE,
            TME_SHOW_PLACE_HOUSES,
        ));
    }

    popup_main_toolbar_menu(w, WID_TN_TOWNS, list, 0);

    Cbf::CBF_NONE
}

/// `MenuClickTown`: handle click on one of the entries in the Town menu.
fn menu_click_town(index: i32) -> CallBackFunction {
    match index {
        TME_SHOW_DIRECTORY => show_town_directory(),
        // Setting could be changed when the dropdown was open
        TME_SHOW_FOUND_TOWN if may_found_town() => show_found_town_window(),
        // Setting could be changed when the dropdown was open
        TME_SHOW_PLACE_HOUSES if may_place_houses() => show_build_house_picker(),
        _ => {}
    }
    Cbf::CBF_NONE
}

// --- Subidies button menu ---

/// `ToolbarSubsidiesClick`.
fn toolbar_subsidies_click(w: WindowRef) -> CallBackFunction {
    popup_main_toolbar_strings(w, WID_TN_SUBSIDIES, &[STR_SUBSIDIES_MENU_SUBSIDIES]);
    Cbf::CBF_NONE
}

/// `MenuClickSubsidies`: handle click on the entry in the Subsidies menu.
fn menu_click_subsidies(_index: i32) -> CallBackFunction {
    show_subsidies_list();
    Cbf::CBF_NONE
}

// --- Stations button menu ---

/// `ToolbarStationsClick`.
fn toolbar_stations_click(w: WindowRef) -> CallBackFunction {
    popup_main_company_toolb_menu(w, WID_TN_STATIONS, CompanyMask::EMPTY);
    Cbf::CBF_NONE
}

/// `MenuClickStations`: handle click on the entry in the Stations menu, for the company `index`.
fn menu_click_stations(index: i32) -> CallBackFunction {
    show_company_stations(CompanyID::from_base(id_of(index)));
    Cbf::CBF_NONE
}

// --- Finances button menu ---

/// `ToolbarFinancesClick`.
fn toolbar_finances_click(w: WindowRef) -> CallBackFunction {
    popup_main_company_toolb_menu(w, WID_TN_FINANCES, CompanyMask::EMPTY);
    Cbf::CBF_NONE
}

/// `MenuClickFinances`: handle click on the entry in the finances overview menu, for the company
/// `index`.
fn menu_click_finances(index: i32) -> CallBackFunction {
    show_company_finances(CompanyID::from_base(id_of(index)));
    Cbf::CBF_NONE
}

// --- Company's button menu ---

/// `ToolbarCompaniesClick`.
fn toolbar_companies_click(w: WindowRef) -> CallBackFunction {
    popup_main_company_toolb_menu(w, WID_TN_COMPANIES, CompanyMask::EMPTY);
    Cbf::CBF_NONE
}

/// `MenuClickCompany`: handle click on the entry in the Company menu.
fn menu_click_company(index: i32) -> CallBackFunction {
    if networking() {
        match index {
            CTMN_CLIENT_LIST => {
                show_client_list();
                return Cbf::CBF_NONE;
            }

            CTMN_SPECTATE => {
                if network_server() {
                    network_server_do_move(
                        ClientID::CLIENT_ID_SERVER,
                        CompanyID::COMPANY_SPECTATOR,
                    );
                    mark_whole_screen_dirty();
                } else {
                    network_client_request_move(CompanyID::COMPANY_SPECTATOR);
                }
                return Cbf::CBF_NONE;
            }

            _ => {}
        }
    }
    show_company(CompanyID::from_base(id_of(index)));
    Cbf::CBF_NONE
}

/// The company of an entry in the Story or the Goal menu, or none for those of everybody.
const fn company_or_everybody(index: i32) -> CompanyID {
    if index == CTMN_SPECTATOR {
        CompanyID::Invalid
    } else {
        CompanyID::from_base(id_of(index))
    }
}

// --- Story button menu ---

/// `ToolbarStoryClick`.
fn toolbar_story_click(w: WindowRef) -> CallBackFunction {
    popup_main_company_toolb_menu(w, WID_TN_STORY, CompanyMask::EMPTY);
    Cbf::CBF_NONE
}

/// `MenuClickStory`: handle click on the entry in the Story menu.
fn menu_click_story(index: i32) -> CallBackFunction {
    show_story_book(company_or_everybody(index), StoryPageID::Invalid, false);
    Cbf::CBF_NONE
}

// --- Goal button menu ---

/// `ToolbarGoalClick`.
fn toolbar_goal_click(w: WindowRef) -> CallBackFunction {
    popup_main_company_toolb_menu(w, WID_TN_GOAL, CompanyMask::EMPTY);
    Cbf::CBF_NONE
}

/// `MenuClickGoal`: handle click on the entry in the Goal menu.
fn menu_click_goal(index: i32) -> CallBackFunction {
    show_goals_list(company_or_everybody(index));
    Cbf::CBF_NONE
}

// --- Graphs and League Table button menu ---

// Enum for the League Toolbar's and Graph Toolbar's related buttons.
// Use continuous numbering as League Toolbar can be combined into the Graph Toolbar.
/// Show operating profit graph
const GRMN_OPERATING_PROFIT_GRAPH: i32 = -1;
/// Show income graph
const GRMN_INCOME_GRAPH: i32 = -2;
/// Show delivered cargo graph
const GRMN_DELIVERED_CARGO_GRAPH: i32 = -3;
/// Show performance history graph
const GRMN_PERFORMANCE_HISTORY_GRAPH: i32 = -4;
/// Show company value graph
const GRMN_COMPANY_VALUE_GRAPH: i32 = -5;
/// Show cargo payment rates graph
const GRMN_CARGO_PAYMENT_RATES: i32 = -6;
/// Show default league table
const LTMN_PERFORMANCE_LEAGUE: i32 = -7;
/// Show detailed performance rating
const LTMN_PERFORMANCE_RATING: i32 = -8;
/// Show highscrore table
const LTMN_HIGHSCORE: i32 = -9;

/// `AddDropDownLeagueTableOptions`.
fn add_drop_down_league_table_options(list: &mut DropDownList) {
    let mut tables = league_table_titles().peekable();
    if tables.peek().is_some() {
        for (index, title) in tables {
            let item = make_drop_down_list_string_item(title, index.base().into(), false, false);
            list.push(item);
        }
    } else {
        list.push(string_item(
            STR_GRAPH_MENU_COMPANY_LEAGUE_TABLE,
            LTMN_PERFORMANCE_LEAGUE,
        ));
        list.push(string_item(
            STR_GRAPH_MENU_DETAILED_PERFORMANCE_RATING,
            LTMN_PERFORMANCE_RATING,
        ));
        if !networking() {
            list.push(string_item(STR_GRAPH_MENU_HIGHSCORE, LTMN_HIGHSCORE));
        }
    }
}

/// `ToolbarGraphsClick`.
fn toolbar_graphs_click(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();

    list.push(string_item(
        STR_GRAPH_MENU_OPERATING_PROFIT_GRAPH,
        GRMN_OPERATING_PROFIT_GRAPH,
    ));
    list.push(string_item(STR_GRAPH_MENU_INCOME_GRAPH, GRMN_INCOME_GRAPH));
    list.push(string_item(
        STR_GRAPH_MENU_DELIVERED_CARGO_GRAPH,
        GRMN_DELIVERED_CARGO_GRAPH,
    ));
    list.push(string_item(
        STR_GRAPH_MENU_PERFORMANCE_HISTORY_GRAPH,
        GRMN_PERFORMANCE_HISTORY_GRAPH,
    ));
    list.push(string_item(
        STR_GRAPH_MENU_COMPANY_VALUE_GRAPH,
        GRMN_COMPANY_VALUE_GRAPH,
    ));
    list.push(string_item(
        STR_GRAPH_MENU_CARGO_PAYMENT_RATES,
        GRMN_CARGO_PAYMENT_RATES,
    ));

    if toolbar_mode() != ToolbarMode::TB_NORMAL {
        add_drop_down_league_table_options(&mut list);
    }

    show_toolbar_list(w, WID_TN_GRAPHS, list, GRMN_OPERATING_PROFIT_GRAPH, 140);
    Cbf::CBF_NONE
}

/// `ToolbarLeagueClick`.
fn toolbar_league_click(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();

    add_drop_down_league_table_options(&mut list);

    let selected = list.iter().next().map(DropDownListItem::result);
    let selected = selected.expect("without a table there are the entries of the game");
    show_toolbar_list(w, WID_TN_LEAGUE, list, selected, 140);
    Cbf::CBF_NONE
}

/// `MenuClickGraphsOrLeague`: handle click on the entry in the Graphs or `CompanyLeague`. `index` is
/// the graph to show.
fn menu_click_graphs_or_league(index: i32) -> CallBackFunction {
    match index {
        GRMN_OPERATING_PROFIT_GRAPH => show_operating_profit_graph(),
        GRMN_INCOME_GRAPH => show_income_graph(),
        GRMN_DELIVERED_CARGO_GRAPH => show_delivered_cargo_graph(),
        GRMN_PERFORMANCE_HISTORY_GRAPH => show_performance_history_graph(),
        GRMN_COMPANY_VALUE_GRAPH => show_company_value_graph(),
        GRMN_CARGO_PAYMENT_RATES => show_cargo_payment_rates(),
        LTMN_PERFORMANCE_LEAGUE => show_performance_league_table(),
        LTMN_PERFORMANCE_RATING => show_performance_rating_detail(),
        LTMN_HIGHSCORE => show_highscore_table(),
        _ => {
            if let Some(table) = league_table_with_number(index) {
                show_script_league_table(table);
            }
        }
    }
    Cbf::CBF_NONE
}

// --- Industries button menu ---

/// `ToolbarIndustryClick`.
fn toolbar_industry_click(w: WindowRef) -> CallBackFunction {
    let strings = [
        STR_INDUSTRY_MENU_INDUSTRY_DIRECTORY,
        STR_INDUSTRY_MENU_INDUSTRY_CHAIN,
        STR_INDUSTRY_MENU_FUND_NEW_INDUSTRY,
    ];
    // Disable build-industry menu if we are a spectator
    let shown = if local_company(shared()) == CompanyID::COMPANY_SPECTATOR {
        &strings[..2]
    } else {
        &strings
    };
    popup_main_toolbar_strings(w, WID_TN_INDUSTRIES, shown);
    Cbf::CBF_NONE
}

/// `MenuClickIndustry`: handle click on the entry in the Industry menu.
fn menu_click_industry(index: i32) -> CallBackFunction {
    match index {
        0 => show_industry_directory(),
        1 => show_industry_cargoes_window(),
        2 => show_build_industry_window(),
        _ => {}
    }
    Cbf::CBF_NONE
}

// --- Trains button menu + 1 helper function for all vehicles. ---

/// `ToolbarVehicleClick`.
fn toolbar_vehicle_click(w: WindowRef, veh: VehicleType) {
    let mut dis = CompanyMask::EMPTY;

    for c in CompanyRef::iterate_all() {
        if c.group_all(veh).num_vehicle() == 0 {
            dis.set(c.index());
        }
    }
    let widget = WID_TN_VEHICLE_START + WidgetID::from(veh.to_underlying());
    popup_main_company_toolb_menu(w, widget, dis);
}

/// `ToolbarTrainClick`.
fn toolbar_train_click(w: WindowRef) -> CallBackFunction {
    toolbar_vehicle_click(w, VehicleType::VEH_TRAIN);
    Cbf::CBF_NONE
}

/// `MenuClickShowTrains`: handle click on the entry in the Train menu, for the company `index`.
fn menu_click_show_trains(index: i32) -> CallBackFunction {
    show_vehicle_list_window(CompanyID::from_base(id_of(index)), VehicleType::VEH_TRAIN);
    Cbf::CBF_NONE
}

// --- Road vehicle button menu ---

/// `ToolbarRoadClick`.
fn toolbar_road_click(w: WindowRef) -> CallBackFunction {
    toolbar_vehicle_click(w, VehicleType::VEH_ROAD);
    Cbf::CBF_NONE
}

/// `MenuClickShowRoad`: handle click on the entry in the Road Vehicles menu, for the company
/// `index`.
fn menu_click_show_road(index: i32) -> CallBackFunction {
    show_vehicle_list_window(CompanyID::from_base(id_of(index)), VehicleType::VEH_ROAD);
    Cbf::CBF_NONE
}

// --- Ship button menu ---

/// `ToolbarShipClick`.
fn toolbar_ship_click(w: WindowRef) -> CallBackFunction {
    toolbar_vehicle_click(w, VehicleType::VEH_SHIP);
    Cbf::CBF_NONE
}

/// `MenuClickShowShips`: handle click on the entry in the Ships menu, for the company `index`.
fn menu_click_show_ships(index: i32) -> CallBackFunction {
    show_vehicle_list_window(CompanyID::from_base(id_of(index)), VehicleType::VEH_SHIP);
    Cbf::CBF_NONE
}

// --- Aircraft button menu ---

/// `ToolbarAirClick`.
fn toolbar_air_click(w: WindowRef) -> CallBackFunction {
    toolbar_vehicle_click(w, VehicleType::VEH_AIRCRAFT);
    Cbf::CBF_NONE
}

/// `MenuClickShowAir`: handle click on the entry in the Aircraft menu, for the company `index`.
fn menu_click_show_air(index: i32) -> CallBackFunction {
    show_vehicle_list_window(
        CompanyID::from_base(id_of(index)),
        VehicleType::VEH_AIRCRAFT,
    );
    Cbf::CBF_NONE
}

// --- Zoom in button ---

/// `ToolbarZoomInClick`.
fn toolbar_zoom_in_click(w: WindowRef) -> CallBackFunction {
    if do_zoom_in_out_window(ZoomStateChange::ZOOM_IN, get_main_window()) {
        w.handle_button_click(widget_of_mode(WID_TE_ZOOM_IN, WID_TN_ZOOM_IN));
    }
    Cbf::CBF_NONE
}

// --- Zoom out button ---

/// `ToolbarZoomOutClick`.
fn toolbar_zoom_out_click(w: WindowRef) -> CallBackFunction {
    if do_zoom_in_out_window(ZoomStateChange::ZOOM_OUT, get_main_window()) {
        w.handle_button_click(widget_of_mode(WID_TE_ZOOM_OUT, WID_TN_ZOOM_OUT));
    }
    Cbf::CBF_NONE
}

// --- Rail button menu ---

/// `ToolbarBuildRailClick`.
fn toolbar_build_rail_click(w: WindowRef) -> CallBackFunction {
    let list = get_rail_type_drop_down_list(false, false);
    let selected = load(&LAST_BUILT_RAILTYPE).to_underlying().into();
    show_toolbar_list(w, WID_TN_RAILS, list, selected, 140);
    Cbf::CBF_NONE
}

/// `MenuClickBuildRail`: handle click on the entry in the Build Rail menu. `index` is the rail type
/// to show the build toolbar for.
fn menu_click_build_rail(index: i32) -> CallBackFunction {
    store(
        &LAST_BUILT_RAILTYPE,
        RailType::from_underlying(id_of(index)),
    );
    show_build_rail_toolbar(load(&LAST_BUILT_RAILTYPE));
    Cbf::CBF_NONE
}

/// Show the list of road or tram types under a button, with the type that was built last selected.
fn show_road_types(
    w: WindowRef,
    widget: WidgetID,
    list: DropDownList,
    last_built: &GameState<RoadType>,
) {
    let selected = load(last_built).to_underlying().into();
    show_toolbar_list(w, widget, list, selected, 140);
}

// --- Road button menu ---

/// `ToolbarBuildRoadClick`.
fn toolbar_build_road_click(w: WindowRef) -> CallBackFunction {
    let list = get_road_type_drop_down_list(RoadTramTypes::RTTB_ROAD, false, false);
    show_road_types(w, WID_TN_ROADS, list, &LAST_BUILT_ROADTYPE);
    Cbf::CBF_NONE
}

/// `MenuClickBuildRoad`: handle click on the entry in the Build Road menu. `index` is the road type
/// to show the build toolbar for.
fn menu_click_build_road(index: i32) -> CallBackFunction {
    store(
        &LAST_BUILT_ROADTYPE,
        RoadType::from_underlying(id_of(index)),
    );
    show_build_road_toolbar(load(&LAST_BUILT_ROADTYPE));
    Cbf::CBF_NONE
}

// --- Tram button menu ---

/// `ToolbarBuildTramClick`.
fn toolbar_build_tram_click(w: WindowRef) -> CallBackFunction {
    let list = get_road_type_drop_down_list(RoadTramTypes::RTTB_TRAM, false, false);
    show_road_types(w, WID_TN_TRAMS, list, &LAST_BUILT_TRAMTYPE);
    Cbf::CBF_NONE
}

/// `MenuClickBuildTram`: handle click on the entry in the Build Tram menu. `index` is the road type
/// to show the build toolbar for.
fn menu_click_build_tram(index: i32) -> CallBackFunction {
    store(
        &LAST_BUILT_TRAMTYPE,
        RoadType::from_underlying(id_of(index)),
    );
    show_build_road_toolbar(load(&LAST_BUILT_TRAMTYPE));
    Cbf::CBF_NONE
}

// --- Water button menu ---

/// `ToolbarBuildWaterClick`.
fn toolbar_build_water_click(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();
    list.push(icon_item(
        SPR_IMG_BUILD_CANAL,
        STR_WATERWAYS_MENU_WATERWAYS_CONSTRUCTION,
        0,
    ));
    show_toolbar_list(w, WID_TN_WATER, list, 0, 140);
    Cbf::CBF_NONE
}

/// `MenuClickBuildWater`: handle click on the entry in the Build Waterways menu.
fn menu_click_build_water(_index: i32) -> CallBackFunction {
    show_build_docks_toolbar();
    Cbf::CBF_NONE
}

// --- Airport button menu ---

/// `ToolbarBuildAirClick`.
fn toolbar_build_air_click(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();
    list.push(icon_item(
        SPR_IMG_AIRPORT,
        STR_AIRCRAFT_MENU_AIRPORT_CONSTRUCTION,
        0,
    ));
    show_toolbar_list(w, WID_TN_AIR, list, 0, 140);
    Cbf::CBF_NONE
}

/// `MenuClickBuildAir`: handle click on the entry in the Build Air menu.
fn menu_click_build_air(_index: i32) -> CallBackFunction {
    show_build_air_toolbar();
    Cbf::CBF_NONE
}

// --- Forest button menu ---

/// `ToolbarForestClick`.
fn toolbar_forest_click(w: WindowRef) -> CallBackFunction {
    let mut list = DropDownList::new();
    list.push(icon_item(
        SPR_IMG_LANDSCAPING,
        STR_LANDSCAPING_MENU_LANDSCAPING,
        0,
    ));
    list.push(icon_item(
        SPR_IMG_PLANTTREES,
        STR_LANDSCAPING_MENU_PLANT_TREES,
        1,
    ));
    list.push(icon_item(SPR_IMG_SIGN, STR_LANDSCAPING_MENU_PLACE_SIGN, 2));
    show_toolbar_list(w, WID_TN_LANDSCAPE, list, 0, 100);
    Cbf::CBF_NONE
}

/// `MenuClickForest`: handle click on the entry in the landscaping menu.
fn menu_click_forest(index: i32) -> CallBackFunction {
    match index {
        0 => show_terraform_toolbar(),
        1 => show_build_trees_toolbar(),
        2 => return select_sign_tool(),
        _ => {}
    }
    Cbf::CBF_NONE
}

// --- Music button menu ---

/// `ToolbarMusicClick`.
fn toolbar_music_click(w: WindowRef) -> CallBackFunction {
    let widget = widget_of_mode(WID_TE_MUSIC_SOUND, WID_TN_MUSIC_SOUND);
    popup_main_toolbar_strings(w, widget, &[STR_TOOLBAR_SOUND_MUSIC]);
    Cbf::CBF_NONE
}

/// `MenuClickMusicWindow`: handle click on the entry in the Music menu.
fn menu_click_music_window(_index: i32) -> CallBackFunction {
    show_music_window();
    Cbf::CBF_NONE
}

// --- Newspaper button menu ---

/// `ToolbarNewspaperClick`.
fn toolbar_newspaper_click(w: WindowRef) -> CallBackFunction {
    popup_main_toolbar_strings(
        w,
        WID_TN_MESSAGES,
        &[
            STR_NEWS_MENU_LAST_MESSAGE_NEWS_REPORT,
            STR_NEWS_MENU_MESSAGE_HISTORY_MENU,
            STR_NEWS_MENU_DELETE_ALL_MESSAGES,
        ],
    );
    Cbf::CBF_NONE
}

/// `MenuClickNewspaper`: handle click on the entry in the Newspaper menu.
fn menu_click_newspaper(index: i32) -> CallBackFunction {
    match index {
        0 => show_last_news_message(),
        1 => show_message_history(),
        2 => delete_all_messages(),
        _ => {}
    }
    Cbf::CBF_NONE
}

// --- Help button menu ---

/// `PlaceLandBlockInfo`.
fn place_land_block_info() -> CallBackFunction {
    toggle_tool(Cbf::CBF_PLACE_LANDINFO, SPR_CURSOR_QUERY)
}

/// `ToolbarHelpClick`.
fn toolbar_help_click(w: WindowRef) -> CallBackFunction {
    let strings = [
        STR_ABOUT_MENU_LAND_BLOCK_INFO,
        STR_ABOUT_MENU_HELP,
        STR_NULL,
        STR_ABOUT_MENU_TOGGLE_CONSOLE,
        STR_ABOUT_MENU_AI_DEBUG,
        STR_ABOUT_MENU_SCREENSHOT,
        STR_ABOUT_MENU_SHOW_FRAMERATE,
        STR_ABOUT_MENU_ABOUT_OPENTTD,
        STR_ABOUT_MENU_SPRITE_ALIGNER,
        STR_ABOUT_MENU_TOGGLE_BOUNDING_BOXES,
        STR_ABOUT_MENU_TOGGLE_DIRTY_BLOCKS,
        STR_ABOUT_MENU_TOGGLE_WIDGET_OUTLINES,
    ];
    // The last four are for developers.
    let shown = if settings_client().gui.newgrf_developer_tools.get() {
        &strings
    } else {
        &strings[..8]
    };
    popup_main_toolbar_strings(w, widget_of_mode(WID_TE_HELP, WID_TN_HELP), shown);
    Cbf::CBF_NONE
}

/// `MenuClickHelp`: choose the proper callback function for the main toolbar's help menu. `index` is
/// the menu index which was selected.
fn menu_click_help(index: i32) -> CallBackFunction {
    match index {
        0 => return place_land_block_info(),
        1 => show_help_window(),
        2 => iconsole_switch(),
        3 => show_script_debug_window(CompanyID::Invalid, ctrl_pressed()),
        4 => show_screenshot_window(),
        5 => show_framerate_window(),
        6 => show_about_window(),
        7 => show_sprite_aligner_window(),
        8 => toggle_bounding_boxes(),
        9 => toggle_dirty_blocks(),
        10 => toggle_widget_outlines(),
        _ => {}
    }
    Cbf::CBF_NONE
}

// --- Switch toolbar button ---

/// `ToolbarSwitchClick`.
fn toolbar_switch_click(w: WindowRef) -> CallBackFunction {
    if toolbar_mode() == ToolbarMode::TB_LOWER {
        store(&TOOLBAR_MODE, ToolbarMode::TB_UPPER);
    } else {
        store(&TOOLBAR_MODE, ToolbarMode::TB_LOWER);
    }

    w.re_init(0, 0, false);
    w.set_widget_lowered_state(
        widget_of_mode(WID_TE_SWITCH_BAR, WID_TN_SWITCH_BAR),
        toolbar_mode() == ToolbarMode::TB_LOWER,
    );
    snd_click_beep();
    Cbf::CBF_NONE
}

// --- Scenario editor specific handlers.

/// `_settings_game.game_creation.starting_year`.
fn starting_year() -> CalendarYear {
    settings_game().game_creation.starting_year.get()
}

/// `ToolbarScenDatePanel`: called when clicking at the date panel of the scenario editor toolbar.
fn toolbar_scen_date_panel(w: WindowRef) -> CallBackFunction {
    show_query_string(
        &get_string(STR_JUST_INT, [number(starting_year().base())]),
        STR_MAPGEN_START_DATE_QUERY_CAPT,
        8,
        w,
        CharSetFilter::CS_NUMERAL,
        QueryStringFlags::EMPTY.set(QueryStringFlag::EnableDefault),
    );
    Cbf::CBF_NONE
}

/// Move the starting year by the button `widget`: `ToolbarScenDateBackward` and
/// `ToolbarScenDateForward`.
fn move_starting_year(w: WindowRef, widget: WidgetID, years: i32) -> CallBackFunction {
    // don't allow too fast scrolling
    if !w.flags().test(WindowFlag::Timeout) || w.timeout_timer() <= 1 {
        w.handle_button_click(widget);
        w.set_dirty();

        set_starting_year(starting_year().plus(years));
    }
    set_left_button_clicked(false);
    Cbf::CBF_NONE
}

/// `ToolbarScenDateBackward`.
fn toolbar_scen_date_backward(w: WindowRef) -> CallBackFunction {
    move_starting_year(w, WID_TE_DATE_BACKWARD, -1)
}

/// `ToolbarScenDateForward`.
fn toolbar_scen_date_forward(w: WindowRef) -> CallBackFunction {
    move_starting_year(w, WID_TE_DATE_FORWARD, 1)
}

/// `ToolbarScenGenLand`.
fn toolbar_scen_gen_land(w: WindowRef) -> CallBackFunction {
    w.handle_button_click(WID_TE_LAND_GENERATE);

    show_editor_terraform_toolbar();
    Cbf::CBF_NONE
}

/// `ToolbarScenGenTownClick`.
fn toolbar_scen_gen_town_click(w: WindowRef) -> CallBackFunction {
    popup_main_toolbar_strings(
        w,
        WID_TE_TOWN_GENERATE,
        &[
            STR_SCENEDIT_TOWN_MENU_BUILD_TOWN,
            STR_SCENEDIT_TOWN_MENU_PACE_HOUSE,
        ],
    );
    Cbf::CBF_NONE
}

/// `ToolbarScenGenTown`.
fn toolbar_scen_gen_town(index: i32) -> CallBackFunction {
    match index {
        0 => show_found_town_window(),
        1 => show_build_house_picker(),
        _ => {}
    }
    Cbf::CBF_NONE
}

/// `ToolbarScenGenIndustry`.
fn toolbar_scen_gen_industry(w: WindowRef) -> CallBackFunction {
    w.handle_button_click(WID_TE_INDUSTRY);
    show_build_industry_window();
    Cbf::CBF_NONE
}

/// `ToolbarScenBuildRoadClick`.
fn toolbar_scen_build_road_click(w: WindowRef) -> CallBackFunction {
    let list = get_scen_road_type_drop_down_list(RoadTramTypes::RTTB_ROAD);
    show_road_types(w, WID_TE_ROADS, list, &LAST_BUILT_ROADTYPE);
    Cbf::CBF_NONE
}

/// `ToolbarScenBuildRoad`: handle click on the entry in the Build Road menu. `index` is the road
/// type to show the build toolbar for.
fn toolbar_scen_build_road(index: i32) -> CallBackFunction {
    store(
        &LAST_BUILT_ROADTYPE,
        RoadType::from_underlying(id_of(index)),
    );
    show_build_road_scen_toolbar(load(&LAST_BUILT_ROADTYPE));
    Cbf::CBF_NONE
}

/// `ToolbarScenBuildTramClick`.
fn toolbar_scen_build_tram_click(w: WindowRef) -> CallBackFunction {
    let list = get_scen_road_type_drop_down_list(RoadTramTypes::RTTB_TRAM);
    show_road_types(w, WID_TE_TRAMS, list, &LAST_BUILT_TRAMTYPE);
    Cbf::CBF_NONE
}

/// `ToolbarScenBuildTram`: handle click on the entry in the Build Tram menu. `index` is the road
/// type to show the build toolbar for.
fn toolbar_scen_build_tram(index: i32) -> CallBackFunction {
    store(
        &LAST_BUILT_TRAMTYPE,
        RoadType::from_underlying(id_of(index)),
    );
    show_build_road_scen_toolbar(load(&LAST_BUILT_TRAMTYPE));
    Cbf::CBF_NONE
}

/// `ToolbarScenBuildDocks`.
fn toolbar_scen_build_docks(w: WindowRef) -> CallBackFunction {
    w.handle_button_click(WID_TE_WATER);
    show_build_docks_scen_toolbar();
    Cbf::CBF_NONE
}

/// `ToolbarScenPlantTrees`.
fn toolbar_scen_plant_trees(w: WindowRef) -> CallBackFunction {
    w.handle_button_click(WID_TE_TREES);
    show_build_trees_toolbar();
    Cbf::CBF_NONE
}

/// `ToolbarScenPlaceSign`.
fn toolbar_scen_place_sign(w: WindowRef) -> CallBackFunction {
    w.handle_button_click(WID_TE_SIGNS);
    select_sign_tool()
}

/// `ToolbarBtn_NULL`.
fn toolbar_btn_null(_w: WindowRef) -> CallBackFunction {
    Cbf::CBF_NONE
}

/// `MenuClickedProc`.
type MenuClickedProc = fn(i32) -> CallBackFunction;
/// `ToolbarButtonProc`.
type ToolbarButtonProc = fn(WindowRef) -> CallBackFunction;

/// The entry of a table for the widget of a click.
fn proc_of<T: Copy>(procs: &[T], widget: WidgetID) -> T {
    procs[usize::try_from(widget).expect("a click is on a widget with an ID")]
}

/// Run the entry of a menu.
fn click_menu(procs: &[Option<MenuClickedProc>], widget: WidgetID, index: i32) -> CallBackFunction {
    proc_of(procs, widget).expect("a button with a menu")(index)
}

/// `_menu_clicked_procs`.
static MENU_CLICKED_PROCS: [Option<MenuClickedProc>; 30] = [
    None,                              // 0
    None,                              // 1
    Some(menu_click_settings),         // 2
    Some(menu_click_save_load),        // 3
    Some(menu_click_map),              // 4
    Some(menu_click_town),             // 5
    Some(menu_click_subsidies),        // 6
    Some(menu_click_stations),         // 7
    Some(menu_click_finances),         // 8
    Some(menu_click_company),          // 9
    Some(menu_click_story),            // 10
    Some(menu_click_goal),             // 11
    Some(menu_click_graphs_or_league), // 12
    Some(menu_click_graphs_or_league), // 13
    Some(menu_click_industry),         // 14
    Some(menu_click_show_trains),      // 15
    Some(menu_click_show_road),        // 16
    Some(menu_click_show_ships),       // 17
    Some(menu_click_show_air),         // 18
    Some(menu_click_map),              // 19
    None,                              // 20
    Some(menu_click_build_rail),       // 21
    Some(menu_click_build_road),       // 22
    Some(menu_click_build_tram),       // 23
    Some(menu_click_build_water),      // 24
    Some(menu_click_build_air),        // 25
    Some(menu_click_forest),           // 26
    Some(menu_click_music_window),     // 27
    Some(menu_click_newspaper),        // 28
    Some(menu_click_help),             // 29
];

// --- Toolbar handling for the 'normal' case

/// `_toolbar_button_procs`.
static TOOLBAR_BUTTON_PROCS: [ToolbarButtonProc; 31] = [
    toolbar_pause_click,
    toolbar_fast_forward_click,
    toolbar_options_click,
    toolbar_save_click,
    toolbar_map_click,
    toolbar_town_click,
    toolbar_subsidies_click,
    toolbar_stations_click,
    toolbar_finances_click,
    toolbar_companies_click,
    toolbar_story_click,
    toolbar_goal_click,
    toolbar_graphs_click,
    toolbar_league_click,
    toolbar_industry_click,
    toolbar_train_click,
    toolbar_road_click,
    toolbar_ship_click,
    toolbar_air_click,
    toolbar_zoom_in_click,
    toolbar_zoom_out_click,
    toolbar_build_rail_click,
    toolbar_build_road_click,
    toolbar_build_tram_click,
    toolbar_build_water_click,
    toolbar_build_air_click,
    toolbar_forest_click,
    toolbar_music_click,
    toolbar_newspaper_click,
    toolbar_help_click,
    toolbar_switch_click,
];

/// What the constructors of both toolbars do after the widgets are made, but for the buttons of the
/// main toolbar that a network game disables.
fn forget_action(w: WindowRef) {
    store(&LAST_STARTED_ACTION, Cbf::CBF_NONE);
    w.set_flags(w.flags().reset(WindowFlag::WhiteBorder));
}

/// Put a new toolbar in its place, and update its zoom buttons.
fn place_toolbar(w: WindowRef) {
    let _ = position_main_toolbar(Some(w));
    do_zoom_in_out_window(ZoomStateChange::ZOOM_NONE, w);
}

/// `OnPlaceObject` of both toolbars.
fn place_object(tile: TileIndex) {
    match load(&LAST_STARTED_ACTION) {
        Cbf::CBF_PLACE_SIGN => place_proc_sign(tile),

        Cbf::CBF_PLACE_LANDINFO => show_land_info(tile),

        _ => not_reached(),
    }
}

/// `MainToolbarWindow`: main toolbar.
struct MainToolbarWindow {
    /// Refresh the state of pause / game-speed on a regular interval.
    _refresh_interval: IntervalTimer<Self>,
}

impl MainToolbarWindow {
    /// The constructor.
    fn open() {
        new_window(
            &TOOLB_NORMAL_DESC,
            |w| Self {
                _refresh_interval: IntervalTimer::new(w, 30, |_: &Self, w, _| {
                    if w.is_widget_lowered(WID_TN_PAUSE) != pause_mode().any() {
                        w.toggle_widget_lowered_state(WID_TN_PAUSE);
                        w.set_widget_dirty(WID_TN_PAUSE);
                    }

                    if w.is_widget_lowered(WID_TN_FAST_FORWARD) != (game_speed() != 100) {
                        w.toggle_widget_lowered_state(WID_TN_FAST_FORWARD);
                        w.set_widget_dirty(WID_TN_FAST_FORWARD);
                    }
                }),
            },
            |_, w| {
                w.init_nested(WindowNumber::from_base(0));

                forget_action(w);
                // if not server, disable pause button
                w.set_widget_disabled_state(WID_TN_PAUSE, networking() && !network_server());
                // if networking, disable fast-forward button
                w.set_widget_disabled_state(WID_TN_FAST_FORWARD, networking());
                place_toolbar(w);
            },
        );
    }
}

impl WindowHandler for MainToolbarWindow {
    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        _def_width: i32,
        def_height: i32,
        allow_resize: bool,
    ) {
        let def_width = toolbar_width().cast_signed();
        w.base_find_window_placement_and_resize(def_width, def_height, allow_resize);
    }

    fn on_paint(&self, w: WindowRef) {
        // If spectator, disable all construction buttons
        // ie : Build road, rail, ships, airports and landscaping
        // Since enabled state is the default, just disable when needed
        w.set_widgets_disabled_state(
            local_company(shared()) == CompanyID::COMPANY_SPECTATOR,
            &[
                WID_TN_RAILS,
                WID_TN_ROADS,
                WID_TN_TRAMS,
                WID_TN_WATER,
                WID_TN_AIR,
                WID_TN_LANDSCAPE,
            ],
        );
        // disable company list drop downs, if there are no companies
        w.set_widgets_disabled_state(
            CompanyRef::get_num_items() == 0,
            &[
                WID_TN_STATIONS,
                WID_TN_FINANCES,
                WID_TN_TRAINS,
                WID_TN_ROADVEHS,
                WID_TN_SHIPS,
                WID_TN_AIRCRAFT,
            ],
        );

        w.set_widget_disabled_state(WID_TN_GOAL, num_goals() == 0);
        w.set_widget_disabled_state(WID_TN_STORY, num_story_pages() == 0);

        w.draw_widgets();
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if game_mode() != GameMode::GM_MENU && !w.is_widget_disabled(widget) {
            proc_of(&TOOLBAR_BUTTON_PROCS, widget)(w);
        }
    }

    fn on_dropdown_select(&self, _w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        remember_action(click_menu(&MENU_CLICKED_PROCS, widget, index));
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        let mut cbf = Cbf::CBF_NONE;
        let local_company = || local_company(shared());
        match hotkey {
            MTHK_PAUSE => {
                toolbar_pause_click(w);
            }
            MTHK_FASTFORWARD => {
                toolbar_fast_forward_click(w);
            }
            MTHK_SETTINGS => show_game_options(),
            MTHK_SAVEGAME => {
                menu_click_save_load(0);
            }
            MTHK_LOADGAME => {
                show_save_load_dialog(AbstractFileType::FT_SAVEGAME, SaveLoadOperation::SLO_LOAD);
            }
            MTHK_SMALLMAP => show_small_map(),
            MTHK_TOWNDIRECTORY => show_town_directory(),
            MTHK_SUBSIDIES => show_subsidies_list(),
            MTHK_STATIONS => show_company_stations(local_company()),
            MTHK_FINANCES => show_company_finances(local_company()),
            MTHK_COMPANIES => show_company(local_company()),
            MTHK_STORY => show_story_book(local_company(), StoryPageID::Invalid, false),
            MTHK_GOAL => show_goals_list(local_company()),
            MTHK_GRAPHS => show_operating_profit_graph(),
            MTHK_LEAGUE => show_first_league_table(),
            MTHK_INDUSTRIES => show_build_industry_window(),
            MTHK_TRAIN_LIST => show_vehicle_list_window(local_company(), VehicleType::VEH_TRAIN),
            MTHK_ROADVEH_LIST => show_vehicle_list_window(local_company(), VehicleType::VEH_ROAD),
            MTHK_SHIP_LIST => show_vehicle_list_window(local_company(), VehicleType::VEH_SHIP),
            MTHK_AIRCRAFT_LIST => {
                show_vehicle_list_window(local_company(), VehicleType::VEH_AIRCRAFT);
            }
            MTHK_ZOOM_IN => {
                toolbar_zoom_in_click(w);
            }
            MTHK_ZOOM_OUT => {
                toolbar_zoom_out_click(w);
            }
            MTHK_BUILD_RAIL => show_build_rail_toolbar(load(&LAST_BUILT_RAILTYPE)),
            MTHK_BUILD_ROAD => show_build_road_toolbar(load(&LAST_BUILT_ROADTYPE)),
            MTHK_BUILD_TRAM => show_build_road_toolbar(load(&LAST_BUILT_TRAMTYPE)),
            MTHK_BUILD_DOCKS => show_build_docks_toolbar(),
            MTHK_BUILD_AIRPORT => show_build_air_toolbar(),
            MTHK_BUILD_TREES => show_build_trees_toolbar(),
            MTHK_MUSIC => show_music_window(),
            MTHK_SCRIPT_DEBUG => show_script_debug_window(CompanyID::Invalid, false),
            MTHK_SMALL_SCREENSHOT => make_screenshot_with_confirm(ScreenshotType::SC_VIEWPORT),
            MTHK_ZOOMEDIN_SCREENSHOT => make_screenshot_with_confirm(ScreenshotType::SC_ZOOMEDIN),
            MTHK_DEFAULTZOOM_SCREENSHOT => {
                make_screenshot_with_confirm(ScreenshotType::SC_DEFAULTZOOM);
            }
            MTHK_GIANT_SCREENSHOT => make_screenshot_with_confirm(ScreenshotType::SC_WORLD),
            MTHK_CHEATS => {
                if !networking() {
                    show_cheat_window();
                }
            }
            MTHK_TERRAFORM => show_terraform_toolbar(),
            MTHK_EXTRA_VIEWPORT => show_extra_viewport_window_for_tile_under_cursor(),
            MTHK_CLIENT_LIST => {
                if networking() {
                    show_client_list();
                }
            }
            MTHK_SIGN_LIST => {
                show_sign_list();
            }
            MTHK_LANDINFO => cbf = place_land_block_info(),
            _ => return EventState::ES_NOT_HANDLED,
        }
        remember_action(cbf);
        EventState::ES_HANDLED
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        place_object(tile);
    }

    fn on_place_object_abort(&self, _w: WindowRef) {
        store(&LAST_STARTED_ACTION, Cbf::CBF_NONE);
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        let vp = get_main_window().viewport_data();
        handle_zoom_message(w, vp, WID_TN_ZOOM_IN, WID_TN_ZOOM_OUT);
    }
}

// `MainToolbarHotkeys`: the hotkeys of the main toolbar.
const MTHK_PAUSE: i32 = 0;
const MTHK_FASTFORWARD: i32 = 1;
const MTHK_SETTINGS: i32 = 2;
const MTHK_SAVEGAME: i32 = 3;
const MTHK_LOADGAME: i32 = 4;
const MTHK_SMALLMAP: i32 = 5;
const MTHK_TOWNDIRECTORY: i32 = 6;
const MTHK_SUBSIDIES: i32 = 7;
const MTHK_STATIONS: i32 = 8;
const MTHK_FINANCES: i32 = 9;
const MTHK_COMPANIES: i32 = 10;
const MTHK_STORY: i32 = 11;
const MTHK_GOAL: i32 = 12;
const MTHK_GRAPHS: i32 = 13;
const MTHK_LEAGUE: i32 = 14;
const MTHK_INDUSTRIES: i32 = 15;
const MTHK_TRAIN_LIST: i32 = 16;
const MTHK_ROADVEH_LIST: i32 = 17;
const MTHK_SHIP_LIST: i32 = 18;
const MTHK_AIRCRAFT_LIST: i32 = 19;
const MTHK_ZOOM_IN: i32 = 20;
const MTHK_ZOOM_OUT: i32 = 21;
const MTHK_BUILD_RAIL: i32 = 22;
const MTHK_BUILD_ROAD: i32 = 23;
const MTHK_BUILD_TRAM: i32 = 24;
const MTHK_BUILD_DOCKS: i32 = 25;
const MTHK_BUILD_AIRPORT: i32 = 26;
const MTHK_BUILD_TREES: i32 = 27;
const MTHK_MUSIC: i32 = 28;
const MTHK_LANDINFO: i32 = 29;
const MTHK_SCRIPT_DEBUG: i32 = 30;
const MTHK_SMALL_SCREENSHOT: i32 = 31;
const MTHK_ZOOMEDIN_SCREENSHOT: i32 = 32;
const MTHK_DEFAULTZOOM_SCREENSHOT: i32 = 33;
const MTHK_GIANT_SCREENSHOT: i32 = 34;
const MTHK_CHEATS: i32 = 35;
const MTHK_TERRAFORM: i32 = 36;
const MTHK_EXTRA_VIEWPORT: i32 = 37;
const MTHK_CLIENT_LIST: i32 = 38;
const MTHK_SIGN_LIST: i32 = 39;

/// `MainToolbarWindow::hotkeys`.
static MAIN_TOOLBAR_HOTKEYS: HotkeyList = HotkeyList::new(
    "maintoolbar",
    &[
        Hotkey::new(
            &[Key::WKC_F1.to_underlying(), Key::WKC_PAUSE.to_underlying()],
            "pause",
            MTHK_PAUSE,
        ),
        Hotkey::new(&[], "fastforward", MTHK_FASTFORWARD),
        Hotkey::new(&[Key::WKC_F2.to_underlying()], "settings", MTHK_SETTINGS),
        Hotkey::new(&[Key::WKC_F3.to_underlying()], "saveload", MTHK_SAVEGAME),
        Hotkey::new(&[], "load_game", MTHK_LOADGAME),
        Hotkey::new(
            &[Key::WKC_F4.to_underlying(), b'M' as u16],
            "smallmap",
            MTHK_SMALLMAP,
        ),
        Hotkey::new(
            &[Key::WKC_F5.to_underlying()],
            "town_list",
            MTHK_TOWNDIRECTORY,
        ),
        Hotkey::new(&[Key::WKC_F6.to_underlying()], "subsidies", MTHK_SUBSIDIES),
        Hotkey::new(
            &[Key::WKC_F7.to_underlying()],
            "station_list",
            MTHK_STATIONS,
        ),
        Hotkey::new(&[Key::WKC_F8.to_underlying()], "finances", MTHK_FINANCES),
        Hotkey::new(&[Key::WKC_F9.to_underlying()], "companies", MTHK_COMPANIES),
        Hotkey::new(&[], "story_book", MTHK_STORY),
        Hotkey::new(&[], "goal_list", MTHK_GOAL),
        Hotkey::new(&[Key::WKC_F10.to_underlying()], "graphs", MTHK_GRAPHS),
        Hotkey::new(&[Key::WKC_F11.to_underlying()], "league", MTHK_LEAGUE),
        Hotkey::new(
            &[Key::WKC_F12.to_underlying()],
            "industry_list",
            MTHK_INDUSTRIES,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F1).to_underlying()],
            "train_list",
            MTHK_TRAIN_LIST,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F2).to_underlying()],
            "roadveh_list",
            MTHK_ROADVEH_LIST,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F3).to_underlying()],
            "ship_list",
            MTHK_SHIP_LIST,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F4).to_underlying()],
            "aircraft_list",
            MTHK_AIRCRAFT_LIST,
        ),
        Hotkey::new(
            &[
                Key::WKC_NUM_PLUS.to_underlying(),
                Key::WKC_EQUALS.to_underlying(),
                Key::WKC_SHIFT.with(Key::WKC_EQUALS).to_underlying(),
                Key::WKC_SHIFT.with(Key::WKC_F5).to_underlying(),
            ],
            "zoomin",
            MTHK_ZOOM_IN,
        ),
        Hotkey::new(
            &[
                Key::WKC_NUM_MINUS.to_underlying(),
                Key::WKC_MINUS.to_underlying(),
                Key::WKC_SHIFT.with(Key::WKC_MINUS).to_underlying(),
                Key::WKC_SHIFT.with(Key::WKC_F6).to_underlying(),
            ],
            "zoomout",
            MTHK_ZOOM_OUT,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F7).to_underlying()],
            "build_rail",
            MTHK_BUILD_RAIL,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F8).to_underlying()],
            "build_road",
            MTHK_BUILD_ROAD,
        ),
        Hotkey::new(&[], "build_tram", MTHK_BUILD_TRAM),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F9).to_underlying()],
            "build_docks",
            MTHK_BUILD_DOCKS,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F10).to_underlying()],
            "build_airport",
            MTHK_BUILD_AIRPORT,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F11).to_underlying()],
            "build_trees",
            MTHK_BUILD_TREES,
        ),
        Hotkey::new(
            &[Key::WKC_SHIFT.with(Key::WKC_F12).to_underlying()],
            "music",
            MTHK_MUSIC,
        ),
        Hotkey::new(&[], "ai_debug", MTHK_SCRIPT_DEBUG),
        Hotkey::new(
            &[Key::WKC_CTRL.with_character(b'S').to_underlying()],
            "small_screenshot",
            MTHK_SMALL_SCREENSHOT,
        ),
        Hotkey::new(
            &[Key::WKC_CTRL.with_character(b'P').to_underlying()],
            "zoomedin_screenshot",
            MTHK_ZOOMEDIN_SCREENSHOT,
        ),
        Hotkey::new(
            &[Key::WKC_CTRL.with_character(b'D').to_underlying()],
            "defaultzoom_screenshot",
            MTHK_DEFAULTZOOM_SCREENSHOT,
        ),
        Hotkey::new(&[], "giant_screenshot", MTHK_GIANT_SCREENSHOT),
        Hotkey::new(
            &[Key::WKC_CTRL
                .with(Key::WKC_ALT)
                .with_character(b'C')
                .to_underlying()],
            "cheats",
            MTHK_CHEATS,
        ),
        Hotkey::new(&[b'L' as u16], "terraform", MTHK_TERRAFORM),
        Hotkey::new(&[b'V' as u16], "extra_viewport", MTHK_EXTRA_VIEWPORT),
        Hotkey::new(&[], "client_list", MTHK_CLIENT_LIST),
        Hotkey::new(&[], "sign_list", MTHK_SIGN_LIST),
        Hotkey::new(&[], "land_info", MTHK_LANDINFO),
    ],
    None,
);

/// `_toolbar_button_sprites`: sprites to use for the different toolbar buttons.
static TOOLBAR_BUTTON_SPRITES: [(WidgetID, WidgetType, SpriteID); 31] = [
    (WID_TN_PAUSE, WidgetType::WWT_IMGBTN, SPR_IMG_PAUSE),
    (
        WID_TN_FAST_FORWARD,
        WidgetType::WWT_IMGBTN,
        SPR_IMG_FASTFORWARD,
    ),
    (WID_TN_SETTINGS, WidgetType::WWT_IMGBTN, SPR_IMG_SETTINGS),
    (WID_TN_SAVE, WidgetType::WWT_IMGBTN_2, SPR_IMG_SAVE),
    (WID_TN_SMALL_MAP, WidgetType::WWT_IMGBTN, SPR_IMG_SMALLMAP),
    (WID_TN_TOWNS, WidgetType::WWT_IMGBTN, SPR_IMG_TOWN),
    (WID_TN_SUBSIDIES, WidgetType::WWT_IMGBTN, SPR_IMG_SUBSIDIES),
    (
        WID_TN_STATIONS,
        WidgetType::WWT_IMGBTN,
        SPR_IMG_COMPANY_LIST,
    ),
    (
        WID_TN_FINANCES,
        WidgetType::WWT_IMGBTN,
        SPR_IMG_COMPANY_FINANCE,
    ),
    (
        WID_TN_COMPANIES,
        WidgetType::WWT_IMGBTN,
        SPR_IMG_COMPANY_GENERAL,
    ),
    (WID_TN_STORY, WidgetType::WWT_IMGBTN, SPR_IMG_STORY_BOOK),
    (WID_TN_GOAL, WidgetType::WWT_IMGBTN, SPR_IMG_GOAL),
    (WID_TN_GRAPHS, WidgetType::WWT_IMGBTN, SPR_IMG_GRAPHS),
    (
        WID_TN_LEAGUE,
        WidgetType::WWT_IMGBTN,
        SPR_IMG_COMPANY_LEAGUE,
    ),
    (WID_TN_INDUSTRIES, WidgetType::WWT_IMGBTN, SPR_IMG_INDUSTRY),
    (WID_TN_TRAINS, WidgetType::WWT_IMGBTN, SPR_IMG_TRAINLIST),
    (WID_TN_ROADVEHS, WidgetType::WWT_IMGBTN, SPR_IMG_TRUCKLIST),
    (WID_TN_SHIPS, WidgetType::WWT_IMGBTN, SPR_IMG_SHIPLIST),
    (
        WID_TN_AIRCRAFT,
        WidgetType::WWT_IMGBTN,
        SPR_IMG_AIRPLANESLIST,
    ),
    (WID_TN_ZOOM_IN, WidgetType::WWT_PUSHIMGBTN, SPR_IMG_ZOOMIN),
    (WID_TN_ZOOM_OUT, WidgetType::WWT_PUSHIMGBTN, SPR_IMG_ZOOMOUT),
    (WID_TN_RAILS, WidgetType::WWT_IMGBTN, SPR_IMG_BUILDRAIL),
    (WID_TN_ROADS, WidgetType::WWT_IMGBTN, SPR_IMG_BUILDROAD),
    (WID_TN_TRAMS, WidgetType::WWT_IMGBTN, SPR_IMG_BUILDTRAMS),
    (WID_TN_WATER, WidgetType::WWT_IMGBTN, SPR_IMG_BUILDWATER),
    (WID_TN_AIR, WidgetType::WWT_IMGBTN, SPR_IMG_BUILDAIR),
    (
        WID_TN_LANDSCAPE,
        WidgetType::WWT_IMGBTN,
        SPR_IMG_LANDSCAPING,
    ),
    (WID_TN_MUSIC_SOUND, WidgetType::WWT_IMGBTN, SPR_IMG_MUSIC),
    (WID_TN_MESSAGES, WidgetType::WWT_IMGBTN, SPR_IMG_MESSAGES),
    (WID_TN_HELP, WidgetType::WWT_IMGBTN, SPR_IMG_QUERY),
    (
        WID_TN_SWITCH_BAR,
        WidgetType::WWT_IMGBTN,
        SPR_IMG_SWITCH_TOOLBAR,
    ),
];

/// `GetToolbarMaximalImageSize`: get maximal square size of a toolbar image.
pub(crate) fn get_toolbar_maximal_image_size() -> Dimension {
    let mut d = Dimension::default();
    for &(_, _, sprite) in &TOOLBAR_BUTTON_SPRITES {
        if !sprite_exists(sprite) {
            continue;
        }
        d = maxdim(d, get_square_scaled_sprite_size(sprite));
    }
    d
}

/// `MakeMainToolbar`: make widgets for the main toolbar.
fn make_main_toolbar() -> WidgetRef {
    let hor = make_main_container();
    for &(widget, tp, sprite) in &TOOLBAR_BUTTON_SPRITES {
        match widget {
            WID_TN_SMALL_MAP
            | WID_TN_FINANCES
            | WID_TN_VEHICLE_START
            | WID_TN_ZOOM_IN
            | WID_TN_BUILDING_TOOLS_START
            | WID_TN_MUSIC_SOUND => hor.add(make_spacer(0, 0)),
            _ => {}
        }
        let data = WidgetData {
            sprite,
            ..WidgetData::NONE
        };
        let tip = STR_TOOLBAR_TOOLTIP_PAUSE_GAME.base();
        let tip = StringID::from_base(tip.wrapping_add_signed(widget));
        let leaf = make_leaf(tp, Colours::COLOUR_GREY, widget, data, tip);
        leaf.set_toolbar_minimal_size(1);
        hor.add(leaf);
    }

    hor
}

const NESTED_TOOLBAR_NORMAL_WIDGETS: &[NWidgetPart] =
    &[nwidget_function(|| Some(make_main_toolbar()))];

/// `_toolb_normal_desc`.
pub(crate) static TOOLB_NORMAL_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_MAIN_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoFocus).set(WindowDefaultFlag::NoClose),
    NESTED_TOOLBAR_NORMAL_WIDGETS,
)
.with_hotkeys(&MAIN_TOOLBAR_HOTKEYS);

// --- Toolbar handling for the scenario editor

/// `_scen_toolbar_dropdown_procs`.
static SCEN_TOOLBAR_DROPDOWN_PROCS: [Option<MenuClickedProc>; 23] = [
    None,                          // 0
    None,                          // 1
    Some(menu_click_settings),     // 2
    Some(menu_click_save_load),    // 3
    None,                          // 4
    None,                          // 5
    None,                          // 6
    None,                          // 7
    Some(menu_click_map),          // 8
    None,                          // 9
    None,                          // 10
    None,                          // 11
    Some(toolbar_scen_gen_town),   // 12
    None,                          // 13
    Some(toolbar_scen_build_road), // 14
    Some(toolbar_scen_build_tram), // 15
    None,                          // 16
    None,                          // 17
    None,                          // 18
    None,                          // 19
    Some(menu_click_music_window), // 20
    Some(menu_click_help),         // 21
    None,                          // 22
];

/// `_scen_toolbar_button_procs`.
static SCEN_TOOLBAR_BUTTON_PROCS: [ToolbarButtonProc; 23] = [
    toolbar_pause_click,
    toolbar_fast_forward_click,
    toolbar_options_click,
    toolbar_scen_save_or_load,
    toolbar_btn_null,
    toolbar_scen_date_panel,
    toolbar_scen_date_backward,
    toolbar_scen_date_forward,
    toolbar_scen_map_town_dir,
    toolbar_zoom_in_click,
    toolbar_zoom_out_click,
    toolbar_scen_gen_land,
    toolbar_scen_gen_town_click,
    toolbar_scen_gen_industry,
    toolbar_scen_build_road_click,
    toolbar_scen_build_tram_click,
    toolbar_scen_build_docks,
    toolbar_scen_plant_trees,
    toolbar_scen_place_sign,
    toolbar_btn_null,
    toolbar_music_click,
    toolbar_help_click,
    toolbar_switch_click,
];

// `MainToolbarEditorHotkeys`: the hotkeys of the toolbar of the scenario editor.
const MTEHK_PAUSE: i32 = 0;
const MTEHK_FASTFORWARD: i32 = 1;
const MTEHK_SETTINGS: i32 = 2;
const MTEHK_SAVEGAME: i32 = 3;
const MTEHK_GENLAND: i32 = 4;
const MTEHK_GENTOWN: i32 = 5;
const MTEHK_GENINDUSTRY: i32 = 6;
const MTEHK_BUILD_ROAD: i32 = 7;
const MTEHK_BUILD_TRAM: i32 = 8;
const MTEHK_BUILD_DOCKS: i32 = 9;
const MTEHK_BUILD_TREES: i32 = 10;
const MTEHK_SIGN: i32 = 11;
const MTEHK_MUSIC: i32 = 12;
const MTEHK_LANDINFO: i32 = 13;
const MTEHK_SMALL_SCREENSHOT: i32 = 14;
const MTEHK_ZOOMEDIN_SCREENSHOT: i32 = 15;
const MTEHK_DEFAULTZOOM_SCREENSHOT: i32 = 16;
const MTEHK_GIANT_SCREENSHOT: i32 = 17;
const MTEHK_ZOOM_IN: i32 = 18;
const MTEHK_ZOOM_OUT: i32 = 19;
const MTEHK_TERRAFORM: i32 = 20;
const MTEHK_SMALLMAP: i32 = 21;
const MTEHK_EXTRA_VIEWPORT: i32 = 22;

/// `ScenarioEditorToolbarWindow`.
struct ScenarioEditorToolbarWindow {
    /// Refresh the state of pause / game-speed on a regular interval.
    _refresh_interval: IntervalTimer<Self>,
}

impl ScenarioEditorToolbarWindow {
    /// The constructor.
    fn open() {
        new_window(
            &TOOLB_SCEN_DESC,
            |w| Self {
                _refresh_interval: IntervalTimer::new(w, 30, |_: &Self, w, _| {
                    if w.is_widget_lowered(WID_TE_PAUSE) != pause_mode().any() {
                        w.toggle_widget_lowered_state(WID_TE_PAUSE);
                        w.set_dirty();
                    }

                    if w.is_widget_lowered(WID_TE_FAST_FORWARD) != (game_speed() != 100) {
                        w.toggle_widget_lowered_state(WID_TE_FAST_FORWARD);
                        w.set_dirty();
                    }
                }),
            },
            |_, w| {
                w.init_nested(WindowNumber::from_base(0));

                forget_action(w);
                place_toolbar(w);
            },
        );
    }
}

/// `GetString(STR_JUST_DATE_LONG, ConvertYMDToDate(year, 0, 1))`: the first day of a year.
fn first_day_of(year: CalendarYear) -> Vec<u8> {
    let date = convert_ymd_to_date(year, 0, 1);
    get_string(STR_JUST_DATE_LONG, [number(date.base())])
}

impl WindowHandler for ScenarioEditorToolbarWindow {
    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        _def_width: i32,
        def_height: i32,
        allow_resize: bool,
    ) {
        let def_width = toolbar_width().cast_signed();
        w.base_find_window_placement_and_resize(def_width, def_height, allow_resize);
    }

    fn on_paint(&self, w: WindowRef) {
        let has_types = |rtt: RoadTramType| {
            get_road_types(type_availability(shared()), true).any(get_mask_for_road_tram_type(rtt))
        };
        let year = starting_year();
        w.set_widget_disabled_state(WID_TE_DATE_BACKWARD, year <= CalendarTime::MIN_YEAR);
        w.set_widget_disabled_state(WID_TE_DATE_FORWARD, year >= CalendarTime::MAX_YEAR);
        w.set_widget_disabled_state(WID_TE_ROADS, !has_types(RoadTramType::RTT_ROAD));
        w.set_widget_disabled_state(WID_TE_TRAMS, !has_types(RoadTramType::RTT_TRAM));

        w.draw_widgets();
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_TE_DATE => first_day_of(starting_year()),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_TE_SPACER {
            return;
        }
        let height = r.height();
        let character_height = get_height(FontSize::FS_NORMAL);
        let draw_centred = |top: i32, string: StringID| {
            let style = TextStyle {
                colour: TextColour::TC_FROMSTRING,
                align: StringAlignment::SA_HOR_CENTER,
                ..TextStyle::DEFAULT
            };
            draw_string(r.left, r.right, top, &get_string(string, []), style);
        };
        if height > 2 * character_height {
            draw_centred(height / 2 - character_height, STR_SCENEDIT_TOOLBAR_OPENTTD);
            draw_centred(height / 2, STR_SCENEDIT_TOOLBAR_SCENARIO_EDITOR);
        } else {
            let top = (height - character_height) / 2;
            draw_centred(top, STR_SCENEDIT_TOOLBAR_SCENARIO_EDITOR);
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let bounding_box = |str: &[u8]| get_string_bounding_box(str, FontSize::FS_NORMAL);
        match widget {
            WID_TE_SPACER => {
                let width = |string: StringID| bounding_box(&get_string(string, [])).width;
                let widest = width(STR_SCENEDIT_TOOLBAR_OPENTTD)
                    .max(width(STR_SCENEDIT_TOOLBAR_SCENARIO_EDITOR));
                size.size.width = widest.wrapping_add(size.padding.width);
            }

            WID_TE_DATE => size.size = bounding_box(&first_day_of(CalendarTime::MAX_YEAR)),

            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if game_mode() == GameMode::GM_MENU {
            return;
        }
        remember_action(proc_of(&SCEN_TOOLBAR_BUTTON_PROCS, widget)(w));
    }

    fn on_dropdown_select(&self, _w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        remember_action(click_menu(&SCEN_TOOLBAR_DROPDOWN_PROCS, widget, index));
        snd_click_beep();
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        let mut cbf = Cbf::CBF_NONE;
        match hotkey {
            MTEHK_PAUSE => {
                toolbar_pause_click(w);
            }
            MTEHK_FASTFORWARD => {
                toolbar_fast_forward_click(w);
            }
            MTEHK_SETTINGS => show_game_options(),
            MTEHK_SAVEGAME => {
                menu_click_save_load(0);
            }
            MTEHK_GENLAND => {
                toolbar_scen_gen_land(w);
            }
            MTEHK_GENTOWN => {
                toolbar_scen_gen_town_click(w);
            }
            MTEHK_GENINDUSTRY => {
                toolbar_scen_gen_industry(w);
            }
            MTEHK_BUILD_ROAD => {
                toolbar_scen_build_road_click(w);
            }
            MTEHK_BUILD_TRAM => {
                toolbar_scen_build_tram_click(w);
            }
            MTEHK_BUILD_DOCKS => {
                toolbar_scen_build_docks(w);
            }
            MTEHK_BUILD_TREES => {
                toolbar_scen_plant_trees(w);
            }
            MTEHK_SIGN => cbf = toolbar_scen_place_sign(w),
            MTEHK_MUSIC => show_music_window(),
            MTEHK_LANDINFO => cbf = place_land_block_info(),
            MTEHK_SMALL_SCREENSHOT => make_screenshot_with_confirm(ScreenshotType::SC_VIEWPORT),
            MTEHK_ZOOMEDIN_SCREENSHOT => make_screenshot_with_confirm(ScreenshotType::SC_ZOOMEDIN),
            MTEHK_DEFAULTZOOM_SCREENSHOT => {
                make_screenshot_with_confirm(ScreenshotType::SC_DEFAULTZOOM);
            }
            MTEHK_GIANT_SCREENSHOT => make_screenshot_with_confirm(ScreenshotType::SC_WORLD),
            MTEHK_ZOOM_IN => {
                toolbar_zoom_in_click(w);
            }
            MTEHK_ZOOM_OUT => {
                toolbar_zoom_out_click(w);
            }
            MTEHK_TERRAFORM => show_editor_terraform_toolbar(),
            MTEHK_SMALLMAP => show_small_map(),
            MTEHK_EXTRA_VIEWPORT => show_extra_viewport_window_for_tile_under_cursor(),
            _ => return EventState::ES_NOT_HANDLED,
        }
        remember_action(cbf);
        EventState::ES_HANDLED
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        place_object(tile);
    }

    fn on_place_object_abort(&self, _w: WindowRef) {
        store(&LAST_STARTED_ACTION, Cbf::CBF_NONE);
    }

    fn on_timeout(&self, w: WindowRef) {
        w.set_widgets_lowered_state(false, &[WID_TE_DATE_BACKWARD, WID_TE_DATE_FORWARD]);
        w.set_widget_dirty(WID_TE_DATE_BACKWARD);
        w.set_widget_dirty(WID_TE_DATE_FORWARD);
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        let vp = get_main_window().viewport_data();
        handle_zoom_message(w, vp, WID_TE_ZOOM_IN, WID_TE_ZOOM_OUT);
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        // Was 'cancel' pressed?
        let Some(str) = str else { return };

        let value = if str.is_empty() {
            // An empty string means revert to the default
            CalendarTime::DEF_START_YEAR
        } else {
            let Some(val) = parse_integer_clamped(str, 10) else {
                return;
            };
            CalendarYear::from_base(val.cast_signed())
        };
        set_starting_year(value);

        w.set_dirty();
    }
}

/// `ScenarioEditorToolbarWindow::hotkeys`.
static SCENARIO_EDITOR_TOOLBAR_HOTKEYS: HotkeyList = HotkeyList::new(
    "scenedit_maintoolbar",
    &[
        Hotkey::new(
            &[Key::WKC_F1.to_underlying(), Key::WKC_PAUSE.to_underlying()],
            "pause",
            MTEHK_PAUSE,
        ),
        Hotkey::new(&[], "fastforward", MTEHK_FASTFORWARD),
        Hotkey::new(&[Key::WKC_F2.to_underlying()], "settings", MTEHK_SETTINGS),
        Hotkey::new(&[Key::WKC_F3.to_underlying()], "saveload", MTEHK_SAVEGAME),
        Hotkey::new(&[Key::WKC_F4.to_underlying()], "gen_land", MTEHK_GENLAND),
        Hotkey::new(&[Key::WKC_F5.to_underlying()], "gen_town", MTEHK_GENTOWN),
        Hotkey::new(
            &[Key::WKC_F6.to_underlying()],
            "gen_industry",
            MTEHK_GENINDUSTRY,
        ),
        Hotkey::new(
            &[Key::WKC_F7.to_underlying()],
            "build_road",
            MTEHK_BUILD_ROAD,
        ),
        Hotkey::new(&[], "build_tram", MTEHK_BUILD_TRAM),
        Hotkey::new(
            &[Key::WKC_F8.to_underlying()],
            "build_docks",
            MTEHK_BUILD_DOCKS,
        ),
        Hotkey::new(
            &[Key::WKC_F9.to_underlying()],
            "build_trees",
            MTEHK_BUILD_TREES,
        ),
        Hotkey::new(&[Key::WKC_F10.to_underlying()], "build_sign", MTEHK_SIGN),
        Hotkey::new(&[Key::WKC_F11.to_underlying()], "music", MTEHK_MUSIC),
        Hotkey::new(&[Key::WKC_F12.to_underlying()], "land_info", MTEHK_LANDINFO),
        Hotkey::new(
            &[Key::WKC_CTRL.with_character(b'S').to_underlying()],
            "small_screenshot",
            MTEHK_SMALL_SCREENSHOT,
        ),
        Hotkey::new(
            &[Key::WKC_CTRL.with_character(b'P').to_underlying()],
            "zoomedin_screenshot",
            MTEHK_ZOOMEDIN_SCREENSHOT,
        ),
        Hotkey::new(
            &[Key::WKC_CTRL.with_character(b'D').to_underlying()],
            "defaultzoom_screenshot",
            MTEHK_DEFAULTZOOM_SCREENSHOT,
        ),
        Hotkey::new(&[], "giant_screenshot", MTEHK_GIANT_SCREENSHOT),
        Hotkey::new(
            &[
                Key::WKC_NUM_PLUS.to_underlying(),
                Key::WKC_EQUALS.to_underlying(),
                Key::WKC_SHIFT.with(Key::WKC_EQUALS).to_underlying(),
                Key::WKC_SHIFT.with(Key::WKC_F5).to_underlying(),
            ],
            "zoomin",
            MTEHK_ZOOM_IN,
        ),
        Hotkey::new(
            &[
                Key::WKC_NUM_MINUS.to_underlying(),
                Key::WKC_MINUS.to_underlying(),
                Key::WKC_SHIFT.with(Key::WKC_MINUS).to_underlying(),
                Key::WKC_SHIFT.with(Key::WKC_F6).to_underlying(),
            ],
            "zoomout",
            MTEHK_ZOOM_OUT,
        ),
        Hotkey::new(&[b'L' as u16], "terraform", MTEHK_TERRAFORM),
        Hotkey::new(&[b'M' as u16], "smallmap", MTEHK_SMALLMAP),
        Hotkey::new(&[b'V' as u16], "extra_viewport", MTEHK_EXTRA_VIEWPORT),
    ],
    None,
);

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TOOLB_SCEN_INNER_WIDGETS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_PAUSE), set_sprite_tip(SPR_IMG_PAUSE, STR_TOOLBAR_TOOLTIP_PAUSE_GAME),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_FAST_FORWARD), set_sprite_tip(SPR_IMG_FASTFORWARD, STR_TOOLBAR_TOOLTIP_FORWARD),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_SETTINGS), set_sprite_tip(SPR_IMG_SETTINGS, STR_TOOLBAR_TOOLTIP_OPTIONS),
    nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_GREY, WID_TE_SAVE), set_sprite_tip(SPR_IMG_SAVE, STR_SCENEDIT_TOOLBAR_SAVE_SCENARIO_LOAD_SCENARIO_TOOLTIP),
    ncontainer(WidgetType::NWID_SPACER),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_TE_SPACER), end_container(),
    ncontainer(WidgetType::NWID_SPACER),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_TE_DATE_PANEL),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(2, 2, 2), set_padding_all(1),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_DATE_BACKWARD), set_sprite_tip(SPR_ARROW_DOWN, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_BACKWARD_TOOLTIP), set_fill(0, 1),
            nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_TE_DATE), set_tool_tip(STR_SCENEDIT_TOOLBAR_SET_DATE_TOOLTIP), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL), set_alignment(StringAlignment::SA_CENTER), set_fill(0, 1),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_DATE_FORWARD), set_sprite_tip(SPR_ARROW_UP, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_FORWARD_TOOLTIP), set_fill(0, 1),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_SPACER),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_SMALL_MAP), set_sprite_tip(SPR_IMG_SMALLMAP, STR_SCENEDIT_TOOLBAR_DISPLAY_MAP_TOWN_DIRECTORY_TOOLTIP),
    ncontainer(WidgetType::NWID_SPACER),
    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_TE_ZOOM_IN), set_sprite_tip(SPR_IMG_ZOOMIN, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_IN),
    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_TE_ZOOM_OUT), set_sprite_tip(SPR_IMG_ZOOMOUT, STR_TOOLBAR_TOOLTIP_ZOOM_THE_VIEW_OUT),
    ncontainer(WidgetType::NWID_SPACER),
    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_TE_LAND_GENERATE), set_sprite_tip(SPR_IMG_LANDSCAPING, STR_SCENEDIT_TOOLBAR_LANDSCAPE_GENERATION_TOOLTIP),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_TOWN_GENERATE), set_sprite_tip(SPR_IMG_TOWN, STR_SCENEDIT_TOOLBAR_TOWN_GENERATION_TOOLTIP),
    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_TE_INDUSTRY), set_sprite_tip(SPR_IMG_INDUSTRY, STR_SCENEDIT_TOOLBAR_INDUSTRY_GENERATION_TOOLTIP),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_ROADS), set_sprite_tip(SPR_IMG_BUILDROAD, STR_SCENEDIT_TOOLBAR_ROAD_CONSTRUCTION_TOOLTIP),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_TRAMS), set_sprite_tip(SPR_IMG_BUILDTRAMS, STR_SCENEDIT_TOOLBAR_TRAM_CONSTRUCTION_TOOLTIP),
    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_TE_WATER), set_sprite_tip(SPR_IMG_BUILDWATER, STR_TOOLBAR_TOOLTIP_BUILD_SHIP_DOCKS),
    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_TE_TREES), set_sprite_tip(SPR_IMG_PLANTTREES, STR_SCENEDIT_TOOLBAR_PLANT_TREES_TOOLTIP),
    nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_TE_SIGNS), set_sprite_tip(SPR_IMG_SIGN, STR_SCENEDIT_TOOLBAR_PLACE_SIGN_TOOLTIP),
    ncontainer(WidgetType::NWID_SPACER),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_MUSIC_SOUND), set_sprite_tip(SPR_IMG_MUSIC, STR_TOOLBAR_TOOLTIP_SHOW_SOUND_MUSIC_WINDOW),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_HELP), set_sprite_tip(SPR_IMG_QUERY, STR_TOOLBAR_TOOLTIP_LAND_BLOCK_INFORMATION),
    nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_TE_SWITCH_BAR), set_sprite_tip(SPR_IMG_SWITCH_TOOLBAR, STR_TOOLBAR_TOOLTIP_SWITCH_TOOLBAR),
];

/// `MakeScenarioToolbar`.
fn make_scenario_toolbar() -> WidgetRef {
    make_nwidgets(
        NESTED_TOOLB_SCEN_INNER_WIDGETS,
        Some(make_scenario_container()),
    )
}

const NESTED_TOOLB_SCEN_WIDGETS: &[NWidgetPart] =
    &[nwidget_function(|| Some(make_scenario_toolbar()))];

/// `_toolb_scen_desc`.
pub(crate) static TOOLB_SCEN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_MAIN_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoFocus).set(WindowDefaultFlag::NoClose),
    NESTED_TOOLB_SCEN_WIDGETS,
)
.with_hotkeys(&SCENARIO_EDITOR_TOOLBAR_HOTKEYS);

/// `AllocateToolbar`: allocate the toolbar.
fn allocate_toolbar() {
    // Clean old GUI values; railtype is (re)set by rail_gui.cpp
    store(&LAST_BUILT_ROADTYPE, RoadType::ROADTYPE_ROAD);
    store(&LAST_BUILT_TRAMTYPE, RoadType::ROADTYPE_TRAM);

    if in_editor() {
        ScenarioEditorToolbarWindow::open();
    } else {
        MainToolbarWindow::open();
    }
}

/// `AllocateToolbar`, for the main window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_allocate_toolbar() {
    allocate_toolbar();
}

#[cfg(test)]
mod tests;
