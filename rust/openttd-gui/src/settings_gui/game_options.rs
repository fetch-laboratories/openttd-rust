/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Game options window (`GameOptionsWindow` and `NWidgetSocialPlugins` in `settings_gui.cpp`).

use super::custom_currency::show_cust_currency;
use super::show_base_set_textfile_window;
use crate::dropdown::{DropDownButton, show_drop_down_list, show_drop_down_list_at};
use crate::error_gui::show_error_message;
use crate::misc_gui::{show_query, show_query_string};
use crate::network_content_gui::show_network_content_list_window;
use crate::network_gui::show_survey_result_textfile_window;
use crate::newgrf_gui::GrfConfigRef;
use crate::newgrf_gui::parameters::open_grf_parameter_window;
use crate::rail_gui::pip;
use crate::settingentry_gui::{
    BaseSettingEntry, DrawParams, RestrictionMode, SettingEntry, SettingEntryFlag,
    SettingEntryFlags, SettingFilter, get_settings_tree, line_height, resolve_object,
    set_circle_size, set_line_height, value_param_data,
};
use openttd_core::bitmath_func::has_bit64;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::company_type::CompanyID;
#[cfg(any(windows, feature = "freetype"))]
use openttd_kernels::gfx_type::FontSizes;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    BaseSet, BaseSetKind, ContentType, Currencies, CustomWidgetClass, DropDownList,
    DropDownOptions, ErrorMessageData, GameSettings, GameState, MAX_INTERFACE_SCALE,
    MIN_INTERFACE_SCALE, NETWORK_SURVEY_DETAILS_LINK, NWidContainerFlag, NWidContainerFlags,
    NWidgetClass, NWidgetPart, ParticipateSurvey, Point, QueryCallback, QueryCallbackProc,
    QueryString, QueryStringFlag, QueryStringFlags, Rect, ResizeWidgetValues, RustWindowDesc,
    SPR_CIRCLE_FOLDED, SPR_CIRCLE_UNFOLDED, SPR_IMG_MUSIC, SettingFlag, SettingType, Slider,
    SocialIntegrationPlugin, SocialPluginState, TextStyle, TextfileType, WarningLevel,
    WidgetDimensions, WidgetID, WidgetRef, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber, WindowNumberEnum, WindowPosition,
    WindowRecord, WindowRef, adjust_gui_zoom, base_set, ceil_div, change_autosave_frequency,
    change_music_set, change_res_in_game, change_sound_set, check_blitter,
    check_for_missing_glyphs, clamp_to_i32, clear_all_cached_names, click_slider_widget,
    close_window_by_class, close_window_by_id, ctrl_pressed, currency_spec, current_language,
    current_language_isocode, current_text_dir, draw_slider_widget, draw_string,
    draw_string_multi_line, draw_string_multi_line_with_clipping, fill_draw_pixel_info, fullscreen,
    game_mode, get_currency, get_encoded_string, get_game_settings, get_height,
    get_index_of_used_set, get_info_string, get_list_of_monitor_refresh_rates,
    get_mask_of_allowed_currencies, get_num_sets, get_social_plugins, get_sprite_size, get_string,
    get_string_bounding_box, get_string_height, get_string_line_count, gui_scale, gui_scale_cfg,
    gui_zoom, is_reasonably_finished, is_released_version, languages, left_button_down,
    make_custom_widget, make_drop_down_list_divider_item, make_drop_down_list_string_item,
    make_nwidgets, maxdim, music_driver, network_available, new_window, open_browser,
    parse_signed_integer_clamped_i64, re_init_all_windows, read_language_pack, resolution_at,
    resolution_count, screen_size, set_effect_volume, set_graphics_set_by_index, set_gui_scale_cfg,
    set_int_setting_value, set_left_button_clicked, set_switch_mode, set_video_hw_accel,
    set_video_vsync, set_window_classes_dirty, setting_button_size, settings_client,
    settings_newgame, setup_widget_dimensions, show_music_window,
    snd_click_beep, toggle_full_screen, toggle_vsync,
    update_all_virt_coords, used_base_set, used_graphics_set_extra_config,
    used_graphics_set_is_configurable, video_hw_accel, video_vsync, widget_dimensions,
    with_cur_dpi,
};
#[cfg(any(windows, feature = "freetype"))]
use openttd_kernels::gui_api::{
    clear_font_caches, global_aa, load_font_caches, mark_whole_screen_dirty, prefer_sprite,
    set_global_aa, set_prefer_sprite,
};
use openttd_kernels::openttd::{GameMode, SwitchMode};
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{EncodedString, StringID, StringParameterData};
use openttd_kernels::table::strings::{
    LANGUAGE_TOTAL_STRINGS, STR_BASESET_STATUS, STR_CONFIG_SETTING_CATEGORY_HIDES,
    STR_CONFIG_SETTING_COLLAPSE_ALL, STR_CONFIG_SETTING_DEFAULT_VALUE,
    STR_CONFIG_SETTING_EXPAND_ALL, STR_CONFIG_SETTING_FILTER_TITLE, STR_CONFIG_SETTING_OFF,
    STR_CONFIG_SETTING_ON, STR_CONFIG_SETTING_QUERY_CAPTION, STR_CONFIG_SETTING_RESET_ALL,
    STR_CONFIG_SETTING_RESET_ALL_CONFIRMATION_DIALOG_CAPTION,
    STR_CONFIG_SETTING_RESET_ALL_CONFIRMATION_DIALOG_TEXT, STR_CONFIG_SETTING_RESTRICT_ADVANCED,
    STR_CONFIG_SETTING_RESTRICT_ALL, STR_CONFIG_SETTING_RESTRICT_BASIC,
    STR_CONFIG_SETTING_RESTRICT_CATEGORY, STR_CONFIG_SETTING_RESTRICT_CHANGED_AGAINST_DEFAULT,
    STR_CONFIG_SETTING_RESTRICT_CHANGED_AGAINST_NEW, STR_CONFIG_SETTING_RESTRICT_DROPDOWN_HELPTEXT,
    STR_CONFIG_SETTING_RESTRICT_TYPE, STR_CONFIG_SETTING_TYPE, STR_CONFIG_SETTING_TYPE_CLIENT,
    STR_CONFIG_SETTING_TYPE_COMPANY_INGAME, STR_CONFIG_SETTING_TYPE_COMPANY_MENU,
    STR_CONFIG_SETTING_TYPE_DROPDOWN_ALL, STR_CONFIG_SETTING_TYPE_DROPDOWN_CLIENT,
    STR_CONFIG_SETTING_TYPE_DROPDOWN_COMPANY_INGAME, STR_CONFIG_SETTING_TYPE_DROPDOWN_COMPANY_MENU,
    STR_CONFIG_SETTING_TYPE_DROPDOWN_GAME_INGAME, STR_CONFIG_SETTING_TYPE_DROPDOWN_GAME_MENU,
    STR_CONFIG_SETTING_TYPE_DROPDOWN_HELPTEXT, STR_CONFIG_SETTING_TYPE_GAME_INGAME,
    STR_CONFIG_SETTING_TYPE_GAME_MENU, STR_CONFIG_SETTINGS_NONE, STR_CONTENT_OPEN_URL,
    STR_CONTENT_OPEN_URL_TOOLTIP, STR_CONTENT_TYPE_BASE_GRAPHICS, STR_CONTENT_TYPE_BASE_MUSIC,
    STR_CONTENT_TYPE_BASE_SOUNDS, STR_EMPTY, STR_ERROR_FULLSCREEN_FAILED,
    STR_ERROR_RESOLUTION_LIST_FAILED, STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_EVERY_10_MINUTES,
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_EVERY_30_MINUTES,
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_EVERY_60_MINUTES,
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_EVERY_120_MINUTES, STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_OFF,
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_TOOLTIP, STR_GAME_OPTIONS_AUTOSAVE_FRAME,
    STR_GAME_OPTIONS_BASE_GRF, STR_GAME_OPTIONS_BASE_GRF_DESCRIPTION_TOOLTIP,
    STR_GAME_OPTIONS_BASE_GRF_TOOLTIP, STR_GAME_OPTIONS_BASE_MUSIC,
    STR_GAME_OPTIONS_BASE_MUSIC_DESCRIPTION_TOOLTIP, STR_GAME_OPTIONS_BASE_MUSIC_TOOLTIP,
    STR_GAME_OPTIONS_BASE_SFX, STR_GAME_OPTIONS_BASE_SFX_DESCRIPTION_TOOLTIP,
    STR_GAME_OPTIONS_BASE_SFX_TOOLTIP, STR_GAME_OPTIONS_CAPTION, STR_GAME_OPTIONS_CURRENCY_CODE,
    STR_GAME_OPTIONS_CURRENCY_CUSTOM, STR_GAME_OPTIONS_CURRENCY_UNITS_DROPDOWN_TOOLTIP,
    STR_GAME_OPTIONS_CURRENCY_UNITS_FRAME, STR_GAME_OPTIONS_DISPLAY, STR_GAME_OPTIONS_FULLSCREEN,
    STR_GAME_OPTIONS_FULLSCREEN_TOOLTIP, STR_GAME_OPTIONS_GUI_FONT_AA,
    STR_GAME_OPTIONS_GUI_FONT_SPRITE, STR_GAME_OPTIONS_GUI_SCALE_AUTO,
    STR_GAME_OPTIONS_GUI_SCALE_AUTO_TOOLTIP, STR_GAME_OPTIONS_GUI_SCALE_BEVELS,
    STR_GAME_OPTIONS_GUI_SCALE_BEVELS_TOOLTIP, STR_GAME_OPTIONS_GUI_SCALE_FRAME,
    STR_GAME_OPTIONS_GUI_SCALE_MARK, STR_GAME_OPTIONS_GUI_SCALE_TOOLTIP,
    STR_GAME_OPTIONS_INTERFACE, STR_GAME_OPTIONS_LANGUAGE, STR_GAME_OPTIONS_LANGUAGE_PERCENTAGE,
    STR_GAME_OPTIONS_LANGUAGE_TOOLTIP, STR_GAME_OPTIONS_MUSIC_VOLUME,
    STR_GAME_OPTIONS_ONLINE_CONTENT, STR_GAME_OPTIONS_ONLINE_CONTENT_TOOLTIP,
    STR_GAME_OPTIONS_PARTICIPATE_SURVEY, STR_GAME_OPTIONS_PARTICIPATE_SURVEY_FRAME,
    STR_GAME_OPTIONS_PARTICIPATE_SURVEY_LINK, STR_GAME_OPTIONS_PARTICIPATE_SURVEY_LINK_TOOLTIP,
    STR_GAME_OPTIONS_PARTICIPATE_SURVEY_PREVIEW,
    STR_GAME_OPTIONS_PARTICIPATE_SURVEY_PREVIEW_TOOLTIP,
    STR_GAME_OPTIONS_PARTICIPATE_SURVEY_TOOLTIP, STR_GAME_OPTIONS_REFRESH_RATE,
    STR_GAME_OPTIONS_REFRESH_RATE_ITEM, STR_GAME_OPTIONS_REFRESH_RATE_TOOLTIP,
    STR_GAME_OPTIONS_REFRESH_RATE_WARNING, STR_GAME_OPTIONS_RESOLUTION,
    STR_GAME_OPTIONS_RESOLUTION_ITEM, STR_GAME_OPTIONS_RESOLUTION_OTHER,
    STR_GAME_OPTIONS_RESOLUTION_TOOLTIP, STR_GAME_OPTIONS_SETTING, STR_GAME_OPTIONS_SFX_VOLUME,
    STR_GAME_OPTIONS_SOCIAL_PLUGIN_PLATFORM, STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE,
    STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_DUPLICATE, STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_FAILED,
    STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_INVALID_SIGNATURE,
    STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_PLATFORM_NOT_RUNNING,
    STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_RUNNING, STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_UNLOADED,
    STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_UNSUPPORTED_API, STR_GAME_OPTIONS_SOCIAL_PLUGIN_TITLE,
    STR_GAME_OPTIONS_SOCIAL_PLUGINS_NONE, STR_GAME_OPTIONS_TAB_ADVANCED,
    STR_GAME_OPTIONS_TAB_ADVANCED_TOOLTIP, STR_GAME_OPTIONS_TAB_GENERAL,
    STR_GAME_OPTIONS_TAB_GENERAL_TOOLTIP, STR_GAME_OPTIONS_TAB_GRAPHICS,
    STR_GAME_OPTIONS_TAB_GRAPHICS_TOOLTIP, STR_GAME_OPTIONS_TAB_SOCIAL,
    STR_GAME_OPTIONS_TAB_SOCIAL_TOOLTIP, STR_GAME_OPTIONS_TAB_SOUND,
    STR_GAME_OPTIONS_TAB_SOUND_TOOLTIP, STR_GAME_OPTIONS_VIDEO_ACCELERATION,
    STR_GAME_OPTIONS_VIDEO_ACCELERATION_RESTART, STR_GAME_OPTIONS_VIDEO_ACCELERATION_TOOLTIP,
    STR_GAME_OPTIONS_VIDEO_DRIVER_INFO, STR_GAME_OPTIONS_VIDEO_VSYNC,
    STR_GAME_OPTIONS_VIDEO_VSYNC_TOOLTIP, STR_GAME_OPTIONS_VOLUME, STR_GAME_OPTIONS_VOLUME_MARK,
    STR_JUST_INT, STR_JUST_RAW_STRING, STR_JUST_STRING1, STR_LIST_FILTER_OSKTITLE,
    STR_LIST_FILTER_TOOLTIP, STR_MUSIC_TOOLTIP_DRAG_SLIDERS_TO_SET_MUSIC,
    STR_NEWGRF_SETTINGS_SET_PARAMETERS, STR_NULL, STR_TEXTFILE_VIEW_CHANGELOG,
    STR_TEXTFILE_VIEW_CHANGELOG_TOOLTIP, STR_TEXTFILE_VIEW_LICENCE,
    STR_TEXTFILE_VIEW_LICENCE_TOOLTIP, STR_TEXTFILE_VIEW_README, STR_TEXTFILE_VIEW_README_TOOLTIP,
    STR_TOOLBAR_TOOLTIP_SHOW_SOUND_MUSIC_WINDOW, STR_TOOLTIP_RESIZE,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
#[cfg(any(windows, feature = "freetype", test))]
use openttd_kernels::table::strings::{
    STR_GAME_OPTIONS_GUI_FONT_AA_TOOLTIP, STR_GAME_OPTIONS_GUI_FONT_SPRITE_TOOLTIP,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_function, nwidget_id,
    set_alignment, set_alternate_colour_tip, set_fill, set_minimal_text_lines, set_padding_rect,
    set_pip, set_pip_ratio, set_resize, set_resize_widget_type_tip, set_scrollbar, set_sprite_tip,
    set_string_tip, set_text_style, set_tool_tip, set_toolbar_minimal_size,
};
use openttd_kernels::widgets::{
    WID_GO_AUTOSAVE_DROPDOWN, WID_GO_BASE_GRF_CONTENT_DOWNLOAD, WID_GO_BASE_GRF_DESCRIPTION,
    WID_GO_BASE_GRF_DROPDOWN, WID_GO_BASE_GRF_OPEN_URL, WID_GO_BASE_GRF_PARAMETERS,
    WID_GO_BASE_GRF_TEXTFILE, WID_GO_BASE_MUSIC_CONTENT_DOWNLOAD, WID_GO_BASE_MUSIC_DESCRIPTION,
    WID_GO_BASE_MUSIC_DROPDOWN, WID_GO_BASE_MUSIC_JUKEBOX, WID_GO_BASE_MUSIC_OPEN_URL,
    WID_GO_BASE_MUSIC_TEXTFILE, WID_GO_BASE_MUSIC_VOLUME, WID_GO_BASE_SFX_CONTENT_DOWNLOAD,
    WID_GO_BASE_SFX_DESCRIPTION, WID_GO_BASE_SFX_DROPDOWN, WID_GO_BASE_SFX_OPEN_URL,
    WID_GO_BASE_SFX_TEXTFILE, WID_GO_BASE_SFX_VOLUME, WID_GO_COLLAPSE_ALL,
    WID_GO_CURRENCY_DROPDOWN, WID_GO_EXPAND_ALL, WID_GO_FILTER, WID_GO_FULLSCREEN_BUTTON,
    WID_GO_FULLSCREEN_TEXT, WID_GO_GUI_FONT_AA, WID_GO_GUI_FONT_AA_TEXT, WID_GO_GUI_FONT_SPRITE,
    WID_GO_GUI_FONT_SPRITE_TEXT, WID_GO_GUI_SCALE, WID_GO_GUI_SCALE_AUTO,
    WID_GO_GUI_SCALE_AUTO_TEXT, WID_GO_GUI_SCALE_BEVEL_BUTTON, WID_GO_GUI_SCALE_BEVEL_TEXT,
    WID_GO_HELP_TEXT, WID_GO_HELP_TEXT_SCROLL, WID_GO_LANG_DROPDOWN, WID_GO_OPTIONSPANEL,
    WID_GO_REFRESH_RATE_DROPDOWN, WID_GO_RESET_ALL, WID_GO_RESOLUTION_DROPDOWN,
    WID_GO_RESTRICT_CATEGORY, WID_GO_RESTRICT_DROPDOWN, WID_GO_RESTRICT_TYPE, WID_GO_SCROLLBAR,
    WID_GO_SETTING_DROPDOWN, WID_GO_SETTING_PROPERTIES, WID_GO_SOCIAL_PLUGIN_PLATFORM,
    WID_GO_SOCIAL_PLUGIN_STATE, WID_GO_SOCIAL_PLUGIN_TITLE, WID_GO_SOCIAL_PLUGINS,
    WID_GO_SURVEY_LINK_BUTTON, WID_GO_SURVEY_PARTICIPATE_BUTTON, WID_GO_SURVEY_PARTICIPATE_TEXT,
    WID_GO_SURVEY_PREVIEW_BUTTON, WID_GO_SURVEY_SEL, WID_GO_TAB_ADVANCED, WID_GO_TAB_GENERAL,
    WID_GO_TAB_GRAPHICS, WID_GO_TAB_SELECTION, WID_GO_TAB_SOCIAL, WID_GO_TAB_SOUND,
    WID_GO_TEXT_MUSIC_VOLUME, WID_GO_TEXT_SFX_VOLUME, WID_GO_TYPE_DROPDOWN,
    WID_GO_VIDEO_ACCEL_BUTTON, WID_GO_VIDEO_ACCEL_TEXT, WID_GO_VIDEO_DRIVER_INFO,
    WID_GO_VIDEO_VSYNC_BUTTON, WID_GO_VIDEO_VSYNC_TEXT,
};
use std::cell::Cell;
use std::collections::BTreeSet;
use std::ffi::CStr;

/// `_autosave_dropdown`.
const AUTOSAVE_DROPDOWN: [StringID; 5] = [
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_OFF,
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_EVERY_10_MINUTES,
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_EVERY_30_MINUTES,
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_EVERY_60_MINUTES,
    STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_EVERY_120_MINUTES,
];

/// Available settings for autosave intervals (`_autosave_dropdown_to_minutes`).
const AUTOSAVE_DROPDOWN_TO_MINUTES: [u32; 5] = [
    0, // never
    10, 30, 60, 120,
];

/// `_game_settings_restrict_dropdown`.
const GAME_SETTINGS_RESTRICT_DROPDOWN: [StringID;
    RestrictionMode::RM_END.to_underlying() as usize] = [
    STR_CONFIG_SETTING_RESTRICT_BASIC,                   // RM_BASIC
    STR_CONFIG_SETTING_RESTRICT_ADVANCED,                // RM_ADVANCED
    STR_CONFIG_SETTING_RESTRICT_ALL,                     // RM_ALL
    STR_CONFIG_SETTING_RESTRICT_CHANGED_AGAINST_DEFAULT, // RM_CHANGED_AGAINST_DEFAULT
    STR_CONFIG_SETTING_RESTRICT_CHANGED_AGAINST_NEW,     // RM_CHANGED_AGAINST_NEW
];

/// Default refresh rates before adding config and monitor rates (`_refresh_rates`).
const INITIAL_REFRESH_RATES: [i32; 8] = [30, 60, 75, 90, 100, 120, 144, 240];

/// `_refresh_rates`: sorted set of refresh rates shown in the GUI.
static REFRESH_RATES: GameState<Option<BTreeSet<i32>>> = GameState::new(None);
/// `GameOptionsWindow::previous_gui_scale`: previous GUI scale.
static PREVIOUS_GUI_SCALE: GameState<i32> = GameState::new(0);
/// `GameOptionsWindow::active_tab`.
static ACTIVE_TAB: GameState<WidgetID> = GameState::new(WID_GO_TAB_GENERAL);

/// Show marks at 25% increments (`SCALE_NMARKS`).
const SCALE_NMARKS: i32 = (MAX_INTERFACE_SCALE - MIN_INTERFACE_SCALE) / 25 + 1;
/// Show 5 values and 4 empty marks (`VOLUME_NMARKS`).
const VOLUME_NMARKS: i32 = 9;

/// Colour for background of game options (`GAME_OPTIONS_BACKGROUND`).
const GAME_OPTIONS_BACKGROUND: Colours = Colours::COLOUR_MAUVE;
/// Colour for buttons of game options (`GAME_OPTIONS_BUTTON`).
const GAME_OPTIONS_BUTTON: Colours = Colours::COLOUR_YELLOW;
/// Colour for frame text of game options (`GAME_OPTIONS_FRAME`).
const GAME_OPTIONS_FRAME: TextColour = TextColour::TC_ORANGE;
/// Colour for label text of game options (`GAME_OPTIONS_LABEL`).
const GAME_OPTIONS_LABEL: TextColour = TextColour::TC_LIGHT_BLUE;
/// Colour for selected text of game options (`GAME_OPTIONS_SELECTED`).
const GAME_OPTIONS_SELECTED: TextColour = TextColour::TC_WHITE;

/// Number of description lines shown in the help box (`GameOptionsWindow::NUM_DESCRIPTION_LINES`).
const NUM_DESCRIPTION_LINES: u32 = 5;

/// `NWidget::SetMinimalTextLines(1, 12 + WidgetDimensions::unscaled.vsep_normal, FS_SMALL)`.
const SLIDER_SPACING: u8 = 12 + pip(WidgetDimensions::UNSCALED.vsep_normal);

/// An integer as a parameter of a string.
fn int_param(value: i64) -> StringParameterData<'static> {
    StringParameterData::Integer(value.cast_unsigned())
}

