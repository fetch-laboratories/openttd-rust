/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUIs for loading/saving games, scenarios, heightmaps, and town data (`src/fios_gui.cpp`).
//!
//! Rust owns [`SaveLoadWindow`], its four window descriptions, and the file-dialog path/sort
//! statics ([`FIOS_PATH_CHANGED`], [`SAVEGAME_SORT_DIRTY`], [`BACKGROUND_PATH`], and
//! [`BACKGROUND_FREE_SPACE`]), all accessed through [`GameState::take`]/[`GameState::put`] under
//! the game-state mutex without raw pointers or borrows spanning callbacks.

use crate::error_gui::{clear_error_messages, show_error_message};
use crate::genworld_gui::show_heightmap_load;
use crate::misc_gui::show_query;
use crate::network_content_gui::show_network_content_list_window;
use crate::newgrf_gui::settings::show_newgrf_settings;
use crate::newgrf_gui::show_missing_content_window;
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{
    Colours, Fill, FontSize, StringAlignment, TextColour, WindowKeyCodes,
};
use openttd_kernels::gui_api::{
    AbstractFileType, AspectFlag, AspectFlags, CmdPause, ColourShade, CommandCallback, ContentType,
    DetailedFileType, ErrorMessageData, EventState, FiosItems, GRFListCompatibility, GameState,
    HighLightStyle, LoadCheckPreview, NWidContainerFlag, NWidContainerFlags, NWidgetPart, PAL_NONE,
    PC_BLACK, PC_DARK_BLUE, PC_VERY_DARK_BLUE, Point, PostedCommand, QueryCallback,
    QueryCallbackProc, QueryString, Rect, RustWindowDesc, SPR_CURSOR_ZZZ, SPR_HOUSE_ICON,
    SZSP_HORIZONTAL, SaveLoadInvalidateWindowData, SaveLoadOperation, SortButtonState, SortingBits,
    StringFilter, Subdirectory, TextStyle, WarningLevel, WidgetDimensions, WidgetID, WidgetSize,
    WidgetType, WindowCell, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, build_file_list, clear_load_check_data, close_window_by_id,
    convert_ymd_to_date, decoded, draw_string, draw_string_in, draw_string_multi_line,
    fio_check_file_exists, fio_find_directory, fio_remove, fios_browse_to, fios_get_current_path,
    fios_get_disk_free_space, fios_make_heightmap_name, fios_make_savegame_name, game_mode,
    generate_default_save_name, get_colour_gradient, get_encoded_string, get_height, get_string,
    get_string_id_bounding_box, gfx_fill_rect, load_check_companies, load_check_grfconfig,
    load_check_preview, load_check_status, load_town_data, maxdim, network_available, networking,
    new_window, personal_dir, reset_object_to_place, save_or_load_check, savegame_sort_order,
    set_file_to_saveload, set_file_to_saveload_name, set_object_to_place, set_savegame_sort_order,
    set_switch_mode, settings_client, settings_game, sort_button_width, sort_items,
    startup_engines_all, user_is_allowed_to_change_newgrfs, widget_dimensions,
};
use openttd_kernels::landscape_type::{LandscapeType, NUM_LANDSCAPE};
use openttd_kernels::openttd::{GameMode, PauseMode, SwitchMode};
use openttd_kernels::services_assert::{native_assert, not_reached};
use openttd_kernels::strings_type::StringParameterData::{Integer, String};
use openttd_kernels::strings_type::{EncodedString, StringID};
use openttd_kernels::table::strings::{
    STR_CLIMATE_TEMPERATE_LANDSCAPE, STR_ERROR_UNABLE_TO_DELETE_FILE,
    STR_ERROR_UNABLE_TO_READ_DRIVE, STR_INTRO_ONLINE_CONTENT, STR_INTRO_TOOLTIP_ONLINE_CONTENT,
    STR_JUST_RAW_STRING, STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP,
    STR_MAPGEN_NEWGRF_SETTINGS, STR_MAPGEN_NEWGRF_SETTINGS_TOOLTIP, STR_NETWORK_ERROR_NOTAVAILABLE,
    STR_NETWORK_SERVER_LIST_CURRENT_DATE, STR_NETWORK_SERVER_LIST_LANDSCAPE,
    STR_NETWORK_SERVER_LIST_MAP_SIZE, STR_NETWORK_SERVER_LIST_START_DATE,
    STR_NEWGRF_LIST_ALL_FOUND, STR_NEWGRF_LIST_NONE,
    STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_BUTTON,
    STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_TOOLTIP, STR_NULL, STR_SAVELOAD_BYTES_FREE,
    STR_SAVELOAD_DELETE_BUTTON, STR_SAVELOAD_DELETE_TITLE, STR_SAVELOAD_DELETE_TOOLTIP,
    STR_SAVELOAD_DELETE_WARNING, STR_SAVELOAD_DETAIL_CAPTION, STR_SAVELOAD_DETAIL_COMPANY_INDEX,
    STR_SAVELOAD_DETAIL_GRFSTATUS, STR_SAVELOAD_DETAIL_NOT_AVAILABLE, STR_SAVELOAD_EDITBOX_TOOLTIP,
    STR_SAVELOAD_FILTER_TITLE, STR_SAVELOAD_HOME_BUTTON_TOOLTIP, STR_SAVELOAD_LIST_TOOLTIP,
    STR_SAVELOAD_LOAD_BUTTON, STR_SAVELOAD_LOAD_CAPTION, STR_SAVELOAD_LOAD_HEIGHTMAP,
    STR_SAVELOAD_LOAD_HEIGHTMAP_TOOLTIP, STR_SAVELOAD_LOAD_SCENARIO, STR_SAVELOAD_LOAD_TOOLTIP,
    STR_SAVELOAD_LOAD_TOWN_DATA, STR_SAVELOAD_LOAD_TOWN_DATA_TOOLTIP, STR_SAVELOAD_OSKTITLE,
    STR_SAVELOAD_OVERWRITE_TITLE, STR_SAVELOAD_OVERWRITE_WARNING, STR_SAVELOAD_SAVE_BUTTON,
    STR_SAVELOAD_SAVE_CAPTION, STR_SAVELOAD_SAVE_HEIGHTMAP, STR_SAVELOAD_SAVE_SCENARIO,
    STR_SAVELOAD_SAVE_TOOLTIP, STR_SORT_BY_CAPTION_DATE, STR_SORT_BY_CAPTION_NAME,
    STR_TOOLTIP_SORT_ORDER,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_padding, set_pip, set_resize, set_scrollbar, set_sprite_tip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_SL_BACKGROUND, WID_SL_CAPTION, WID_SL_CONTENT_DOWNLOAD, WID_SL_CONTENT_DOWNLOAD_SEL,
    WID_SL_DELETE_SELECTION, WID_SL_DETAILS, WID_SL_DRIVES_DIRECTORIES_LIST,
    WID_SL_FILE_BACKGROUND, WID_SL_FILTER, WID_SL_HOME_BUTTON, WID_SL_LOAD_BUTTON,
    WID_SL_MISSING_NEWGRFS, WID_SL_NEWGRF_INFO, WID_SL_SAVE_GAME, WID_SL_SAVE_OSK_TITLE,
    WID_SL_SCROLLBAR, WID_SL_SORT_BYDATE, WID_SL_SORT_BYNAME,
};
use std::cell::Cell;

