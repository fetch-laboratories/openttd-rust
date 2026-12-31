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

pub use crate::afterload::sequence::update_all_virt_coords;
pub use crate::ai_config::get_config as get_ai_config;
pub use crate::aircraft::{AircraftSubType, get_range as aircraft_range, is_normal_aircraft};
pub use crate::airport::AirportTypes;
pub use crate::alternating::AlternatingIterator;
pub use crate::autocompletion::{AutoCompletion, Suggestions};
pub use crate::autoreplace_func::{
    engine_has_replacement_for_company, engine_has_replacement_when_old_for_company,
    engine_replacement_for_company,
};
pub use crate::backup_type::with_cur_dpi;
pub use crate::base_consist::VehicleFlag;
pub use crate::base_media_base::BaseSet;
pub use crate::base_station_base::is_station;
pub use crate::byte_strings::native_str_ends_with_ignore_case;
pub use crate::cargo_payment::get_transported_goods_income;
pub use crate::cargo_registry::{
    cargo_mask, get_cargo_translation, get_cargo_type_by_label, iterate_sorted_cargo_specs,
    iterate_sorted_standard_cargo_specs, standard_cargo_mask, town_production_cargoes,
};
pub use crate::cargo_type::{EMPTY_CARGO_ARRAY, cargo_array_get_count, is_valid_cargo_type};
pub use crate::cargotype::{
    CargoSpecRef, build_cargo_acceptance_string, cargo_spec_get, get_largest_cargo_icon_size,
};
pub use crate::command::PostedCommand;
pub use crate::command_post::{fleet_transactions, groups};
pub use crate::company::{CompanyRef, SCORE_INFO, price, score_part};
pub use crate::company_base::is_valid_company;
pub use crate::company_func::{
    company_service_interval, company_service_interval_is_percent, current_company,
    get_company_palette, get_params_for_owned_by, local_company,
};
pub use crate::company_gui::{
    draw_company_icon, draw_company_manager_face, show_company_finances, show_company_stations,
};
pub use crate::console::{ICON_CMDLN_SIZE, names_that_start_with};
pub use crate::console_func::{iconsole_exec_typed, iconsole_print};
pub use crate::console_type::{CC_COMMAND, CC_ERROR, CC_WARNING, CC_WHITE, IConsoleModes};
#[cfg(feature = "native-debug")]
pub use crate::crashlog::access_violation;
pub use crate::currency::get_currency;
#[doc(hidden)] // For the macro alone.
pub use crate::debug::{debug, level as debug_level, print as debug_print};
pub use crate::direction_func::{
    diag_dir_to_axis, is_valid_axis, is_valid_diag_direction, reverse_diag_dir,
};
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
pub use crate::engine::{CmdWantEnginePreview, get_aircraft_type_text, is_variant_hidden};
pub use crate::engine_capabilities::{
    can_carry_cargo, engine_capabilities, get_capacity_of_articulated_parts, get_cost,
    get_display_default_capacity, get_display_max_speed, get_display_max_tractive_effort,
    get_display_weight, get_grfid, get_life_length_in_days, get_power, get_range, get_running_cost,
    get_union_of_articulated_refit_masks, is_articulated_vehicle_refittable,
};
pub use crate::engine_gui::{
    EnginePicture, GUIEngineListItem, NativeEngineList, TestedEngineDetails, VehicleCellSize,
    draw_vehicle_engine, get_engine_category_name, get_engine_sprite_size,
};
pub use crate::engine_type::{
    EngineDisplayFlag, EngineDisplayFlags, EngineID, EngineNameContext, RailVehicleTypes,
    VehicleAccelerationModel, apply_water_class_speed_frac, pack_engine_name_d_param,
};
pub use crate::error::{ErrorMessageData, WarningLevel};
pub use crate::error_func::terminate_thrown;
pub use crate::fileio_func::{PATHSEPCHAR, fio_check_file_exists, fio_get_directory};
pub use crate::fileio_type::{AbstractFileType, SaveLoadOperation, Searchpath, Subdirectory};
pub use crate::fios::show_save_load_dialog;
pub use crate::flatset_type::insert as flat_set_insert;
pub use crate::fleet::transactions::{CmdSetAutoReplace, check_autoreplace_validity};
pub use crate::fleet::{
    CmdAddSharedVehicleGroup, CmdAddVehicleGroup, CmdAlterGroup, CmdCreateGroup, CmdDeleteGroup,
    CmdRemoveAllVehiclesGroup, CmdSetGroupFlag, get_group_num_engines, get_group_num_vehicle,
    get_group_num_vehicle_min_age, get_group_profit_last_year_min_age, group_list,
    group_statistics_get,
};
pub use crate::fontcache::get_height;
pub use crate::framerate_type::show_framerate_window;
pub use crate::game_config::get_config as get_game_config;
pub use crate::game_state::{GameState, ffi_slice, ffi_slice_mut};
pub use crate::genworld::GENERATE_NEW_SEED;
pub use crate::geometry_func::maxdim;
pub use crate::geometry_type::{Dimension, Point, Rect, RectPadding, centre_bounds};
pub use crate::gfx_func::cursor::{
    clear_cursor_sprites, cursor, move_cursor_sprites, push_cursor_sprite, update_cursor_size,
};
pub use crate::gfx_func::screen::{
    change_game_speed, ctrl_pressed, draw_clipped_to, fill_draw_pixel_info, game_speed, gui_zoom,
    left_button_clicked, mark_whole_screen_dirty, right_button_down, screen_size,
    set_left_button_clicked, shift_pressed,
};
pub use crate::gfx_func::shapes::{gfx_draw_line, gfx_fill_rect};
pub use crate::gfx_func::sprites::{
    draw_char_centered, draw_sprite, draw_sprite_ignore_padding, get_sprite_size,
};
pub use crate::gfx_func::text::{
    TextStyle, draw_string, draw_string_in, draw_string_multi_line,
    draw_string_multi_line_with_clipping, get_string_bounding_box, get_string_height,
    get_string_id_bounding_box, get_string_list_bounding_box, get_string_list_width,
    get_string_multi_line_bounding_box,
};
pub use crate::gfx_func::{get_character_width, get_digit_width};
pub use crate::gfx_layout::Layouter;
pub use crate::gfx_type::{Fill, PalSpriteID};
pub use crate::gfxinit::{check_blitter, missing_extra_graphics};
pub use crate::goal_base::{GoalRef, iterate_goals, num_goals};
pub use crate::group::{GroupFlag, GroupRef, is_all_group_id, is_default_group_id};
pub use crate::group_cmd::AlterGroupMode;
pub use crate::highscore::show_highscore_table;
pub use crate::history_type::{HISTORY_MONTH, HISTORY_QUARTER, HISTORY_YEAR, HistoryRange};
pub use crate::hotkeys::{Hotkey, HotkeyList, HotkeyListRecord};
pub use crate::industry::record::IndustryRef;
pub use crate::integer::{parse_integer, parse_integer_clamped};
pub use crate::landscape::remap_coords;
pub use crate::landscape_cmd::CmdLandscapeClear;
pub use crate::language::{current_language_missing, current_text_dir};
pub use crate::league_base::{
    LeagueTableElementRef, LeagueTableRef, get_num_league_tables, iterate_league_table_elements,
    iterate_league_tables, league_table_with_number,
};
pub use crate::main_gui::setup_colour_gradients;
pub use crate::map_func::{Map, NATIVE_DEBUG, Tile, World, with_tile};
pub use crate::math::{
    ceil_div, clamp, clamp_to_i32, clamp_to_u32, is_inside_mm, soft_clamp_int, to_percent16,
};
pub use crate::misc_cmd::CmdMoneyCheat;
pub use crate::movement::get_tile_track_status_in_world;
pub use crate::network::{network_available, network_server, networking, set_is_network_server};
pub use crate::network_base::ClientInfoRef;
pub use crate::network_client::{
    network_can_join_company, network_client_prefer_team_chat, network_client_request_move,
    own_client_id,
};
pub use crate::network_command::CommandCallback;
pub use crate::network_server::network_server_do_move;
pub use crate::newgrf_airport::{
    AirportClassID, AirportSpecRef, airport_class_count, airport_class_name,
    airport_class_spec_count,
};
pub use crate::newgrf_badge::{
    BadgeRef, BadgeTextFilter, badges, get_badge_sprite, used_badge_classes,
};
pub use crate::newgrf_badge_config::{
    get_badge_class_config_item, move_badge_class_after, move_badge_class_before,
    reset_badge_class_configuration, toggle_badge_class_filter, toggle_badge_class_icon,
};
pub use crate::newgrf_badge_gui::{
    BadgeFilters, GUIBadgeClass, GUIBadgeClasses, get_badge_maximal_dimension,
};
pub use crate::newgrf_commons::error_unknown_callback_result;
pub use crate::newgrf_config::{GRFConfig, get_grf_config_name, show_newgrf_settings};
pub use crate::newgrf_debug::{
    get_grf_spec_feature_of_tile, is_newgrf_inspectable, show_newgrf_inspect_window,
    show_sprite_aligner_window,
};
pub use crate::newgrf_engine::VEHICLEINFO_FULL_VEHICLE_WIDTH;
pub use crate::newgrf_roadstop::draw::draw_road_stop_tile;
pub use crate::newgrf_roadstop::{
    RoadStopClassID, RoadStopClassRef, RoadStopSpecFlag, RoadStopSpecRef, RoadStopView,
    is_for_stop_type, is_road_stop_available, is_road_stop_ever_available, road_stop_class_index,
};
pub use crate::newgrf_specs::BadgeSpan;
pub use crate::newgrf_spritegroup::RegisterSpan;
pub use crate::newgrf_station::draw::draw_station_tile;
pub use crate::newgrf_station::{
    StationClassID, StationSpecRef, is_station_available, is_station_class_for_waypoints,
    station_class_index, station_class_name,
};
pub use crate::newgrf_text::text_stack::get_grf_string_with_text_stack;
pub use crate::newgrf_vehicle::{get_vehicle_callback, vehicle_resolver};
pub use crate::news_type::NewsItem;
pub use crate::objectives::{CmdGoalQuestionAnswer, CmdStoryPageButton};
pub use crate::objects::draw::draw_object_in_gui;
pub use crate::objects::{CmdBuildObject, CmdBuildObjectArea, iterate_own_object_specs};
pub use crate::openttd::shutdown::{handle_exit_game_request, transmit_exit_survey};
pub use crate::openttd::{open_browser, set_exit_game};
pub use crate::order_func::{MAX_SERVINT_DAYS, get_service_interval_clamped};
pub use crate::orders::{
    CmdSetTimetableStart, OrderListRef, first_shared, get_start_tick_from_date, order_list,
};
pub use crate::os::show_info;
pub use crate::palette::get_colour_gradient;
pub use crate::palette_func::{
    ColourShade, PC_BLACK, PC_DARK_RED, PC_LIGHT_YELLOW, PC_VERY_DARK_RED, PC_WHITE, grey_scale,
};
pub use crate::picker_gui::{
    BUS_PICKER, HOUSE_PICKER, NewGRFClassItems, OBJECT_CLASS_ITEMS, OBJECT_PICKER, Picker,
    PickerFilterMode, PickerFilterModes, PickerInvalidation, PickerInvalidations, PickerItem,
    PickerItems, ROAD_WAYPOINT_PICKER, ROADSTOP_CLASS_ITEMS, STATION_CLASS_ITEMS, STATION_PICKER,
    TRUCK_PICKER, WAYPOINT_PICKER,
};
pub use crate::progress::has_modal_progress;
pub use crate::querystring_gui::{QueryString, QueryStringRef};
pub use crate::rail::{
    get_company_rail_types, get_rail_type_info, get_rail_types, has_rail_type_avail,
    rail_build_cost, val_param_rail_type,
};
pub use crate::rail_cmd::draw::draw_train_depot_sprite;
pub use crate::rail_cmd::{
    CmdBuildRailroadTrack, CmdBuildSignalTrack, CmdBuildSingleRail, CmdBuildSingleSignal,
    CmdBuildTrainDepot, CmdConvertRail, CmdRemoveRailroadTrack, CmdRemoveSignalTrack,
    CmdRemoveSingleRail, CmdRemoveSingleSignal,
};
pub use crate::rail_gui::{
    SignalCycleSettings, SignalGUISettings, cur_railtype, set_cur_railtype, station_gui,
    used_station_items, used_waypoint_items,
};
pub use crate::rev::{is_released_version, openttd_revision, openttd_revision_year};
pub use crate::road::availability::{
    add_date_introduced_road_types, get_company_road_types, get_mask_for_road_tram_type,
    get_road_tram_type, get_road_types, road_type_is_road, road_type_is_tram, val_param_road_type,
};
pub use crate::road::{get_road_type_info, road_build_cost};
pub use crate::road_cmd::draw::draw_road_depot_sprite;
pub use crate::road_cmd::{CmdBuildLongRoad, CmdBuildRoadDepot, CmdConvertRoad, CmdRemoveLongRoad};
pub use crate::road_gui::{
    cur_roadtype, set_cur_roadtype, used_road_stop_items, used_road_waypoint_items,
};
pub use crate::saveload::control::{do_autosave, do_exit_save};
pub use crate::screenshot::{ScreenshotType, make_screenshot_with_confirm};
pub use crate::script_config::{ScriptConfig, ScriptSettingSource};
pub use crate::session::{CmdPause, game_mode, pause_mode, set_switch_mode};
pub use crate::settings_gui::{UpDownButtons, draw_up_down_buttons};
pub use crate::settings_table::CmdChangeCompanySetting;
pub use crate::settings_type::{
    GUISettings, PlaceHouses, ScrollWheelScrollingSetting, settings_client, settings_game,
    user_is_allowed_to_change_newgrfs,
};
pub use crate::signs_cmd::{CmdMoveSign, CmdRenameSign, company_can_edit_sign, place_proc_sign};
pub use crate::slope_func::get_inclined_slope_direction;
pub use crate::sortlist_type::{GUIList, Listing};
pub use crate::sound::{snd_click_beep, snd_confirm_beep};
pub use crate::spritecache::sprite_exists;
pub use crate::sprites::{
    ANIMCURSOR_BUILDSIGNALS, ANIMCURSOR_DEMOLISH, ANIMCURSOR_LOWERLAND, ANIMCURSOR_PICKSTATION,
    ANIMCURSOR_RAISELAND, PAL_NONE, PALETTE_ALL_BLACK, PALETTE_CRASH, PALETTE_TO_GREEN,
    PALETTE_TO_YELLOW, SPR_ARROW_DOWN, SPR_ARROW_UP, SPR_BLOT, SPR_BUILD_X_ELRAIL,
    SPR_CIRCLE_FOLDED, SPR_CIRCLE_UNFOLDED, SPR_COMPANY_ICON, SPR_CURSOR_AIRPORT,
    SPR_CURSOR_AQUEDUCT, SPR_CURSOR_AUTOELRAIL, SPR_CURSOR_AUTOMAGLEV, SPR_CURSOR_AUTOMONO,
    SPR_CURSOR_AUTORAIL, SPR_CURSOR_AUTOROAD, SPR_CURSOR_AUTOTRAM, SPR_CURSOR_BRIDGE,
    SPR_CURSOR_BUOY, SPR_CURSOR_BUS_STATION, SPR_CURSOR_BUY_LAND, SPR_CURSOR_CANAL,
    SPR_CURSOR_CLONE_AIRPLANE, SPR_CURSOR_CLONE_ROADVEH, SPR_CURSOR_CLONE_SHIP,
    SPR_CURSOR_CLONE_TRAIN, SPR_CURSOR_CONVERT_ELRAIL, SPR_CURSOR_CONVERT_MAGLEV,
    SPR_CURSOR_CONVERT_MONO, SPR_CURSOR_CONVERT_RAIL, SPR_CURSOR_DESERT, SPR_CURSOR_DOCK,
    SPR_CURSOR_ELRAIL_DEPOT, SPR_CURSOR_HQ, SPR_CURSOR_INDUSTRY, SPR_CURSOR_LEVEL_LAND,
    SPR_CURSOR_LOCK, SPR_CURSOR_MAGLEV_DEPOT, SPR_CURSOR_MONO_DEPOT, SPR_CURSOR_MOUSE,
    SPR_CURSOR_QUERY, SPR_CURSOR_RAIL_DEPOT, SPR_CURSOR_RAIL_STATION, SPR_CURSOR_RIVER,
    SPR_CURSOR_ROAD_DEPOT, SPR_CURSOR_ROAD_TUNNEL, SPR_CURSOR_ROCKY_AREA, SPR_CURSOR_SHIP_DEPOT,
    SPR_CURSOR_SIGN, SPR_CURSOR_TOWN, SPR_CURSOR_TRANSMITTER, SPR_CURSOR_TREE,
    SPR_CURSOR_TRUCK_STATION, SPR_CURSOR_TUNNEL_ELRAIL, SPR_CURSOR_TUNNEL_MAGLEV,
    SPR_CURSOR_TUNNEL_MONO, SPR_CURSOR_TUNNEL_RAIL, SPR_CURSOR_WAYPOINT, SPR_CURSOR_ZZZ, SPR_EMPTY,
    SPR_EXTRA_MENU, SPR_FLAG_VEH_RUNNING, SPR_FLAG_VEH_STOPPED, SPR_GOTO_LOCATION, SPR_GRADIENT,
    SPR_GROUP_CREATE_TRAIN, SPR_GROUP_DELETE_TRAIN, SPR_GROUP_LIVERY_TRAIN, SPR_GROUP_RENAME_TRAIN,
    SPR_GROUP_REPLACE_ACTIVE, SPR_GROUP_REPLACE_OFF_TRAIN, SPR_GROUP_REPLACE_ON_TRAIN,
    SPR_GROUP_REPLACE_PROTECT, SPR_IMG_AIRPLANESLIST, SPR_IMG_AIRPORT, SPR_IMG_AQUEDUCT,
    SPR_IMG_AUTORAIL, SPR_IMG_AUTOROAD, SPR_IMG_AUTOTRAM, SPR_IMG_BRIDGE, SPR_IMG_BUILD_CANAL,
    SPR_IMG_BUILD_LOCK, SPR_IMG_BUILD_RIVER, SPR_IMG_BUILDAIR, SPR_IMG_BUILDRAIL,
    SPR_IMG_BUILDROAD, SPR_IMG_BUILDTRAMS, SPR_IMG_BUILDWATER, SPR_IMG_BUOY, SPR_IMG_BUS_STATION,
    SPR_IMG_COMPANY_FINANCE, SPR_IMG_COMPANY_GENERAL, SPR_IMG_COMPANY_LEAGUE, SPR_IMG_COMPANY_LIST,
    SPR_IMG_CONVERT_RAIL, SPR_IMG_CONVERT_ROAD, SPR_IMG_DEPOT_RAIL, SPR_IMG_DYNAMITE,
    SPR_IMG_FASTFORWARD, SPR_IMG_GOAL, SPR_IMG_GOAL_BROKEN_REF, SPR_IMG_GOAL_COMPLETED,
    SPR_IMG_GRAPHS, SPR_IMG_INDUSTRY, SPR_IMG_LANDSCAPING, SPR_IMG_MESSAGES, SPR_IMG_MUSIC,
    SPR_IMG_PAUSE, SPR_IMG_PLANTTREES, SPR_IMG_QUERY, SPR_IMG_RAIL_EW, SPR_IMG_RAIL_NE,
    SPR_IMG_RAIL_NS, SPR_IMG_RAIL_NW, SPR_IMG_RAIL_SIGNALS, SPR_IMG_RAIL_STATION, SPR_IMG_REMOVE,
    SPR_IMG_ROAD_DEPOT, SPR_IMG_ROAD_ONE_WAY, SPR_IMG_ROAD_TUNNEL, SPR_IMG_ROAD_X_DIR,
    SPR_IMG_ROAD_Y_DIR, SPR_IMG_SAVE, SPR_IMG_SETTINGS, SPR_IMG_SHIP_DEPOT, SPR_IMG_SHIP_DOCK,
    SPR_IMG_SHIPLIST, SPR_IMG_SHOW_COUNTOURS, SPR_IMG_SHOW_VEHICLES, SPR_IMG_SIGN,
    SPR_IMG_SIGNAL_CONVERT, SPR_IMG_SMALLMAP, SPR_IMG_STORY_BOOK, SPR_IMG_SUBSIDIES,
    SPR_IMG_SWITCH_TOOLBAR, SPR_IMG_TOWN, SPR_IMG_TRAINLIST, SPR_IMG_TRAMWAY_X_DIR,
    SPR_IMG_TRAMWAY_Y_DIR, SPR_IMG_TRANSMITTER, SPR_IMG_TRUCK_BAY, SPR_IMG_TRUCKLIST,
    SPR_IMG_TUNNEL_RAIL, SPR_IMG_VIEW_LOCATION, SPR_IMG_WAYPOINT, SPR_IMG_ZOOMIN, SPR_IMG_ZOOMOUT,
    SPR_LOCK, SPR_OSK_BACKSPACE, SPR_OSK_CAPS, SPR_OSK_LEFT, SPR_OSK_RIGHT, SPR_OSK_SHIFT,
    SPR_OSK_SPECIAL, SPR_OTTD_D, SPR_OTTD_E, SPR_OTTD_N, SPR_OTTD_O, SPR_OTTD_P, SPR_OTTD_T,
    SPR_PROFIT_LOT, SPR_PROFIT_NA, SPR_PROFIT_NEGATIVE, SPR_PROFIT_SOME, SPR_RENAME,
    SPR_ROTOR_STOPPED, SPR_UNREAD_NEWS, SPR_WARNING_SIGN,
};
pub use crate::station_cmd::draw::{draw_waypoint_sprite, station_picker_draw_sprite};
pub use crate::station_cmd::waypoint::{
    CmdBuildBuoy, CmdBuildRailWaypoint, CmdBuildRoadWaypoint, CmdMoveWaypointName,
    CmdRenameWaypoint, get_axis_for_new_rail_waypoint, get_axis_for_new_road_waypoint,
};
pub use crate::station_cmd::{
    CmdBuildAirport, CmdBuildDock, CmdBuildRailStation, CmdBuildRoadStop, CmdMoveStationName,
    CmdRemoveFromRailStation, CmdRemoveFromRailWaypoint, CmdRemoveFromRoadWaypoint,
    CmdRemoveRoadStop,
};
pub use crate::station_gui::{
    StationCoverageType, StationPickerCmd, check_redraw_rail_waypoint_coverage,
    check_redraw_road_waypoint_coverage, check_redraw_station_coverage,
    draw_station_coverage_area_text, show_select_rail_waypoint_if_needed,
    show_select_road_waypoint_if_needed, show_select_station_if_needed,
};
pub use crate::statusbar_gui::StatusBarInvalidate;
pub use crate::std_sort::sort as std_sort;
pub use crate::story_base::{
    StoryPageButtonCursor, StoryPageButtonData, StoryPageButtonFlag, StoryPageElementRef,
    StoryPageElementType, StoryPageRef, iterate_story_page_elements, iterate_story_pages,
    num_story_pages,
};
pub use crate::string_func::{is_printable, is_valid_char, is_whitespace, str_natural_compare};
pub use crate::string_services::append as append_to_native_string;
pub use crate::string_validation::make_valid;
pub use crate::stringfilter_type::StringFilter;
pub use crate::strings::{
    SearchedLines, append_get_string, append_list_separator, check_for_missing_glyphs,
    get_param_max_digits, get_param_max_value,
};
pub use crate::strings_func::{get_encoded_string, get_string, pack_velocity};
pub use crate::tcp_content_type::{ContentInfo, ContentType, get_content_info_sub_dir};
pub use crate::terraform_gui::show_terraform_toolbar;
pub use crate::textbuf_gui::{
    NativeQueryCallback, OSK_KEYBOARD_ENTRIES, QueryCallback, QueryCallbackProc, QueryStringFlag,
    QueryStringFlags, keyboard_opt, show_query,
};
pub use crate::textbuf_type::{HandleKeyPressResult, Textbuf, clipboard_for};
pub use crate::textfile_gui::read_textfile;
pub use crate::textfile_type::TextfileType;
pub use crate::tile_cmd::{TileDesc, accepted_cargo_of_tile, get_tile_desc};
pub use crate::tilearea::TileArea;
pub use crate::tilehighlight_type::{
    HighLightStyle, ViewportDragDropSelectionProcess, ViewportPlaceMethod,
};
pub use crate::timer_game_calendar::{
    CalendarDate, CalendarTime, CalendarYear, convert_date_to_ymd, convert_ymd_to_date,
    date_at_start_of_year as calendar_date_at_start_of_year, date_to_year,
};
pub use crate::timer_game_common::{
    Priority, TPeriod, Trigger, WindowCalendarTimer, calendar_date, calendar_year, economy_date,
    economy_month, economy_year,
};
pub use crate::timer_game_economy::{
    EconomyDate, EconomyTime, EconomyYear, YearMonthDay,
    convert_date_to_ymd as economy_date_to_ymd, convert_ymd_to_date as economy_ymd_to_date,
    date_at_start_of_year, using_wallclock_units,
};
pub use crate::timer_game_tick::DAY_TICKS;
pub use crate::timer_window::{IntervalTimer, TIMER_BLINK_INTERVAL, TimeoutTimer};
pub use crate::toolbar_gui::{
    set_starting_year, set_toolbar_width, toggle_bounding_boxes, toggle_dirty_blocks,
    toggle_widget_outlines, toolbar_width,
};
pub use crate::town::building_house_id_counts;
pub use crate::town::draw::draw_house_in_gui;
pub use crate::town::house::{
    CmdPlaceHouse, get_accepted_cargo_of_house, get_house_callback_of_prototype, get_house_name,
};
pub use crate::town::record::TownRef;
pub use crate::town::spatial::closest_town_id_from_tile;
pub use crate::track_func::{find_first_track, is_valid_track, track_status_to_track_bits};
pub use crate::train::freight_wagon_mult;
pub use crate::transparency::{
    TransparencyOption, facility_display_opt, has_invisibility_bit, is_displayed,
    is_transparency_locked, is_transparency_set, reset_restore_all_transparency,
    set_facility_display_opt, toggle_display_opt, toggle_invisibility,
    toggle_invisibility_with_transparency, toggle_transparency, toggle_transparency_lock,
};
pub use crate::tunnelbridge_cmd::{CmdBuildBridge, CmdBuildTunnel, get_build_tunnel_end_tile};
pub use crate::type_availability::services as type_availability;
pub use crate::vehicle::palette::{get_engine_palette, get_vehicle_palette};
pub use crate::vehicle::{EngineRef, VehicleRef};
pub use crate::vehicle_base::{GroundCacheRef, VehState, VehicleSpriteSeq};
pub use crate::vehicle_func::can_build_vehicle_infrastructure;
pub use crate::vehicle_gui::{
    VehicleInvalidateWindowData, get_cargo_subtype_text, get_window_class_for_vehicle_type,
    show_vehicle_view_window, vehicle_clicked, vehicles_clicked,
};
pub use crate::vehicle_transactions::mass::{CmdMassStartStopVehicle, CmdSendVehicleToDepot};
pub use crate::vehicle_transactions::{CmdChangeServiceInt, generate_vehicle_sort_list};
pub use crate::vehicle_type::{
    AccelerationModel, DepotCommandFlag, DepotCommandFlags, EngineImageType, VehicleID, VehicleType,
};
pub use crate::viewport::drag::{vp_select_tiles_with_method, vp_set_presize_range};
pub use crate::viewport::highlight::{
    THD, is_viewport_catchment_waypoint, set_viewport_catchment_station,
    set_viewport_catchment_waypoint, set_viewport_station_rect, set_viewport_waypoint_rect,
};
pub use crate::viewport::movement::{
    get_tile_below_cursor, handle_zoom_message, is_pt_in_viewport, new_viewport_overlay,
    rebuild_viewport_overlay, scroll_main_window_to, scroll_main_window_to_tile,
    scroll_window_to_tile, show_viewport_overlay_tooltip, update_viewport_position,
};
pub use crate::viewport::placing::{
    gui_place_proc_drag_xy, handle_place_push_button, place_proc_demolish_area,
    reset_object_to_place, set_object_to_place, set_object_to_place_wnd, set_red_error_square,
    set_selection_red, set_tile_select_big_size, set_tile_select_size, tile_fract_coords,
    tile_virt_xy, vp_set_place_sizing_limit, vp_start_place_sizing,
};
pub use crate::viewport::{ViewportFocus, mark_tile_dirty_by_tile};
pub use crate::viewport_func::{
    do_zoom_in_out_window, fix_title_game_zoom, max_zoom_in_out, zoom_in_or_out_to_cursor_window,
};
pub use crate::viewport_type::{ViewportRef, ZoomStateChange};
pub use crate::water_cmd::draw::draw_ship_depot_sprite;
pub use crate::water_cmd::{CmdBuildCanal, CmdBuildLock, CmdBuildShipDepot};
pub use crate::water_map::{DepotPart, WaterClass};
pub use crate::water_regions::print_water_region_debug_info;
pub use crate::waypoint_base::WaypointRef;
pub use crate::widget::custom::{CustomWidgetClass, GivenPlace, make_custom_widget};
pub use crate::widget::{
    CompanyButtonRows, get_scaled_sprite_size, get_square_scaled_sprite_size,
    get_vertical_dimension, make_background, make_company_button_rows, make_leaf,
    make_nwidget_tree, make_nwidgets, make_spacer, make_vertical, setting_button_size,
};
pub use crate::widget_type::stacked_zero_size_planes::{SZSP_HORIZONTAL, SZSP_NONE, SZSP_VERTICAL};
pub use crate::widget_type::{
    ArrowWidgetValues, AspectFlag, AspectFlags, NWidContainerFlag, NWidContainerFlags,
    NWidgetClass, NWidgetDisplayFlag, NWidgetPart, ResizeWidgetValues, ScrollbarRef,
    ScrollbarStepping, SizingType, WidgetData, WidgetRef, WidgetType,
};
pub use crate::window::desc::{
    RustWindowDesc, WindowDefaultFlag, WindowDefaultFlags, WindowDescRef, WindowPosition,
};
pub use crate::window::handler::WindowHandler;
pub use crate::window::installed::{RustWindows, install};
pub use crate::window::list::windows_from_back;
pub use crate::window::mouse::mouse_hovering;
pub use crate::window::opening::{close_all_non_vital_windows, close_non_vital_windows};
pub use crate::window::placing::{
    align_initial_construction_toolbar, get_main_view_bottom, get_main_view_top,
    get_toolbar_aligned_window_position, position_main_toolbar, position_statusbar, resize_window,
};
pub use crate::window::rust_window::{WindowCell, allocate_window_desc_front, new_window};
pub use crate::window::update::can_continue_realtime_tick;
pub use crate::window::{
    edit_box_gained_focus, edit_box_lost_focus, find_window_from_pt, focused_window,
    set_focused_window,
};
pub use crate::window_func::{
    close_window_by_class, close_window_by_id, delete_all_messages, find_window_by_class,
    find_window_by_id, get_main_window, invalidate_window_classes_data, invalidate_window_data,
    set_window_dirty,
};
pub use crate::window_gui::{
    FrameFlag, FrameFlags, SortButtonState, SpecialMouseMode, TooltipCloseCondition,
    WidgetDimensions, WidgetSize, WindowFlag, WindowRecord, WindowRef, draw_frame_rect,
    gui_show_tooltips, sort_button_width, special_mouse_mode, widget_dimensions,
};
pub use crate::window_openers::{
    get_statusbar_news, get_vehicle_image_cell_size, hide_active_news_message,
    news_item_get_status_text, news_item_headline, show_ai_config_window, show_build_bridge_window,
    show_build_industry_window, show_build_trees_toolbar, show_build_vehicle_window,
    show_cheat_window, show_client_list, show_company, show_company_livery_window,
    show_editor_terraform_toolbar, show_found_town_window, show_game_options,
    show_generate_landscape, show_gs_config_window, show_industry_cargoes_window,
    show_industry_directory, show_last_news_message, show_link_graph_legend, show_message_history,
    show_music_window, show_network_chat_query_window, show_network_content_list_window,
    show_network_game_window, show_orders_window, show_script_debug_window, show_small_map,
    show_subsidies_list, show_town_directory, start_new_game_without_gui, start_scenario_editor,
};
pub use crate::window_type::{
    EventState, INVALID_WIDGET, WN_GAME_OPTIONS_GAME_SETTINGS, WN_QUERY_STRING_SIGN, WidgetID,
    WindowClass, WindowNumber, WindowNumberEnum,
};
pub use crate::zoom_func::scale_gui_trad;

/// The functions of `roadveh.h` for windows. `train` has the same names.
pub mod road {
    pub use crate::road::get_display_image_width;
}

/// The functions of `train.h` for windows.
pub mod train {
    pub use crate::train::{
        get_acceleration_type, get_cursor_image_offset, get_display_image_width,
    };
}

// For the tests of windows alone.
#[cfg(feature = "test-kit")]
pub use crate::{
    console::install_console,
    dropdown_type::{
        DropDownListItemRecord, Services as DropDownItemServices, openttd_rust_drop_down_item_bind,
    },
    spritecache::testing::install_missing_sprite,
    viewport::placing::forget_red_error_square,
    window::list::delete_closed_windows,
    window::rust_window::testing::install_windows,
};
#[cfg(any(test, feature = "test-kit"))]
pub use crate::{
    engine_capabilities::fixture::{Train, install_trains},
    language::testing::install_empty_strings,
    services_assert::bind_test_services,
    session::{fixture::install_pausing, set_game_mode},
    signs_base::fixture::TestSigns,
    sound::beeps::beeps_of,
    test_tables::SHARED,
    transparency::set_display_opt,
};