/// A `StringID` as a parameter of a string.
fn str_param(id: StringID) -> StringParameterData<'static> {
    StringParameterData::Integer(id.base().into())
}

/// Convert a NUL-terminated fixed-size header byte array into its byte slice.
fn header_bytes(field: &[u8]) -> &[u8] {
    CStr::from_bytes_until_nul(field).map_or(field, CStr::to_bytes)
}

/// Access `_refresh_rates`, initializing with [`INITIAL_REFRESH_RATES`] on first use.
#[expect(unsafe_code, reason = "borrows the serialized refresh-rate set")]
fn with_refresh_rates<R>(body: impl FnOnce(&mut BTreeSet<i32>) -> R) -> R {
    // SAFETY: The contract of `GameState`; `body` makes no reentrant call.
    let slot = unsafe { &mut *REFRESH_RATES.get() };
    let rates = slot.get_or_insert_with(|| INITIAL_REFRESH_RATES.into_iter().collect());
    body(rates)
}

/// Read `GameOptionsWindow::previous_gui_scale`.
#[expect(unsafe_code, reason = "one load of the serialized static")]
fn previous_gui_scale() -> i32 {
    // SAFETY: The contract of `GameState`; one load.
    unsafe { PREVIOUS_GUI_SCALE.get().read() }
}

/// Store `GameOptionsWindow::previous_gui_scale`.
#[expect(unsafe_code, reason = "one store of the serialized static")]
fn set_previous_gui_scale(value: i32) {
    // SAFETY: The contract of `GameState`; one store.
    unsafe { PREVIOUS_GUI_SCALE.get().write(value) };
}

/// Read `GameOptionsWindow::active_tab`.
#[expect(unsafe_code, reason = "one load of the serialized static")]
fn active_tab() -> WidgetID {
    // SAFETY: The contract of `GameState`; one load.
    unsafe { ACTIVE_TAB.get().read() }
}

/// Store `GameOptionsWindow::active_tab`.
#[expect(unsafe_code, reason = "one store of the serialized static")]
fn set_active_tab(value: WidgetID) {
    // SAFETY: The contract of `GameState`; one store.
    unsafe { ACTIVE_TAB.get().write(value) };
}

/// `GetCurrentResolutionIndex`: get index of the current screen resolution if it is a known
/// resolution, `resolutions.len()` otherwise.
fn get_current_resolution_index() -> usize {
    let (w, h) = screen_size();
    let count = resolution_count();
    for i in 0..count {
        if let Some(r) = resolution_at(i)
            && r.width == w.cast_unsigned()
            && r.height == h.cast_unsigned()
        {
            return i;
        }
    }
    count
}

/// `GetListLabel`: get string to use when listing this set in the settings window. If there are no
/// invalid files, then this is just the set name, otherwise a string is formatted including the
/// number of invalid files.
fn get_list_label(baseset: &BaseSet) -> Vec<u8> {
    let invalid = baseset.get_num_invalid();
    if invalid == 0 {
        get_string(
            STR_JUST_RAW_STRING,
            [StringParameterData::String(baseset.name())],
        )
    } else {
        get_string(
            STR_BASESET_STATUS,
            [
                StringParameterData::String(baseset.name()),
                int_param(i64::from(invalid)),
            ],
        )
    }
}

/// `BuildSetDropDownList`: build the drop-down list of base sets for `kind` and return its
/// currently selected index.
fn build_set_drop_down_list(kind: BaseSetKind) -> (DropDownList, i32) {
    let n = get_num_sets(kind);
    let selected = get_index_of_used_set(kind);
    let mut list = DropDownList::new();
    for i in 0..n {
        list.push(make_drop_down_list_string_item(
            get_list_label(base_set(kind, i)),
            i,
            false,
            false,
        ));
    }
    (list, selected)
}

/// Build and show the `BaseMusic` set drop-down list under `widget` of `w`.
///
/// The pinned GCC build of `MusicTrackSelectionWindow::OnClick` (`src/music_gui.cpp`) evaluates
/// `selected` (`0`) before `BuildSetDropDownList<BaseMusic>(&selected)` writes to it, so the
/// drop-down always opens with item `0` selected (ADR 0002).
fn show_music_set_drop_down_list(w: WindowRef, widget: WidgetID) {
    let (list, _selected) = build_set_drop_down_list(BaseSetKind::MUSIC);
    show_drop_down_list(w, list, 0, widget, 0, DropDownOptions::EMPTY);
}

/// [`show_music_set_drop_down_list`] for `music_gui.cpp` (#1510 PR 2).
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_music_set_drop_down_list(
    w: *mut WindowRecord,
    widget: WidgetID,
) {
    show_music_set_drop_down_list(WindowRef::new(w), widget);
}

/// `AddCustomRefreshRates`: add the refresh rate from the config and the refresh rates from all
/// the monitors to our list of refresh rates shown in the GUI.
fn add_custom_refresh_rates() {
    let configured = settings_client().gui.refresh_rate.get();
    let monitor_rates = get_list_of_monitor_refresh_rates();
    with_refresh_rates(|rates| {
        // Add the refresh rate as selected in the config.
        rates.insert(i32::from(configured));

        // Add all the refresh rates of all monitors connected to the machine.
        rates.extend(monitor_rates);
    });
}

/// `ScaleMarkFunc`: mark labels for the interface scale slider.
fn scale_mark_func(_nmarks: i32, _mark: i32, value: i32) -> Vec<u8> {
    // Label only every 100% mark.
    if value % 100 != 0 {
        return Vec::new();
    }

    get_string(
        STR_GAME_OPTIONS_GUI_SCALE_MARK,
        [int_param(i64::from(value / 100)), int_param(0)],
    )
}

/// `VolumeMarkFunc`: mark labels for the volume sliders.
fn volume_mark_func(_nmarks: i32, mark: i32, value: i32) -> Vec<u8> {
    // Label only every other mark.
    if mark % 2 != 0 {
        return Vec::new();
    }

    // 0-127 does not map nicely to 0-100. Dividing first gives us nice round numbers.
    get_string(
        STR_GAME_OPTIONS_VOLUME_MARK,
        [int_param(i64::from((value / 31) * 25))],
    )
}

/// Show an error or info popup message with no detailed/extra text or company face.
fn show_simple_error(string: StringID, wl: WarningLevel) {
    show_error_message(
        wl,
        ErrorMessageData {
            is_critical: false,
            summary_msg: get_encoded_string(string, &[]),
            detailed_msg: EncodedString::default(),
            extra_msg: EncodedString::default(),
            position: Point { x: 0, y: 0 },
            company: CompanyID::Invalid,
        },
    );
}

/// `_nested_social_plugins_widgets`.
#[rustfmt::skip]
const NESTED_SOCIAL_PLUGINS_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND, WID_GO_SOCIAL_PLUGIN_TITLE), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_GAME_OPTIONS_SOCIAL_PLUGIN_PLATFORM, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_SOCIAL_PLUGIN_PLATFORM), set_alignment(StringAlignment::SA_RIGHT),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_SOCIAL_PLUGIN_STATE), set_alignment(StringAlignment::SA_RIGHT),
            end_container(),
        end_container(),
    end_container(),
];

/// `_nested_social_plugins_none_widgets`.
#[rustfmt::skip]
const NESTED_SOCIAL_PLUGINS_NONE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_GAME_OPTIONS_SOCIAL_PLUGINS_NONE, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
    end_container(),
];

/// Which string field of a [`SocialIntegrationPlugin`] to read.
#[derive(Clone, Copy)]
enum PluginField {
    Basepath,
    SocialPlatform,
    Name,
    Version,
}

/// State of `NWidgetSocialPlugins`, held by [`GameOptionsWindow`] and updated by the custom widget
/// during `SetupSmallestSize` and `Draw`.
struct SocialPluginsState {
    current_index: Cell<i32>,
    plugins: Vec<*mut SocialIntegrationPlugin>,
}

impl SocialPluginsState {
    /// Snapshot the loaded plugin addresses, which live until shutdown.
    fn new() -> Self {
        Self {
            current_index: Cell::new(-1),
            plugins: get_social_plugins().collect(),
        }
    }

    /// Copy one text field from a live plugin record.
    #[expect(unsafe_code, reason = "copies a text from a live social plugin")]
    fn copy_field(plugin: *mut SocialIntegrationPlugin, field: PluginField) -> Vec<u8> {
        // SAFETY: `social_integration.rs` contract: every plugin lives until shutdown and its
        // fields are immutable while the window runs.
        let plugin = unsafe { &*plugin };
        let bytes = match field {
            PluginField::Basepath => plugin.basepath.as_slice(),
            PluginField::SocialPlatform => plugin.social_platform.as_slice(),
            PluginField::Name => plugin.name.as_slice(),
            PluginField::Version => plugin.version.as_slice(),
        };
        bytes.to_vec()
    }

    /// Read the `state` field of a live plugin record.
    #[expect(unsafe_code, reason = "reads the state of a live social plugin")]
    fn plugin_state(plugin: *mut SocialIntegrationPlugin) -> SocialPluginState {
        // SAFETY: As in `copy_field`.
        unsafe { (*plugin).state }
    }

    /// `GetWidestPlugin`: find of all the plugins the one where `field` is the widest (in pixels).
    fn get_widest_plugin(&self, field: PluginField) -> Vec<u8> {
        let mut longest = Self::copy_field(self.plugins[0], field);
        let mut longest_length = 0_u32;

        for &plugin in &self.plugins {
            let text = Self::copy_field(plugin, field);
            let length = get_string_bounding_box(&text, FontSize::FS_NORMAL).width;
            if length > longest_length {
                longest_length = length;
                longest = text;
            }
        }

        longest
    }