/// `_fios_path_changed`.
static FIOS_PATH_CHANGED: GameState<bool> = GameState::new(false);
/// `_savegame_sort_dirty`.
static SAVEGAME_SORT_DIRTY: GameState<bool> = GameState::new(false);
/// `path` in `SaveLoadWindow::DrawWidget(WID_SL_BACKGROUND)`: cached current directory text.
static BACKGROUND_PATH: GameState<Vec<u8>> = GameState::new(Vec::new());
/// `free_space` in `SaveLoadWindow::DrawWidget(WID_SL_BACKGROUND)`: cached drive free bytes.
static BACKGROUND_FREE_SPACE: GameState<Option<u64>> = GameState::new(None);

const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);
const ASPECT_RESIZE_X: AspectFlags = AspectFlags::from_element(AspectFlag::ResizeX);

/// Load game/scenario with optional content download (`_nested_load_dialog_widgets`).
#[rustfmt::skip]
const NESTED_LOAD_DIALOG_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_SL_CAPTION),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
    end_container(),
    // Current directory and free space
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_BACKGROUND), set_fill(1, 0), set_resize(1, 0),
    end_container(),

    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        // Left side : filter box and available files
        ncontainer(WidgetType::NWID_VERTICAL),
            // Filter box with label
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), set_resize(1, 1),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_padding(WidgetDimensions::UNSCALED.framerect.top, 0, WidgetDimensions::UNSCALED.framerect.bottom, 0),
                        set_pip(WidgetDimensions::UNSCALED.frametext.left, WidgetDimensions::UNSCALED.frametext.right, 0),
                    nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(0, 1), set_string_tip(STR_SAVELOAD_FILTER_TITLE, STR_NULL),
                    nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_SL_FILTER), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
                end_container(),
            end_container(),
            // Sort buttons
            ncontainer(WidgetType::NWID_HORIZONTAL),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SORT_BYNAME), set_string_tip(STR_SORT_BY_CAPTION_NAME, STR_TOOLTIP_SORT_ORDER), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SORT_BYDATE), set_string_tip(STR_SORT_BY_CAPTION_DATE, STR_TOOLTIP_SORT_ORDER), set_fill(1, 0), set_resize(1, 0),
                end_container(),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SL_HOME_BUTTON), set_aspect(1.0, ASPECT_RESIZE_X), set_sprite_tip(SPR_HOUSE_ICON, STR_SAVELOAD_HOME_BUTTON_TOOLTIP),
            end_container(),
            // Files
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_FILE_BACKGROUND),
                    nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_GREY, WID_SL_DRIVES_DIRECTORIES_LIST), set_fill(1, 1), set_padding(2, 2, 2, 2),
                            set_tool_tip(STR_SAVELOAD_LIST_TOOLTIP), set_resize(1, 10), set_scrollbar(WID_SL_SCROLLBAR),
                    end_container(),
                end_container(),
                nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SL_SCROLLBAR),
            end_container(),
            // Online Content button
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_SL_CONTENT_DOWNLOAD_SEL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_CONTENT_DOWNLOAD), set_resize(1, 0),
                        set_string_tip(STR_INTRO_ONLINE_CONTENT, STR_INTRO_TOOLTIP_ONLINE_CONTENT),
            end_container(),
        end_container(),

        // Right side : game details
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_DETAILS), set_resize(1, 1), set_fill(1, 1),
            end_container(),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_MISSING_NEWGRFS), set_string_tip(STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_BUTTON, STR_NEWGRF_SETTINGS_FIND_MISSING_CONTENT_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_NEWGRF_INFO), set_string_tip(STR_MAPGEN_NEWGRF_SETTINGS, STR_MAPGEN_NEWGRF_SETTINGS_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_LOAD_BUTTON), set_string_tip(STR_SAVELOAD_LOAD_BUTTON, STR_SAVELOAD_LOAD_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                end_container(),
                nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
            end_container(),
        end_container(),
    end_container(),
];

