/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the windows in `openttd-gui` use of this crate, by the module that defines it.
//!
//! A window that needs more adds a row here and makes the item `pub`; its module stays private.
//! What stands in a public module is imported from there.

pub use crate::autocompletion::{AutoCompletion, Suggestions};
pub use crate::backup_type::with_cur_dpi;
pub use crate::command::PostedCommand;
pub use crate::company::CompanyRef;
pub use crate::company_func::{get_company_palette, local_company};
pub use crate::company_gui::{draw_company_icon, show_company_finances, show_company_stations};
pub use crate::console::{ICON_CMDLN_SIZE, names_that_start_with};
pub use crate::console_func::{iconsole_exec_typed, iconsole_print};
pub use crate::console_type::{CC_COMMAND, CC_WHITE, IConsoleModes};
pub use crate::debug::debug;
#[doc(hidden)] // For the macro alone.
pub use crate::debug::{level as debug_level, print as debug_print};
pub use crate::dropdown_common_type::{
    DropDownCheck, DropDownDivider, DropDownIcon, DropDownIndent, DropDownListCheckedItem,
    DropDownListDividerItem, DropDownListIconItem, DropDownListStringItem, DropDownSpacer,
    DropDownString, DropDownToggle, DropDownUnselectable, at_right, of_base,
};
pub use crate::dropdown_func::{
    make_drop_down_list_checked_item, make_drop_down_list_divider_item,
    make_drop_down_list_icon_item, make_drop_down_list_string_item,
};
pub use crate::dropdown_type::{
    DropDownList, DropDownListItem, DropDownListItemBase, DropDownOption, DropDownOptions,
    NativeItems, NativeMenu,
};
pub use crate::fileio_type::{AbstractFileType, SaveLoadOperation};
pub use crate::fios::show_save_load_dialog;
pub use crate::flatset_type::insert as flat_set_insert;
pub use crate::fontcache::get_height;
pub use crate::framerate_type::show_framerate_window;
pub use crate::game_state::GameState;
pub use crate::geometry_func::maxdim;
pub use crate::geometry_type::{Dimension, Point, Rect, RectPadding};
pub use crate::gfx_func::cursor::cursor;
pub use crate::gfx_func::get_character_width;
pub use crate::gfx_func::screen::{
    change_game_speed, ctrl_pressed, fill_draw_pixel_info, game_speed, gui_zoom,
    left_button_clicked, mark_whole_screen_dirty, screen_size, set_left_button_clicked,
};
pub use crate::gfx_func::shapes::gfx_fill_rect;
pub use crate::gfx_func::sprites::{draw_sprite_ignore_padding, get_sprite_size};
pub use crate::gfx_func::text::{
    TextStyle, draw_string, draw_string_multi_line, get_string_bounding_box,
};
pub use crate::gfxinit::check_blitter;
pub use crate::goal_base::num_goals;
pub use crate::highscore::show_highscore_table;
pub use crate::hotkeys::{Hotkey, HotkeyList, HotkeyListRecord};
pub use crate::house::show_build_house_picker;
pub use crate::integer::parse_integer_clamped;
pub use crate::league_base::{
    get_league_table_title, get_num_league_tables, iterate_league_tables, league_table_with_number,
};
pub use crate::math::ceil_div;
pub use crate::network_client::{network_can_join_company, network_client_request_move};
pub use crate::network_command::CommandCallback;
pub use crate::network_server::network_server_do_move;
pub use crate::newgrf_badge::{BadgeRef, badges, get_badge_sprite, used_badge_classes};
pub use crate::newgrf_badge_config::{
    get_badge_class_config_item, move_badge_class_after, move_badge_class_before,
    reset_badge_class_configuration, toggle_badge_class_filter, toggle_badge_class_icon,
};
pub use crate::newgrf_badge_gui::{
    BadgeFilters, GUIBadgeClass, GUIBadgeClasses, get_badge_maximal_dimension,
};
pub use crate::newgrf_config::show_newgrf_settings;
pub use crate::newgrf_debug::show_sprite_aligner_window;
pub use crate::newgrf_specs::BadgeSpan;
pub use crate::openttd::ask_exit_to_game_menu;
pub use crate::openttd::shutdown::handle_exit_game_request;
pub use crate::palette_func::{PC_BLACK, PC_DARK_RED, PC_VERY_DARK_RED};
pub use crate::querystring_gui::QueryString;
pub use crate::rail::{
    get_company_rail_types, get_rail_type_info, get_rail_types, rail_build_cost,
};
pub use crate::rail_gui::show_build_rail_toolbar;
pub use crate::rev::openttd_revision;
pub use crate::road::availability::{
    add_date_introduced_road_types, get_company_road_types, get_mask_for_road_tram_type,
    get_road_types,
};
pub use crate::road::{get_road_type_info, road_build_cost};
pub use crate::screenshot::{ScreenshotType, make_screenshot_with_confirm};
pub use crate::session::{CmdPause, game_mode, pause_mode};
pub use crate::settings_gui::{UpDownButtons, draw_up_down_buttons};
pub use crate::settings_table::{network_server, networking};
pub use crate::settings_type::{
    PlaceHouses, ScrollWheelScrollingSetting, settings_client, settings_game,
    user_is_allowed_to_change_newgrfs,
};
pub use crate::signs_cmd::{CmdMoveSign, CmdRenameSign, company_can_edit_sign, place_proc_sign};
pub use crate::sortlist_type::GUIList;
pub use crate::sound::{snd_click_beep, snd_confirm_beep};
pub use crate::spritecache::sprite_exists;
pub use crate::sprites::{
    PAL_NONE, SPR_ARROW_DOWN, SPR_ARROW_UP, SPR_COMPANY_ICON, SPR_CURSOR_QUERY, SPR_CURSOR_SIGN,
    SPR_EMPTY, SPR_GOTO_LOCATION, SPR_IMG_AIRPLANESLIST, SPR_IMG_AIRPORT, SPR_IMG_BUILD_CANAL,
    SPR_IMG_BUILDAIR, SPR_IMG_BUILDRAIL, SPR_IMG_BUILDROAD, SPR_IMG_BUILDTRAMS, SPR_IMG_BUILDWATER,
    SPR_IMG_COMPANY_FINANCE, SPR_IMG_COMPANY_GENERAL, SPR_IMG_COMPANY_LEAGUE, SPR_IMG_COMPANY_LIST,
    SPR_IMG_FASTFORWARD, SPR_IMG_GOAL, SPR_IMG_GRAPHS, SPR_IMG_INDUSTRY, SPR_IMG_LANDSCAPING,
    SPR_IMG_MESSAGES, SPR_IMG_MUSIC, SPR_IMG_PAUSE, SPR_IMG_PLANTTREES, SPR_IMG_QUERY,
    SPR_IMG_SAVE, SPR_IMG_SETTINGS, SPR_IMG_SHIPLIST, SPR_IMG_SIGN, SPR_IMG_SMALLMAP,
    SPR_IMG_STORY_BOOK, SPR_IMG_SUBSIDIES, SPR_IMG_SWITCH_TOOLBAR, SPR_IMG_TOWN, SPR_IMG_TRAINLIST,
    SPR_IMG_TRUCKLIST, SPR_IMG_ZOOMIN, SPR_IMG_ZOOMOUT, SPR_LOCK,
};
pub use crate::story_base::num_story_pages;
pub use crate::string_func::{is_whitespace, str_natural_compare};
pub use crate::string_services::append as append_to_native_string;
pub use crate::stringfilter_type::StringFilter;
pub use crate::strings::{append_list_separator, append_string_in_place, get_param_max_value};
pub use crate::strings_func::get_string;
pub use crate::textbuf_gui::{QueryStringFlag, QueryStringFlags, show_query_string};
pub use crate::textbuf_type::{HandleKeyPressResult, Textbuf, clipboard_for};
pub use crate::tilehighlight_type::HighLightStyle;
pub use crate::timer_game_calendar::{
    CalendarDate, CalendarTime, CalendarYear, convert_ymd_to_date,
};
pub use crate::timer_game_common::calendar_date;
pub use crate::timer_window::IntervalTimer;
pub use crate::toolbar_gui::{
    set_starting_year, set_toolbar_width, toggle_bounding_boxes, toggle_dirty_blocks,
    toggle_widget_outlines, toolbar_width,
};
pub use crate::transparency::{
    TransparencyOption, facility_display_opt, is_displayed, is_transparency_set,
    set_facility_display_opt, toggle_display_opt, toggle_transparency,
};
pub use crate::type_availability::services as type_availability;
pub use crate::vehicle_gui::show_vehicle_list_window;
pub use crate::vehicle_type::{VehicleID, VehicleType};
pub use crate::viewport::ViewportFocus;
pub use crate::viewport::movement::{
    get_tile_below_cursor, handle_zoom_message, scroll_main_window_to_tile,
};
pub use crate::viewport::placing::{
    handle_place_push_button, reset_object_to_place, set_object_to_place, tile_virt_xy,
};
pub use crate::viewport_func::{do_zoom_in_out_window, zoom_in_or_out_to_cursor_window};
pub use crate::viewport_type::{ViewportRef, ZoomStateChange};
pub use crate::widget::custom::{CustomWidgetClass, GivenPlace, make_custom_widget};
pub use crate::widget::{
    get_square_scaled_sprite_size, get_vertical_dimension, make_leaf, make_nwidgets, make_spacer,
    setting_button_size,
};
pub use crate::widget_type::stacked_zero_size_planes::SZSP_NONE;
pub use crate::widget_type::{
    ArrowWidgetValues, AspectFlag, AspectFlags, NWidContainerFlag, NWidContainerFlags,
    NWidgetClass, NWidgetDisplayFlag, NWidgetPart, ScrollbarStepping, SizingType, WidgetData,
    WidgetRef, WidgetType,
};
pub use crate::window::desc::{
    RustWindowDesc, WindowDefaultFlag, WindowDefaultFlags, WindowDescRef, WindowPosition,
};
pub use crate::window::handler::WindowHandler;
pub use crate::window::installed::{RustWindows, install};
pub use crate::window::placing::{
    get_main_view_bottom, get_main_view_top, position_main_toolbar, resize_window,
};
pub use crate::window::rust_window::{WindowCell, allocate_window_desc_front, new_window};
pub use crate::window::{edit_box_gained_focus, edit_box_lost_focus, focused_window};
pub use crate::window_func::{
    close_window_by_class, close_window_by_id, delete_all_messages, find_window_by_id,
    get_main_window, invalidate_window_classes_data, set_window_dirty,
};
pub use crate::window_gui::{
    WidgetDimensions, WidgetSize, WindowFlag, WindowRecord, WindowRef, widget_dimensions,
};
pub use crate::window_openers::{
    show_about_window, show_ai_config_window, show_build_air_toolbar,
    show_build_docks_scen_toolbar, show_build_docks_toolbar, show_build_industry_window,
    show_build_road_scen_toolbar, show_build_road_toolbar, show_build_trees_toolbar,
    show_cargo_payment_rates, show_cheat_window, show_client_list, show_company,
    show_company_value_graph, show_delivered_cargo_graph, show_editor_terraform_toolbar,
    show_found_town_window, show_game_options, show_goals_list, show_gs_config_window,
    show_help_window, show_income_graph, show_industry_cargoes_window, show_industry_directory,
    show_land_info, show_last_news_message, show_link_graph_legend, show_message_history,
    show_music_window, show_operating_profit_graph, show_performance_history_graph,
    show_performance_league_table, show_performance_rating_detail, show_screenshot_window,
    show_script_debug_window, show_script_league_table, show_small_map, show_story_book,
    show_subsidies_list, show_terraform_toolbar, show_town_directory, show_transparency_toolbar,
};
pub use crate::window_type::{
    EventState, INVALID_WIDGET, WN_QUERY_STRING_SIGN, WidgetID, WindowClass, WindowNumber,
};
pub use crate::zoom_func::scale_gui_trad;

// For the tests of windows alone.
#[cfg(feature = "test-kit")]
pub use crate::{
    dropdown_type::{
        DropDownListItemRecord, Services as DropDownItemServices, openttd_rust_drop_down_item_bind,
    },
    window::list::delete_closed_windows,
    window::rust_window::testing::install_windows,
};
#[cfg(any(test, feature = "test-kit"))]
pub use crate::{
    services_assert::bind_test_services, session::set_game_mode, signs_base::fixture::TestSigns,
    sound::beeps::beeps_of, test_tables::SHARED, transparency::set_display_opt,
};