    /// `NWidgetSocialPlugins::GetWidgetString`.
    fn get_widget_string(&self, widget: WidgetID) -> Vec<u8> {
        let current_index = self.current_index.get();
        match widget {
            WID_GO_SOCIAL_PLUGIN_TITLE => {
                // For SetupSmallestSize, use the longest string we have.
                if current_index < 0 {
                    let name = self.get_widest_plugin(PluginField::Name);
                    let version = self.get_widest_plugin(PluginField::Version);
                    return get_string(
                        STR_GAME_OPTIONS_SOCIAL_PLUGIN_TITLE,
                        [
                            StringParameterData::String(&name),
                            StringParameterData::String(&version),
                        ],
                    );
                }

                let plugin = self.plugins[current_index.cast_unsigned() as usize];
                let name = Self::copy_field(plugin, PluginField::Name);
                if name.is_empty() {
                    return Self::copy_field(plugin, PluginField::Basepath);
                }

                let version = Self::copy_field(plugin, PluginField::Version);
                get_string(
                    STR_GAME_OPTIONS_SOCIAL_PLUGIN_TITLE,
                    [
                        StringParameterData::String(&name),
                        StringParameterData::String(&version),
                    ],
                )
            }

            WID_GO_SOCIAL_PLUGIN_PLATFORM => {
                // For SetupSmallestSize, use the longest string we have.
                if current_index < 0 {
                    return self.get_widest_plugin(PluginField::SocialPlatform);
                }

                Self::copy_field(
                    self.plugins[current_index.cast_unsigned() as usize],
                    PluginField::SocialPlatform,
                )
            }

            WID_GO_SOCIAL_PLUGIN_STATE => {
                const STATE_TO_STRING: [(SocialPluginState, StringID); 7] = [
                    (
                        SocialPluginState::RUNNING,
                        STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_RUNNING,
                    ),
                    (
                        SocialPluginState::FAILED,
                        STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_FAILED,
                    ),
                    (
                        SocialPluginState::PLATFORM_NOT_RUNNING,
                        STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_PLATFORM_NOT_RUNNING,
                    ),
                    (
                        SocialPluginState::UNLOADED,
                        STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_UNLOADED,
                    ),
                    (
                        SocialPluginState::DUPLICATE,
                        STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_DUPLICATE,
                    ),
                    (
                        SocialPluginState::UNSUPPORTED_API,
                        STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_UNSUPPORTED_API,
                    ),
                    (
                        SocialPluginState::INVALID_SIGNATURE,
                        STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_INVALID_SIGNATURE,
                    ),
                ];

                // For SetupSmallestSize, use the longest string we have.
                if current_index < 0 {
                    let longest_plugin = self.get_widest_plugin(PluginField::SocialPlatform);

                    // Set the longest plugin when looking for the longest status.
                    let mut longest = STR_NULL;
                    let mut longest_length = 0_u32;
                    for (state, string) in STATE_TO_STRING {
                        let _ = state;
                        let formatted =
                            get_string(string, [StringParameterData::String(&longest_plugin)]);
                        let length = get_string_bounding_box(&formatted, FontSize::FS_NORMAL).width;
                        if length > longest_length {
                            longest_length = length;
                            longest = string;
                        }
                    }

                    return get_string(longest, [StringParameterData::String(&longest_plugin)]);
                }

                let plugin = self.plugins[current_index.cast_unsigned() as usize];
                let state = Self::plugin_state(plugin);
                let platform = Self::copy_field(plugin, PluginField::SocialPlatform);

                // Find the string for the state.
                for (known_state, string) in STATE_TO_STRING {
                    if state == known_state {
                        return get_string(string, [StringParameterData::String(&platform)]);
                    }
                }

                // Default string, in case no state matches.
                get_string(
                    STR_GAME_OPTIONS_SOCIAL_PLUGIN_STATE_FAILED,
                    [StringParameterData::String(&platform)],
                )
            }

            _ => not_reached(),
        }
    }
}

/// `NWidgetSocialPlugins`: vertical container widget for the list of social integration plugins.
struct NWidgetSocialPlugins;

impl CustomWidgetClass for NWidgetSocialPlugins {
    fn setup_smallest_size(&self, nwid: WidgetRef, w: WindowRef) {
        w.with_state(|win: &GameOptionsWindow| win.social_plugins.current_index.set(-1));
        nwid.base_setup_smallest_size(w);
    }

    fn draw(&self, nwid: WidgetRef, w: WindowRef) {
        let mut index = 0_i32;
        for child in nwid.children() {
            w.with_state(|win: &GameOptionsWindow| win.social_plugins.current_index.set(index));
            child.draw(w);
            index = index.wrapping_add(1);
        }
    }
}

/// `MakeNWidgetSocialPlugins`: construct nested container widget for managing the list of social
/// plugins.
fn make_nwidget_social_plugins() -> WidgetRef {
    let widget = make_custom_widget(
        NWidgetClass::Vertical,
        WidgetType::NWID_VERTICAL,
        NWidgetSocialPlugins,
    );
    widget.set_index(WID_GO_SOCIAL_PLUGINS);

    let count = get_social_plugins().count();
    if count == 0 {
        widget.add(make_nwidgets(NESTED_SOCIAL_PLUGINS_NONE_WIDGETS, None));
    } else {
        for _ in 0..count {
            widget.add(make_nwidgets(NESTED_SOCIAL_PLUGINS_WIDGETS, None));
        }
    }

    widget.set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0);
    widget
}

/// Warnings about hidden search results (`WarnHiddenResult`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct WarnHiddenResult(u32);
impl WarnHiddenResult {
    /// Nothing was filtering matches away.
    const WHR_NONE: Self = Self(0);
    /// Category setting filtered matches away.
    const WHR_CATEGORY: Self = Self(1);
    /// Type setting filtered matches away.
    const WHR_TYPE: Self = Self(2);
    /// Both category and type settings filtered matches away.
    const WHR_CATEGORY_TYPE: Self = Self(3);
}

/// `ResetAllSettingsConfirmationCallback`: callback function for the reset all settings button.
static RESET_ALL_SETTINGS_CONFIRMATION_CALLBACK: QueryCallback = QueryCallback(|w, confirmed| {
    if confirmed {
        get_settings_tree().reset_all();
        get_settings_tree().fold_all();
        w.invalidate_data(0, true);
    }
});

/// `GameOptionsWindow`.
struct GameOptionsWindow {
    /// Pointer to the game settings being displayed and modified (`settings_ptr` and `opt`).
    settings_ptr: &'static GameSettings,

    /// Setting for which a value-entering window has been opened.
    valuewindow_entry: Cell<Option<&'static SettingEntry>>,
    /// Clicked numeric setting (with a depressed left or right button).
    clicked_entry: Cell<Option<&'static SettingEntry>>,
    /// Last clicked setting.
    last_clicked: Cell<Option<&'static SettingEntry>>,
    /// Setting for which a dropdown window is currently opened.
    valuedropdown_entry: Cell<Option<&'static SettingEntry>>,
    /// True if the dropdown list is currently closing.
    closing_dropdown: Cell<bool>,

    /// Filter for the list.
    filter: WindowCell<SettingFilter>,
    /// Filter editbox.
    filter_editbox: QueryString,
    /// Whether the user expanded/collapsed something manually.
    manually_changed_folding: Cell<bool>,
    /// Whether and how to warn about missing search results.
    warn_missing: Cell<WarnHiddenResult>,
    /// Number of lines used for warning about missing search results.
    warn_lines: Cell<i32>,

    reload: Cell<bool>,
    gui_scale_changed: Cell<bool>,
    gui_scale: Cell<i32>,
    social_plugins: SocialPluginsState,
}