/// Load heightmap with content download (`_nested_load_heightmap_dialog_widgets`).
#[rustfmt::skip]
const NESTED_LOAD_HEIGHTMAP_DIALOG_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_SL_CAPTION),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
    end_container(),
    // Current directory and free space
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_BACKGROUND), set_fill(1, 0), set_resize(1, 0),
    end_container(),

    // Filter box with label
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), set_resize(1, 1),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_padding(WidgetDimensions::UNSCALED.framerect.top, 0, WidgetDimensions::UNSCALED.framerect.bottom, 0),
                set_pip(WidgetDimensions::UNSCALED.frametext.left, WidgetDimensions::UNSCALED.frametext.right, 0),
            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(0, 1), set_string_tip(STR_SAVELOAD_FILTER_TITLE, STR_NULL),
            nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_SL_FILTER), set_fill(1, 0), set_resize(1, 0),
                    set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
        end_container(),
    end_container(),
    // Sort Buttons
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SORT_BYNAME), set_string_tip(STR_SORT_BY_CAPTION_NAME, STR_TOOLTIP_SORT_ORDER), set_fill(1, 0), set_resize(1, 0),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SORT_BYDATE), set_string_tip(STR_SORT_BY_CAPTION_DATE, STR_TOOLTIP_SORT_ORDER), set_fill(1, 0), set_resize(1, 0),
        end_container(),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SL_HOME_BUTTON), set_aspect(1.0, ASPECT_RESIZE_X), set_sprite_tip(SPR_HOUSE_ICON, STR_SAVELOAD_HOME_BUTTON_TOOLTIP),
    end_container(),
    // Files
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_FILE_BACKGROUND),
            nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_GREY, WID_SL_DRIVES_DIRECTORIES_LIST), set_fill(1, 1), set_padding(2, 2, 2, 2),
                    set_tool_tip(STR_SAVELOAD_LIST_TOOLTIP), set_resize(1, 10), set_scrollbar(WID_SL_SCROLLBAR),
            end_container(),
        end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SL_SCROLLBAR),
    end_container(),
    // Online Content and Load button
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_CONTENT_DOWNLOAD), set_resize(1, 0), set_fill(1, 0),
                set_string_tip(STR_INTRO_ONLINE_CONTENT, STR_INTRO_TOOLTIP_ONLINE_CONTENT),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_LOAD_BUTTON), set_resize(1, 0), set_fill(1, 0),
                set_string_tip(STR_SAVELOAD_LOAD_BUTTON, STR_SAVELOAD_LOAD_HEIGHTMAP_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// Load town data (`_nested_load_town_data_dialog_widgets`).
#[rustfmt::skip]
const NESTED_LOAD_TOWN_DATA_DIALOG_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_SL_CAPTION),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
    end_container(),
    // Current directory and free space
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_BACKGROUND), set_fill(1, 0), set_resize(1, 0), end_container(),

    // Filter box with label
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), set_resize(1, 1),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_padding(WidgetDimensions::UNSCALED.framerect.top, 0, WidgetDimensions::UNSCALED.framerect.bottom, 0),
                set_pip(WidgetDimensions::UNSCALED.frametext.left, WidgetDimensions::UNSCALED.frametext.right, 0),
            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(0, 1), set_string_tip(STR_SAVELOAD_FILTER_TITLE, STR_NULL),
            nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_SL_FILTER), set_fill(1, 0), set_resize(1, 0), set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
        end_container(),
    end_container(),
    // Sort Buttons
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SORT_BYNAME), set_string_tip(STR_SORT_BY_CAPTION_NAME, STR_TOOLTIP_SORT_ORDER), set_fill(1, 0), set_resize(1, 0),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SORT_BYDATE), set_string_tip(STR_SORT_BY_CAPTION_DATE, STR_TOOLTIP_SORT_ORDER), set_fill(1, 0), set_resize(1, 0),
        end_container(),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SL_HOME_BUTTON), set_aspect(1.0, ASPECT_RESIZE_X), set_sprite_tip(SPR_HOUSE_ICON, STR_SAVELOAD_HOME_BUTTON_TOOLTIP),
    end_container(),
    // Files
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_FILE_BACKGROUND),
            nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_GREY, WID_SL_DRIVES_DIRECTORIES_LIST), set_fill(1, 1), set_padding(2, 2, 2, 2),
                    set_tool_tip(STR_SAVELOAD_LIST_TOOLTIP), set_resize(1, 10), set_scrollbar(WID_SL_SCROLLBAR), end_container(),
        end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SL_SCROLLBAR),
    end_container(),
    // Load button
    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_LOAD_BUTTON), set_resize(1, 0), set_fill(1, 0),
                set_string_tip(STR_SAVELOAD_LOAD_BUTTON, STR_SAVELOAD_LOAD_TOWN_DATA_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// Save game/scenario (`_nested_save_dialog_widgets`).
#[rustfmt::skip]
const NESTED_SAVE_DIALOG_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_SL_CAPTION),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
    end_container(),
    // Current directory and free space
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_BACKGROUND), set_fill(1, 0), set_resize(1, 0),
    end_container(),

    ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
        // Left side : filter box and available files
        ncontainer(WidgetType::NWID_VERTICAL),
            // Filter box with label
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_fill(1, 1), set_resize(1, 1),
                ncontainer(WidgetType::NWID_HORIZONTAL), set_padding(WidgetDimensions::UNSCALED.framerect.top, 0, WidgetDimensions::UNSCALED.framerect.bottom, 0),
                        set_pip(WidgetDimensions::UNSCALED.frametext.left, WidgetDimensions::UNSCALED.frametext.right, 0),
                    nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_fill(0, 1), set_string_tip(STR_SAVELOAD_FILTER_TITLE, STR_NULL),
                    nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_SL_FILTER), set_fill(1, 0), set_resize(1, 0),
                            set_string_tip(STR_LIST_FILTER_OSKTITLE, STR_LIST_FILTER_TOOLTIP),
                end_container(),
            end_container(),
            // Sort buttons
            ncontainer(WidgetType::NWID_HORIZONTAL),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SORT_BYNAME), set_string_tip(STR_SORT_BY_CAPTION_NAME, STR_TOOLTIP_SORT_ORDER), set_fill(1, 0), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SORT_BYDATE), set_string_tip(STR_SORT_BY_CAPTION_DATE, STR_TOOLTIP_SORT_ORDER), set_fill(1, 0), set_resize(1, 0),
                end_container(),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_SL_HOME_BUTTON), set_aspect(1.0, ASPECT_RESIZE_X), set_sprite_tip(SPR_HOUSE_ICON, STR_SAVELOAD_HOME_BUTTON_TOOLTIP),
            end_container(),
            // Files
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_FILE_BACKGROUND),
                    nwidget_id(WidgetType::WWT_INSET, Colours::COLOUR_GREY, WID_SL_DRIVES_DIRECTORIES_LIST), set_padding(2, 2, 2, 2),
                            set_tool_tip(STR_SAVELOAD_LIST_TOOLTIP), set_resize(1, 10), set_scrollbar(WID_SL_SCROLLBAR),
                    end_container(),
                end_container(),
                nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_SL_SCROLLBAR),
            end_container(),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
                nwidget_id(WidgetType::WWT_EDITBOX, Colours::COLOUR_GREY, WID_SL_SAVE_OSK_TITLE), set_padding(2, 2, 2, 2), set_fill(1, 0), set_resize(1, 0),
                        set_string_tip(STR_SAVELOAD_OSKTITLE, STR_SAVELOAD_EDITBOX_TOOLTIP),
            end_container(),
            // Save/delete buttons
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_DELETE_SELECTION), set_string_tip(STR_SAVELOAD_DELETE_BUTTON, STR_SAVELOAD_DELETE_TOOLTIP), set_fill(1, 0), set_resize(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_SL_SAVE_GAME),        set_string_tip(STR_SAVELOAD_SAVE_BUTTON, STR_SAVELOAD_SAVE_TOOLTIP),     set_fill(1, 0), set_resize(1, 0),
            end_container(),
        end_container(),

        // Right side : game details
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_SL_DETAILS), set_resize(1, 1), set_fill(1, 1),
            end_container(),
            ncontainer(WidgetType::NWID_HORIZONTAL),
                nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), set_fill(1, 1),
                end_container(),
                nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
            end_container(),
        end_container(),
    end_container(),
];

/// Text colours of [`DetailedFileType`] fios entries in the window (`_fios_colours`).
/// This should align with the `DetailedFileType` enum defined in `fileio_type.h`.
const FIOS_COLOURS: [TextColour; DetailedFileType::DFT_END.to_underlying() as usize] = [
    TextColour::TC_LIGHT_BROWN, // DFT_OLD_GAME_FILE
    TextColour::TC_ORANGE,      // DFT_GAME_FILE
    TextColour::TC_YELLOW,      // DFT_HEIGHTMAP_BMP
    TextColour::TC_ORANGE,      // DFT_HEIGHTMAP_PNG
    TextColour::TC_LIGHT_BROWN, // DFT_TOWN_DATA_JSON
    TextColour::TC_LIGHT_BLUE,  // DFT_FIOS_DRIVE
    TextColour::TC_DARK_GREEN,  // DFT_FIOS_PARENT
    TextColour::TC_DARK_GREEN,  // DFT_FIOS_DIR
    TextColour::TC_ORANGE,      // DFT_FIOS_DIRECT
];

/// `SortSaveGameList`: sort the collected list save games prior to displaying it in the save/load
/// gui.
fn sort_save_game_list(file_list: &mut FiosItems) {
    let mut sort_start: usize = 0;
    let mut sort_end: usize = 0;

    // Directories are always above the files (FIOS_TYPE_DIR)
    // Drives (A:\ (windows only) are always under the files (FIOS_TYPE_DRIVE)
    // Only sort savegames/scenarios, not directories
    for item in file_list.as_slice() {
        match item.r#type.detailed {
            DetailedFileType::DFT_FIOS_DIR | DetailedFileType::DFT_FIOS_PARENT => sort_start += 1,
            DetailedFileType::DFT_FIOS_DRIVE => sort_end += 1,
            _ => {}
        }
    }

    let end = file_list.len() - sort_end;
    sort_items(&mut file_list[sort_start..end], savegame_sort_order());
}

/// `SaveLoadWindow::EDITBOX_MAX_SIZE`.
const EDITBOX_MAX_SIZE: usize = 50;

/// `SaveLoadWindow::SaveGameConfirmationCallback`.
static SAVE_GAME_CONFIRMATION_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    // File name has already been written to _file_to_saveload
    if confirmed {
        set_switch_mode(SwitchMode::SM_SAVE_GAME);
    }
});

/// `SaveLoadWindow::SaveHeightmapConfirmationCallback`.
static SAVE_HEIGHTMAP_CONFIRMATION_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    // File name has already been written to _file_to_saveload
    if confirmed {
        set_switch_mode(SwitchMode::SM_SAVE_HEIGHTMAP);
    }
});

/// Report a simple error message.
fn show_error(summary: StringID) {
    show_error_message(
        WarningLevel::WL_ERROR,
        ErrorMessageData {
            is_critical: false,
            summary_msg: get_encoded_string(summary, &[]),
            detailed_msg: EncodedString::default(),
            extra_msg: EncodedString::default(),
            position: Point { x: 0, y: 0 },
            company: CompanyID::Invalid,
        },
    );
}

