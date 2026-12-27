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

pub use crate::aircraft::{AircraftSubType, get_range as aircraft_range, is_normal_aircraft};
pub use crate::autocompletion::{AutoCompletion, Suggestions};
pub use crate::autoreplace_func::engine_has_replacement_for_company;
pub use crate::backup_type::with_cur_dpi;
pub use crate::cargo_registry::{cargo_mask, get_cargo_type_by_label, iterate_sorted_cargo_specs};
pub use crate::cargo_type::{EMPTY_CARGO_ARRAY, cargo_array_get_count, is_valid_cargo_type};
pub use crate::cargotype::{CargoSpecRef, cargo_spec_get, get_largest_cargo_icon_size};
pub use crate::command::PostedCommand;
pub use crate::command_post::groups;
pub use crate::company::CompanyRef;
pub use crate::company_func::{
    company_service_interval, company_service_interval_is_percent, local_company,
};
pub use crate::company_gui::draw_company_icon;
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
pub use crate::engine::{CmdWantEnginePreview, get_aircraft_type_text};
pub use crate::engine_capabilities::{
    can_carry_cargo, engine_capabilities, get_capacity_of_articulated_parts, get_cost,
    get_display_default_capacity, get_display_max_speed, get_display_max_tractive_effort,
    get_display_weight, get_grfid, get_life_length_in_days, get_power, get_range, get_running_cost,
    get_union_of_articulated_refit_masks, is_articulated_vehicle_refittable,
};
pub use crate::engine_gui::{
    EnginePicture, GUIBadgeClassesPtr, GUIEngineListItem, NativeEngineList, TestedEngineDetails,
    VehicleCellSize, draw_vehicle_engine, get_engine_category_name, get_engine_sprite_size,
};
pub use crate::engine_type::{
    EngineDisplayFlag, EngineDisplayFlags, EngineID, EngineNameContext, RailVehicleTypes,
    VehicleAccelerationModel, apply_water_class_speed_frac, pack_engine_name_d_param,
};
pub use crate::flatset_type::insert as flat_set_insert;
pub use crate::fleet::get_group_num_engines;
pub use crate::fontcache::get_height;
pub use crate::game_state::{GameState, ffi_slice, ffi_slice_mut};
pub use crate::geometry_func::maxdim;
pub use crate::geometry_type::{Dimension, Point, Rect, RectPadding, centre_bounds};
pub use crate::gfx_func::cursor::{
    clear_cursor_sprites, cursor, move_cursor_sprites, push_cursor_sprite, update_cursor_size,
};
pub use crate::gfx_func::get_character_width;
pub use crate::gfx_func::screen::{
    ctrl_pressed, draw_clipped_to, fill_draw_pixel_info, gui_zoom, left_button_clicked,
    mark_whole_screen_dirty, screen_size, shift_pressed,
};
pub use crate::gfx_func::shapes::{gfx_draw_line, gfx_fill_rect};
pub use crate::gfx_func::sprites::{draw_sprite, draw_sprite_ignore_padding, get_sprite_size};
pub use crate::gfx_func::text::{
    TextStyle, draw_string, draw_string_multi_line, get_string_bounding_box, get_string_height,
    get_string_list_bounding_box,
};
pub use crate::gfx_type::{Fill, PalSpriteID};
pub use crate::hotkeys::{Hotkey, HotkeyList, HotkeyListRecord};
pub use crate::math::{clamp_to_i32, to_percent16};
pub use crate::network_command::CommandCallback;
pub use crate::newgrf_badge::{BadgeRef, badges, get_badge_sprite, used_badge_classes};
pub use crate::newgrf_badge_config::{
    get_badge_class_config_item, move_badge_class_after, move_badge_class_before,
    reset_badge_class_configuration, toggle_badge_class_filter, toggle_badge_class_icon,
};
pub use crate::newgrf_badge_gui::{
    BadgeFilters, GUIBadgeClass, GUIBadgeClasses, get_badge_maximal_dimension,
};
pub use crate::newgrf_commons::error_unknown_callback_result;
pub use crate::newgrf_config::get_grf_config_name;
pub use crate::newgrf_engine::VEHICLEINFO_FULL_VEHICLE_WIDTH;
pub use crate::newgrf_specs::BadgeSpan;
pub use crate::newgrf_spritegroup::RegisterSpan;
pub use crate::newgrf_text::text_stack::get_grf_string_with_text_stack;
pub use crate::newgrf_vehicle::{get_vehicle_callback, vehicle_resolver};
pub use crate::order_func::{MAX_SERVINT_DAYS, get_service_interval_clamped};
pub use crate::palette::get_colour_gradient;
pub use crate::palette_func::{ColourShade, PC_BLACK, PC_DARK_RED};
pub use crate::querystring_gui::QueryString;
pub use crate::rail::{
    get_company_rail_types, get_rail_type_info, get_rail_types, rail_build_cost,
};
pub use crate::rev::openttd_revision;
pub use crate::road::availability::{
    add_date_introduced_road_types, get_company_road_types, get_mask_for_road_tram_type,
    get_road_types,
};
pub use crate::road::{get_road_type_info, road_build_cost};
pub use crate::session::game_mode;
pub use crate::settings_gui::{UpDownButtons, draw_up_down_buttons};
pub use crate::settings_type::{ScrollWheelScrollingSetting, settings_client, settings_game};
pub use crate::signs_cmd::{CmdMoveSign, CmdRenameSign, company_can_edit_sign};
pub use crate::sortlist_type::GUIList;
pub use crate::sound::snd_click_beep;
pub use crate::sprites::{
    PAL_NONE, PALETTE_ALL_BLACK, PALETTE_CRASH, SPR_CIRCLE_FOLDED, SPR_CIRCLE_UNFOLDED,
    SPR_COMPANY_ICON, SPR_CURSOR_SIGN, SPR_GOTO_LOCATION, SPR_GROUP_REPLACE_ACTIVE, SPR_IMG_ZOOMIN,
    SPR_IMG_ZOOMOUT, SPR_ROTOR_STOPPED,
};
pub use crate::std_sort::sort as std_sort;
pub use crate::string_func::{is_whitespace, str_natural_compare};
pub use crate::string_services::append as append_to_native_string;
pub use crate::stringfilter_type::StringFilter;
pub use crate::strings::{append_get_string, append_list_separator, get_param_max_value};
pub use crate::strings_func::{get_encoded_string, get_string, pack_velocity};
pub use crate::textbuf_type::{HandleKeyPressResult, Textbuf, clipboard_for};
pub use crate::tilehighlight_type::HighLightStyle;
pub use crate::timer_game_calendar::{
    CalendarDate, CalendarTime, convert_date_to_ymd, date_to_year,
};
pub use crate::timer_game_common::{calendar_date, economy_date};
pub use crate::timer_game_economy::{EconomyTime, date_at_start_of_year, using_wallclock_units};
pub use crate::timer_window::IntervalTimer;
pub use crate::train::freight_wagon_mult;
pub use crate::transparency::is_displayed;
pub use crate::type_availability::services as type_availability;
pub use crate::vehicle::palette::{get_engine_palette, get_vehicle_palette};
pub use crate::vehicle::{EngineRef, VehicleRef};
pub use crate::vehicle_base::{GroundCacheRef, VehState, VehicleSpriteSeq};
pub use crate::vehicle_gui::{VehicleInvalidateWindowData, get_cargo_subtype_text};
pub use crate::vehicle_transactions::CmdChangeServiceInt;
pub use crate::vehicle_type::{AccelerationModel, EngineImageType, VehicleID, VehicleType};
pub use crate::viewport::ViewportFocus;
pub use crate::viewport::movement::{
    get_tile_below_cursor, handle_zoom_message, scroll_main_window_to_tile,
};
pub use crate::viewport::placing::{handle_place_push_button, tile_virt_xy};
pub use crate::viewport_func::{do_zoom_in_out_window, zoom_in_or_out_to_cursor_window};
pub use crate::viewport_type::{ViewportRef, ZoomStateChange};
pub use crate::widget::{
    get_scaled_sprite_size, get_vertical_dimension, make_nwidgets, setting_button_size,
};
pub use crate::widget_type::stacked_zero_size_planes::SZSP_NONE;
pub use crate::widget_type::{
    ArrowWidgetValues, AspectFlag, AspectFlags, NWidContainerFlag, NWidContainerFlags,
    NWidgetDisplayFlag, NWidgetPart, ScrollbarRef, ScrollbarStepping, WidgetRef, WidgetType,
};
pub use crate::window::desc::{
    RustWindowDesc, WindowDefaultFlag, WindowDefaultFlags, WindowDescRef, WindowPosition,
};
pub use crate::window::handler::WindowHandler;
pub use crate::window::installed::{RustWindows, install};
pub use crate::window::placing::{get_main_view_bottom, get_main_view_top, resize_window};
pub use crate::window::rust_window::{WindowCell, allocate_window_desc_front, new_window};
pub use crate::window::{edit_box_gained_focus, edit_box_lost_focus, focused_window};
pub use crate::window_func::{
    close_window_by_class, close_window_by_id, find_window_by_id, get_main_window, set_window_dirty,
};
pub use crate::window_gui::{
    FrameFlag, FrameFlags, TooltipCloseCondition, WidgetDimensions, WidgetSize, WindowFlag,
    WindowRecord, WindowRef, draw_frame_rect, gui_show_tooltips, widget_dimensions,
};
pub use crate::window_openers::{
    draw_badge_column, draw_badge_name_list, get_vehicle_image_cell_size,
};
pub use crate::window_type::{
    EventState, INVALID_WIDGET, WN_QUERY_STRING_SIGN, WidgetID, WindowClass, WindowNumber,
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
    dropdown_type::{
        DropDownListItemRecord, Services as DropDownItemServices, openttd_rust_drop_down_item_bind,
    },
    gfx_func::screen::set_left_button_clicked,
    window::list::delete_closed_windows,
    window::rust_window::testing::install_windows,
};
#[cfg(any(test, feature = "test-kit"))]
pub use crate::{
    engine_capabilities::fixture::{Train, install_trains},
    services_assert::bind_test_services,
    session::set_game_mode,
    signs_base::fixture::TestSigns,
    test_tables::SHARED,
    transparency::set_display_opt,
};