impl GameOptionsWindow {
    /// Open the game options window.
    fn open() {
        new_window(
            &GAME_OPTIONS_DESC,
            |_| {
                add_custom_refresh_rates();

                let mut filter = SettingFilter::new();
                filter.mode = RestrictionMode::from_underlying(
                    settings_client().gui.settings_restriction_mode.get(),
                );
                filter.min_cat = RestrictionMode::RM_ALL;
                filter.r#type = SettingType::ST_ALL;
                filter.type_hides = false;

                get_settings_tree().fold_all(); // Close all sub-pages

                Self {
                    settings_ptr: get_game_settings(),
                    valuewindow_entry: Cell::new(None),
                    clicked_entry: Cell::new(None),
                    last_clicked: Cell::new(None),
                    valuedropdown_entry: Cell::new(None),
                    closing_dropdown: Cell::new(false),
                    filter: WindowCell::new(filter),
                    filter_editbox: QueryString::new(50, u16::MAX.into()),
                    manually_changed_folding: Cell::new(false),
                    warn_missing: Cell::new(WarnHiddenResult::WHR_NONE),
                    warn_lines: Cell::new(0),
                    reload: Cell::new(false),
                    gui_scale_changed: Cell::new(false),
                    gui_scale: Cell::new(0),
                    social_plugins: SocialPluginsState::new(),
                }
            },
            |this, w| {
                w.create_nested_tree();
                w.scrollbar(WID_GO_HELP_TEXT_SCROLL)
                    .set_capacity(NUM_DESCRIPTION_LINES as usize);
                w.finish_init_nested(WindowNumber::from(
                    WindowNumberEnum::WN_GAME_OPTIONS_GAME_OPTIONS,
                ));

                w.set_query_string(WID_GO_FILTER, |win: &Self| &win.filter_editbox);
                this.filter_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);

                this.on_invalidate_data(w, 0, true);

                Self::set_tab(w, active_tab());
            },
        );
    }

    /// `BuildDropDownList`: build the dropdown list for a specific widget and its selected index
    /// (`-1` if none).
    /// Format the label of currency `index` (name alone, or name with ISO code).
    #[expect(
        unsafe_code,
        reason = "borrows the static `_currency_specs` code bytes while formatting"
    )]
    fn format_currency_label(index: u8) -> Vec<u8> {
        let currency = currency_spec(usize::from(index));
        let code = currency.code();
        // SAFETY: `code` borrows the static `_currency_specs` entry while formatting.
        let code_bytes = unsafe { code.bytes() };
        if code_bytes.is_empty() {
            get_string(currency.name(), [])
        } else {
            get_string(
                STR_GAME_OPTIONS_CURRENCY_CODE,
                [
                    str_param(currency.name()),
                    StringParameterData::String(code_bytes),
                ],
            )
        }
    }

    fn build_currency_dropdown(&self) -> (DropDownList, i32) {
        let mut list = DropDownList::new();
        let selected_index = i32::from(self.settings_ptr.locale.currency.get());
        let disabled = if game_mode() == GameMode::GM_MENU {
            0_u64
        } else {
            !get_mask_of_allowed_currencies()
        };

        // Add non-custom currencies; sorted naturally
        for i in 0..Currencies::CURRENCY_END.to_underlying() {
            if i == Currencies::CURRENCY_CUSTOM.to_underlying() {
                continue;
            }
            list.push(make_drop_down_list_string_item(
                Self::format_currency_label(i),
                i32::from(i),
                has_bit64(disabled, i),
                false,
            ));
        }
        list.sort_naturally(0);

        // Append custom currency at the end
        list.push(make_drop_down_list_divider_item()); // separator line
        let custom = Currencies::CURRENCY_CUSTOM.to_underlying();
        list.push(make_drop_down_list_string_item(
            get_string(STR_GAME_OPTIONS_CURRENCY_CUSTOM, []),
            i32::from(custom),
            has_bit64(disabled, custom),
            false,
        ));
        (list, selected_index)
    }

    /// Build the setting-type filter dropdown (`WID_GO_TYPE_DROPDOWN`).
    fn build_type_dropdown() -> DropDownList {
        let mut list = DropDownList::new();
        let menu = game_mode() == GameMode::GM_MENU;
        for (str_id, st) in [
            (STR_CONFIG_SETTING_TYPE_DROPDOWN_ALL, SettingType::ST_ALL),
            (
                if menu {
                    STR_CONFIG_SETTING_TYPE_DROPDOWN_GAME_MENU
                } else {
                    STR_CONFIG_SETTING_TYPE_DROPDOWN_GAME_INGAME
                },
                SettingType::ST_GAME,
            ),
            (
                if menu {
                    STR_CONFIG_SETTING_TYPE_DROPDOWN_COMPANY_MENU
                } else {
                    STR_CONFIG_SETTING_TYPE_DROPDOWN_COMPANY_INGAME
                },
                SettingType::ST_COMPANY,
            ),
            (
                STR_CONFIG_SETTING_TYPE_DROPDOWN_CLIENT,
                SettingType::ST_CLIENT,
            ),
        ] {
            list.push(make_drop_down_list_string_item(
                get_string(str_id, []),
                i32::from(st.to_underlying()),
                false,
                false,
            ));
        }
        list
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "language indices match original i32 dropdown results"
    )]
    fn build_lang_dropdown() -> (DropDownList, i32) {
        let mut list = DropDownList::new();
        let mut selected_index = -1;
        let released = is_released_version();
        let threshold = u16::from(settings_client().gui.missing_strings_threshold.get());
        let current = current_language();
        for (i, lang) in languages().iter().enumerate() {
            let hide_language = released && !is_reasonably_finished(&lang.header);
            if hide_language {
                continue;
            }
            let hide_percentage = released || lang.header.missing < threshold;
            let name = if current.is_some_and(|cur| std::ptr::eq(lang, cur)) {
                selected_index = i as i32;
                header_bytes(&lang.header.own_name)
            } else {
                // Especially with sprite-fonts, not all localized names can be rendered.
                // So instead, we use the international names for anything but the current
                // selected language. This avoids showing a few ???? entries in the
                // dropdown list.
                header_bytes(&lang.header.name)
            };
            let text = if hide_percentage {
                name.to_vec()
            } else {
                let percentage = (LANGUAGE_TOTAL_STRINGS - u32::from(lang.header.missing)) * 100
                    / LANGUAGE_TOTAL_STRINGS;
                get_string(
                    STR_GAME_OPTIONS_LANGUAGE_PERCENTAGE,
                    [
                        StringParameterData::String(name),
                        int_param(i64::from(percentage)),
                    ],
                )
            };
            list.push(make_drop_down_list_string_item(
                text, i as i32, false, false,
            ));
        }
        list.sort_naturally(0);
        (list, selected_index)
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "autosave/resolution/refresh indices fit in i32 dropdown results"
    )]
    fn build_drop_down_list(&self, widget: WidgetID) -> (DropDownList, i32) {
        let mut list = DropDownList::new();
        let mut selected_index = -1;
        match widget {
            WID_GO_CURRENCY_DROPDOWN => return self.build_currency_dropdown(),

            WID_GO_AUTOSAVE_DROPDOWN => {
                // Setup autosave dropdown
                let autosave = settings_client().gui.autosave_interval.get();
                let mut index = 0_i32;
                for minutes in AUTOSAVE_DROPDOWN_TO_MINUTES {
                    index += 1;
                    if autosave <= minutes {
                        break;
                    }
                }
                selected_index = index - 1;

                for (i, &item) in AUTOSAVE_DROPDOWN.iter().enumerate() {
                    list.push(make_drop_down_list_string_item(
                        get_string(item, []),
                        i as i32,
                        false,
                        false,
                    ));
                }
            }

            WID_GO_LANG_DROPDOWN => return Self::build_lang_dropdown(),

            WID_GO_RESOLUTION_DROPDOWN => {
                // Setup resolution dropdown
                let count = resolution_count();
                if count != 0 {
                    selected_index = get_current_resolution_index() as i32;
                    for i in 0..count {
                        if let Some(res) = resolution_at(i) {
                            let text = get_string(
                                STR_GAME_OPTIONS_RESOLUTION_ITEM,
                                [
                                    int_param(i64::from(res.width)),
                                    int_param(i64::from(res.height)),
                                ],
                            );
                            list.push(make_drop_down_list_string_item(
                                text, i as i32, false, false,
                            ));
                        }
                    }
                }
            }

            WID_GO_REFRESH_RATE_DROPDOWN => {
                // Setup refresh rate dropdown
                let refresh_rate = i32::from(settings_client().gui.refresh_rate.get());
                with_refresh_rates(|rates| {
                    for (i, &rate) in rates.iter().enumerate() {
                        if rate == refresh_rate {
                            selected_index = i as i32;
                        }
                        let text = get_string(
                            STR_GAME_OPTIONS_REFRESH_RATE_ITEM,
                            [int_param(i64::from(rate))],
                        );
                        list.push(make_drop_down_list_string_item(
                            text, i as i32, false, false,
                        ));
                    }
                });
            }

            WID_GO_BASE_GRF_DROPDOWN => return build_set_drop_down_list(BaseSetKind::GRAPHICS),
            WID_GO_BASE_SFX_DROPDOWN => return build_set_drop_down_list(BaseSetKind::SOUNDS),
            WID_GO_BASE_MUSIC_DROPDOWN => return build_set_drop_down_list(BaseSetKind::MUSIC),

            WID_GO_RESTRICT_DROPDOWN => {
                for mode in 0..RestrictionMode::RM_END.to_underlying() {
                    // If we are in adv. settings screen for the new game's settings,
                    // we don't want to allow comparing with new game's settings.
                    let disabled = mode == RestrictionMode::RM_CHANGED_AGAINST_NEW.to_underlying()
                        && std::ptr::eq(self.settings_ptr, settings_newgame());

                    list.push(make_drop_down_list_string_item(
                        get_string(GAME_SETTINGS_RESTRICT_DROPDOWN[usize::from(mode)], []),
                        i32::from(mode),
                        disabled,
                        false,
                    ));
                }
            }

            WID_GO_TYPE_DROPDOWN => return (Self::build_type_dropdown(), selected_index),

            _ => {}
        }

        (list, selected_index)
    }

    /// `GetToggleString`.
    fn get_toggle_string(w: WindowRef, stringid: StringID, state_widget: WidgetID) -> Vec<u8> {
        let state = if w.is_widget_lowered(state_widget) {
            STR_CONFIG_SETTING_ON
        } else {
            STR_CONFIG_SETTING_OFF
        };
        get_string(
            STR_GAME_OPTIONS_SETTING,
            [str_param(stringid), str_param(state)],
        )
    }

    /// `SetDisplayedHelpText`: set the entry that should have its help text displayed, and mark
    /// the window dirty so it gets repainted.
    fn set_displayed_help_text(&self, w: WindowRef, pe: Option<&'static SettingEntry>) {
        let same = match (self.last_clicked.get(), pe) {
            (Some(a), Some(b)) => std::ptr::eq(a, b),
            (None, None) => true,
            _ => false,
        };
        if !same {
            w.set_dirty();
        }
        self.last_clicked.set(pe);
        self.update_help_text_size(w);
    }

    /// `UpdateHelpTextSize`.
    fn update_help_text_size(&self, w: WindowRef) {
        let wid = w.widget(WID_GO_HELP_TEXT).expect("help text widget exists");
        let count = self.last_clicked.get().map_or(0, |entry| {
            let max_height = entry.get_max_help_height(wid.current_x().cast_signed());
            ceil_div(max_height, get_height(FontSize::FS_NORMAL).cast_unsigned())
        });
        w.scrollbar(WID_GO_HELP_TEXT_SCROLL)
            .set_count(count as usize);
    }

    /// `SetTab`.
    fn set_tab(w: WindowRef, widget: WidgetID) {
        w.set_widgets_lowered_state(
            false,
            &[
                WID_GO_TAB_GENERAL,
                WID_GO_TAB_GRAPHICS,
                WID_GO_TAB_SOUND,
                WID_GO_TAB_ADVANCED,
                WID_GO_TAB_SOCIAL,
            ],
        );
        w.lower_widget(widget);
        set_active_tab(widget);

        let plane = match widget {
            WID_GO_TAB_GENERAL => 0,
            WID_GO_TAB_GRAPHICS => 1,
            WID_GO_TAB_SOUND => 2,
            WID_GO_TAB_SOCIAL => 3,
            WID_GO_TAB_ADVANCED => 4,
            _ => not_reached(),
        };

        w.set_displayed_plane(WID_GO_TAB_SELECTION, plane);
        if widget == WID_GO_TAB_ADVANCED {
            w.set_focused_widget(WID_GO_FILTER);
        }
        w.set_dirty();
    }

    /// `OptionsPanelClick`: handle a click inside `WID_GO_OPTIONSPANEL`.
    fn options_panel_click(&self, w: WindowRef, pt: Point) {
        let scaled = widget_dimensions();
        let mut btn = w.scrollbar(WID_GO_SCROLLBAR).get_scrolled_row_from_widget(
            pt.y,
            w,
            WID_GO_OPTIONSPANEL,
            i32::from(scaled.framerect.top),
            -1,
        );
        let warn_lines = self.warn_lines.get();
        if btn == i32::MAX || btn < warn_lines {
            return;
        }
        btn -= warn_lines;

        let Some(clicked_entry) = get_settings_tree().find_entry(btn.cast_unsigned()) else {
            return; // Clicked below the last setting of the page
        };

        let wid = w
            .widget(WID_GO_OPTIONSPANEL)
            .expect("options panel widget exists");
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        // Shift x coordinate
        let x = if rtl {
            w.width().wrapping_sub(1).wrapping_sub(pt.x)
        } else {
            pt.x
        }
        .wrapping_sub(i32::from(scaled.frametext.left))
        .wrapping_sub((i32::from(clicked_entry.level()) + 1).wrapping_mul(scaled.hsep_indent))
        .wrapping_sub(wid.pos_x());
        if x < 0 {
            return; // Clicked left of the entry
        }

        let pe = match clicked_entry {
            BaseSettingEntry::Page(clicked_page) => {
                self.set_displayed_help_text(w, None);
                clicked_page.folded.set(!clicked_page.folded.get()); // Flip 'folded'-ness of the sub-page

                self.manually_changed_folding.set(true);

                w.invalidate_data(0, true);
                return;
            }
            BaseSettingEntry::Setting(pe) => pe,
        };

        let sd = pe.setting;

        // return if action is only active in network, or only settable by server
        if !sd.is_editable(false) {
            self.set_displayed_help_text(w, Some(pe));
            return;
        }

        let button_width = setting_button_size().width.cast_signed();

        // clicked on the icon on the left side. Either scroller, bool on/off or dropdown
        if x < button_width && sd.test(SettingFlag::GuiDropdown) {
            self.click_setting_dropdown(w, wid, pt, x, rtl, pe);
        } else if x < button_width {
            self.click_setting_button(w, x, rtl, pe);
        } else {
            self.open_setting_value_query(w, pe);
        }
    }

    /// Toggle or open the dropdown list for a dropdown setting entry.
    fn click_setting_dropdown(
        &self,
        w: WindowRef,
        wid: WidgetRef,
        pt: Point,
        x: i32,
        rtl: bool,
        pe: &'static SettingEntry,
    ) {
        let scaled = widget_dimensions();
        let sd = pe.setting;
        let (min_val, max_val) = sd.get_range();
        let value = sd.read_int(resolve_object(self.settings_ptr, sd));
        let button = setting_button_size();
        let button_width = button.width.cast_signed();
        let button_height = button.height.cast_signed();
        self.set_displayed_help_text(w, Some(pe));

        if self
            .valuedropdown_entry
            .get()
            .is_some_and(|entry| std::ptr::eq(entry, pe))
        {
            // unclick the dropdown
            w.close_child_windows(WindowClass::WC_DROPDOWN_MENU);
            self.closing_dropdown.set(false);
            if let Some(entry) = self.valuedropdown_entry.take() {
                entry.set_buttons(SettingEntryFlags::EMPTY);
            }
        } else {
            if let Some(entry) = self.valuedropdown_entry.get() {
                entry.set_buttons(SettingEntryFlags::EMPTY);
            }
            self.closing_dropdown.set(false);

            let rel_y =
                pt.y.wrapping_sub(wid.pos_y())
                    .wrapping_sub(i32::from(scaled.framerect.top))
                    % wid.resize_y().cast_signed();

            let wi_left = pt.x.wrapping_sub(if rtl {
                button_width.wrapping_sub(1).wrapping_sub(x)
            } else {
                x
            });
            let wi_top =
                pt.y.wrapping_sub(rel_y)
                    .wrapping_add(line_height().wrapping_sub(button_height) / 2);
            let wi_rect = Rect {
                left: wi_left,
                top: wi_top,
                right: wi_left.wrapping_add(button_width).wrapping_sub(1),
                bottom: wi_top.wrapping_add(button_height).wrapping_sub(1),
            };

            // For dropdowns we also have to check the y position thoroughly, the mouse may not
            // be above the just opening dropdown
            if pt.y >= wi_rect.top && pt.y <= wi_rect.bottom {
                self.valuedropdown_entry.set(Some(pe));
                pe.set_buttons(SettingEntryFlags::from_element(
                    SettingEntryFlag::LeftDepressed,
                ));

                let mut list = DropDownList::new();
                let mut i = min_val;
                loop {
                    let (param1, param2) = value_param_data(sd.get_value_params(i));
                    list.push(make_drop_down_list_string_item(
                        get_string(STR_JUST_STRING1, [param1, param2]),
                        i,
                        false,
                        false,
                    ));
                    if i == max_val.cast_signed() {
                        break;
                    }
                    i = i.wrapping_add(1);
                }

                show_drop_down_list_at(
                    w,
                    list,
                    value,
                    DropDownButton {
                        widget: WID_GO_SETTING_DROPDOWN,
                        rect: wi_rect,
                        colour: Colours::COLOUR_ORANGE,
                    },
                    DropDownOptions::EMPTY,
                );
            }
        }
        w.set_dirty();
    }

    /// Handle a click on a boolean toggle or numeric `<`/`>` scroller button.
    fn click_setting_button(&self, w: WindowRef, x: i32, rtl: bool, pe: &'static SettingEntry) {
        let sd = pe.setting;
        let (min_val, max_val) = sd.get_range();
        let mut value = sd.read_int(resolve_object(self.settings_ptr, sd));
        let button_width = setting_button_size().width.cast_signed();
        self.set_displayed_help_text(w, Some(pe));
        let oldvalue = value;

        if sd.is_bool_setting() {
            value ^= 1;
        } else {
            // Add a dynamic step-size to the scroller. In a maximum of
            // 50-steps you should be able to get from min to max,
            // unless specified otherwise in the 'interval' variable
            // of the current setting.
            let mut step = if sd.interval() == 0 {
                max_val.wrapping_sub(min_val.cast_unsigned()) / 50
            } else {
                sd.interval().cast_unsigned()
            };
            if step == 0 {
                step = 1;
            }

            // don't allow too fast scrolling
            if w.flags().test(WindowFlag::Timeout) && w.timeout_timer() > 1 {
                set_left_button_clicked(false);
                return;
            }

            // Increase or decrease the value and clamp it to extremes
            if x >= button_width / 2 {
                value = value.wrapping_add(step.cast_signed());
                if min_val < 0 {
                    native_assert!(max_val.cast_signed() >= 0);
                    if value > max_val.cast_signed() {
                        value = max_val.cast_signed();
                    }
                } else if value.cast_unsigned() > max_val {
                    value = max_val.cast_signed();
                }
                if value < min_val {
                    value = min_val; // skip between "disabled" and minimum
                }
            } else {
                value = value.wrapping_sub(step.cast_signed());
                if value < min_val {
                    value = if sd.test(SettingFlag::GuiZeroIsSpecial) {
                        0
                    } else {
                        min_val
                    };
                }
            }

            // Set up scroller timeout for numeric values
            if value != oldvalue {
                if let Some(prev) = self.clicked_entry.get() {
                    // Release previous buttons if any
                    prev.set_buttons(SettingEntryFlags::EMPTY);
                }
                self.clicked_entry.set(Some(pe));
                let flag = if (x >= button_width / 2) == rtl {
                    SettingEntryFlag::LeftDepressed
                } else {
                    SettingEntryFlag::RightDepressed
                };
                pe.set_buttons(SettingEntryFlags::from_element(flag));
                w.set_timeout();
                set_left_button_clicked(false);
            }
        }

        if value != oldvalue {
            let _ = set_int_setting_value(sd, value, false);
            w.set_dirty();
        }
    }

    /// Open a numeric query string dialog when a numeric setting row is clicked twice.
    fn open_setting_value_query(&self, w: WindowRef, pe: &'static SettingEntry) {
        let sd = pe.setting;
        let (min_val, _) = sd.get_range();
        let value = sd.read_int(resolve_object(self.settings_ptr, sd));
        // Only open editbox if clicked for the second time, and only for types where it is
        // sensible for.
        if self
            .last_clicked
            .get()
            .is_some_and(|entry| std::ptr::eq(entry, pe))
            && !sd.is_bool_setting()
            && !sd.test(SettingFlag::GuiDropdown)
        {
            let mut value64 = i64::from(value);
            // Show the correct currency-translated value
            if sd.test(SettingFlag::GuiCurrency) {
                value64 = value64.wrapping_mul(i64::from(get_currency().rate()));
            }

            // default, only numeric input allowed; special case, also allow '-' sign for
            // negative input
            let charset_filter = if min_val < 0 {
                CharSetFilter::CS_NUMERAL_SIGNED
            } else {
                CharSetFilter::CS_NUMERAL
            };

            self.valuewindow_entry.set(Some(pe));
            // Limit string length to 14 so that MAX_INT32 * max currency rate doesn't exceed
            // MAX_INT64.
            let text = get_string(STR_JUST_INT, [int_param(value64)]);
            show_query_string(
                &text,
                STR_CONFIG_SETTING_QUERY_CAPTION,
                15,
                w,
                charset_filter,
                QueryStringFlags::EMPTY.set(QueryStringFlag::EnableDefault),
            );
        }
        self.set_displayed_help_text(w, Some(pe));
    }

    /// Handle clicks on display, scaling, and survey widgets.
    fn click_display_or_survey(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_GO_SURVEY_PARTICIPATE_BUTTON => {
                let cell = &settings_client().network.participate_survey;
                match cell.get() {
                    ParticipateSurvey::PS_ASK | ParticipateSurvey::PS_NO => {
                        cell.set(ParticipateSurvey::PS_YES);
                    }
                    ParticipateSurvey::PS_YES => {
                        cell.set(ParticipateSurvey::PS_NO);
                    }
                    _ => {}
                }

                w.set_widget_lowered_state(
                    WID_GO_SURVEY_PARTICIPATE_BUTTON,
                    cell.get() == ParticipateSurvey::PS_YES,
                );
                w.set_widget_dirty(WID_GO_SURVEY_PARTICIPATE_BUTTON);
                w.set_widget_dirty(WID_GO_SURVEY_PARTICIPATE_TEXT);
            }

            WID_GO_SURVEY_LINK_BUTTON => {
                open_browser(NETWORK_SURVEY_DETAILS_LINK);
            }

            WID_GO_SURVEY_PREVIEW_BUTTON => {
                show_survey_result_textfile_window(w);
            }

            WID_GO_FULLSCREEN_BUTTON => {
                // try to toggle full-screen on/off
                if !toggle_full_screen(!fullscreen()) {
                    show_simple_error(STR_ERROR_FULLSCREEN_FAILED, WarningLevel::WL_ERROR);
                }
                w.set_widget_lowered_state(WID_GO_FULLSCREEN_BUTTON, fullscreen());
                w.set_widget_dirty(WID_GO_FULLSCREEN_BUTTON);
                w.set_widget_dirty(WID_GO_FULLSCREEN_TEXT);
            }

            WID_GO_VIDEO_ACCEL_BUTTON => {
                let accel = !video_hw_accel();
                set_video_hw_accel(accel);
                show_simple_error(
                    STR_GAME_OPTIONS_VIDEO_ACCELERATION_RESTART,
                    WarningLevel::WL_INFO,
                );
                w.set_widget_lowered_state(WID_GO_VIDEO_ACCEL_BUTTON, accel);
                w.set_widget_dirty(WID_GO_VIDEO_ACCEL_BUTTON);
                w.set_widget_dirty(WID_GO_VIDEO_ACCEL_TEXT);
                w.set_widget_lowered_state(WID_GO_VIDEO_VSYNC_BUTTON, accel && video_vsync());
                w.set_widget_disabled_state(WID_GO_VIDEO_VSYNC_BUTTON, !accel);
                w.set_widget_dirty(WID_GO_VIDEO_VSYNC_BUTTON);
                w.set_widget_dirty(WID_GO_VIDEO_VSYNC_TEXT);
            }

            WID_GO_VIDEO_VSYNC_BUTTON => {
                if !video_hw_accel() {
                    return;
                }

                let vsync = !video_vsync();
                set_video_vsync(vsync);
                toggle_vsync(vsync);

                w.set_widget_lowered_state(WID_GO_VIDEO_VSYNC_BUTTON, vsync);
                w.set_widget_dirty(WID_GO_VIDEO_VSYNC_BUTTON);
                w.set_widget_dirty(WID_GO_VIDEO_VSYNC_TEXT);
                w.set_widget_disabled_state(WID_GO_REFRESH_RATE_DROPDOWN, vsync);
                w.set_widget_dirty(WID_GO_REFRESH_RATE_DROPDOWN);
            }

            WID_GO_GUI_SCALE_BEVEL_BUTTON => {
                let cell = &settings_client().gui.scale_bevels;
                let bevels = !cell.get();
                cell.set(bevels);

                w.set_widget_lowered_state(WID_GO_GUI_SCALE_BEVEL_BUTTON, bevels);
                w.set_dirty();

                setup_widget_dimensions();
                re_init_all_windows(true);
            }

            WID_GO_GUI_SCALE | WID_GO_GUI_SCALE_AUTO => {
                self.click_gui_scale(w, pt, widget, click_count);
            }

            _ => {}
        }
    }

    /// Handle clicks on the interface scale slider and auto-scale toggle.
    fn click_gui_scale(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        if widget == WID_GO_GUI_SCALE {
            // Any click on the slider deactivates automatic interface scaling, setting it to
            // the current value before being adjusted.
            if gui_scale_cfg() == -1 {
                set_gui_scale_cfg(self.gui_scale.get());
                w.set_widget_lowered_state(WID_GO_GUI_SCALE_AUTO, false);
                w.set_widget_dirty(WID_GO_GUI_SCALE_AUTO);
                w.set_widget_dirty(WID_GO_GUI_SCALE_AUTO_TEXT);
            }

            let rect = w
                .widget(widget)
                .expect("gui scale slider exists")
                .get_current_rect();
            let new_scale = click_slider_widget(
                rect,
                pt,
                MIN_INTERFACE_SCALE,
                MAX_INTERFACE_SCALE,
                if ctrl_pressed() { 0 } else { SCALE_NMARKS },
            );
            if new_scale != self.gui_scale.get() {
                self.gui_scale.set(new_scale);
                self.gui_scale_changed.set(true);
                w.set_widget_dirty(widget);
            }

            if click_count > 0 {
                w.set_mouse_capture_widget(widget);
            }
        } else {
            if gui_scale_cfg() == -1 {
                set_gui_scale_cfg(previous_gui_scale()); // Load the previous GUI scale
                w.set_widget_lowered_state(WID_GO_GUI_SCALE_AUTO, false);
            } else {
                set_previous_gui_scale(gui_scale()); // Set the previous GUI scale value as the current one
                set_gui_scale_cfg(-1);
                w.set_widget_lowered_state(WID_GO_GUI_SCALE_AUTO, true);
            }
            if adjust_gui_zoom(false) {
                re_init_all_windows(true);
            }
            self.gui_scale.set(gui_scale());
            w.set_widget_dirty(widget);
            w.set_widget_dirty(WID_GO_GUI_SCALE_AUTO_TEXT);
        }
    }

    /// Handle clicks on font toggles (`WITH_FREETYPE || _WIN32`).
    #[cfg(any(windows, feature = "freetype"))]
    fn click_font_option(w: WindowRef, widget: WidgetID) {
        match widget {
            WID_GO_GUI_FONT_SPRITE => {
                let sprite = !prefer_sprite();
                set_prefer_sprite(sprite);

                w.set_widget_lowered_state(WID_GO_GUI_FONT_SPRITE, sprite);
                w.set_widget_disabled_state(WID_GO_GUI_FONT_AA, sprite);
                w.set_dirty();

                load_font_caches(FontSizes::ALL);
                clear_font_caches(FontSizes::ALL);
                check_for_missing_glyphs(None);
                setup_widget_dimensions();
                update_all_virt_coords(shared());
                re_init_all_windows(true);
            }

            WID_GO_GUI_FONT_AA => {
                let aa = !global_aa();
                set_global_aa(aa);

                w.set_widget_lowered_state(WID_GO_GUI_FONT_AA, aa);
                mark_whole_screen_dirty();

                clear_font_caches(FontSizes::ALL);
            }

            _ => {}
        }
    }

    /// Handle clicks on base-set actions and sound/music volume sliders.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "slider volume is clamped to 0..=127"
    )]
    fn click_base_set_or_audio(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_GO_BASE_GRF_PARAMETERS => {
                if !used_graphics_set_is_configurable() {
                    return;
                }
                let Some(extra_cfg) = used_graphics_set_extra_config().and_then(GrfConfigRef::new)
                else {
                    return;
                };
                extra_cfg.with_mut(|cfg| {
                    if cfg.param.is_empty() {
                        cfg.set_parameter_defaults();
                    }
                });
                open_grf_parameter_window(true, extra_cfg, game_mode() == GameMode::GM_MENU);
                if game_mode() == GameMode::GM_MENU {
                    self.reload.set(true);
                }
            }

            WID_GO_BASE_SFX_VOLUME | WID_GO_BASE_MUSIC_VOLUME => {
                let cell = if widget == WID_GO_BASE_MUSIC_VOLUME {
                    &settings_client().music.music_vol
                } else {
                    &settings_client().music.effect_vol
                };
                let rect = w
                    .widget(widget)
                    .expect("volume slider exists")
                    .get_current_rect();
                let new_vol =
                    click_slider_widget(rect, pt, 0, i32::from(i8::MAX), 0).cast_unsigned() as u8;
                if new_vol != cell.get() {
                    cell.set(new_vol);
                    if widget == WID_GO_BASE_MUSIC_VOLUME {
                        music_driver().set_volume(new_vol);
                    } else {
                        set_effect_volume(new_vol);
                    }
                    w.set_widget_dirty(widget);
                    set_window_classes_dirty(WindowClass::WC_MUSIC_WINDOW);
                }

                if click_count > 0 {
                    w.set_mouse_capture_widget(widget);
                }
            }

            WID_GO_BASE_MUSIC_JUKEBOX => {
                show_music_window();
            }

            WID_GO_BASE_GRF_OPEN_URL | WID_GO_BASE_SFX_OPEN_URL | WID_GO_BASE_MUSIC_OPEN_URL => {
                let kind = match widget {
                    WID_GO_BASE_GRF_OPEN_URL => BaseSetKind::GRAPHICS,
                    WID_GO_BASE_SFX_OPEN_URL => BaseSetKind::SOUNDS,
                    _ => BaseSetKind::MUSIC,
                };
                let Some(used_set) = used_base_set(kind) else {
                    return;
                };
                let url = used_set.url();
                if url.is_empty() {
                    return;
                }
                open_browser(url);
            }

            WID_GO_BASE_GRF_CONTENT_DOWNLOAD => {
                show_network_content_list_window(
                    Vec::new(),
                    ContentType::CONTENT_TYPE_BASE_GRAPHICS,
                    ContentType::CONTENT_TYPE_END,
                );
            }

            WID_GO_BASE_SFX_CONTENT_DOWNLOAD => {
                show_network_content_list_window(
                    Vec::new(),
                    ContentType::CONTENT_TYPE_BASE_SOUNDS,
                    ContentType::CONTENT_TYPE_END,
                );
            }

            WID_GO_BASE_MUSIC_CONTENT_DOWNLOAD => {
                show_network_content_list_window(
                    Vec::new(),
                    ContentType::CONTENT_TYPE_BASE_MUSIC,
                    ContentType::CONTENT_TYPE_END,
                );
            }

            _ => {}
        }
    }

    /// Format the on/off text for any toggle label widget.
    fn get_toggle_widget_string(w: WindowRef, widget: WidgetID) -> Vec<u8> {
        let (stringid, state_widget) = match widget {
            WID_GO_SURVEY_PARTICIPATE_TEXT => (
                STR_GAME_OPTIONS_PARTICIPATE_SURVEY,
                WID_GO_SURVEY_PARTICIPATE_BUTTON,
            ),
            WID_GO_GUI_SCALE_AUTO_TEXT => (STR_GAME_OPTIONS_GUI_SCALE_AUTO, WID_GO_GUI_SCALE_AUTO),
            WID_GO_GUI_SCALE_BEVEL_TEXT => (
                STR_GAME_OPTIONS_GUI_SCALE_BEVELS,
                WID_GO_GUI_SCALE_BEVEL_BUTTON,
            ),
            WID_GO_GUI_FONT_SPRITE_TEXT => {
                (STR_GAME_OPTIONS_GUI_FONT_SPRITE, WID_GO_GUI_FONT_SPRITE)
            }
            WID_GO_GUI_FONT_AA_TEXT => (STR_GAME_OPTIONS_GUI_FONT_AA, WID_GO_GUI_FONT_AA),
            WID_GO_FULLSCREEN_TEXT => (STR_GAME_OPTIONS_FULLSCREEN, WID_GO_FULLSCREEN_BUTTON),
            WID_GO_VIDEO_ACCEL_TEXT => (
                STR_GAME_OPTIONS_VIDEO_ACCELERATION,
                WID_GO_VIDEO_ACCEL_BUTTON,
            ),
            _ => (STR_GAME_OPTIONS_VIDEO_VSYNC, WID_GO_VIDEO_VSYNC_BUTTON),
        };
        Self::get_toggle_string(w, stringid, state_widget)
    }

    /// Draw the GUI scale, sound volume, or music volume slider.
    fn draw_slider(&self, r: Rect, widget: WidgetID) {
        let (min_value, max_value, nmarks, value, is_scale) = match widget {
            WID_GO_GUI_SCALE => (
                MIN_INTERFACE_SCALE,
                MAX_INTERFACE_SCALE,
                SCALE_NMARKS,
                self.gui_scale.get(),
                true,
            ),
            WID_GO_BASE_SFX_VOLUME => (
                0,
                i32::from(i8::MAX),
                VOLUME_NMARKS,
                i32::from(settings_client().music.effect_vol.get()),
                false,
            ),
            _ => (
                0,
                i32::from(i8::MAX),
                VOLUME_NMARKS,
                i32::from(settings_client().music.music_vol.get()),
                false,
            ),
        };
        let slider = Slider {
            r,
            min_value,
            max_value,
            nmarks,
            value,
            text_colour: TextColour::TC_BLACK,
            wedge_colour: GAME_OPTIONS_BACKGROUND,
            handle_colour: GAME_OPTIONS_BUTTON,
        };
        let scale_marks = |n, m, v| Some(scale_mark_func(n, m, v));
        let volume_marks = |n, m, v| Some(volume_mark_func(n, m, v));
        if is_scale {
            draw_slider_widget(&slider, Some(&scale_marks));
        } else {
            draw_slider_widget(&slider, Some(&volume_marks));
        }
    }

    /// Draw the settings tree panel (`WID_GO_OPTIONSPANEL`).
    fn draw_options_panel(&self, w: WindowRef, r: Rect) {
        let scaled = widget_dimensions();
        let mut tr = r.shrink_across(scaled.frametext, scaled.framerect);
        let warn_lines = self.warn_lines.get();
        tr.top = tr.top.wrapping_add(warn_lines.wrapping_mul(line_height()));
        let sb = w.scrollbar(WID_GO_SCROLLBAR);
        let first_row = sb.pos().cast_unsigned();
        let last_row = sb
            .pos()
            .wrapping_add(sb.cap())
            .wrapping_sub(warn_lines)
            .cast_unsigned();
        let next_row = get_settings_tree().draw(&DrawParams {
            settings_ptr: self.settings_ptr,
            left: tr.left,
            right: tr.right,
            y: tr.top,
            first_row,
            max_row: last_row,
            selected: self.last_clicked.get(),
        });
        if next_row == 0 {
            let text = get_string(STR_CONFIG_SETTINGS_NONE, []);
            draw_string(
                tr.left,
                tr.right,
                tr.top,
                &text,
                TextStyle {
                    colour: TextColour::TC_FROMSTRING,
                    align: StringAlignment::SA_LEFT,
                    underline: false,
                    fontsize: FontSize::FS_NORMAL,
                },
            );
        }
    }

    /// Draw the type and default value of the selected setting (`WID_GO_SETTING_PROPERTIES`).
    fn draw_setting_properties(&self, r: Rect) {
        let Some(entry) = self.last_clicked.get() else {
            return;
        };
        let sd = entry.setting;
        let mut tr = r;
        let menu = game_mode() == GameMode::GM_MENU;
        let type_str = match sd.get_type() {
            SettingType::ST_COMPANY => {
                if menu {
                    STR_CONFIG_SETTING_TYPE_COMPANY_MENU
                } else {
                    STR_CONFIG_SETTING_TYPE_COMPANY_INGAME
                }
            }
            SettingType::ST_CLIENT => STR_CONFIG_SETTING_TYPE_CLIENT,
            SettingType::ST_GAME => {
                if menu {
                    STR_CONFIG_SETTING_TYPE_GAME_MENU
                } else {
                    STR_CONFIG_SETTING_TYPE_GAME_INGAME
                }
            }
            _ => not_reached(),
        };
        let style = TextStyle {
            colour: TextColour::TC_FROMSTRING,
            align: StringAlignment::SA_LEFT,
            underline: false,
            fontsize: FontSize::FS_NORMAL,
        };
        let str = get_string(STR_CONFIG_SETTING_TYPE, [str_param(type_str)]);
        draw_string(tr.left, tr.right, tr.top, &str, style);
        tr.top = tr.top.wrapping_add(get_height(FontSize::FS_NORMAL));

        let (param1, param2) = value_param_data(sd.get_value_params(sd.get_default_value()));
        let def_str = get_string(STR_CONFIG_SETTING_DEFAULT_VALUE, [param1, param2]);
        draw_string(tr.left, tr.right, tr.top, &def_str, style);
    }

    /// Draw the scrollable help text for the selected setting (`WID_GO_HELP_TEXT`).
    fn draw_help_text(&self, w: WindowRef, r: Rect) {
        let Some(entry) = self.last_clicked.get() else {
            return;
        };
        let sd = entry.setting;
        if let Some(tmp_dpi) = fill_draw_pixel_info(r) {
            with_cur_dpi(tmp_dpi, || {
                let scrolls_pos = w
                    .scrollbar(WID_GO_HELP_TEXT_SCROLL)
                    .pos()
                    .wrapping_mul(get_height(FontSize::FS_NORMAL));
                let help = get_string(sd.get_help(), []);
                draw_string_multi_line(
                    Rect {
                        left: 0,
                        top: scrolls_pos.wrapping_neg(),
                        right: r.width().wrapping_sub(1),
                        bottom: r.height().wrapping_sub(1),
                    },
                    &help,
                    TextStyle {
                        colour: TextColour::TC_WHITE,
                        align: StringAlignment::SA_LEFT,
                        underline: false,
                        fontsize: FontSize::FS_NORMAL,
                    },
                );
            });
        }
    }

    /// Handle clicks on any base-set readme/changelog/license button.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "textfile widget offset fits in TextfileType (u8)"
    )]
    fn click_base_set_textfile(w: WindowRef, widget: WidgetID) -> bool {
        let tft_end = i32::from(TextfileType::TFT_CONTENT_END.to_underlying());
        for (base_wid, kind, content_type) in [
            (
                WID_GO_BASE_GRF_TEXTFILE,
                BaseSetKind::GRAPHICS,
                STR_CONTENT_TYPE_BASE_GRAPHICS,
            ),
            (
                WID_GO_BASE_SFX_TEXTFILE,
                BaseSetKind::SOUNDS,
                STR_CONTENT_TYPE_BASE_SOUNDS,
            ),
            (
                WID_GO_BASE_MUSIC_TEXTFILE,
                BaseSetKind::MUSIC,
                STR_CONTENT_TYPE_BASE_MUSIC,
            ),
        ] {
            if widget >= base_wid && widget < base_wid + tft_end {
                if let Some(used_set) = used_base_set(kind) {
                    let file_type =
                        TextfileType::from_underlying((widget - base_wid).cast_unsigned() as u8);
                    show_base_set_textfile_window(w, file_type, used_set, content_type);
                }
                return true;
            }
        }
        false
    }

    /// Handle clicks on settings tree controls (expand/collapse/reset/filter dropdowns).
    fn click_settings_control(&self, w: WindowRef, widget: WidgetID) {
        match widget {
            WID_GO_EXPAND_ALL => {
                self.manually_changed_folding.set(true);
                get_settings_tree().unfold_all();
                w.invalidate_data(0, true);
            }

            WID_GO_COLLAPSE_ALL => {
                self.manually_changed_folding.set(true);
                get_settings_tree().fold_all();
                w.invalidate_data(0, true);
            }

            WID_GO_RESET_ALL => {
                show_query(
                    get_encoded_string(
                        STR_CONFIG_SETTING_RESET_ALL_CONFIRMATION_DIALOG_CAPTION,
                        &[],
                    ),
                    get_encoded_string(STR_CONFIG_SETTING_RESET_ALL_CONFIRMATION_DIALOG_TEXT, &[]),
                    Some(w),
                    Some(QueryCallbackProc::Rust(
                        &RESET_ALL_SETTINGS_CONFIRMATION_CALLBACK,
                    )),
                    false,
                );
            }

            WID_GO_RESTRICT_DROPDOWN => {
                let (list, _) = self.build_drop_down_list(widget);
                if !list.is_empty() {
                    let mode = self.filter.with(|filter| filter.mode);
                    show_drop_down_list(
                        w,
                        list,
                        i32::from(mode.to_underlying()),
                        widget,
                        0,
                        DropDownOptions::EMPTY,
                    );
                }
            }

            WID_GO_TYPE_DROPDOWN => {
                let (list, _) = self.build_drop_down_list(widget);
                if !list.is_empty() {
                    let filter_type = self.filter.with(|filter| filter.r#type);
                    show_drop_down_list(
                        w,
                        list,
                        i32::from(filter_type.to_underlying()),
                        widget,
                        0,
                        DropDownOptions::EMPTY,
                    );
                }
            }

            _ => {}
        }
    }

    /// Handle dropdown selection on settings filter and per-setting dropdowns.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "dropdown indices match RestrictionMode / SettingType u8 values"
    )]
    fn select_settings_dropdown(&self, w: WindowRef, widget: WidgetID, index: i32) {
        match widget {
            WID_GO_RESTRICT_DROPDOWN => {
                let mode = RestrictionMode::from_underlying(index as u8);
                let expand = self.filter.with_mut(|filter| {
                    filter.mode = mode;
                    if mode == RestrictionMode::RM_CHANGED_AGAINST_DEFAULT
                        || mode == RestrictionMode::RM_CHANGED_AGAINST_NEW
                    {
                        if !self.manually_changed_folding.get() {
                            // Expand all when selecting 'changes'. Update the filter state first,
                            // in case it becomes less restrictive in some cases.
                            get_settings_tree().update_filter_state(filter, false);
                            return true;
                        }
                    } else {
                        // Non-'changes' filter. Save as default.
                        settings_client()
                            .gui
                            .settings_restriction_mode
                            .set(mode.to_underlying());
                    }
                    false
                });
                if expand {
                    get_settings_tree().unfold_all();
                }
                w.invalidate_data(0, true);
            }

            WID_GO_TYPE_DROPDOWN => {
                self.filter
                    .with_mut(|filter| filter.r#type = SettingType::from_underlying(index as u8));
                w.invalidate_data(0, true);
            }

            WID_GO_SETTING_DROPDOWN => {
                // Deal with drop down boxes on the panel.
                let entry = self
                    .valuedropdown_entry
                    .get()
                    .expect("valuedropdown_entry is set");
                let sd = entry.setting;
                native_assert!(sd.test(SettingFlag::GuiDropdown));

                let _ = set_int_setting_value(sd, index, false);
                w.set_dirty();
            }

            _ => {}
        }
    }

    /// Update lowered and disabled states for non-tree option widgets during `OnInvalidateData`.
    fn update_option_widget_states(w: WindowRef) {
        w.set_widget_lowered_state(
            WID_GO_SURVEY_PARTICIPATE_BUTTON,
            settings_client().network.participate_survey.get() == ParticipateSurvey::PS_YES,
        );
        w.set_widget_lowered_state(WID_GO_FULLSCREEN_BUTTON, fullscreen());
        let accel = video_hw_accel();
        let vsync = video_vsync();
        w.set_widget_lowered_state(WID_GO_VIDEO_ACCEL_BUTTON, accel);
        w.set_widget_disabled_state(WID_GO_REFRESH_RATE_DROPDOWN, vsync);

        w.set_widget_lowered_state(WID_GO_VIDEO_VSYNC_BUTTON, accel && vsync);
        w.set_widget_disabled_state(WID_GO_VIDEO_VSYNC_BUTTON, !accel);

        w.set_widget_lowered_state(WID_GO_GUI_SCALE_AUTO, gui_scale_cfg() == -1);
        w.set_widget_lowered_state(
            WID_GO_GUI_SCALE_BEVEL_BUTTON,
            settings_client().gui.scale_bevels.get(),
        );
        #[cfg(any(windows, feature = "freetype"))]
        {
            let sprite = prefer_sprite();
            w.set_widget_lowered_state(WID_GO_GUI_FONT_SPRITE, sprite);
            w.set_widget_lowered_state(WID_GO_GUI_FONT_AA, global_aa());
            w.set_widget_disabled_state(WID_GO_GUI_FONT_AA, sprite);
        }

        w.set_widget_disabled_state(WID_GO_BASE_GRF_DROPDOWN, game_mode() != GameMode::GM_MENU);
        w.set_widget_disabled_state(
            WID_GO_BASE_GRF_PARAMETERS,
            !used_graphics_set_is_configurable(),
        );

        for (url_wid, textfile_wid, kind) in [
            (
                WID_GO_BASE_GRF_OPEN_URL,
                WID_GO_BASE_GRF_TEXTFILE,
                BaseSetKind::GRAPHICS,
            ),
            (
                WID_GO_BASE_SFX_OPEN_URL,
                WID_GO_BASE_SFX_TEXTFILE,
                BaseSetKind::SOUNDS,
            ),
            (
                WID_GO_BASE_MUSIC_OPEN_URL,
                WID_GO_BASE_MUSIC_TEXTFILE,
                BaseSetKind::MUSIC,
            ),
        ] {
            let used = used_base_set(kind);
            w.set_widget_disabled_state(url_wid, used.is_none_or(|set| set.url().is_empty()));
            for tft in TextfileType::TFT_CONTENT_BEGIN.to_underlying()
                ..TextfileType::TFT_CONTENT_END.to_underlying()
            {
                let file_type = TextfileType::from_underlying(tft);
                w.set_widget_disabled_state(
                    textfile_wid + i32::from(tft),
                    used.is_none_or(|set| set.get_textfile(file_type).is_none()),
                );
            }
        }

        w.set_widgets_disabled_state(
            !network_available(),
            &[
                WID_GO_BASE_GRF_CONTENT_DOWNLOAD,
                WID_GO_BASE_SFX_CONTENT_DOWNLOAD,
                WID_GO_BASE_MUSIC_CONTENT_DOWNLOAD,
            ],
        );
    }
}