/// `SaveLoadWindow::DeleteFileConfirmationCallback`.
static DELETE_FILE_CONFIRMATION_CALLBACK: QueryCallback = QueryCallback(|w, confirmed| {
    let action = w
        .with_state(|this: &SaveLoadWindow| {
            let selected = this.selected.get();
            native_assert!(selected.is_some());
            confirmed.then(|| {
                let name = selected
                    .map(|idx| this.state.with(|state| state.fios_items[idx].name.clone()))
                    .unwrap_or_default();
                (name, this.abstract_filetype)
            })
        })
        .expect("parent is SaveLoadWindow");

    if let Some((name, abstract_filetype)) = action {
        if fio_remove(&name) {
            w.invalidate_data(
                i32::from(SaveLoadInvalidateWindowData::SLIWD_RESCAN_FILES.to_underlying()),
                true,
            );
            // Reset file name to current date on successful delete
            if abstract_filetype == AbstractFileType::FT_SAVEGAME {
                w.with_state(|this: &SaveLoadWindow| this.generate_file_name());
            }
        } else {
            show_error(STR_ERROR_UNABLE_TO_DELETE_FILE);
        }
    }
});

/// Mutable container state of [`SaveLoadWindow`], held in a [`WindowCell`].
struct SaveLoadState {
    /// Item list.
    fios_items: FiosItems,
    /// Original dir (home dir for this browser).
    o_dir: Vec<u8>,
    /// Filter for available items.
    string_filter: StringFilter,
    /// Filtered display list (indices into `fios_items`).
    display_list: Vec<usize>,
}

/// `SaveLoadWindow` (`src/fios_gui.cpp`).
struct SaveLoadWindow {
    /// Filename editbox.
    filename_editbox: QueryString,
    /// Type of file to select.
    abstract_filetype: AbstractFileType,
    /// File operation to perform.
    fop: SaveLoadOperation,
    /// Selected item in `fios_items`, or `None`.
    selected: Cell<Option<usize>>,
    /// Item in `fios_items` highlighted by mouse pointer, or `None`.
    highlighted: Cell<Option<usize>>,
    /// Filter editbox.
    filter_editbox: QueryString,
    /// File list, home directory, filter, and filtered display list.
    state: WindowCell<SaveLoadState>,
}

impl SaveLoadWindow {
    /// `GenerateFileName`: generate a default save filename.
    fn generate_file_name(&self) {
        let name = generate_default_save_name();
        self.filename_editbox.assign(&name);
    }

    /// Select caption string of the window.
    fn caption_string(&self) -> StringID {
        match self.abstract_filetype {
            AbstractFileType::FT_SAVEGAME => {
                if self.fop == SaveLoadOperation::SLO_SAVE {
                    STR_SAVELOAD_SAVE_CAPTION
                } else {
                    STR_SAVELOAD_LOAD_CAPTION
                }
            }
            AbstractFileType::FT_SCENARIO => {
                if self.fop == SaveLoadOperation::SLO_SAVE {
                    STR_SAVELOAD_SAVE_SCENARIO
                } else {
                    STR_SAVELOAD_LOAD_SCENARIO
                }
            }
            AbstractFileType::FT_HEIGHTMAP => {
                if self.fop == SaveLoadOperation::SLO_SAVE {
                    STR_SAVELOAD_SAVE_HEIGHTMAP
                } else {
                    STR_SAVELOAD_LOAD_HEIGHTMAP
                }
            }
            // It's not currently possible to save town data.
            AbstractFileType::FT_TOWN_DATA => STR_SAVELOAD_LOAD_TOWN_DATA,
            _ => not_reached(),
        }
    }

    /// Select the initial directory (`o_dir`) for the home button.
    fn initial_directory(&self) -> Vec<u8> {
        match self.abstract_filetype {
            AbstractFileType::FT_SAVEGAME => fio_find_directory(Subdirectory::SAVE_DIR),
            AbstractFileType::FT_SCENARIO => fio_find_directory(Subdirectory::SCENARIO_DIR),
            AbstractFileType::FT_HEIGHTMAP | AbstractFileType::FT_TOWN_DATA => {
                fio_find_directory(Subdirectory::HEIGHTMAP_DIR)
            }
            _ => personal_dir().to_vec(),
        }
    }

    /// Construct and open a `SaveLoadWindow`.
    fn open(
        desc: &'static RustWindowDesc,
        abstract_filetype: AbstractFileType,
        fop: SaveLoadOperation,
    ) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                filename_editbox: QueryString::new(64, usize::from(u16::MAX)),
                abstract_filetype,
                fop,
                selected: Cell::new(None),
                highlighted: Cell::new(None),
                filter_editbox: QueryString::new(EDITBOX_MAX_SIZE, usize::from(u16::MAX)),
                state: WindowCell::new(SaveLoadState {
                    fios_items: FiosItems::new(),
                    o_dir: Vec::new(),
                    string_filter: StringFilter::new(None, true),
                    display_list: Vec::new(),
                }),
            },
            |this, w| {
                native_assert!(
                    this.fop == SaveLoadOperation::SLO_SAVE
                        || this.fop == SaveLoadOperation::SLO_LOAD
                );

                // For saving, construct an initial file name.
                if this.fop == SaveLoadOperation::SLO_SAVE {
                    match this.abstract_filetype {
                        AbstractFileType::FT_SAVEGAME => this.generate_file_name(),
                        AbstractFileType::FT_SCENARIO | AbstractFileType::FT_HEIGHTMAP => {
                            this.filename_editbox.assign(b"UNNAMED");
                        }
                        // It's not currently possible to save town data.
                        _ => not_reached(),
                    }
                }
                w.set_query_string(WID_SL_SAVE_OSK_TITLE, |this: &Self| &this.filename_editbox);
                this.filename_editbox.set_ok_button(WID_SL_SAVE_GAME);

                w.create_nested_tree();
                if this.fop == SaveLoadOperation::SLO_LOAD
                    && this.abstract_filetype == AbstractFileType::FT_SAVEGAME
                {
                    w.set_displayed_plane(WID_SL_CONTENT_DOWNLOAD_SEL, SZSP_HORIZONTAL);
                }

                w.core_widget(WID_SL_CAPTION)
                    .set_string(this.caption_string());
                w.finish_init_nested(WindowNumber::from_base(0));

                w.lower_widget(WID_SL_DRIVES_DIRECTORIES_LIST);
                w.set_query_string(WID_SL_FILTER, |this: &Self| &this.filter_editbox);
                this.filter_editbox
                    .set_cancel_button(QueryString::ACTION_CLEAR);

                // pause is only used in single-player, non-editor mode, non-menu mode. It
                // will be unpaused in the WE_DESTROY event handler.
                if game_mode() != GameMode::GM_MENU
                    && !networking()
                    && game_mode() != GameMode::GM_EDITOR
                {
                    CmdPause {
                        mode: PauseMode::SaveLoad,
                        pause: true,
                    }
                    .post(STR_NULL, CommandCallback::NONE);
                }
                set_object_to_place(
                    SPR_CURSOR_ZZZ,
                    PAL_NONE,
                    HighLightStyle::HT_NONE,
                    WindowClass::WC_MAIN_WINDOW,
                    WindowNumber::from_base(0),
                );

                this.on_invalidate_data(
                    w,
                    i32::from(SaveLoadInvalidateWindowData::SLIWD_RESCAN_FILES.to_underlying()),
                    true,
                );

                reset_object_to_place();

                let o_dir = this.initial_directory();
                this.state.with_mut(|state| state.o_dir = o_dir);

                if this.fop == SaveLoadOperation::SLO_SAVE {
                    // Focus the edit box by default in the save window
                    w.set_focused_widget(WID_SL_SAVE_OSK_TITLE);
                } else {
                    w.set_focused_widget(WID_SL_FILTER);
                }
            },
        )
    }

    /// `DrawDetails`: draw the right-hand game details panel.
    fn draw_details(&self, r: Rect) {
        let dims = widget_dimensions();
        let line_height = get_height(FontSize::FS_NORMAL);

        // Header panel
        let header_height = line_height.wrapping_add_unsigned(dims.frametext.vertical());

        let hr = r.with_height(header_height, false).shrink(dims.frametext);
        let mut tr = r.shrink(dims.frametext);
        tr.top = tr.top.wrapping_add(header_height);

        // Create the nice lighter rectangle at the details top
        gfx_fill_rect(
            r.with_height(header_height, false).shrink_sides(
                i32::from(dims.bevel.left),
                i32::from(dims.bevel.top),
                i32::from(dims.bevel.right),
                0,
            ),
            Fill::Opaque(get_colour_gradient(
                Colours::COLOUR_GREY,
                ColourShade::SHADE_LIGHTEST,
            )),
        );
        draw_string(
            hr.left,
            hr.right,
            hr.top,
            &get_string(STR_SAVELOAD_DETAIL_CAPTION, []),
            TextStyle {
                colour: TextColour::TC_FROMSTRING,
                align: StringAlignment::SA_HOR_CENTER,
                ..TextStyle::DEFAULT
            },
        );

        if self.selected.get().is_none() {
            return;
        }

        // Details panel
        tr.bottom = tr.bottom.wrapping_sub(line_height.wrapping_sub(1));
        if tr.top > tr.bottom {
            return;
        }

        self.draw_details_body(tr, line_height);
    }

    /// Draw the body of the details panel for the selected savegame.
    fn draw_details_body(&self, mut tr: Rect, line_height: i32) {
        let dims = widget_dimensions();
        let details = load_check_preview();

        if !details.checkable {
            // Old savegame, no information available
            draw_string_in(
                tr,
                &get_string(STR_SAVELOAD_DETAIL_NOT_AVAILABLE, []),
                TextStyle::DEFAULT,
            );
            return;
        }
        if details.error != StringID::INVALID_STRING_ID {
            // Incompatible / broken savegame
            draw_string_multi_line(
                tr,
                &get_string(details.error, [String(&details.error_msg)]),
                TextStyle {
                    colour: TextColour::TC_RED,
                    ..TextStyle::DEFAULT
                },
            );
            return;
        }

        // Mapsize
        draw_string_in(
            tr,
            &get_string(
                STR_NETWORK_SERVER_LIST_MAP_SIZE,
                [
                    Integer(u64::from(details.map_size_x)),
                    Integer(u64::from(details.map_size_y)),
                ],
            ),
            TextStyle::DEFAULT,
        );
        tr.top = tr.top.wrapping_add(line_height);
        if tr.top > tr.bottom {
            return;
        }

        // Climate
        if details.landscape.to_underlying() < NUM_LANDSCAPE {
            let climate_str = STR_CLIMATE_TEMPERATE_LANDSCAPE
                .base()
                .wrapping_add(u32::from(details.landscape.to_underlying()));
            draw_string_in(
                tr,
                &get_string(
                    STR_NETWORK_SERVER_LIST_LANDSCAPE,
                    [Integer(u64::from(climate_str))],
                ),
                TextStyle::DEFAULT,
            );
            tr.top = tr.top.wrapping_add(line_height);
        }

        tr.top = tr.top.wrapping_add(dims.vsep_normal);
        if tr.top <= tr.bottom {
            self.draw_details_dates_and_grfs(tr, line_height, &details);
        }
    }

    /// Draw dates, `NewGRF` status, and companies rows in the savegame details panel.
    fn draw_details_dates_and_grfs(
        &self,
        mut tr: Rect,
        line_height: i32,
        details: &LoadCheckPreview,
    ) {
        let dims = widget_dimensions();

        // Start date (if available)
        if details.starting_year.base() != 0 {
            let start_date = convert_ymd_to_date(details.starting_year, 0, 1);
            draw_string_in(
                tr,
                &get_string(
                    STR_NETWORK_SERVER_LIST_START_DATE,
                    [Integer(i64::from(start_date.base()).cast_unsigned())],
                ),
                TextStyle::DEFAULT,
            );
            tr.top = tr.top.wrapping_add(line_height);
        }
        if tr.top > tr.bottom {
            return;
        }

        // Hide current date for scenarios
        if self.abstract_filetype != AbstractFileType::FT_SCENARIO {
            // Current date
            draw_string_in(
                tr,
                &get_string(
                    STR_NETWORK_SERVER_LIST_CURRENT_DATE,
                    [Integer(
                        i64::from(details.current_date.base()).cast_unsigned(),
                    )],
                ),
                TextStyle::DEFAULT,
            );
            tr.top = tr.top.wrapping_add(line_height);
        }

        // Hide the NewGRF stuff when saving. We also hide the button.
        if self.fop == SaveLoadOperation::SLO_LOAD
            && (self.abstract_filetype == AbstractFileType::FT_SAVEGAME
                || self.abstract_filetype == AbstractFileType::FT_SCENARIO)
        {
            tr.top = tr.top.wrapping_add(dims.vsep_normal);
            if tr.top > tr.bottom {
                return;
            }

            // NewGrf compatibility
            let status_str = if details.grfconfig_empty {
                STR_NEWGRF_LIST_NONE.base()
            } else {
                STR_NEWGRF_LIST_ALL_FOUND
                    .base()
                    .wrapping_add(u32::from(details.grf_compatibility.to_underlying()))
            };
            draw_string_in(
                tr,
                &get_string(
                    STR_SAVELOAD_DETAIL_GRFSTATUS,
                    [Integer(u64::from(status_str))],
                ),
                TextStyle::DEFAULT,
            );
            tr.top = tr.top.wrapping_add(line_height);
        }
        if tr.top > tr.bottom {
            return;
        }

        // Hide the company stuff for scenarios
        if self.abstract_filetype != AbstractFileType::FT_SCENARIO {
            tr.top = tr.top.wrapping_add(dims.vsep_wide);
            if tr.top <= tr.bottom {
                Self::draw_details_companies(tr, line_height, details.landscape);
            }
        }
    }

    /// Draw the companies / AIs rows in the savegame details panel.
    fn draw_details_companies(mut tr: Rect, line_height: i32, landscape: LandscapeType) {
        // Companies / AIs
        for company in load_check_companies() {
            let company_num = Integer(u64::from(company.index.wrapping_add(1)));
            if company.name.is_empty() {
                let saved_landscape = settings_game().game_creation.landscape.get();
                settings_game().game_creation.landscape.set(landscape);
                draw_string_in(
                    tr,
                    &get_string(
                        STR_SAVELOAD_DETAIL_COMPANY_INDEX,
                        [
                            company_num,
                            Integer(u64::from(company.name_1.base())),
                            Integer(u64::from(company.name_2)),
                        ],
                    ),
                    TextStyle::DEFAULT,
                );
                settings_game().game_creation.landscape.set(saved_landscape);
            } else {
                draw_string_in(
                    tr,
                    &get_string(
                        STR_SAVELOAD_DETAIL_COMPANY_INDEX,
                        [
                            company_num,
                            Integer(u64::from(STR_JUST_RAW_STRING.base())),
                            String(&company.name),
                        ],
                    ),
                    TextStyle::DEFAULT,
                );
            }

            tr.top = tr.top.wrapping_add(line_height);
            if tr.top > tr.bottom {
                break;
            }
        }
    }

    /// Handle a click on `WID_SL_LOAD_BUTTON`.
    fn click_load_button(&self, w: WindowRef) {
        let Some(selected) = self.selected.get() else {
            return;
        };
        let status = load_check_status();
        if status.has_errors {
            return;
        }

        self.state.with(|state| {
            set_file_to_saveload(&state.fios_items[selected]);
        });

        if self.abstract_filetype == AbstractFileType::FT_HEIGHTMAP {
            w.close(0);
            show_heightmap_load();
        } else if self.abstract_filetype == AbstractFileType::FT_TOWN_DATA {
            w.close(0);
            load_town_data();
        } else if !status.has_newgrfs
            || status.grf_compatibility != GRFListCompatibility::GLC_NOT_FOUND
            || user_is_allowed_to_change_newgrfs(&settings_client().gui)
        {
            set_switch_mode(if game_mode() == GameMode::GM_EDITOR {
                SwitchMode::SM_LOAD_SCENARIO
            } else {
                SwitchMode::SM_LOAD_GAME
            });
            clear_error_messages();
            w.close(0);
        }
    }

    /// Handle a click on `WID_SL_DRIVES_DIRECTORIES_LIST`.
    fn click_file_list(&self, w: WindowRef, pt: Point, click_count: i32) {
        let clicked = self.state.with(|state| {
            let row = w.scrollbar(WID_SL_SCROLLBAR).scrolled_item(
                state.display_list.len(),
                pt.y,
                w,
                WID_SL_DRIVES_DIRECTORIES_LIST,
                i32::from(widget_dimensions().inset.top),
                -1,
            )?;
            // Get the corresponding non-filtered out item from the list
            let file_idx = state.display_list[row];
            let item = &state.fios_items[file_idx];
            let browsed = fios_browse_to(item.r#type.detailed, &item.name);
            Some((file_idx, browsed))
        });
        let Some((file_idx, browsed)) = clicked else {
            return;
        };

        if browsed {
            // Changed directory, need refresh.
            w.invalidate_data(
                i32::from(SaveLoadInvalidateWindowData::SLIWD_RESCAN_FILES.to_underlying()),
                true,
            );
            return;
        }

        if click_count == 1 {
            if self.selected.get() != Some(file_idx) {
                self.selected.set(Some(file_idx));
                clear_load_check_data();

                let check_name = self.state.with(|state| {
                    let file = &state.fios_items[file_idx];
                    (file.r#type.detailed == DetailedFileType::DFT_GAME_FILE)
                        .then(|| file.name.clone())
                });
                if let Some(name) = check_name {
                    // Other detailed file types cannot be checked before.
                    save_or_load_check(
                        &name,
                        DetailedFileType::DFT_GAME_FILE,
                        Subdirectory::NO_DIRECTORY,
                        false,
                    );
                }

                w.invalidate_data(
                    i32::from(
                        SaveLoadInvalidateWindowData::SLIWD_SELECTION_CHANGES.to_underlying(),
                    ),
                    true,
                );
            }
            if self.fop == SaveLoadOperation::SLO_SAVE {
                // Copy clicked name to editbox
                let title = self
                    .state
                    .with(|state| decoded(&state.fios_items[file_idx].title));
                self.filename_editbox.assign(&title);
                w.set_widget_dirty(WID_SL_SAVE_OSK_TITLE);
            }
        } else if !load_check_status().has_errors {
            self.selected.set(Some(file_idx));
            if self.fop == SaveLoadOperation::SLO_LOAD {
                if self.abstract_filetype == AbstractFileType::FT_SAVEGAME
                    || self.abstract_filetype == AbstractFileType::FT_SCENARIO
                    || self.abstract_filetype == AbstractFileType::FT_TOWN_DATA
                {
                    self.on_click(w, pt, WID_SL_LOAD_BUTTON, 1);
                } else {
                    native_assert!(self.abstract_filetype == AbstractFileType::FT_HEIGHTMAP);
                    self.state.with(|state| {
                        set_file_to_saveload(&state.fios_items[file_idx]);
                    });

                    w.close(0);
                    show_heightmap_load();
                }
            }
        }
    }

    /// `BuildDisplayList`: rebuild `display_list` from `fios_items` using `string_filter`.
    fn build_display_list(&self, w: WindowRef) {
        let mut selection_cleared = false;
        self.state.with_mut(|state| {
            // Filter changes
            state.display_list.clear();
            state.display_list.reserve(state.fios_items.len());

            if state.string_filter.is_empty() {
                // We don't filter anything out if the filter editbox is empty
                state.display_list.extend(0..state.fios_items.len());
            } else {
                for (idx, item) in state.fios_items.as_slice().iter().enumerate() {
                    state.string_filter.reset_state();
                    let title = decoded(&item.title);
                    state.string_filter.add_line(&title);
                    // We set the vector to show this fios element as filtered depending on the
                    // result of the filter
                    if state.string_filter.get_state() {
                        state.display_list.push(idx);
                    } else if self.selected.get() == Some(idx) {
                        // The selected element has been filtered out
                        self.selected.set(None);
                        selection_cleared = true;
                    }
                }
            }

            w.scrollbar(WID_SL_SCROLLBAR)
                .set_count(state.display_list.len());
        });

        if selection_cleared {
            self.on_invalidate_data(
                w,
                i32::from(SaveLoadInvalidateWindowData::SLIWD_SELECTION_CHANGES.to_underlying()),
                true,
            );
        }
    }
}

impl WindowHandler for SaveLoadWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        // pause is only used in single-player, non-editor mode, non menu mode
        if !networking() && game_mode() != GameMode::GM_EDITOR && game_mode() != GameMode::GM_MENU {
            CmdPause {
                mode: PauseMode::SaveLoad,
                pause: false,
            }
            .post(STR_NULL, CommandCallback::NONE);
        }
        w.base_close();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_SL_SORT_BYNAME | WID_SL_SORT_BYDATE => {
                let order = savegame_sort_order();
                if order.has(SortingBits::SORT_BY_NAME) == (widget == WID_SL_SORT_BYNAME) {
                    w.draw_sort_button_state(
                        widget,
                        if order.has(SortingBits::SORT_DESCENDING) {
                            SortButtonState::SBS_DOWN
                        } else {
                            SortButtonState::SBS_UP
                        },
                    );
                }
            }

            WID_SL_BACKGROUND => {
                let mut path = BACKGROUND_PATH.take();
                let mut free_space = BACKGROUND_FREE_SPACE.take();

                if FIOS_PATH_CHANGED.take() {
                    path = fios_get_current_path();
                    free_space = fios_get_disk_free_space(&path);
                }
                BACKGROUND_FREE_SPACE.put(free_space);

                let ir = r.shrink(widget_dimensions().framerect);
                let line_y = ir.top.wrapping_add(get_height(FontSize::FS_NORMAL));

                if let Some(bytes_free) = free_space {
                    draw_string(
                        ir.left,
                        ir.right,
                        line_y,
                        &get_string(STR_SAVELOAD_BYTES_FREE, [Integer(bytes_free)]),
                        TextStyle::DEFAULT,
                    );
                } else {
                    draw_string(
                        ir.left,
                        ir.right,
                        line_y,
                        &get_string(STR_ERROR_UNABLE_TO_READ_DRIVE, []),
                        TextStyle::DEFAULT,
                    );
                }
                draw_string(
                    ir.left,
                    ir.right,
                    ir.top,
                    &path,
                    TextStyle {
                        colour: TextColour::TC_BLACK,
                        ..TextStyle::DEFAULT
                    },
                );
                BACKGROUND_PATH.put(path);
            }

            WID_SL_DRIVES_DIRECTORIES_LIST => {
                let dims = widget_dimensions();
                let br = r.shrink(dims.bevel);
                gfx_fill_rect(br, Fill::Opaque(PC_BLACK));

                let step_height = w.resize().step_height.cast_signed();
                let mut tr = r.shrink(dims.inset).with_height(step_height, false);
                let selected = self.selected.get();
                let highlighted = self.highlighted.get();
                self.state.with(|state| {
                    let visible = w
                        .scrollbar(WID_SL_SCROLLBAR)
                        .visible_range(state.display_list.len());
                    for &idx in &state.display_list[visible] {
                        let item = &state.fios_items[idx];
                        if selected == Some(idx) {
                            gfx_fill_rect(br.with_y(tr.top, tr.bottom), Fill::Opaque(PC_DARK_BLUE));
                        } else if highlighted == Some(idx) {
                            gfx_fill_rect(
                                br.with_y(tr.top, tr.bottom),
                                Fill::Opaque(PC_VERY_DARK_BLUE),
                            );
                        }
                        let title = decoded(&item.title);
                        draw_string_in(
                            tr,
                            &title,
                            TextStyle {
                                colour: FIOS_COLOURS
                                    [usize::from(item.r#type.detailed.to_underlying())],
                                ..TextStyle::DEFAULT
                            },
                        );
                        tr = tr.translate(0, step_height);
                    }
                });
            }

            WID_SL_DETAILS => self.draw_details(r),

            _ => {}
        }
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_SL_BACKGROUND => {
                size.size.height = 2_u32
                    .wrapping_mul(get_height(FontSize::FS_NORMAL).cast_unsigned())
                    .wrapping_add(size.padding.height);
            }
            WID_SL_DRIVES_DIRECTORIES_LIST => {
                let height = get_height(FontSize::FS_NORMAL).cast_unsigned();
                size.fill.height = height;
                size.resize.height = height;
                size.size.height = size
                    .resize
                    .height
                    .wrapping_mul(10)
                    .wrapping_add(size.padding.height);
            }
            WID_SL_SORT_BYNAME | WID_SL_SORT_BYDATE => {
                let mut d =
                    get_string_id_bounding_box(w.core_widget(widget).string(), FontSize::FS_NORMAL);
                // Doubled since the string is centred and it also looks better.
                d.width = d
                    .width
                    .wrapping_add(size.padding.width)
                    .wrapping_add(sort_button_width().wrapping_mul(2));
                d.height = d.height.wrapping_add(size.padding.height);
                size.size = maxdim(size.size, d);
            }
            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        if SAVEGAME_SORT_DIRTY.take() {
            self.state
                .with_mut(|state| sort_save_game_list(&mut state.fios_items));
            self.on_invalidate_data(
                w,
                i32::from(SaveLoadInvalidateWindowData::SLIWD_FILTER_CHANGES.to_underlying()),
                true,
            );
        }

        w.draw_widgets();
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        match widget {
            WID_SL_SORT_BYNAME => {
                // Sort save names by name
                set_savegame_sort_order(if savegame_sort_order() == SortingBits::SORT_BY_NAME {
                    SortingBits::SORT_BY_NAME | SortingBits::SORT_DESCENDING
                } else {
                    SortingBits::SORT_BY_NAME
                });
                SAVEGAME_SORT_DIRTY.put(true);
                w.set_dirty();
            }

            WID_SL_SORT_BYDATE => {
                // Sort save names by date
                set_savegame_sort_order(if savegame_sort_order() == SortingBits::SORT_BY_DATE {
                    SortingBits::SORT_BY_DATE | SortingBits::SORT_DESCENDING
                } else {
                    SortingBits::SORT_BY_DATE
                });
                SAVEGAME_SORT_DIRTY.put(true);
                w.set_dirty();
            }

            WID_SL_HOME_BUTTON => {
                // OpenTTD 'button', jumps to OpenTTD directory
                self.state.with(|state| {
                    let _ = fios_browse_to(DetailedFileType::DFT_FIOS_DIRECT, &state.o_dir);
                });
                w.invalidate_data(
                    i32::from(SaveLoadInvalidateWindowData::SLIWD_RESCAN_FILES.to_underlying()),
                    true,
                );
            }

            WID_SL_LOAD_BUTTON => self.click_load_button(w),

            WID_SL_NEWGRF_INFO => {
                if load_check_status().has_newgrfs {
                    show_newgrf_settings(false, false, false, load_check_grfconfig());
                }
            }

            WID_SL_MISSING_NEWGRFS => {
                if !network_available() {
                    show_error(STR_NETWORK_ERROR_NOTAVAILABLE);
                } else if load_check_status().has_newgrfs {
                    show_missing_content_window(load_check_grfconfig());
                }
            }

            WID_SL_DRIVES_DIRECTORIES_LIST => {
                // Click the listbox
                self.click_file_list(w, pt, click_count);
            }

            WID_SL_CONTENT_DOWNLOAD => {
                if network_available() {
                    native_assert!(self.fop == SaveLoadOperation::SLO_LOAD);
                    match self.abstract_filetype {
                        AbstractFileType::FT_SCENARIO => show_network_content_list_window(
                            Vec::new(),
                            ContentType::CONTENT_TYPE_SCENARIO,
                            ContentType::CONTENT_TYPE_END,
                        ),
                        AbstractFileType::FT_HEIGHTMAP => show_network_content_list_window(
                            Vec::new(),
                            ContentType::CONTENT_TYPE_HEIGHTMAP,
                            ContentType::CONTENT_TYPE_END,
                        ),
                        _ => not_reached(),
                    }
                } else {
                    show_error(STR_NETWORK_ERROR_NOTAVAILABLE);
                }
            }

            WID_SL_SAVE_GAME => {
                // Save game
                // Note, this is also called via the OSK; and we need to lower the button.
                w.handle_button_click(WID_SL_SAVE_GAME);
            }

            // WID_SL_DELETE_SELECTION is handled on timeout.
            _ => {}
        }
    }

    fn on_mouse_over(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        if widget == WID_SL_DRIVES_DIRECTORIES_LIST {
            let file_idx = self.state.with(|state| {
                let row = w.scrollbar(WID_SL_SCROLLBAR).scrolled_item(
                    state.display_list.len(),
                    pt.y,
                    w,
                    WID_SL_DRIVES_DIRECTORIES_LIST,
                    i32::from(widget_dimensions().inset.top),
                    -1,
                )?;
                // Get the corresponding non-filtered out item from the list
                Some(state.display_list[row])
            });
            let Some(file_idx) = file_idx else {
                return;
            };

            if self.highlighted.get() != Some(file_idx) {
                self.highlighted.set(Some(file_idx));
                w.set_widget_dirty(WID_SL_DRIVES_DIRECTORIES_LIST);
            }
        } else if self.highlighted.get().is_some() {
            self.highlighted.set(None);
            w.set_widget_dirty(WID_SL_DRIVES_DIRECTORIES_LIST);
        }
    }

    fn on_key_press(&self, w: WindowRef, _key: u32, keycode: u16) -> EventState {
        if keycode == WindowKeyCodes::WKC_ESC.to_underlying() {
            w.close(0);
            return EventState::ES_HANDLED;
        }

        EventState::ES_NOT_HANDLED
    }

    fn on_timeout(&self, w: WindowRef) {
        // Widgets WID_SL_DELETE_SELECTION and WID_SL_SAVE_GAME only exist when saving to a file.
        if self.fop != SaveLoadOperation::SLO_SAVE {
            return;
        }

        if w.is_widget_lowered(WID_SL_DELETE_SELECTION) {
            // Delete button clicked
            show_query(
                get_encoded_string(STR_SAVELOAD_DELETE_TITLE, &[]),
                get_encoded_string(STR_SAVELOAD_DELETE_WARNING, &[]),
                Some(w),
                Some(QueryCallbackProc::Rust(&DELETE_FILE_CONFIRMATION_CALLBACK)),
                false,
            );
        } else if w.is_widget_lowered(WID_SL_SAVE_GAME) {
            // Save button clicked
            let text = self.filename_editbox.text();
            if self.abstract_filetype == AbstractFileType::FT_SAVEGAME
                || self.abstract_filetype == AbstractFileType::FT_SCENARIO
            {
                let name = fios_make_savegame_name(&text);
                let exists = fio_check_file_exists(&name, Subdirectory::SAVE_DIR);
                set_file_to_saveload_name(name);
                if exists {
                    show_query(
                        get_encoded_string(STR_SAVELOAD_OVERWRITE_TITLE, &[]),
                        get_encoded_string(STR_SAVELOAD_OVERWRITE_WARNING, &[]),
                        Some(w),
                        Some(QueryCallbackProc::Rust(&SAVE_GAME_CONFIRMATION_CALLBACK)),
                        false,
                    );
                } else {
                    set_switch_mode(SwitchMode::SM_SAVE_GAME);
                }
            } else {
                let name = fios_make_heightmap_name(&text);
                let exists = fio_check_file_exists(&name, Subdirectory::SAVE_DIR);
                set_file_to_saveload_name(name);
                if exists {
                    show_query(
                        get_encoded_string(STR_SAVELOAD_OVERWRITE_TITLE, &[]),
                        get_encoded_string(STR_SAVELOAD_OVERWRITE_WARNING, &[]),
                        Some(w),
                        Some(QueryCallbackProc::Rust(
                            &SAVE_HEIGHTMAP_CONFIRMATION_CALLBACK,
                        )),
                        false,
                    );
                } else {
                    set_switch_mode(SwitchMode::SM_SAVE_HEIGHTMAP);
                }
            }

            // In the editor set up the vehicle engines correctly (date might have changed)
            if game_mode() == GameMode::GM_EDITOR {
                startup_engines_all();
            }
        }
    }

    fn on_resize(&self, w: WindowRef) {
        w.scrollbar(WID_SL_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_SL_DRIVES_DIRECTORIES_LIST,
            0,
        );
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        let rescan = i32::from(SaveLoadInvalidateWindowData::SLIWD_RESCAN_FILES.to_underlying());
        let selection_changes =
            i32::from(SaveLoadInvalidateWindowData::SLIWD_SELECTION_CHANGES.to_underlying());
        let filter_changes =
            i32::from(SaveLoadInvalidateWindowData::SLIWD_FILTER_CHANGES.to_underlying());

        if data == rescan {
            // Rescan files
            self.selected.set(None);
            clear_load_check_data();
            if !gui_scope {
                return;
            }

            FIOS_PATH_CHANGED.put(true);
            // Match the original's raw-pointer hover slot: preserve the highlighted slot index
            // when rescan reuses `fios_items` storage, and clear it when storage reallocates.
            let reallocated = self.state.with_mut(|state| {
                let before_addr = state.fios_items.as_ptr().addr();
                let before_cap = state.fios_items.capacity();
                build_file_list(
                    &mut state.fios_items,
                    self.abstract_filetype,
                    self.fop,
                    true,
                );
                state.fios_items.as_ptr().addr() != before_addr
                    || state.fios_items.capacity() != before_cap
            });
            if reallocated {
                self.highlighted.set(None);
            }
            self.selected.set(None);
            clear_load_check_data();

            // We reset the files filtered
            self.on_invalidate_data(w, filter_changes, true);
        }

        if data == rescan || data == selection_changes {
            // Selection changes
            if !gui_scope {
                return;
            }

            let selected_is_none = self.selected.get().is_none();
            if self.fop == SaveLoadOperation::SLO_SAVE {
                w.set_widget_disabled_state(WID_SL_DELETE_SELECTION, selected_is_none);
            }

            if self.fop != SaveLoadOperation::SLO_LOAD {
                return;
            }

            let status = load_check_status();

            match self.abstract_filetype {
                AbstractFileType::FT_HEIGHTMAP | AbstractFileType::FT_TOWN_DATA => {
                    w.set_widget_disabled_state(
                        WID_SL_LOAD_BUTTON,
                        selected_is_none || status.has_errors,
                    );
                }
                AbstractFileType::FT_SAVEGAME | AbstractFileType::FT_SCENARIO => {
                    let mut disabled = selected_is_none || status.has_errors;
                    if !user_is_allowed_to_change_newgrfs(&settings_client().gui) {
                        disabled |= status.has_newgrfs
                            && status.grf_compatibility == GRFListCompatibility::GLC_NOT_FOUND;
                    }
                    w.set_widget_disabled_state(WID_SL_LOAD_BUTTON, disabled);
                    w.set_widget_disabled_state(WID_SL_NEWGRF_INFO, !status.has_newgrfs);
                    w.set_widget_disabled_state(
                        WID_SL_MISSING_NEWGRFS,
                        !status.has_newgrfs
                            || status.grf_compatibility == GRFListCompatibility::GLC_ALL_GOOD,
                    );
                }
                _ => not_reached(),
            }
        } else if data == filter_changes {
            self.build_display_list(w);
        }
    }

    fn on_editbox_changed(&self, w: WindowRef, wid: WidgetID) {
        if wid == WID_SL_FILTER {
            self.state.with_mut(|state| {
                self.filter_editbox
                    .set_filter_term_of(&mut state.string_filter);
            });
            w.invalidate_data(
                i32::from(SaveLoadInvalidateWindowData::SLIWD_FILTER_CHANGES.to_underlying()),
                true,
            );
        }

        if wid == WID_SL_SAVE_OSK_TITLE {
            self.selected.set(None);
            w.invalidate_data(
                i32::from(SaveLoadInvalidateWindowData::SLIWD_SELECTION_CHANGES.to_underlying()),
                true,
            );
        }
    }
}