impl WindowHandler for GameOptionsWindow {
    fn on_init(&self, _w: WindowRef) {
        let (folded, _) = get_sprite_size(SPR_CIRCLE_FOLDED, gui_zoom());
        let (unfolded, _) = get_sprite_size(SPR_CIRCLE_UNFOLDED, gui_zoom());
        let circle = maxdim(folded, unfolded);
        set_circle_size(circle);
        let button_height = setting_button_size().height.cast_signed();
        let line_h = circle
            .height
            .cast_signed()
            .max(button_height)
            .max(get_height(FontSize::FS_NORMAL))
            .wrapping_add(widget_dimensions().vsep_normal);
        set_line_height(line_h);

        self.gui_scale.set(gui_scale());
    }

    fn close(&self, w: WindowRef, _data: i32) {
        close_window_by_id(
            WindowClass::WC_CUSTOM_CURRENCY,
            WindowNumber::from_base(0),
            true,
            0,
        );
        if self.reload.get() {
            set_switch_mode(SwitchMode::SM_MENU);
        }
        w.base_close();
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_GO_CURRENCY_DROPDOWN => {
                Self::format_currency_label(self.settings_ptr.locale.currency.get())
            }

            WID_GO_AUTOSAVE_DROPDOWN => {
                let autosave = settings_client().gui.autosave_interval.get();
                let mut index = 0_usize;
                for minutes in AUTOSAVE_DROPDOWN_TO_MINUTES {
                    index += 1;
                    if autosave <= minutes {
                        break;
                    }
                }
                get_string(AUTOSAVE_DROPDOWN[index - 1], [])
            }

            WID_GO_LANG_DROPDOWN => {
                let cur = current_language().expect("a language is loaded");
                header_bytes(&cur.header.own_name).to_vec()
            }
            WID_GO_BASE_GRF_DROPDOWN => get_list_label(
                used_base_set(BaseSetKind::GRAPHICS).expect("a graphics set is active"),
            ),
            WID_GO_BASE_SFX_DROPDOWN => {
                get_list_label(used_base_set(BaseSetKind::SOUNDS).expect("a sounds set is active"))
            }
            WID_GO_BASE_MUSIC_DROPDOWN => {
                get_list_label(used_base_set(BaseSetKind::MUSIC).expect("a music set is active"))
            }
            WID_GO_REFRESH_RATE_DROPDOWN => get_string(
                STR_GAME_OPTIONS_REFRESH_RATE_ITEM,
                [int_param(i64::from(
                    settings_client().gui.refresh_rate.get(),
                ))],
            ),
            WID_GO_RESOLUTION_DROPDOWN => {
                let current_resolution = get_current_resolution_index();
                if let Some(res) = resolution_at(current_resolution) {
                    get_string(
                        STR_GAME_OPTIONS_RESOLUTION_ITEM,
                        [
                            int_param(i64::from(res.width)),
                            int_param(i64::from(res.height)),
                        ],
                    )
                } else {
                    get_string(STR_GAME_OPTIONS_RESOLUTION_OTHER, [])
                }
            }

            WID_GO_SOCIAL_PLUGIN_TITLE
            | WID_GO_SOCIAL_PLUGIN_PLATFORM
            | WID_GO_SOCIAL_PLUGIN_STATE => self.social_plugins.get_widget_string(widget),

            WID_GO_RESTRICT_DROPDOWN => {
                let mode = self.filter.with(|filter| filter.mode);
                get_string(
                    GAME_SETTINGS_RESTRICT_DROPDOWN[usize::from(mode.to_underlying())],
                    [],
                )
            }

            WID_GO_TYPE_DROPDOWN => {
                let menu = game_mode() == GameMode::GM_MENU;
                let filter_type = self.filter.with(|filter| filter.r#type);
                let str = match filter_type {
                    SettingType::ST_GAME => {
                        if menu {
                            STR_CONFIG_SETTING_TYPE_DROPDOWN_GAME_MENU
                        } else {
                            STR_CONFIG_SETTING_TYPE_DROPDOWN_GAME_INGAME
                        }
                    }
                    SettingType::ST_COMPANY => {
                        if menu {
                            STR_CONFIG_SETTING_TYPE_DROPDOWN_COMPANY_MENU
                        } else {
                            STR_CONFIG_SETTING_TYPE_DROPDOWN_COMPANY_INGAME
                        }
                    }
                    SettingType::ST_CLIENT => STR_CONFIG_SETTING_TYPE_DROPDOWN_CLIENT,
                    _ => STR_CONFIG_SETTING_TYPE_DROPDOWN_ALL,
                };
                get_string(str, [])
            }

            WID_GO_SURVEY_PARTICIPATE_TEXT
            | WID_GO_GUI_SCALE_AUTO_TEXT
            | WID_GO_GUI_SCALE_BEVEL_TEXT
            | WID_GO_GUI_FONT_SPRITE_TEXT
            | WID_GO_GUI_FONT_AA_TEXT
            | WID_GO_FULLSCREEN_TEXT
            | WID_GO_VIDEO_ACCEL_TEXT
            | WID_GO_VIDEO_VSYNC_TEXT => Self::get_toggle_widget_string(w, widget),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let normal_selected = TextStyle {
            colour: GAME_OPTIONS_SELECTED,
            align: StringAlignment::SA_LEFT,
            underline: false,
            fontsize: FontSize::FS_NORMAL,
        };
        match widget {
            WID_GO_BASE_GRF_DESCRIPTION
            | WID_GO_BASE_SFX_DESCRIPTION
            | WID_GO_BASE_MUSIC_DESCRIPTION => {
                let kind = match widget {
                    WID_GO_BASE_GRF_DESCRIPTION => BaseSetKind::GRAPHICS,
                    WID_GO_BASE_SFX_DESCRIPTION => BaseSetKind::SOUNDS,
                    _ => BaseSetKind::MUSIC,
                };
                let isocode = current_language_isocode();
                let desc = used_base_set(kind)
                    .expect("a base set is active")
                    .get_description(header_bytes(&isocode));
                let text = get_string(STR_JUST_RAW_STRING, [StringParameterData::String(desc)]);
                draw_string_multi_line(r, &text, normal_selected);
            }

            WID_GO_GUI_SCALE | WID_GO_BASE_SFX_VOLUME | WID_GO_BASE_MUSIC_VOLUME => {
                self.draw_slider(r, widget);
            }

            WID_GO_VIDEO_DRIVER_INFO => {
                let info = get_info_string();
                let text = get_string(
                    STR_GAME_OPTIONS_VIDEO_DRIVER_INFO,
                    [StringParameterData::String(&info)],
                );
                draw_string_multi_line(r, &text, normal_selected);
            }

            WID_GO_OPTIONSPANEL => self.draw_options_panel(w, r),
            WID_GO_SETTING_PROPERTIES => self.draw_setting_properties(r),
            WID_GO_HELP_TEXT => self.draw_help_text(w, r),

            _ => {}
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_GO_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_GO_OPTIONSPANEL,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
        self.update_help_text_size(w);

        let mut changed = false;
        let isocode_buf = current_language_isocode();
        let isocode = header_bytes(&isocode_buf);

        for (widget, kind) in [
            (WID_GO_BASE_GRF_DESCRIPTION, BaseSetKind::GRAPHICS),
            (WID_GO_BASE_SFX_DESCRIPTION, BaseSetKind::SOUNDS),
            (WID_GO_BASE_MUSIC_DESCRIPTION, BaseSetKind::MUSIC),
        ] {
            let wid = w
                .widget(widget)
                .expect("base set description widget exists");
            let mut y = 0_i32;
            for i in 0..get_num_sets(kind) {
                let desc = base_set(kind, i).get_description(isocode);
                let str = get_string(STR_JUST_RAW_STRING, [StringParameterData::String(desc)]);
                y = y.max(get_string_height(
                    &str,
                    wid.current_x().cast_signed(),
                    FontSize::FS_NORMAL,
                ));
            }
            changed |= wid.update_vertical_size(y.cast_unsigned());
        }

        let wid = w
            .widget(WID_GO_VIDEO_DRIVER_INFO)
            .expect("video driver info widget exists");
        let info = get_info_string();
        let str = get_string(
            STR_GAME_OPTIONS_VIDEO_DRIVER_INFO,
            [StringParameterData::String(&info)],
        );
        let y = get_string_height(&str, wid.current_x().cast_signed(), FontSize::FS_NORMAL);
        changed |= wid.update_vertical_size(y.cast_unsigned());

        if changed {
            w.re_init(0, 0, w.flags().test(WindowFlag::Centred));
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_GO_TEXT_SFX_VOLUME | WID_GO_TEXT_MUSIC_VOLUME => {
                let sfx = get_string(STR_GAME_OPTIONS_SFX_VOLUME, []);
                let music = get_string(STR_GAME_OPTIONS_MUSIC_VOLUME, []);
                let mut d = maxdim(
                    get_string_bounding_box(&sfx, FontSize::FS_NORMAL),
                    get_string_bounding_box(&music, FontSize::FS_NORMAL),
                );
                d.width = d.width.wrapping_add(size.padding.width);
                d.height = d.height.wrapping_add(size.padding.height);
                size.size = maxdim(size.size, d);
            }

            WID_GO_CURRENCY_DROPDOWN
            | WID_GO_AUTOSAVE_DROPDOWN
            | WID_GO_LANG_DROPDOWN
            | WID_GO_RESOLUTION_DROPDOWN
            | WID_GO_REFRESH_RATE_DROPDOWN
            | WID_GO_BASE_GRF_DROPDOWN
            | WID_GO_BASE_SFX_DROPDOWN
            | WID_GO_BASE_MUSIC_DROPDOWN => {
                let (list, _) = self.build_drop_down_list(widget);
                size.size.width = size
                    .size
                    .width
                    .max(list.get_dimension().width.wrapping_add(size.padding.width));
            }

            WID_GO_OPTIONSPANEL => {
                let lh = line_height().cast_unsigned();
                size.fill.height = lh;
                size.resize.height = lh;
                size.resize.width = 1;

                size.size.height = 8_u32
                    .wrapping_mul(size.resize.height)
                    .wrapping_add(widget_dimensions().framerect.vertical());
            }

            WID_GO_SETTING_PROPERTIES => {
                const SETTING_TYPES: [StringID; 5] = [
                    STR_CONFIG_SETTING_TYPE_CLIENT,
                    STR_CONFIG_SETTING_TYPE_COMPANY_MENU,
                    STR_CONFIG_SETTING_TYPE_COMPANY_INGAME,
                    STR_CONFIG_SETTING_TYPE_GAME_MENU,
                    STR_CONFIG_SETTING_TYPE_GAME_INGAME,
                ];
                for setting_type in SETTING_TYPES {
                    let text = get_string(STR_CONFIG_SETTING_TYPE, [str_param(setting_type)]);
                    let w = get_string_bounding_box(&text, FontSize::FS_NORMAL)
                        .width
                        .wrapping_add(size.padding.width);
                    size.size.width = size.size.width.max(w);
                }
                size.size.height =
                    2_u32.wrapping_mul(get_height(FontSize::FS_NORMAL).cast_unsigned());
            }

            WID_GO_HELP_TEXT => {
                size.size.height = NUM_DESCRIPTION_LINES
                    .wrapping_mul(get_height(FontSize::FS_NORMAL).cast_unsigned());
            }

            WID_GO_RESTRICT_CATEGORY | WID_GO_RESTRICT_TYPE => {
                let cat = get_string(STR_CONFIG_SETTING_RESTRICT_CATEGORY, []);
                let r#type = get_string(STR_CONFIG_SETTING_RESTRICT_TYPE, []);
                size.size.width = get_string_bounding_box(&cat, FontSize::FS_NORMAL)
                    .width
                    .max(get_string_bounding_box(&r#type, FontSize::FS_NORMAL).width);
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        if w.widget(WID_GO_TAB_SELECTION)
            .expect("tab selection exists")
            .shown_plane()
            != 4
        {
            w.draw_widgets();
            return;
        }

        if self.closing_dropdown.get() {
            self.closing_dropdown.set(false);
            let entry = self.valuedropdown_entry.take();
            native_assert!(entry.is_some());
            if let Some(entry) = entry {
                entry.set_buttons(SettingEntryFlags::EMPTY);
            }
        }

        // Reserve the correct number of lines for the 'some search results are hidden' notice in
        // the central settings display panel.
        let panel = w
            .widget(WID_GO_OPTIONSPANEL)
            .expect("options panel exists")
            .get_current_rect()
            .shrink(widget_dimensions().frametext);
        let warn_missing = self.warn_missing.get();
        let warn_str = StringID::from_base(
            STR_CONFIG_SETTING_CATEGORY_HIDES
                .base()
                .wrapping_sub(1)
                .wrapping_add(warn_missing.0),
        );
        let min_cat = self.filter.with(|filter| filter.min_cat);
        let new_warn_lines = if warn_missing == WarnHiddenResult::WHR_NONE {
            0
        } else {
            let text = get_string(
                warn_str,
                [str_param(
                    GAME_SETTINGS_RESTRICT_DROPDOWN[usize::from(min_cat.to_underlying())],
                )],
            );
            get_string_line_count(&text, panel.width())
        };
        let old_warn_lines = self.warn_lines.get();
        if old_warn_lines != new_warn_lines {
            let sb = w.scrollbar(WID_GO_SCROLLBAR);
            let count = sb
                .count()
                .wrapping_sub(old_warn_lines)
                .wrapping_add(new_warn_lines)
                .cast_unsigned();
            sb.set_count(count as usize);
            self.warn_lines.set(new_warn_lines);
        }

        w.draw_widgets();

        // Draw the 'some search results are hidden' notice.
        if warn_missing != WarnHiddenResult::WHR_NONE {
            let text = get_string(
                warn_str,
                [str_param(
                    GAME_SETTINGS_RESTRICT_DROPDOWN[usize::from(min_cat.to_underlying())],
                )],
            );
            let _ = draw_string_multi_line_with_clipping(
                panel.with_height(
                    self.warn_lines
                        .get()
                        .wrapping_mul(get_height(FontSize::FS_NORMAL)),
                    false,
                ),
                &text,
                TextStyle {
                    colour: TextColour::TC_BLACK,
                    align: StringAlignment::SA_CENTER,
                    underline: false,
                    fontsize: FontSize::FS_NORMAL,
                },
            );
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        if Self::click_base_set_textfile(w, widget) {
            return;
        }

        match widget {
            WID_GO_TAB_GENERAL | WID_GO_TAB_GRAPHICS | WID_GO_TAB_SOUND | WID_GO_TAB_ADVANCED
            | WID_GO_TAB_SOCIAL => {
                snd_click_beep();
                Self::set_tab(w, widget);
            }

            WID_GO_SURVEY_PARTICIPATE_BUTTON
            | WID_GO_SURVEY_LINK_BUTTON
            | WID_GO_SURVEY_PREVIEW_BUTTON
            | WID_GO_FULLSCREEN_BUTTON
            | WID_GO_VIDEO_ACCEL_BUTTON
            | WID_GO_VIDEO_VSYNC_BUTTON
            | WID_GO_GUI_SCALE_BEVEL_BUTTON
            | WID_GO_GUI_SCALE
            | WID_GO_GUI_SCALE_AUTO => {
                self.click_display_or_survey(w, pt, widget, click_count);
            }

            #[cfg(any(windows, feature = "freetype"))]
            WID_GO_GUI_FONT_SPRITE | WID_GO_GUI_FONT_AA => {
                Self::click_font_option(w, widget);
            }

            WID_GO_BASE_GRF_PARAMETERS
            | WID_GO_BASE_SFX_VOLUME
            | WID_GO_BASE_MUSIC_VOLUME
            | WID_GO_BASE_MUSIC_JUKEBOX
            | WID_GO_BASE_GRF_OPEN_URL
            | WID_GO_BASE_SFX_OPEN_URL
            | WID_GO_BASE_MUSIC_OPEN_URL
            | WID_GO_BASE_GRF_CONTENT_DOWNLOAD
            | WID_GO_BASE_SFX_CONTENT_DOWNLOAD
            | WID_GO_BASE_MUSIC_CONTENT_DOWNLOAD => {
                self.click_base_set_or_audio(w, pt, widget, click_count);
            }

            WID_GO_CURRENCY_DROPDOWN
            | WID_GO_AUTOSAVE_DROPDOWN
            | WID_GO_LANG_DROPDOWN
            | WID_GO_RESOLUTION_DROPDOWN
            | WID_GO_REFRESH_RATE_DROPDOWN
            | WID_GO_BASE_GRF_DROPDOWN
            | WID_GO_BASE_SFX_DROPDOWN
            | WID_GO_BASE_MUSIC_DROPDOWN => {
                let (list, selected) = self.build_drop_down_list(widget);
                if !list.is_empty() {
                    show_drop_down_list(w, list, selected, widget, 0, DropDownOptions::EMPTY);
                } else if widget == WID_GO_RESOLUTION_DROPDOWN {
                    show_simple_error(STR_ERROR_RESOLUTION_LIST_FAILED, WarningLevel::WL_ERROR);
                }
            }

            WID_GO_EXPAND_ALL
            | WID_GO_COLLAPSE_ALL
            | WID_GO_RESET_ALL
            | WID_GO_RESTRICT_DROPDOWN
            | WID_GO_TYPE_DROPDOWN => {
                self.click_settings_control(w, widget);
            }

            WID_GO_OPTIONSPANEL => {
                self.options_panel_click(w, pt);
            }

            _ => {}
        }
    }

    fn on_timeout(&self, w: WindowRef) {
        if let Some(entry) = self.clicked_entry.take() {
            // On timeout, release any depressed buttons
            entry.set_buttons(SettingEntryFlags::EMPTY);
            w.set_dirty();
        }
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        // The user pressed cancel
        let Some(str) = str else {
            return;
        };

        let entry = self
            .valuewindow_entry
            .get()
            .expect("valuewindow_entry is set when query finishes");
        let sd = entry.setting;

        let value = if str.is_empty() {
            sd.get_default_value()
        } else {
            let Some(mut llvalue) = parse_signed_integer_clamped_i64(str, 10) else {
                return;
            };

            // Save the correct currency-translated value
            if sd.test(SettingFlag::GuiCurrency) {
                llvalue /= i64::from(get_currency().rate());
            }

            clamp_to_i32(llvalue)
        };

        let _ = set_int_setting_value(sd, value, false);
        w.set_dirty();
    }

    fn on_mouse_loop(&self, w: WindowRef) {
        if left_button_down() || !self.gui_scale_changed.get() {
            return;
        }

        self.gui_scale_changed.set(false);
        set_gui_scale_cfg(self.gui_scale.get());

        if adjust_gui_zoom(false) {
            re_init_all_windows(true);
            w.set_widget_lowered_state(WID_GO_GUI_SCALE_AUTO, false);
            w.set_dirty();
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "dropdown result indices match the original enum/vector indices"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        match widget {
            WID_GO_CURRENCY_DROPDOWN => {
                // Currency
                if index == i32::from(Currencies::CURRENCY_CUSTOM.to_underlying()) {
                    show_cust_currency();
                }
                self.settings_ptr.locale.currency.set(index as u8);
                re_init_all_windows(false);
            }

            WID_GO_AUTOSAVE_DROPDOWN => {
                // Autosave options
                settings_client()
                    .gui
                    .autosave_interval
                    .set(AUTOSAVE_DROPDOWN_TO_MINUTES[index as usize]);
                change_autosave_frequency(false);
                w.set_dirty();
            }

            WID_GO_LANG_DROPDOWN => {
                // Change interface language
                let _ = read_language_pack(&languages()[index as usize]);
                close_window_by_class(WindowClass::WC_QUERY_STRING, 0);
                check_for_missing_glyphs(None);
                clear_all_cached_names(shared());
                update_all_virt_coords(shared());
                check_blitter();
                re_init_all_windows(false);
            }

            WID_GO_RESOLUTION_DROPDOWN => {
                // Change resolution
                if let Some(res) = resolution_at(index.cast_unsigned() as usize)
                    && change_res_in_game(res.width.cast_signed(), res.height.cast_signed())
                {
                    w.set_dirty();
                }
            }

            WID_GO_REFRESH_RATE_DROPDOWN => {
                let rate = with_refresh_rates(|rates| {
                    *rates
                        .iter()
                        .nth(index as usize)
                        .expect("refresh rate index is valid")
                });
                settings_client().gui.refresh_rate.set(rate as u16);
                if rate > 60 {
                    // Show warning to the user that this refresh rate might not be suitable on
                    // larger maps with many NewGRFs and vehicles.
                    show_simple_error(STR_GAME_OPTIONS_REFRESH_RATE_WARNING, WarningLevel::WL_INFO);
                }
            }

            WID_GO_BASE_GRF_DROPDOWN => {
                if game_mode() == GameMode::GM_MENU {
                    close_window_by_class(WindowClass::WC_GRF_PARAMETERS, 0);
                    let _ = set_graphics_set_by_index(index);
                    self.reload.set(true);
                    w.invalidate_data(0, true);
                }
            }

            WID_GO_BASE_SFX_DROPDOWN => {
                change_sound_set(index);
            }

            WID_GO_BASE_MUSIC_DROPDOWN => {
                change_music_set(index);
            }

            WID_GO_RESTRICT_DROPDOWN | WID_GO_TYPE_DROPDOWN | WID_GO_SETTING_DROPDOWN => {
                self.select_settings_dropdown(w, widget, index);
            }

            _ => {}
        }
    }

    fn on_dropdown_close(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        index: i32,
        click_result: i32,
        instant_close: bool,
    ) {
        if widget == WID_GO_SETTING_DROPDOWN {
            // We cannot raise the dropdown button just yet. OnClick needs some hint, whether
            // the same dropdown button was clicked again, and then not open the dropdown again.
            // So, we only remember that it was closed, and process it on the next OnPaint, which
            // is after OnClick.
            native_assert!(self.valuedropdown_entry.get().is_some());
            self.closing_dropdown.set(true);
            w.set_dirty();
        } else {
            // Normally the default implementation of OnDropdownClose() takes care of
            // a few things. We want that behaviour here too, but only for
            // "normal" dropdown boxes. The special dropdown boxes added for every
            // setting that needs one can't have this call.
            w.base_on_dropdown_close(pt, widget, index, click_result, instant_close);
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        Self::update_option_widget_states(w);

        // Update which settings are to be visible.
        let warn_missing = self.filter.with_mut(|filter| {
            let min_level = if filter.mode <= RestrictionMode::RM_ALL {
                filter.mode
            } else {
                RestrictionMode::RM_BASIC
            };
            filter.min_cat = min_level;
            filter.type_hides = false;
            get_settings_tree().update_filter_state(filter, false);

            if filter.string.is_empty() {
                WarnHiddenResult::WHR_NONE
            } else if min_level < filter.min_cat {
                if filter.type_hides {
                    WarnHiddenResult::WHR_CATEGORY_TYPE
                } else {
                    WarnHiddenResult::WHR_CATEGORY
                }
            } else if filter.type_hides {
                WarnHiddenResult::WHR_TYPE
            } else {
                WarnHiddenResult::WHR_NONE
            }
        });
        self.warn_missing.set(warn_missing);
        let count = get_settings_tree()
            .length()
            .cast_signed()
            .wrapping_add(self.warn_lines.get())
            .cast_unsigned();
        w.scrollbar(WID_GO_SCROLLBAR).set_count(count as usize);

        if let Some(last) = self.last_clicked.get()
            && !get_settings_tree().is_visible(last)
        {
            self.set_displayed_help_text(w, None);
        }

        let mut all_folded = true;
        let mut all_unfolded = true;
        get_settings_tree().get_folding_state(&mut all_folded, &mut all_unfolded);
        w.set_widget_disabled_state(WID_GO_EXPAND_ALL, all_unfolded);
        w.set_widget_disabled_state(WID_GO_COLLAPSE_ALL, all_folded);
    }

    fn on_editbox_changed(&self, w: WindowRef, wid: WidgetID) {
        if wid == WID_GO_FILTER {
            let unfold = self.filter.with_mut(|filter| {
                self.filter_editbox.set_filter_term_of(&mut filter.string);
                !filter.string.is_empty() && !self.manually_changed_folding.get()
            });
            if unfold {
                // User never expanded/collapsed single pages and entered a filter term.
                // Expand everything, to save weird expand clicks.
                get_settings_tree().unfold_all();
            }
            w.invalidate_data(0, true);
        }
    }
}

/// `_nested_game_options_widgets`, parameterized on whether the TrueType font rows are included.
/// Live builds gate those rows strictly on `any(windows, feature = "freetype")`; under `cfg(test)`
/// a second full-font description is built from the same parts for `desc_text`.
#[rustfmt::skip]
macro_rules! game_options_widgets {
    (with_fonts) => {
        game_options_widgets!(@build
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_BOOLBTN, GAME_OPTIONS_BACKGROUND, WID_GO_GUI_FONT_SPRITE), set_alternate_colour_tip(GAME_OPTIONS_BUTTON, STR_GAME_OPTIONS_GUI_FONT_SPRITE_TOOLTIP),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_GUI_FONT_SPRITE_TEXT), set_fill(1, 0), set_resize(1, 0), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                nwidget_id(WidgetType::WWT_BOOLBTN, GAME_OPTIONS_BACKGROUND, WID_GO_GUI_FONT_AA), set_alternate_colour_tip(GAME_OPTIONS_BUTTON, STR_GAME_OPTIONS_GUI_FONT_AA_TOOLTIP),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_GUI_FONT_AA_TEXT), set_fill(1, 0), set_resize(1, 0), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
            end_container(),
        )
    };
    (without_fonts) => {
        game_options_widgets!(@build)
    };
    (@build $($font_rows:expr,)*) => {
        &[
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget(WidgetType::WWT_CLOSEBOX, GAME_OPTIONS_BACKGROUND),
                nwidget(WidgetType::WWT_CAPTION, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
                nwidget(WidgetType::WWT_DEFSIZEBOX, GAME_OPTIONS_BACKGROUND),
            end_container(),
            nwidget(WidgetType::WWT_PANEL, GAME_OPTIONS_BACKGROUND),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_padding_rect(WidgetDimensions::UNSCALED.sparse),
                    nwidget_id(WidgetType::WWT_TEXTBTN, GAME_OPTIONS_BUTTON, WID_GO_TAB_GENERAL),  set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_GAME_OPTIONS_TAB_GENERAL, STR_GAME_OPTIONS_TAB_GENERAL_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, GAME_OPTIONS_BUTTON, WID_GO_TAB_GRAPHICS), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_GAME_OPTIONS_TAB_GRAPHICS, STR_GAME_OPTIONS_TAB_GRAPHICS_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, GAME_OPTIONS_BUTTON, WID_GO_TAB_SOUND),    set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_GAME_OPTIONS_TAB_SOUND, STR_GAME_OPTIONS_TAB_SOUND_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, GAME_OPTIONS_BUTTON, WID_GO_TAB_SOCIAL),   set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_GAME_OPTIONS_TAB_SOCIAL, STR_GAME_OPTIONS_TAB_SOCIAL_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_TEXTBTN, GAME_OPTIONS_BUTTON, WID_GO_TAB_ADVANCED), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_GAME_OPTIONS_TAB_ADVANCED, STR_GAME_OPTIONS_TAB_ADVANCED_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                end_container(),
            end_container(),
            nwidget(WidgetType::WWT_PANEL, GAME_OPTIONS_BACKGROUND),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_GO_TAB_SELECTION),
                    // General tab
                    ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize),
                        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_LANGUAGE, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL),
                                nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_LANG_DROPDOWN), set_tool_tip(STR_GAME_OPTIONS_LANGUAGE_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                            end_container(),

                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_AUTOSAVE_FRAME, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL),
                                nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_AUTOSAVE_DROPDOWN), set_tool_tip(STR_GAME_OPTIONS_AUTOSAVE_DROPDOWN_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                            end_container(),

                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_CURRENCY_UNITS_FRAME, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL),
                                nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_CURRENCY_DROPDOWN), set_tool_tip(STR_GAME_OPTIONS_CURRENCY_UNITS_DROPDOWN_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                            end_container(),

                            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_GO_SURVEY_SEL),
                                nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_PARTICIPATE_SURVEY_FRAME, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                        nwidget_id(WidgetType::WWT_BOOLBTN, GAME_OPTIONS_BACKGROUND, WID_GO_SURVEY_PARTICIPATE_BUTTON), set_alternate_colour_tip(GAME_OPTIONS_BUTTON, STR_GAME_OPTIONS_PARTICIPATE_SURVEY_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_SURVEY_PARTICIPATE_TEXT), set_fill(1, 0), set_resize(1, 0), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                    end_container(),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                                        nwidget_id(WidgetType::WWT_TEXTBTN, GAME_OPTIONS_BUTTON, WID_GO_SURVEY_PREVIEW_BUTTON), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_GAME_OPTIONS_PARTICIPATE_SURVEY_PREVIEW, STR_GAME_OPTIONS_PARTICIPATE_SURVEY_PREVIEW_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_TEXTBTN, GAME_OPTIONS_BUTTON, WID_GO_SURVEY_LINK_BUTTON), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_GAME_OPTIONS_PARTICIPATE_SURVEY_LINK, STR_GAME_OPTIONS_PARTICIPATE_SURVEY_LINK_TOOLTIP),
                                    end_container(),
                                end_container(),
                            end_container(),
                        end_container(),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 1), // Allows this pane to resize
                    end_container(),

                    // Graphics tab
                    ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize),
                        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_INTERFACE, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL),
                                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_GAME_OPTIONS_GUI_SCALE_FRAME, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GO_GUI_SCALE), set_minimal_text_lines(1, SLIDER_SPACING, FontSize::FS_SMALL), set_fill(1, 0), set_resize(1, 0), set_tool_tip(STR_GAME_OPTIONS_GUI_SCALE_TOOLTIP),
                                    end_container(),
                                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                        nwidget_id(WidgetType::WWT_BOOLBTN, GAME_OPTIONS_BACKGROUND, WID_GO_GUI_SCALE_AUTO), set_alternate_colour_tip(GAME_OPTIONS_BUTTON, STR_GAME_OPTIONS_GUI_SCALE_AUTO_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_GUI_SCALE_AUTO_TEXT), set_fill(1, 0), set_resize(1, 0), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                    end_container(),
                                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                        nwidget_id(WidgetType::WWT_BOOLBTN, GAME_OPTIONS_BACKGROUND, WID_GO_GUI_SCALE_BEVEL_BUTTON), set_alternate_colour_tip(GAME_OPTIONS_BUTTON, STR_GAME_OPTIONS_GUI_SCALE_BEVELS_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_GUI_SCALE_BEVEL_TEXT), set_fill(1, 0), set_resize(1, 0), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                    end_container(),
                                    $($font_rows,)*
                                end_container(),
                            end_container(),

                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_DISPLAY, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL),
                                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_GAME_OPTIONS_RESOLUTION, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                        nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_RESOLUTION_DROPDOWN), set_fill(1, 0), set_tool_tip(STR_GAME_OPTIONS_RESOLUTION_TOOLTIP),
                                    end_container(),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_GAME_OPTIONS_REFRESH_RATE, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                        nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_REFRESH_RATE_DROPDOWN), set_fill(1, 0), set_tool_tip(STR_GAME_OPTIONS_REFRESH_RATE_TOOLTIP),
                                    end_container(),
                                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                        nwidget_id(WidgetType::WWT_BOOLBTN, GAME_OPTIONS_BACKGROUND, WID_GO_FULLSCREEN_BUTTON), set_alternate_colour_tip(GAME_OPTIONS_BUTTON, STR_GAME_OPTIONS_FULLSCREEN_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_FULLSCREEN_TEXT), set_fill(1, 0), set_resize(1, 0), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                    end_container(),
                                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                        nwidget_id(WidgetType::WWT_BOOLBTN, GAME_OPTIONS_BACKGROUND, WID_GO_VIDEO_ACCEL_BUTTON), set_alternate_colour_tip(GAME_OPTIONS_BUTTON, STR_GAME_OPTIONS_VIDEO_ACCELERATION_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_VIDEO_ACCEL_TEXT), set_fill(1, 0), set_resize(1, 0), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                    end_container(),
                                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                        nwidget_id(WidgetType::WWT_BOOLBTN, GAME_OPTIONS_BACKGROUND, WID_GO_VIDEO_VSYNC_BUTTON), set_alternate_colour_tip(GAME_OPTIONS_BUTTON, STR_GAME_OPTIONS_VIDEO_VSYNC_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_VIDEO_VSYNC_TEXT), set_fill(1, 0), set_resize(1, 0), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                    end_container(),
                                    ncontainer(WidgetType::NWID_HORIZONTAL),
                                        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GO_VIDEO_DRIVER_INFO), set_minimal_text_lines(1, 0, FontSize::FS_NORMAL), set_fill(1, 0), set_resize(1, 0),
                                    end_container(),
                                end_container(),
                            end_container(),

                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_BASE_GRF, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0), set_fill(1, 0),
                                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                    nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_BASE_GRF_DROPDOWN), set_tool_tip(STR_GAME_OPTIONS_BASE_GRF_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_GRF_PARAMETERS), set_string_tip(STR_NEWGRF_SETTINGS_SET_PARAMETERS, STR_NULL),
                                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_GRF_CONTENT_DOWNLOAD), set_string_tip(STR_GAME_OPTIONS_ONLINE_CONTENT, STR_GAME_OPTIONS_ONLINE_CONTENT_TOOLTIP),
                                end_container(),
                                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_BASE_GRF_DESCRIPTION), set_string_tip(STR_EMPTY, STR_GAME_OPTIONS_BASE_GRF_DESCRIPTION_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                                ncontainer(WidgetType::NWID_VERTICAL),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_GRF_OPEN_URL), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_CONTENT_OPEN_URL, STR_CONTENT_OPEN_URL_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_GRF_TEXTFILE + TextfileType::TFT_README.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_README, STR_TEXTFILE_VIEW_README_TOOLTIP),
                                    end_container(),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_GRF_TEXTFILE + TextfileType::TFT_CHANGELOG.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_CHANGELOG, STR_TEXTFILE_VIEW_CHANGELOG_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_GRF_TEXTFILE + TextfileType::TFT_LICENSE.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_LICENCE, STR_TEXTFILE_VIEW_LICENCE_TOOLTIP),
                                    end_container(),
                                end_container(),
                            end_container(),
                        end_container(),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 1), // Allows this pane to resize
                    end_container(),

                    // Sound/Music tab
                    ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize),
                        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_VOLUME, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0),
                                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_TEXT_SFX_VOLUME), set_string_tip(STR_GAME_OPTIONS_SFX_VOLUME, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GO_BASE_SFX_VOLUME), set_minimal_text_lines(1, SLIDER_SPACING, FontSize::FS_SMALL), set_fill(1, 0), set_resize(1, 0), set_tool_tip(STR_MUSIC_TOOLTIP_DRAG_SLIDERS_TO_SET_MUSIC),
                                end_container(),
                                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                    nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_TEXT_MUSIC_VOLUME), set_string_tip(STR_GAME_OPTIONS_MUSIC_VOLUME, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GO_BASE_MUSIC_VOLUME), set_minimal_text_lines(1, SLIDER_SPACING, FontSize::FS_SMALL), set_fill(1, 0), set_resize(1, 0), set_tool_tip(STR_MUSIC_TOOLTIP_DRAG_SLIDERS_TO_SET_MUSIC),
                                end_container(),
                            end_container(),

                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_BASE_SFX, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                    nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_BASE_SFX_DROPDOWN), set_tool_tip(STR_GAME_OPTIONS_BASE_SFX_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_SFX_CONTENT_DOWNLOAD), set_string_tip(STR_GAME_OPTIONS_ONLINE_CONTENT, STR_GAME_OPTIONS_ONLINE_CONTENT_TOOLTIP),
                                end_container(),
                                nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GO_BASE_SFX_DESCRIPTION), set_minimal_text_lines(1, 0, FontSize::FS_NORMAL), set_tool_tip(STR_GAME_OPTIONS_BASE_SFX_DESCRIPTION_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                                ncontainer(WidgetType::NWID_VERTICAL),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_SFX_OPEN_URL), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_CONTENT_OPEN_URL, STR_CONTENT_OPEN_URL_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_SFX_TEXTFILE + TextfileType::TFT_README.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_README, STR_TEXTFILE_VIEW_README_TOOLTIP),
                                    end_container(),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_SFX_TEXTFILE + TextfileType::TFT_CHANGELOG.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_CHANGELOG, STR_TEXTFILE_VIEW_CHANGELOG_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_SFX_TEXTFILE + TextfileType::TFT_LICENSE.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_LICENCE, STR_TEXTFILE_VIEW_LICENCE_TOOLTIP),
                                    end_container(),
                                end_container(),
                            end_container(),

                            nwidget(WidgetType::WWT_FRAME, GAME_OPTIONS_BACKGROUND), set_string_tip(STR_GAME_OPTIONS_BASE_MUSIC, STR_NULL), set_text_style(GAME_OPTIONS_FRAME, FontSize::FS_NORMAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                    nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_BASE_MUSIC_DROPDOWN), set_tool_tip(STR_GAME_OPTIONS_BASE_MUSIC_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_MUSIC_CONTENT_DOWNLOAD), set_string_tip(STR_GAME_OPTIONS_ONLINE_CONTENT, STR_GAME_OPTIONS_ONLINE_CONTENT_TOOLTIP),
                                end_container(),
                                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GO_BASE_MUSIC_DESCRIPTION), set_minimal_text_lines(1, 0, FontSize::FS_NORMAL), set_tool_tip(STR_GAME_OPTIONS_BASE_MUSIC_DESCRIPTION_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                                    ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(0, 0, 1),
                                        nwidget_id(WidgetType::WWT_PUSHIMGBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_MUSIC_JUKEBOX), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_MUSIC, STR_TOOLBAR_TOOLTIP_SHOW_SOUND_MUSIC_WINDOW),
                                    end_container(),
                                end_container(),
                                ncontainer(WidgetType::NWID_VERTICAL),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_MUSIC_OPEN_URL), set_resize(1, 0), set_fill(1, 0), set_string_tip(STR_CONTENT_OPEN_URL, STR_CONTENT_OPEN_URL_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_MUSIC_TEXTFILE + TextfileType::TFT_README.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_README, STR_TEXTFILE_VIEW_README_TOOLTIP),
                                    end_container(),
                                    ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_MUSIC_TEXTFILE + TextfileType::TFT_CHANGELOG.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_CHANGELOG, STR_TEXTFILE_VIEW_CHANGELOG_TOOLTIP),
                                        nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_BASE_MUSIC_TEXTFILE + TextfileType::TFT_LICENSE.to_underlying() as WidgetID), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_TEXTFILE_VIEW_LICENCE, STR_TEXTFILE_VIEW_LICENCE_TOOLTIP),
                                    end_container(),
                                end_container(),
                            end_container(),
                        end_container(),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 1), // Allows this pane to resize
                    end_container(),

                    // Social tab
                    ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize),
                        nwidget_function(|| Some(make_nwidget_social_plugins())),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1), set_resize(1, 1), // Allows this pane to resize
                    end_container(),

                    // Advanced settings tab
                    ncontainer(WidgetType::NWID_VERTICAL), set_padding_rect(WidgetDimensions::UNSCALED.sparse_resize), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_RESTRICT_CATEGORY), set_string_tip(STR_CONFIG_SETTING_RESTRICT_CATEGORY, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_RESTRICT_DROPDOWN), set_tool_tip(STR_CONFIG_SETTING_RESTRICT_DROPDOWN_HELPTEXT), set_fill(1, 0), set_resize(1, 0),
                            end_container(),
                            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GO_RESTRICT_TYPE), set_string_tip(STR_CONFIG_SETTING_RESTRICT_TYPE, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                nwidget_id(WidgetType::WWT_DROPDOWN, GAME_OPTIONS_BUTTON, WID_GO_TYPE_DROPDOWN), set_tool_tip(STR_CONFIG_SETTING_TYPE_DROPDOWN_HELPTEXT), set_fill(1, 0), set_resize(1, 0),
                            end_container(),
                            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                                nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(0, 1), set_string_tip(STR_CONFIG_SETTING_FILTER_TITLE, STR_NULL), set_text_style(GAME_OPTIONS_LABEL, FontSize::FS_NORMAL),
                                nwidget_id(WidgetType::WWT_EDITBOX, GAME_OPTIONS_BACKGROUND, WID_GO_FILTER), set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                            end_container(),
                        end_container(),

                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_PANEL, GAME_OPTIONS_BACKGROUND, WID_GO_OPTIONSPANEL), set_fill(1, 1), set_resize(1, 1), set_scrollbar(WID_GO_SCROLLBAR),
                            end_container(),
                            nwidget_id(WidgetType::NWID_VSCROLLBAR, GAME_OPTIONS_BACKGROUND, WID_GO_SCROLLBAR),
                        end_container(),

                        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_EXPAND_ALL), set_string_tip(STR_CONFIG_SETTING_EXPAND_ALL, STR_NULL), set_fill(1, 0), set_resize(1, 0),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_COLLAPSE_ALL), set_string_tip(STR_CONFIG_SETTING_COLLAPSE_ALL, STR_NULL), set_fill(1, 0), set_resize(1, 0),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, GAME_OPTIONS_BUTTON, WID_GO_RESET_ALL), set_string_tip(STR_CONFIG_SETTING_RESET_ALL, STR_NULL), set_fill(1, 0), set_resize(1, 0),
                        end_container(),

                        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GO_SETTING_PROPERTIES), set_fill(1, 0), set_resize(1, 0),
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GO_HELP_TEXT), set_fill(1, 0), set_resize(1, 0), set_scrollbar(WID_GO_HELP_TEXT_SCROLL),
                            nwidget_id(WidgetType::NWID_VSCROLLBAR, GAME_OPTIONS_BACKGROUND, WID_GO_HELP_TEXT_SCROLL),
                        end_container(),
                    end_container(),
                end_container(),

                ncontainer(WidgetType::NWID_HORIZONTAL),
                    ncontainer(WidgetType::NWID_SPACER), set_fill(1, 0), set_resize(1, 0),
                    nwidget(WidgetType::WWT_RESIZEBOX, GAME_OPTIONS_BACKGROUND), set_resize_widget_type_tip(ResizeWidgetValues::RWV_HIDE_BEVEL, STR_TOOLTIP_RESIZE),
                end_container(),
            end_container(),
        ]
    };
}