/// Load game/scenario (`_load_dialog_desc`).
pub(crate) static LOAD_DIALOG_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "load_game",
    (500, 294),
    WindowClass::WC_SAVELOAD,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_LOAD_DIALOG_WIDGETS,
);

/// Load heightmap (`_load_heightmap_dialog_desc`).
pub(crate) static LOAD_HEIGHTMAP_DIALOG_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "load_heightmap",
    (257, 320),
    WindowClass::WC_SAVELOAD,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_LOAD_HEIGHTMAP_DIALOG_WIDGETS,
);

/// Load town data (`_load_town_data_dialog_desc`).
pub(crate) static LOAD_TOWN_DATA_DIALOG_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "load_town_data",
    (257, 320),
    WindowClass::WC_SAVELOAD,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_LOAD_TOWN_DATA_DIALOG_WIDGETS,
);

/// Save game/scenario (`_save_dialog_desc`).
pub(crate) static SAVE_DIALOG_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "save_game",
    (500, 294),
    WindowClass::WC_SAVELOAD,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_SAVE_DIALOG_WIDGETS,
);

/// `ShowSaveLoadDialog`: launch save/load dialog in the given mode.
pub(crate) fn show_save_load_dialog(abstract_filetype: AbstractFileType, fop: SaveLoadOperation) {
    close_window_by_id(
        WindowClass::WC_SAVELOAD,
        WindowNumber::from_base(0),
        true,
        0,
    );

    let desc = if fop == SaveLoadOperation::SLO_SAVE {
        &SAVE_DIALOG_DESC
    } else {
        // Dialogue for loading a file.
        match abstract_filetype {
            AbstractFileType::FT_HEIGHTMAP => &LOAD_HEIGHTMAP_DIALOG_DESC,
            AbstractFileType::FT_TOWN_DATA => &LOAD_TOWN_DATA_DIALOG_DESC,
            _ => &LOAD_DIALOG_DESC,
        }
    };
    SaveLoadWindow::open(desc, abstract_filetype, fop);
}