/// `_nested_game_options_widgets` for this build configuration.
#[cfg(any(windows, feature = "freetype"))]
const NESTED_GAME_OPTIONS_WIDGETS: &[NWidgetPart] = game_options_widgets!(with_fonts);
/// `_nested_game_options_widgets` for builds without TrueType fonts.
#[cfg(not(any(windows, feature = "freetype")))]
const NESTED_GAME_OPTIONS_WIDGETS: &[NWidgetPart] = game_options_widgets!(without_fonts);

/// `_game_options_desc`.
pub(crate) static GAME_OPTIONS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "game_options",
    (0, 0),
    WindowClass::WC_GAME_OPTIONS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_GAME_OPTIONS_WIDGETS,
);

/// Full-font `_game_options_desc` built from the same parts for `desc_text`, which compares
/// against the `FreeType` oracle even when `cargo test` runs without `freetype`.
#[cfg(test)]
pub(crate) static GAME_OPTIONS_DESC_WITH_FONTS: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "game_options",
    (0, 0),
    WindowClass::WC_GAME_OPTIONS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    game_options_widgets!(with_fonts),
);

/// `ShowGameOptions`: open the game options window.
pub(crate) fn show_game_options() {
    close_window_by_class(WindowClass::WC_GAME_OPTIONS, 0);
    GameOptionsWindow::open();
}
