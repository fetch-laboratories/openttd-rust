/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI to configure and show progress during map generation (`src/genworld_gui.cpp`).

use crate::dropdown::{show_drop_down_list, show_drop_down_menu};
use crate::misc_gui::{show_query, show_query_string};
use crate::newgrf_gui::settings::show_newgrf_settings;
use crate::rail_gui::pip;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AspectFlag, AspectFlags, BorderFlagPresets, CUSTOM_SEA_LEVEL_MAX_PERCENTAGE,
    CUSTOM_SEA_LEVEL_MIN_PERCENTAGE, CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY,
    CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY, CUSTOM_TOWN_MAX_NUMBER, CUSTOM_TOWN_NUMBER_DIFFICULTY,
    CalendarTime, CalendarYear, Dimension, DropDownList, DropDownOptions, FrameFlag, FrameFlags,
    GENERATION_CLASS_TABLE, GenerateLandscapeWindowMode, HeightmapRotation, IndustryDensity,
    LandscapeGenerator, MAP_HEIGHT_LIMIT_AUTO_MINIMUM, MAX_MAP_SIZE, MAX_MAP_SIZE_BITS,
    MIN_MAP_SIZE_BITS, NWidContainerFlag, NWidContainerFlags, NWidgetPart, PAL_NONE, Point,
    QueryCallback, QueryCallbackProc, QueryStringFlag, QueryStringFlags, Rect, RustWindowDesc,
    SPR_ARROW_DOWN, SPR_ARROW_UP, SPR_CURSOR_ZZZ, SPR_SELECT_SUB_ARCTIC, SPR_SELECT_SUB_TROPICAL,
    SPR_SELECT_TEMPERATE, SPR_SELECT_TOYLAND, TextStyle, WidgetDimensions, WidgetID, WidgetSize,
    WidgetType, WindowCell, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowFlag,
    WindowHandler, WindowNumber, WindowNumberEnum, WindowPosition, WindowRef,
    abort_generating_world, allocate_window_desc_front, bring_window_to_front_by_id, centre_bounds,
    clamp, close_window_by_class, convert_ymd_to_date, current_text_dir, draw_frame_rect,
    draw_string, file_to_saveload, game_mode, gen_world_status, get_encoded_string,
    get_grf_town_name_name, get_height, get_heightmap_dimensions, get_param_max_value, get_string,
    get_string_bounding_box, get_string_list_bounding_box, grf_town_name_count, grfconfig_newgame,
    has_modal_progress, interactive_random, invalidate_window_classes_data,
    is_generating_world_aborted, make_drop_down_list_divider_item, make_drop_down_list_string_item,
    maxdim, new_window, parse_signed_integer_clamped, set_left_button_clicked, set_mouse_cursor,
    set_mouse_cursor_busy, set_window_dirty, settings_newgame, show_ai_config_window,
    show_gs_config_window, snd_click_beep, start_generating_landscape, town_pool_num_items,
    widget_dimensions,
};
use openttd_kernels::industry_type::IndustryID;
use openttd_kernels::landscape_type::{BORDERFLAGS_ALL, BorderFlag, BorderFlags, LandscapeType};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::not_reached;
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::strings_type::{BUILTIN_TOWNNAME_GENERATOR_COUNT, EncodedString, StringID};
use openttd_kernels::table::strings::{
    STR_CONFIG_SETTING_DESERT_COVERAGE_HELPTEXT, STR_CONFIG_SETTING_HEIGHTMAP_ROTATION_CLOCKWISE,
    STR_CONFIG_SETTING_HEIGHTMAP_ROTATION_COUNTER_CLOCKWISE,
    STR_CONFIG_SETTING_HEIGHTMAP_ROTATION_TOOLTIP, STR_CONFIG_SETTING_OFF,
    STR_CONFIG_SETTING_RIVER_AMOUNT_HELPTEXT, STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_HELPTEXT,
    STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_ROUGH, STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_SMOOTH,
    STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_VERY_ROUGH,
    STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_VERY_SMOOTH, STR_CONFIG_SETTING_SNOW_COVERAGE_HELPTEXT,
    STR_CONFIG_SETTING_TERRAIN_TYPE_HELPTEXT, STR_CONFIG_SETTING_VARIETY_HELPTEXT,
    STR_FUNDING_ONLY, STR_GENERATION_ABORT, STR_GENERATION_ABORT_CAPTION,
    STR_GENERATION_ABORT_MESSAGE, STR_GENERATION_PROGRESS, STR_GENERATION_PROGRESS_NUM,
    STR_GENERATION_WORLD, STR_INTRO_TOOLTIP_SUB_ARCTIC_LANDSCAPE,
    STR_INTRO_TOOLTIP_SUB_TROPICAL_LANDSCAPE, STR_INTRO_TOOLTIP_TEMPERATE,
    STR_INTRO_TOOLTIP_TOYLAND_LANDSCAPE, STR_JUST_DATE_LONG, STR_JUST_INT, STR_MAPGEN_AI_SETTINGS,
    STR_MAPGEN_AI_SETTINGS_TOOLTIP, STR_MAPGEN_BORDER_FREEFORM, STR_MAPGEN_BORDER_INFINITE_WATER,
    STR_MAPGEN_BORDER_MANUAL, STR_MAPGEN_BORDER_RANDOM, STR_MAPGEN_BORDER_RANDOMIZE,
    STR_MAPGEN_BORDER_TYPE, STR_MAPGEN_BORDER_TYPE_TOOLTIP, STR_MAPGEN_BORDER_WATER, STR_MAPGEN_BY,
    STR_MAPGEN_DATE, STR_MAPGEN_DATE_TOOLTIP, STR_MAPGEN_DESERT_COVERAGE,
    STR_MAPGEN_DESERT_COVERAGE_DOWN_TOOLTIP, STR_MAPGEN_DESERT_COVERAGE_QUERY_CAPT,
    STR_MAPGEN_DESERT_COVERAGE_TEXT, STR_MAPGEN_DESERT_COVERAGE_UP_TOOLTIP, STR_MAPGEN_GENERATE,
    STR_MAPGEN_GENERATE_TOOLTIP, STR_MAPGEN_GS_SETTINGS, STR_MAPGEN_GS_SETTINGS_TOOLTIP,
    STR_MAPGEN_HEIGHTMAP_HEIGHT, STR_MAPGEN_HEIGHTMAP_HEIGHT_DOWN_TOOLTIP,
    STR_MAPGEN_HEIGHTMAP_HEIGHT_QUERY_CAPT, STR_MAPGEN_HEIGHTMAP_HEIGHT_TOOLTIP,
    STR_MAPGEN_HEIGHTMAP_HEIGHT_UP_TOOLTIP, STR_MAPGEN_HEIGHTMAP_NAME,
    STR_MAPGEN_HEIGHTMAP_NAME_TOOLTIP, STR_MAPGEN_HEIGHTMAP_ROTATION, STR_MAPGEN_HEIGHTMAP_SIZE,
    STR_MAPGEN_HEIGHTMAP_SIZE_LABEL, STR_MAPGEN_HEIGHTMAP_SIZE_LABEL_TOOLTIP, STR_MAPGEN_MAPSIZE,
    STR_MAPGEN_MAPSIZE_TOOLTIP, STR_MAPGEN_NEWGRF_SETTINGS, STR_MAPGEN_NEWGRF_SETTINGS_TOOLTIP,
    STR_MAPGEN_NORTHEAST, STR_MAPGEN_NORTHEAST_TOOLTIP, STR_MAPGEN_NORTHWEST,
    STR_MAPGEN_NORTHWEST_TOOLTIP, STR_MAPGEN_NUMBER_OF_INDUSTRIES,
    STR_MAPGEN_NUMBER_OF_INDUSTRIES_TOOLTIP, STR_MAPGEN_NUMBER_OF_TOWNS,
    STR_MAPGEN_NUMBER_OF_TOWNS_TOOLTIP, STR_MAPGEN_QUANTITY_OF_RIVERS, STR_MAPGEN_SEA_LEVEL,
    STR_MAPGEN_SEA_LEVEL_TOOLTIP, STR_MAPGEN_SMOOTHNESS, STR_MAPGEN_SNOW_COVERAGE,
    STR_MAPGEN_SNOW_COVERAGE_DOWN_TOOLTIP, STR_MAPGEN_SNOW_COVERAGE_QUERY_CAPT,
    STR_MAPGEN_SNOW_COVERAGE_TEXT, STR_MAPGEN_SNOW_COVERAGE_UP_TOOLTIP, STR_MAPGEN_SOUTHEAST,
    STR_MAPGEN_SOUTHEAST_TOOLTIP, STR_MAPGEN_SOUTHWEST, STR_MAPGEN_SOUTHWEST_TOOLTIP,
    STR_MAPGEN_START_DATE_QUERY_CAPT, STR_MAPGEN_TERRAIN_TYPE, STR_MAPGEN_TERRAIN_TYPE_QUERY_CAPT,
    STR_MAPGEN_TOWN_NAME_DROPDOWN_TOOLTIP, STR_MAPGEN_TOWN_NAME_LABEL,
    STR_MAPGEN_TOWN_NAME_ORIGINAL_ENGLISH, STR_MAPGEN_VARIETY, STR_MAPGEN_WORLD_GENERATION_CAPTION,
    STR_MINIMAL, STR_NULL, STR_NUM_CUSTOM, STR_NUM_CUSTOM_NUMBER, STR_NUM_HIGH, STR_NUM_LOW,
    STR_NUM_NORMAL, STR_NUM_VERY_LOW, STR_RIVERS_FEW, STR_RIVERS_LOT, STR_RIVERS_MODERATE,
    STR_RIVERS_NONE, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_BACKWARD_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_FORWARD_TOOLTIP, STR_SE_MAPGEN_CAPTION,
    STR_SE_MAPGEN_FLAT_WORLD, STR_SE_MAPGEN_FLAT_WORLD_HEIGHT,
    STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_DOWN_TOOLTIP, STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_QUERY_CAPT,
    STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_TOOLTIP, STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_UP_TOOLTIP,
    STR_SE_MAPGEN_FLAT_WORLD_TOOLTIP, STR_SE_MAPGEN_RANDOM_LAND, STR_SEA_LEVEL_CUSTOM,
    STR_SEA_LEVEL_CUSTOM_PERCENTAGE, STR_SEA_LEVEL_HIGH, STR_SEA_LEVEL_LOW, STR_SEA_LEVEL_MEDIUM,
    STR_SEA_LEVEL_VERY_LOW, STR_TERRAFORM_TOOLTIP_GENERATE_RANDOM_LAND, STR_TERRAIN_TYPE_ALPINIST,
    STR_TERRAIN_TYPE_CUSTOM, STR_TERRAIN_TYPE_CUSTOM_VALUE, STR_TERRAIN_TYPE_FLAT,
    STR_TERRAIN_TYPE_HILLY, STR_TERRAIN_TYPE_MOUNTAINOUS, STR_TERRAIN_TYPE_VERY_FLAT,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_VARIETY_HIGH, STR_VARIETY_LOW, STR_VARIETY_MEDIUM,
    STR_VARIETY_NONE, STR_VARIETY_VERY_HIGH, STR_VARIETY_VERY_LOW,
    STR_WARNING_HEIGHTMAP_SCALE_CAPTION, STR_WARNING_HEIGHTMAP_SCALE_MESSAGE,
};
use openttd_kernels::tile_type::{
    DEF_DESERT_COVERAGE, DEF_SNOW_COVERAGE, MAX_MAP_HEIGHT_LIMIT, MAX_TILE_HEIGHT,
    MIN_CUSTOM_TERRAIN_TYPE, MIN_HEIGHTMAP_HEIGHT, MIN_MAP_HEIGHT_LIMIT,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_alignment, set_aspect,
    set_fill, set_minimal_text_lines, set_padding, set_padding_rect, set_pip, set_pip_ratio,
    set_sprite_tip, set_string_tip, set_text_style, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_CS_ARCTIC, WID_CS_EMPTY_WORLD, WID_CS_FLAT_LAND_HEIGHT_DOWN, WID_CS_FLAT_LAND_HEIGHT_TEXT,
    WID_CS_FLAT_LAND_HEIGHT_UP, WID_CS_MAPSIZE_X_PULLDOWN, WID_CS_MAPSIZE_Y_PULLDOWN,
    WID_CS_RANDOM_WORLD, WID_CS_START_DATE_DOWN, WID_CS_START_DATE_TEXT, WID_CS_START_DATE_UP,
    WID_CS_TEMPERATE, WID_CS_TOYLAND, WID_CS_TROPICAL, WID_GL_AI_BUTTON, WID_GL_ARCTIC,
    WID_GL_BORDERS_PULLDOWN, WID_GL_CLIMATE_SEL_LABEL, WID_GL_CLIMATE_SEL_SELECTOR,
    WID_GL_DESERT_COVERAGE_DOWN, WID_GL_DESERT_COVERAGE_TEXT, WID_GL_DESERT_COVERAGE_UP,
    WID_GL_GENERATE_BUTTON, WID_GL_GS_BUTTON, WID_GL_HEIGHTMAP_HEIGHT_DOWN,
    WID_GL_HEIGHTMAP_HEIGHT_TEXT, WID_GL_HEIGHTMAP_HEIGHT_UP, WID_GL_HEIGHTMAP_NAME_TEXT,
    WID_GL_HEIGHTMAP_ROTATION_PULLDOWN, WID_GL_HEIGHTMAP_SIZE_TEXT, WID_GL_INDUSTRY_PULLDOWN,
    WID_GL_MAPSIZE_X_PULLDOWN, WID_GL_MAPSIZE_Y_PULLDOWN, WID_GL_NEWGRF_BUTTON,
    WID_GL_RIVER_PULLDOWN, WID_GL_SMOOTHNESS_PULLDOWN, WID_GL_SNOW_COVERAGE_DOWN,
    WID_GL_SNOW_COVERAGE_TEXT, WID_GL_SNOW_COVERAGE_UP, WID_GL_START_DATE_DOWN,
    WID_GL_START_DATE_TEXT, WID_GL_START_DATE_UP, WID_GL_TEMPERATE, WID_GL_TERRAIN_PULLDOWN,
    WID_GL_TOWN_PULLDOWN, WID_GL_TOWNNAME_DROPDOWN, WID_GL_TOYLAND, WID_GL_TROPICAL,
    WID_GL_VARIETY_PULLDOWN, WID_GL_WATER_NE, WID_GL_WATER_NW, WID_GL_WATER_PULLDOWN,
    WID_GL_WATER_SE, WID_GL_WATER_SW, WID_GP_ABORT, WID_GP_PROGRESS_BAR, WID_GP_PROGRESS_TEXT,
};
use std::cell::Cell;

/// Get the map height limit, or if set to "auto", the absolute limit (`GetMapHeightLimit`).
fn get_map_height_limit() -> u32 {
    let limit = settings_newgame().construction.map_height_limit.get();
    if limit == 0 {
        MAX_MAP_HEIGHT_LIMIT
    } else {
        u32::from(limit)
    }
}

/// Changes landscape type and sets genworld window dirty (`SetNewLandscapeType`).
fn set_new_landscape_type(landscape: LandscapeType) {
    settings_newgame().game_creation.landscape.set(landscape);
    invalidate_window_classes_data(WindowClass::WC_SELECT_GAME, 0, true);
    invalidate_window_classes_data(WindowClass::WC_GENERATE_LANDSCAPE, 0, true);
}

const ASPECT_UP_DOWN: AspectFlags = AspectFlags::from_element(AspectFlag::ResizeX);
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

/// Widgets of `GenerateLandscapeWindow` when generating world.
#[rustfmt::skip]
const NESTED_GENERATE_LANDSCAPE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_MAPGEN_WORLD_GENERATION_CAPTION, STR_NULL),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse),
            /* Landscape selection. */
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0), set_pip_ratio(1, 1, 1),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_GL_TEMPERATE), set_sprite_tip(SPR_SELECT_TEMPERATE, STR_INTRO_TOOLTIP_TEMPERATE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_GL_ARCTIC), set_sprite_tip(SPR_SELECT_SUB_ARCTIC, STR_INTRO_TOOLTIP_SUB_ARCTIC_LANDSCAPE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_GL_TROPICAL), set_sprite_tip(SPR_SELECT_SUB_TROPICAL, STR_INTRO_TOOLTIP_SUB_TROPICAL_LANDSCAPE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_GL_TOYLAND), set_sprite_tip(SPR_SELECT_TOYLAND, STR_INTRO_TOOLTIP_TOYLAND_LANDSCAPE),
            end_container(),

            /* Generation options. */
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                /* Left half (land generation options) */
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    /* Labels on the left side (global column 1). */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_MAPSIZE, STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_TERRAIN_TYPE, STR_CONFIG_SETTING_TERRAIN_TYPE_HELPTEXT), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_VARIETY, STR_CONFIG_SETTING_VARIETY_HELPTEXT), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_SMOOTHNESS, STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_HELPTEXT), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_QUANTITY_OF_RIVERS, STR_CONFIG_SETTING_RIVER_AMOUNT_HELPTEXT), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_BORDER_TYPE, STR_MAPGEN_BORDER_TYPE_TOOLTIP), set_fill(1, 1),
                    end_container(),

                    /* Widgets on the right side (global column 2). */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        /* Mapsize X * Y. */
                        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_MAPSIZE_X_PULLDOWN), set_tool_tip(STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(1, 1),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_BY, STR_NULL), set_fill(0, 1), set_alignment(StringAlignment::SA_CENTER),
                            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_MAPSIZE_Y_PULLDOWN), set_tool_tip(STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(1, 1),
                        end_container(),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_TERRAIN_PULLDOWN), set_tool_tip(STR_CONFIG_SETTING_TERRAIN_TYPE_HELPTEXT), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_VARIETY_PULLDOWN), set_tool_tip(STR_CONFIG_SETTING_VARIETY_HELPTEXT), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_SMOOTHNESS_PULLDOWN), set_tool_tip(STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_HELPTEXT), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_RIVER_PULLDOWN), set_tool_tip(STR_CONFIG_SETTING_RIVER_AMOUNT_HELPTEXT), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_BORDERS_PULLDOWN), set_tool_tip(STR_MAPGEN_BORDER_TYPE_TOOLTIP), set_fill(1, 1),
                    end_container(),
                end_container(),

                /* Right half (all other options) */
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    /* Labels on the left side (global column 3). */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_GL_CLIMATE_SEL_LABEL),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_SNOW_COVERAGE, STR_CONFIG_SETTING_SNOW_COVERAGE_HELPTEXT), set_fill(1, 1),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_DESERT_COVERAGE, STR_CONFIG_SETTING_DESERT_COVERAGE_HELPTEXT), set_fill(1, 1),
                            ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1),
                        end_container(),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_DATE, STR_MAPGEN_DATE_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_TOWN_NAME_LABEL, STR_MAPGEN_TOWN_NAME_DROPDOWN_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_NUMBER_OF_TOWNS, STR_MAPGEN_NUMBER_OF_TOWNS_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_NUMBER_OF_INDUSTRIES, STR_MAPGEN_NUMBER_OF_INDUSTRIES_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_SEA_LEVEL, STR_MAPGEN_SEA_LEVEL_TOOLTIP), set_fill(1, 1),
                    end_container(),

                    /* Widgets on the right side (global column 4). */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        /* Climate selector. */
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_GL_CLIMATE_SEL_SELECTOR),
                            /* Snow coverage. */
                            ncontainer(WidgetType::NWID_HORIZONTAL),
                                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_SNOW_COVERAGE_DOWN), set_sprite_tip(SPR_ARROW_DOWN, STR_MAPGEN_SNOW_COVERAGE_DOWN_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_SNOW_COVERAGE_TEXT), set_tool_tip(STR_CONFIG_SETTING_SNOW_COVERAGE_HELPTEXT), set_fill(1, 1),
                                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_SNOW_COVERAGE_UP), set_sprite_tip(SPR_ARROW_UP, STR_MAPGEN_SNOW_COVERAGE_UP_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            end_container(),
                            /* Desert coverage. */
                            ncontainer(WidgetType::NWID_HORIZONTAL),
                                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_DESERT_COVERAGE_DOWN), set_sprite_tip(SPR_ARROW_DOWN, STR_MAPGEN_DESERT_COVERAGE_DOWN_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_DESERT_COVERAGE_TEXT), set_tool_tip(STR_CONFIG_SETTING_DESERT_COVERAGE_HELPTEXT), set_fill(1, 1),
                                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_DESERT_COVERAGE_UP), set_sprite_tip(SPR_ARROW_UP, STR_MAPGEN_DESERT_COVERAGE_UP_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            end_container(),
                            /* Temperate/Toyland spacer. */
                            ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1),
                        end_container(),
                        /* Starting date. */
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_START_DATE_DOWN), set_sprite_tip(SPR_ARROW_DOWN, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_BACKWARD_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_GL_START_DATE_TEXT), set_tool_tip(STR_MAPGEN_DATE_TOOLTIP), set_fill(1, 1),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_START_DATE_UP), set_sprite_tip(SPR_ARROW_UP, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_FORWARD_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                        end_container(),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_TOWNNAME_DROPDOWN), set_tool_tip(STR_MAPGEN_TOWN_NAME_DROPDOWN_TOOLTIP), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_TOWN_PULLDOWN), set_tool_tip(STR_MAPGEN_NUMBER_OF_TOWNS_TOOLTIP), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_INDUSTRY_PULLDOWN), set_tool_tip(STR_MAPGEN_NUMBER_OF_INDUSTRIES_TOOLTIP), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_WATER_PULLDOWN), set_tool_tip(STR_MAPGEN_SEA_LEVEL_TOOLTIP), set_fill(1, 1),
                    end_container(),
                end_container(),
            end_container(),

            /* Map borders buttons for each edge. */
            ncontainer(WidgetType::NWID_VERTICAL),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                    nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_NORTHWEST, STR_NULL), set_padding(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0, 0), set_fill(1, 1), set_alignment(StringAlignment::SA_RIGHT.with(StringAlignment::SA_VERT_CENTER)),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_WATER_NW), set_tool_tip(STR_MAPGEN_NORTHWEST_TOOLTIP), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_WATER_NE), set_tool_tip(STR_MAPGEN_NORTHEAST_TOOLTIP), set_fill(1, 1),
                    nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_NORTHEAST, STR_NULL), set_padding(0, 0, 0, pip(WidgetDimensions::UNSCALED.hsep_normal)), set_fill(1, 1),
                end_container(),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                    nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_SOUTHWEST, STR_NULL), set_padding(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0, 0), set_fill(1, 1), set_alignment(StringAlignment::SA_RIGHT.with(StringAlignment::SA_VERT_CENTER)),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_WATER_SW), set_tool_tip(STR_MAPGEN_SOUTHWEST_TOOLTIP), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_WATER_SE), set_tool_tip(STR_MAPGEN_SOUTHEAST_TOOLTIP), set_fill(1, 1),
                    nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_SOUTHEAST, STR_NULL), set_padding(0, 0, 0, pip(WidgetDimensions::UNSCALED.hsep_normal)), set_fill(1, 1),
                end_container(),
            end_container(),

            /* AI, GS, and NewGRF settings */
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_GL_AI_BUTTON), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_MAPGEN_AI_SETTINGS, STR_MAPGEN_AI_SETTINGS_TOOLTIP), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_GL_GS_BUTTON), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_MAPGEN_GS_SETTINGS, STR_MAPGEN_GS_SETTINGS_TOOLTIP), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_GL_NEWGRF_BUTTON), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_MAPGEN_NEWGRF_SETTINGS, STR_MAPGEN_NEWGRF_SETTINGS_TOOLTIP), set_fill(1, 0),
            end_container(),

            /* Generate */
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_GL_GENERATE_BUTTON), set_minimal_text_lines(3, 0, FontSize::FS_NORMAL), set_string_tip(STR_MAPGEN_GENERATE, STR_MAPGEN_GENERATE_TOOLTIP), set_fill(1, 1),
        end_container(),
    end_container(),
];

/// Widgets of `GenerateLandscapeWindow` when loading heightmap.
#[rustfmt::skip]
const NESTED_HEIGHTMAP_LOAD_WIDGETS: &[NWidgetPart] = &[
    /* Window header. */
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_MAPGEN_WORLD_GENERATION_CAPTION, STR_NULL),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse),
            /* Landscape selection. */
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0), set_pip_ratio(1, 1, 1),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_GL_TEMPERATE), set_sprite_tip(SPR_SELECT_TEMPERATE, STR_INTRO_TOOLTIP_TEMPERATE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_GL_ARCTIC), set_sprite_tip(SPR_SELECT_SUB_ARCTIC, STR_INTRO_TOOLTIP_SUB_ARCTIC_LANDSCAPE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_GL_TROPICAL), set_sprite_tip(SPR_SELECT_SUB_TROPICAL, STR_INTRO_TOOLTIP_SUB_TROPICAL_LANDSCAPE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_GL_TOYLAND), set_sprite_tip(SPR_SELECT_TOYLAND, STR_INTRO_TOOLTIP_TOYLAND_LANDSCAPE),
            end_container(),

            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                /* Heightmap name label. */
                nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_HEIGHTMAP_NAME, STR_MAPGEN_HEIGHTMAP_NAME_TOOLTIP),
                nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GL_HEIGHTMAP_NAME_TEXT), set_text_style(TextColour::TC_ORANGE, FontSize::FS_NORMAL), set_tool_tip(STR_MAPGEN_HEIGHTMAP_NAME_TOOLTIP), set_fill(1, 0),
            end_container(),

            /* Generation options. */
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                /* Left half (land generation options) */
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    /* Labels on the left side (global column 1). */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        /* Land generation option labels. */
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_HEIGHTMAP_SIZE_LABEL, STR_MAPGEN_HEIGHTMAP_SIZE_LABEL_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_MAPSIZE, STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_HEIGHTMAP_ROTATION, STR_CONFIG_SETTING_HEIGHTMAP_ROTATION_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_HEIGHTMAP_HEIGHT, STR_MAPGEN_HEIGHTMAP_HEIGHT_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_QUANTITY_OF_RIVERS, STR_CONFIG_SETTING_RIVER_AMOUNT_HELPTEXT), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_BORDER_TYPE, STR_MAPGEN_BORDER_TYPE_TOOLTIP), set_fill(1, 1),
                    end_container(),

                    /* Left half widgets (global column 2) */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        nwidget_id(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR, WID_GL_HEIGHTMAP_SIZE_TEXT), set_string_tip(STR_MAPGEN_HEIGHTMAP_SIZE, STR_MAPGEN_HEIGHTMAP_SIZE_LABEL_TOOLTIP), set_fill(1, 1),
                        /* Mapsize X * Y. */
                        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_MAPSIZE_X_PULLDOWN), set_tool_tip(STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(1, 1),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_BY, STR_NULL), set_fill(0, 1), set_alignment(StringAlignment::SA_CENTER),
                            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_MAPSIZE_Y_PULLDOWN), set_tool_tip(STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(1, 1),
                        end_container(),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_HEIGHTMAP_ROTATION_PULLDOWN), set_tool_tip(STR_CONFIG_SETTING_HEIGHTMAP_ROTATION_TOOLTIP), set_fill(1, 1),
                        /* Heightmap highest peak. */
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_HEIGHTMAP_HEIGHT_DOWN), set_sprite_tip(SPR_ARROW_DOWN, STR_MAPGEN_HEIGHTMAP_HEIGHT_DOWN_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_HEIGHTMAP_HEIGHT_TEXT), set_tool_tip(STR_MAPGEN_HEIGHTMAP_HEIGHT_TOOLTIP), set_fill(1, 1),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_HEIGHTMAP_HEIGHT_UP), set_sprite_tip(SPR_ARROW_UP, STR_MAPGEN_HEIGHTMAP_HEIGHT_UP_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                        end_container(),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_RIVER_PULLDOWN), set_tool_tip(STR_CONFIG_SETTING_RIVER_AMOUNT_HELPTEXT), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_BORDERS_PULLDOWN), set_tool_tip(STR_MAPGEN_BORDER_TYPE_TOOLTIP), set_fill(1, 1),
                    end_container(),
                end_container(),

                /* Right half (all other options) */
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    /* Right half labels (global column 3) */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_GL_CLIMATE_SEL_LABEL),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_SNOW_COVERAGE, STR_CONFIG_SETTING_SNOW_COVERAGE_HELPTEXT), set_fill(1, 1),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_DESERT_COVERAGE, STR_CONFIG_SETTING_DESERT_COVERAGE_HELPTEXT), set_fill(1, 1),
                            ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1),
                        end_container(),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_DATE, STR_MAPGEN_DATE_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_TOWN_NAME_LABEL, STR_MAPGEN_TOWN_NAME_DROPDOWN_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_NUMBER_OF_TOWNS, STR_MAPGEN_NUMBER_OF_TOWNS_TOOLTIP), set_fill(1, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_NUMBER_OF_INDUSTRIES, STR_MAPGEN_NUMBER_OF_INDUSTRIES_TOOLTIP), set_fill(1, 1),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1),
                    end_container(),

                    /* Right half widgets (global column 4) */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        /* Climate selector. */
                        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_GL_CLIMATE_SEL_SELECTOR),
                            /* Snow coverage. */
                            ncontainer(WidgetType::NWID_HORIZONTAL),
                                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_SNOW_COVERAGE_DOWN), set_sprite_tip(SPR_ARROW_DOWN, STR_MAPGEN_SNOW_COVERAGE_DOWN_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_SNOW_COVERAGE_TEXT), set_tool_tip(STR_CONFIG_SETTING_SNOW_COVERAGE_HELPTEXT), set_fill(1, 1),
                                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_SNOW_COVERAGE_UP), set_sprite_tip(SPR_ARROW_UP, STR_MAPGEN_SNOW_COVERAGE_UP_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            end_container(),
                            /* Desert coverage. */
                            ncontainer(WidgetType::NWID_HORIZONTAL),
                                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_DESERT_COVERAGE_DOWN), set_sprite_tip(SPR_ARROW_DOWN, STR_MAPGEN_DESERT_COVERAGE_DOWN_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_ORANGE, WID_GL_DESERT_COVERAGE_TEXT), set_tool_tip(STR_CONFIG_SETTING_DESERT_COVERAGE_HELPTEXT), set_fill(1, 1),
                                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_DESERT_COVERAGE_UP), set_sprite_tip(SPR_ARROW_UP, STR_MAPGEN_DESERT_COVERAGE_UP_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            end_container(),
                            /* Temperate/Toyland spacer. */
                            ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1),
                        end_container(),
                        /* Starting date. */
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_START_DATE_DOWN), set_sprite_tip(SPR_ARROW_DOWN, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_BACKWARD_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_GL_START_DATE_TEXT), set_tool_tip(STR_MAPGEN_DATE_TOOLTIP), set_fill(1, 1),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_GL_START_DATE_UP), set_sprite_tip(SPR_ARROW_UP, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_FORWARD_TOOLTIP), set_fill(0, 1), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                        end_container(),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_TOWNNAME_DROPDOWN), set_tool_tip(STR_MAPGEN_TOWN_NAME_DROPDOWN_TOOLTIP), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_TOWN_PULLDOWN), set_tool_tip(STR_MAPGEN_NUMBER_OF_TOWNS_TOOLTIP), set_fill(1, 1),
                        nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_GL_INDUSTRY_PULLDOWN), set_tool_tip(STR_MAPGEN_NUMBER_OF_INDUSTRIES_TOOLTIP), set_fill(1, 1),
                        ncontainer(WidgetType::NWID_SPACER), set_fill(1, 1),
                    end_container(),
                end_container(),
            end_container(),

            /* AI, GS, and NewGRF settings */
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_GL_AI_BUTTON), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_MAPGEN_AI_SETTINGS, STR_MAPGEN_AI_SETTINGS_TOOLTIP), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_GL_GS_BUTTON), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_MAPGEN_GS_SETTINGS, STR_MAPGEN_GS_SETTINGS_TOOLTIP), set_fill(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_GL_NEWGRF_BUTTON), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL), set_string_tip(STR_MAPGEN_NEWGRF_SETTINGS, STR_MAPGEN_NEWGRF_SETTINGS_TOOLTIP), set_fill(1, 0),
            end_container(),

            /* Generate */
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_GL_GENERATE_BUTTON), set_minimal_text_lines(3, 0, FontSize::FS_NORMAL), set_string_tip(STR_MAPGEN_GENERATE, STR_MAPGEN_GENERATE_TOOLTIP), set_fill(1, 1),
        end_container(),
    end_container(),
];

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "window_number holds the GenerateLandscapeWindowMode u8"
)]
static LANDSCAPE_GENERATION_CALLBACK: QueryCallback = QueryCallback(|w, confirmed| {
    if confirmed {
        start_generating_landscape(GenerateLandscapeWindowMode::from_underlying(
            w.window_number().base() as u8,
        ));
    }
});

fn build_mapsize_drop_down() -> DropDownList {
    let mut list = DropDownList::new();

    for i in MIN_MAP_SIZE_BITS..=MAX_MAP_SIZE_BITS {
        list.push(make_drop_down_list_string_item(
            get_string(STR_JUST_INT, [Integer(1_u64 << i)]),
            i.cast_signed(),
            false,
            false,
        ));
    }

    list
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "NewGRF townname indices fit in u16/u32 as in BuildTownNameDropDown"
)]
fn build_town_name_drop_down() -> DropDownList {
    let mut list = DropDownList::new();

    /* Add and sort newgrf townnames generators */
    let count = grf_town_name_count();
    for i in 0..count {
        let name = get_grf_town_name_name(i as u16);
        list.push(make_drop_down_list_string_item(
            get_string(name, []),
            BUILTIN_TOWNNAME_GENERATOR_COUNT
                .wrapping_add(i as u32)
                .cast_signed(),
            false,
            false,
        ));
    }
    list.sort_naturally(0);

    let mut newgrf_size = list.len();
    /* Insert newgrf_names at the top of the list */
    if newgrf_size > 0 {
        list.push(make_drop_down_list_divider_item()); // separator line
        newgrf_size += 1;
    }

    /* Add and sort original townnames generators */
    for i in 0..BUILTIN_TOWNNAME_GENERATOR_COUNT {
        list.push(make_drop_down_list_string_item(
            get_string(
                StringID::from_base(STR_MAPGEN_TOWN_NAME_ORIGINAL_ENGLISH.base() + i),
                [],
            ),
            i.cast_signed(),
            false,
            false,
        ));
    }
    list.sort_naturally(newgrf_size);

    list
}

const ELEVATIONS: [StringID; 6] = [
    STR_TERRAIN_TYPE_VERY_FLAT,
    STR_TERRAIN_TYPE_FLAT,
    STR_TERRAIN_TYPE_HILLY,
    STR_TERRAIN_TYPE_MOUNTAINOUS,
    STR_TERRAIN_TYPE_ALPINIST,
    STR_TERRAIN_TYPE_CUSTOM,
];
const SEA_LAKES: [StringID; 5] = [
    STR_SEA_LEVEL_VERY_LOW,
    STR_SEA_LEVEL_LOW,
    STR_SEA_LEVEL_MEDIUM,
    STR_SEA_LEVEL_HIGH,
    STR_SEA_LEVEL_CUSTOM,
];
const RIVERS: [StringID; 4] = [
    STR_RIVERS_NONE,
    STR_RIVERS_FEW,
    STR_RIVERS_MODERATE,
    STR_RIVERS_LOT,
];
const BORDERS: [StringID; 3] = [
    STR_MAPGEN_BORDER_RANDOMIZE,
    STR_MAPGEN_BORDER_MANUAL,
    STR_MAPGEN_BORDER_INFINITE_WATER,
];
const SMOOTHNESS: [StringID; 4] = [
    STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_VERY_SMOOTH,
    STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_SMOOTH,
    STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_ROUGH,
    STR_CONFIG_SETTING_ROUGHNESS_OF_TERRAIN_VERY_ROUGH,
];
const ROTATION: [StringID; 2] = [
    STR_CONFIG_SETTING_HEIGHTMAP_ROTATION_COUNTER_CLOCKWISE,
    STR_CONFIG_SETTING_HEIGHTMAP_ROTATION_CLOCKWISE,
];
const NUM_TOWNS: [StringID; 5] = [
    STR_NUM_VERY_LOW,
    STR_NUM_LOW,
    STR_NUM_NORMAL,
    STR_NUM_HIGH,
    STR_NUM_CUSTOM,
];
const NUM_INDS: [StringID; 7] = [
    STR_FUNDING_ONLY,
    STR_MINIMAL,
    STR_NUM_VERY_LOW,
    STR_NUM_LOW,
    STR_NUM_NORMAL,
    STR_NUM_HIGH,
    STR_NUM_CUSTOM,
];
const VARIETY: [StringID; 6] = [
    STR_VARIETY_NONE,
    STR_VARIETY_VERY_LOW,
    STR_VARIETY_LOW,
    STR_VARIETY_MEDIUM,
    STR_VARIETY_HIGH,
    STR_VARIETY_VERY_HIGH,
];

const _: () = assert!(NUM_INDS.len() == IndustryDensity::ID_END.to_underlying() as usize);

/// `GenerateLandscapeWindow` (`genworld_gui.cpp`).
struct GenerateLandscapeWindow {
    widget_id: Cell<WidgetID>,
    x: Cell<u32>,
    y: Cell<u32>,
    name: WindowCell<EncodedString>,
    mode: Cell<GenerateLandscapeWindowMode>,
}

fn int_string(value: u64) -> Vec<u8> {
    get_string(STR_JUST_INT, [Integer(value)])
}

fn max_param_box(str_id: StringID, max: u64) -> Dimension {
    get_string_bounding_box(
        &get_string(
            str_id,
            [Integer(get_param_max_value(max, 0, FontSize::FS_NORMAL))],
        ),
        FontSize::FS_NORMAL,
    )
}

impl GenerateLandscapeWindow {
    fn show_number_query(
        &self,
        w: WindowRef,
        widget: WidgetID,
        value: u64,
        caption: StringID,
        max_len: u32,
        flags: QueryStringFlags,
    ) {
        self.widget_id.set(widget);
        show_query_string(
            &int_string(value),
            caption,
            max_len,
            w,
            CharSetFilter::CS_NUMERAL,
            flags,
        );
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped u32 heights fit in u8 and window_number holds GenerateLandscapeWindowMode"
    )]
    fn open(desc: &'static RustWindowDesc, number: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                widget_id: Cell::new(0),
                x: Cell::new(0),
                y: Cell::new(0),
                name: WindowCell::new(EncodedString::default()),
                mode: Cell::new(GenerateLandscapeWindowMode::GLWM_GENERATE),
            },
            |this, w| {
                w.init_nested(number);

                let settings = settings_newgame();
                w.lower_widget(
                    i32::from(settings.game_creation.landscape.get().to_underlying())
                        + WID_GL_TEMPERATE,
                );

                this.mode.set(GenerateLandscapeWindowMode::from_underlying(
                    w.window_number().base() as u8,
                ));

                /* Disable town and industry in SE */
                w.set_widget_disabled_state(
                    WID_GL_TOWN_PULLDOWN,
                    game_mode() == GameMode::GM_EDITOR,
                );
                w.set_widget_disabled_state(
                    WID_GL_INDUSTRY_PULLDOWN,
                    game_mode() == GameMode::GM_EDITOR,
                );

                /* In case the map_height_limit is changed, clamp heightmap_height and custom_terrain_type. */
                settings.game_creation.heightmap_height.set(clamp(
                    u32::from(settings.game_creation.heightmap_height.get()),
                    MIN_HEIGHTMAP_HEIGHT,
                    get_map_height_limit(),
                ) as u8);
                settings.game_creation.custom_terrain_type.set(clamp(
                    u32::from(settings.game_creation.custom_terrain_type.get()),
                    MIN_CUSTOM_TERRAIN_TYPE,
                    get_map_height_limit(),
                ) as u8);

                /* If original landgenerator is selected and alpinist terrain_type was selected, revert to mountainous. */
                if settings.game_creation.land_generator.get() == LandscapeGenerator::LG_ORIGINAL {
                    settings.difficulty.terrain_type.set(clamp(
                        settings.difficulty.terrain_type.get(),
                        0,
                        3,
                    ));
                }

                this.on_invalidate_data(w, 0, true);
            },
        )
    }
}

impl WindowHandler for GenerateLandscapeWindow {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::too_many_lines,
        reason = "the original's GetWidgetString switch; town_name minus BUILTIN_TOWNNAME_GENERATOR_COUNT fits in u16"
    )]
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let settings = settings_newgame();
        let border_string = |flag| {
            let borders = settings.game_creation.water_borders.get();
            if borders == BorderFlags::from_element(BorderFlag::Random) {
                STR_MAPGEN_BORDER_RANDOM
            } else if borders.test(flag) {
                STR_MAPGEN_BORDER_WATER
            } else {
                STR_MAPGEN_BORDER_FREEFORM
            }
        };
        match widget {
            WID_GL_START_DATE_TEXT => get_string(
                STR_JUST_DATE_LONG,
                [Integer(u64::from(
                    convert_ymd_to_date(settings.game_creation.starting_year.get(), 0, 1)
                        .base()
                        .cast_unsigned(),
                ))],
            ),
            WID_GL_MAPSIZE_X_PULLDOWN => {
                int_string(1_u64.wrapping_shl(u32::from(settings.game_creation.map_x.get())))
            }
            WID_GL_MAPSIZE_Y_PULLDOWN => {
                int_string(1_u64.wrapping_shl(u32::from(settings.game_creation.map_y.get())))
            }
            WID_GL_HEIGHTMAP_HEIGHT_TEXT => {
                int_string(u64::from(settings.game_creation.heightmap_height.get()))
            }
            WID_GL_SNOW_COVERAGE_TEXT => get_string(
                STR_MAPGEN_SNOW_COVERAGE_TEXT,
                [Integer(u64::from(
                    settings.game_creation.snow_coverage.get(),
                ))],
            ),
            WID_GL_DESERT_COVERAGE_TEXT => get_string(
                STR_MAPGEN_DESERT_COVERAGE_TEXT,
                [Integer(u64::from(
                    settings.game_creation.desert_coverage.get(),
                ))],
            ),
            WID_GL_TOWN_PULLDOWN => {
                if game_mode() == GameMode::GM_EDITOR {
                    return get_string(STR_CONFIG_SETTING_OFF, []);
                }
                if u32::from(settings.difficulty.number_towns.get())
                    == CUSTOM_TOWN_NUMBER_DIFFICULTY
                {
                    return get_string(
                        STR_NUM_CUSTOM_NUMBER,
                        [Integer(u64::from(
                            settings.game_creation.custom_town_number.get(),
                        ))],
                    );
                }
                get_string(
                    NUM_TOWNS[usize::from(settings.difficulty.number_towns.get())],
                    [],
                )
            }
            WID_GL_TOWNNAME_DROPDOWN => {
                let gen_ = u32::from(settings.game_creation.town_name.get());
                let name = if gen_ < BUILTIN_TOWNNAME_GENERATOR_COUNT {
                    StringID::from_base(STR_MAPGEN_TOWN_NAME_ORIGINAL_ENGLISH.base() + gen_)
                } else {
                    get_grf_town_name_name((gen_ - BUILTIN_TOWNNAME_GENERATOR_COUNT) as u16)
                };
                get_string(name, [])
            }
            WID_GL_INDUSTRY_PULLDOWN => {
                if game_mode() == GameMode::GM_EDITOR {
                    return get_string(STR_CONFIG_SETTING_OFF, []);
                }
                let density = settings.difficulty.industry_density.get();
                if density == IndustryDensity::ID_CUSTOM {
                    return get_string(
                        STR_NUM_CUSTOM_NUMBER,
                        [Integer(u64::from(
                            settings.game_creation.custom_industry_number.get(),
                        ))],
                    );
                }
                get_string(NUM_INDS[usize::from(density.to_underlying())], [])
            }
            WID_GL_TERRAIN_PULLDOWN => {
                let terrain = settings.difficulty.terrain_type.get();
                if u32::from(terrain) == CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY {
                    return get_string(
                        STR_TERRAIN_TYPE_CUSTOM_VALUE,
                        [Integer(u64::from(
                            settings.game_creation.custom_terrain_type.get(),
                        ))],
                    );
                }
                get_string(ELEVATIONS[usize::from(terrain)], [])
            }
            WID_GL_WATER_PULLDOWN => {
                let sea = settings.difficulty.quantity_sea_lakes.get();
                if u32::from(sea) == CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY {
                    return get_string(
                        STR_SEA_LEVEL_CUSTOM_PERCENTAGE,
                        [Integer(u64::from(
                            settings.game_creation.custom_sea_level.get(),
                        ))],
                    );
                }
                get_string(SEA_LAKES[usize::from(sea)], [])
            }
            WID_GL_HEIGHTMAP_NAME_TEXT => self.name.with(EncodedString::get_decoded_string),
            WID_GL_RIVER_PULLDOWN => get_string(
                RIVERS[usize::from(settings.game_creation.amount_of_rivers.get())],
                [],
            ),
            WID_GL_SMOOTHNESS_PULLDOWN => get_string(
                SMOOTHNESS[usize::from(settings.game_creation.tgen_smoothness.get())],
                [],
            ),
            WID_GL_VARIETY_PULLDOWN => get_string(
                VARIETY[usize::from(settings.game_creation.variety.get())],
                [],
            ),
            WID_GL_BORDERS_PULLDOWN => get_string(
                BORDERS[usize::from(settings.game_creation.water_border_presets.get())],
                [],
            ),
            WID_GL_WATER_NE => get_string(border_string(BorderFlag::NorthEast), []),
            WID_GL_WATER_NW => get_string(border_string(BorderFlag::NorthWest), []),
            WID_GL_WATER_SE => get_string(border_string(BorderFlag::SouthEast), []),
            WID_GL_WATER_SW => get_string(border_string(BorderFlag::SouthWest), []),
            WID_GL_HEIGHTMAP_ROTATION_PULLDOWN => get_string(
                ROTATION[usize::from(
                    settings
                        .game_creation
                        .heightmap_rotation
                        .get()
                        .to_underlying(),
                )],
                [],
            ),
            WID_GL_HEIGHTMAP_SIZE_TEXT => {
                let (first, second) = if settings.game_creation.heightmap_rotation.get()
                    == HeightmapRotation::HM_CLOCKWISE
                {
                    (self.y.get(), self.x.get())
                } else {
                    (self.x.get(), self.y.get())
                };
                get_string(
                    STR_MAPGEN_HEIGHTMAP_SIZE,
                    [Integer(u64::from(first)), Integer(u64::from(second))],
                )
            }
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        let settings = settings_newgame();
        let landscape = settings.game_creation.landscape.get();
        /* Update the climate buttons */
        w.set_widget_lowered_state(WID_GL_TEMPERATE, landscape == LandscapeType::Temperate);
        w.set_widget_lowered_state(WID_GL_ARCTIC, landscape == LandscapeType::Arctic);
        w.set_widget_lowered_state(WID_GL_TROPICAL, landscape == LandscapeType::Tropic);
        w.set_widget_lowered_state(WID_GL_TOYLAND, landscape == LandscapeType::Toyland);

        let land_generator = settings.game_creation.land_generator.get();
        /* You can't select smoothness / non-water borders if not terragenesis */
        if self.mode.get() == GenerateLandscapeWindowMode::GLWM_GENERATE {
            let original = land_generator == LandscapeGenerator::LG_ORIGINAL;
            let water_borders = settings.game_creation.water_borders.get();
            w.set_widget_disabled_state(WID_GL_SMOOTHNESS_PULLDOWN, original);
            w.set_widget_disabled_state(WID_GL_VARIETY_PULLDOWN, original);
            w.set_widget_disabled_state(WID_GL_BORDERS_PULLDOWN, original);
            w.set_widgets_disabled_state(
                original
                    || !settings.construction.freeform_edges.get()
                    || water_borders == BorderFlags::from_element(BorderFlag::Random),
                &[
                    WID_GL_WATER_NW,
                    WID_GL_WATER_NE,
                    WID_GL_WATER_SE,
                    WID_GL_WATER_SW,
                ],
            );

            w.set_widget_lowered_state(WID_GL_WATER_NW, water_borders.test(BorderFlag::NorthWest));
            w.set_widget_lowered_state(WID_GL_WATER_NE, water_borders.test(BorderFlag::NorthEast));
            w.set_widget_lowered_state(WID_GL_WATER_SE, water_borders.test(BorderFlag::SouthEast));
            w.set_widget_lowered_state(WID_GL_WATER_SW, water_borders.test(BorderFlag::SouthWest));

            w.set_widgets_disabled_state(
                original
                    && (landscape == LandscapeType::Arctic || landscape == LandscapeType::Tropic),
                &[WID_GL_TERRAIN_PULLDOWN, WID_GL_WATER_PULLDOWN],
            );
        }

        /* Disable snowline if not arctic */
        w.set_widget_disabled_state(
            WID_GL_SNOW_COVERAGE_TEXT,
            landscape != LandscapeType::Arctic,
        );
        /* Disable desert if not tropic */
        w.set_widget_disabled_state(
            WID_GL_DESERT_COVERAGE_TEXT,
            landscape != LandscapeType::Tropic,
        );

        /* Set snow/rainforest selections */
        let climate_plane = match landscape {
            LandscapeType::Temperate | LandscapeType::Toyland => 2,
            LandscapeType::Tropic => 1,
            // LandscapeType::Arctic (and any unreachable value)
            _ => 0,
        };
        w.set_displayed_plane(WID_GL_CLIMATE_SEL_LABEL, climate_plane);
        w.set_displayed_plane(WID_GL_CLIMATE_SEL_SELECTOR, climate_plane);

        /* Update availability of decreasing / increasing start date and snow level */
        if self.mode.get() == GenerateLandscapeWindowMode::GLWM_HEIGHTMAP {
            let height = u32::from(settings.game_creation.heightmap_height.get());
            w.set_widget_disabled_state(
                WID_GL_HEIGHTMAP_HEIGHT_DOWN,
                height <= MIN_HEIGHTMAP_HEIGHT,
            );
            w.set_widget_disabled_state(
                WID_GL_HEIGHTMAP_HEIGHT_UP,
                height >= get_map_height_limit(),
            );
        }
        let year = settings.game_creation.starting_year.get();
        w.set_widget_disabled_state(WID_GL_START_DATE_DOWN, year <= CalendarTime::MIN_YEAR);
        w.set_widget_disabled_state(WID_GL_START_DATE_UP, year >= CalendarTime::MAX_YEAR);
        let snow = settings.game_creation.snow_coverage.get();
        w.set_widget_disabled_state(
            WID_GL_SNOW_COVERAGE_DOWN,
            snow == 0 || landscape != LandscapeType::Arctic,
        );
        w.set_widget_disabled_state(
            WID_GL_SNOW_COVERAGE_UP,
            snow >= 100 || landscape != LandscapeType::Arctic,
        );
        let desert = settings.game_creation.desert_coverage.get();
        w.set_widget_disabled_state(
            WID_GL_DESERT_COVERAGE_DOWN,
            desert == 0 || landscape != LandscapeType::Tropic,
        );
        w.set_widget_disabled_state(
            WID_GL_DESERT_COVERAGE_UP,
            desert >= 100 || landscape != LandscapeType::Tropic,
        );

        /* Do not allow a custom sea level or terrain type with the original land generator. */
        if land_generator == LandscapeGenerator::LG_ORIGINAL {
            if u32::from(settings.difficulty.quantity_sea_lakes.get())
                == CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY
            {
                settings.difficulty.quantity_sea_lakes.set(1);
            }
            if u32::from(settings.difficulty.terrain_type.get())
                == CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY
            {
                settings.difficulty.terrain_type.set(1);
            }
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, s: &mut WidgetSize) {
        let mut d = Dimension {
            width: 0,
            height: get_height(FontSize::FS_NORMAL).cast_unsigned(),
        };
        let mut strs: &[StringID] = &[];
        match widget {
            WID_GL_TEMPERATE | WID_GL_ARCTIC | WID_GL_TROPICAL | WID_GL_TOYLAND => {
                let bevel = widget_dimensions().fullbevel;
                s.size.width = s.size.width.wrapping_add(bevel.horizontal());
                s.size.height = s.size.height.wrapping_add(bevel.vertical());
            }

            WID_GL_HEIGHTMAP_HEIGHT_TEXT => {
                d = get_string_bounding_box(
                    &int_string(u64::from(MAX_TILE_HEIGHT)),
                    FontSize::FS_NORMAL,
                );
            }
            WID_GL_START_DATE_TEXT => {
                d = get_string_bounding_box(
                    &get_string(
                        STR_JUST_DATE_LONG,
                        [Integer(u64::from(
                            convert_ymd_to_date(CalendarTime::MAX_YEAR, 0, 1)
                                .base()
                                .cast_unsigned(),
                        ))],
                    ),
                    FontSize::FS_NORMAL,
                );
            }
            WID_GL_MAPSIZE_X_PULLDOWN | WID_GL_MAPSIZE_Y_PULLDOWN => {
                d = max_param_box(STR_JUST_INT, u64::from(MAX_MAP_SIZE));
            }
            WID_GL_SNOW_COVERAGE_TEXT => {
                d = max_param_box(STR_MAPGEN_SNOW_COVERAGE_TEXT, u64::from(MAX_TILE_HEIGHT));
            }
            WID_GL_DESERT_COVERAGE_TEXT => {
                d = max_param_box(STR_MAPGEN_DESERT_COVERAGE_TEXT, u64::from(MAX_TILE_HEIGHT));
            }
            WID_GL_HEIGHTMAP_SIZE_TEXT => {
                d = get_string_bounding_box(
                    &get_string(
                        STR_MAPGEN_HEIGHTMAP_SIZE,
                        [
                            Integer(u64::from(self.x.get())),
                            Integer(u64::from(self.y.get())),
                        ],
                    ),
                    FontSize::FS_NORMAL,
                );
            }
            WID_GL_TOWN_PULLDOWN => {
                strs = &NUM_TOWNS;
                d = max_param_box(STR_NUM_CUSTOM_NUMBER, u64::from(CUSTOM_TOWN_MAX_NUMBER));
            }
            WID_GL_INDUSTRY_PULLDOWN => {
                strs = &NUM_INDS;
                d = max_param_box(STR_NUM_CUSTOM_NUMBER, u64::from(IndustryID::End.base()));
            }
            WID_GL_TERRAIN_PULLDOWN => {
                strs = &ELEVATIONS;
                d = max_param_box(
                    STR_TERRAIN_TYPE_CUSTOM_VALUE,
                    u64::from(MAX_MAP_HEIGHT_LIMIT),
                );
            }
            WID_GL_WATER_PULLDOWN => {
                strs = &SEA_LAKES;
                d = max_param_box(
                    STR_SEA_LEVEL_CUSTOM_PERCENTAGE,
                    u64::from(CUSTOM_SEA_LEVEL_MAX_PERCENTAGE),
                );
            }
            WID_GL_RIVER_PULLDOWN => strs = &RIVERS,
            WID_GL_SMOOTHNESS_PULLDOWN => strs = &SMOOTHNESS,
            WID_GL_VARIETY_PULLDOWN => strs = &VARIETY,
            WID_GL_HEIGHTMAP_ROTATION_PULLDOWN => strs = &ROTATION,
            WID_GL_BORDERS_PULLDOWN => strs = &BORDERS,
            WID_GL_WATER_NE | WID_GL_WATER_NW | WID_GL_WATER_SE | WID_GL_WATER_SW => {
                let border_box =
                    |id| get_string_bounding_box(&get_string(id, []), FontSize::FS_NORMAL);
                d = maxdim(
                    border_box(STR_MAPGEN_BORDER_RANDOM),
                    maxdim(
                        border_box(STR_MAPGEN_BORDER_WATER),
                        border_box(STR_MAPGEN_BORDER_FREEFORM),
                    ),
                );
            }
            WID_GL_HEIGHTMAP_NAME_TEXT => s.size.width = 0,
            _ => return,
        }
        d = maxdim(d, get_string_list_bounding_box(strs, FontSize::FS_NORMAL));
        d.width = d.width.wrapping_add(s.padding.width);
        d.height = d.height.wrapping_add(s.padding.height);
        s.size = maxdim(s.size, d);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::too_many_lines,
        reason = "the original's OnClick switch with clamped integer setting updates"
    )]
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let settings = settings_newgame();
        match widget {
            WID_GL_TEMPERATE | WID_GL_ARCTIC | WID_GL_TROPICAL | WID_GL_TOYLAND => {
                set_new_landscape_type(LandscapeType::from_underlying(
                    (widget - WID_GL_TEMPERATE) as u8,
                ));
                snd_click_beep();
            }

            WID_GL_MAPSIZE_X_PULLDOWN => {
                // Mapsize X
                show_drop_down_list(
                    w,
                    build_mapsize_drop_down(),
                    i32::from(settings.game_creation.map_x.get()),
                    WID_GL_MAPSIZE_X_PULLDOWN,
                    0,
                    DropDownOptions::EMPTY,
                );
            }

            WID_GL_MAPSIZE_Y_PULLDOWN => {
                // Mapsize Y
                show_drop_down_list(
                    w,
                    build_mapsize_drop_down(),
                    i32::from(settings.game_creation.map_y.get()),
                    WID_GL_MAPSIZE_Y_PULLDOWN,
                    0,
                    DropDownOptions::EMPTY,
                );
            }

            WID_GL_TOWN_PULLDOWN => {
                // Number of towns
                show_drop_down_menu(
                    w,
                    &NUM_TOWNS,
                    i32::from(settings.difficulty.number_towns.get()),
                    WID_GL_TOWN_PULLDOWN,
                    0,
                    0,
                    0,
                );
            }

            WID_GL_TOWNNAME_DROPDOWN => {
                // Townname generator
                show_drop_down_list(
                    w,
                    build_town_name_drop_down(),
                    i32::from(settings.game_creation.town_name.get()),
                    WID_GL_TOWNNAME_DROPDOWN,
                    0,
                    DropDownOptions::EMPTY,
                );
            }

            WID_GL_INDUSTRY_PULLDOWN => {
                // Number of industries
                show_drop_down_menu(
                    w,
                    &NUM_INDS,
                    i32::from(settings.difficulty.industry_density.get().to_underlying()),
                    WID_GL_INDUSTRY_PULLDOWN,
                    0,
                    0,
                    0,
                );
            }

            WID_GL_GENERATE_BUTTON => {
                // Generate
                /* Get rotated map size. */
                let (map_x, map_y) = if settings.game_creation.heightmap_rotation.get()
                    == HeightmapRotation::HM_CLOCKWISE
                {
                    (self.y.get(), self.x.get())
                } else {
                    (self.x.get(), self.y.get())
                };
                let mode = self.mode.get();
                if mode == GenerateLandscapeWindowMode::GLWM_HEIGHTMAP
                    && (map_x.wrapping_mul(2)
                        < (1_u32.wrapping_shl(u32::from(settings.game_creation.map_x.get())))
                        || map_x / 2
                            > (1_u32.wrapping_shl(u32::from(settings.game_creation.map_x.get())))
                        || map_y.wrapping_mul(2)
                            < (1_u32.wrapping_shl(u32::from(settings.game_creation.map_y.get())))
                        || map_y / 2
                            > (1_u32.wrapping_shl(u32::from(settings.game_creation.map_y.get()))))
                {
                    show_query(
                        get_encoded_string(STR_WARNING_HEIGHTMAP_SCALE_CAPTION, &[]),
                        get_encoded_string(STR_WARNING_HEIGHTMAP_SCALE_MESSAGE, &[]),
                        Some(w),
                        Some(QueryCallbackProc::Rust(&LANDSCAPE_GENERATION_CALLBACK)),
                        false,
                    );
                } else {
                    start_generating_landscape(mode);
                }
            }

            WID_GL_HEIGHTMAP_HEIGHT_DOWN | WID_GL_HEIGHTMAP_HEIGHT_UP => {
                // Height level buttons
                /* Don't allow too fast scrolling */
                if !w.flags().test(WindowFlag::Timeout) || w.timeout_timer() <= 1 {
                    w.handle_button_click(widget);

                    let next = i32::from(settings.game_creation.heightmap_height.get())
                        + (widget - WID_GL_HEIGHTMAP_HEIGHT_TEXT);
                    settings.game_creation.heightmap_height.set(clamp(
                        next,
                        MIN_HEIGHTMAP_HEIGHT.cast_signed(),
                        get_map_height_limit().cast_signed(),
                    ) as u8);
                    w.invalidate_data(0, true);
                }
                set_left_button_clicked(false);
            }

            WID_GL_HEIGHTMAP_HEIGHT_TEXT => {
                // Height level text
                self.widget_id.set(WID_GL_HEIGHTMAP_HEIGHT_TEXT);
                show_query_string(
                    &get_string(
                        STR_JUST_INT,
                        [Integer(u64::from(
                            settings.game_creation.heightmap_height.get(),
                        ))],
                    ),
                    STR_MAPGEN_HEIGHTMAP_HEIGHT_QUERY_CAPT,
                    4,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY.set(QueryStringFlag::EnableDefault),
                );
                snd_click_beep();
            }

            WID_GL_START_DATE_DOWN | WID_GL_START_DATE_UP => {
                // Year buttons
                /* Don't allow too fast scrolling */
                if !w.flags().test(WindowFlag::Timeout) || w.timeout_timer() <= 1 {
                    w.handle_button_click(widget);

                    let next = CalendarYear::from_base(
                        settings
                            .game_creation
                            .starting_year
                            .get()
                            .base()
                            .wrapping_add(widget - WID_GL_START_DATE_TEXT),
                    );
                    settings.game_creation.starting_year.set(clamp(
                        next,
                        CalendarTime::MIN_YEAR,
                        CalendarTime::MAX_YEAR,
                    ));
                    w.invalidate_data(0, true);
                }
                set_left_button_clicked(false);
            }

            WID_GL_START_DATE_TEXT => {
                // Year text
                self.widget_id.set(WID_GL_START_DATE_TEXT);
                show_query_string(
                    &get_string(
                        STR_JUST_INT,
                        [Integer(u64::from(
                            settings
                                .game_creation
                                .starting_year
                                .get()
                                .base()
                                .cast_unsigned(),
                        ))],
                    ),
                    STR_MAPGEN_START_DATE_QUERY_CAPT,
                    8,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY.set(QueryStringFlag::EnableDefault),
                );
            }

            WID_GL_SNOW_COVERAGE_DOWN | WID_GL_SNOW_COVERAGE_UP => {
                // Snow coverage buttons
                /* Don't allow too fast scrolling */
                if !w.flags().test(WindowFlag::Timeout) || w.timeout_timer() <= 1 {
                    w.handle_button_click(widget);

                    let next = i32::from(settings.game_creation.snow_coverage.get())
                        + (widget - WID_GL_SNOW_COVERAGE_TEXT) * 10;
                    settings
                        .game_creation
                        .snow_coverage
                        .set(clamp(next, 0, 100) as u8);
                    w.invalidate_data(0, true);
                }
                set_left_button_clicked(false);
            }

            WID_GL_SNOW_COVERAGE_TEXT => {
                // Snow coverage text
                self.widget_id.set(WID_GL_SNOW_COVERAGE_TEXT);
                show_query_string(
                    &get_string(
                        STR_JUST_INT,
                        [Integer(u64::from(
                            settings.game_creation.snow_coverage.get(),
                        ))],
                    ),
                    STR_MAPGEN_SNOW_COVERAGE_QUERY_CAPT,
                    4,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY.set(QueryStringFlag::EnableDefault),
                );
                snd_click_beep();
            }

            WID_GL_DESERT_COVERAGE_DOWN | WID_GL_DESERT_COVERAGE_UP => {
                // Desert coverage buttons
                /* Don't allow too fast scrolling */
                if !w.flags().test(WindowFlag::Timeout) || w.timeout_timer() <= 1 {
                    w.handle_button_click(widget);

                    let next = i32::from(settings.game_creation.desert_coverage.get())
                        + (widget - WID_GL_DESERT_COVERAGE_TEXT) * 10;
                    settings
                        .game_creation
                        .desert_coverage
                        .set(clamp(next, 0, 100) as u8);
                    w.invalidate_data(0, true);
                }
                set_left_button_clicked(false);
            }

            WID_GL_DESERT_COVERAGE_TEXT => {
                // Desert line text
                self.widget_id.set(WID_GL_DESERT_COVERAGE_TEXT);
                show_query_string(
                    &get_string(
                        STR_JUST_INT,
                        [Integer(u64::from(
                            settings.game_creation.desert_coverage.get(),
                        ))],
                    ),
                    STR_MAPGEN_DESERT_COVERAGE_QUERY_CAPT,
                    4,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY.set(QueryStringFlag::EnableDefault),
                );
                snd_click_beep();
            }

            WID_GL_HEIGHTMAP_ROTATION_PULLDOWN => {
                // Heightmap rotation
                show_drop_down_menu(
                    w,
                    &ROTATION,
                    i32::from(
                        settings
                            .game_creation
                            .heightmap_rotation
                            .get()
                            .to_underlying(),
                    ),
                    WID_GL_HEIGHTMAP_ROTATION_PULLDOWN,
                    0,
                    0,
                    0,
                );
            }

            WID_GL_TERRAIN_PULLDOWN => {
                // Terrain type
                /* For the original map generation only the first four are valid. */
                let hidden_mask = if settings.game_creation.land_generator.get()
                    == LandscapeGenerator::LG_ORIGINAL
                {
                    !0xF_u32
                } else {
                    0
                };
                show_drop_down_menu(
                    w,
                    &ELEVATIONS,
                    i32::from(settings.difficulty.terrain_type.get()),
                    WID_GL_TERRAIN_PULLDOWN,
                    0,
                    hidden_mask,
                    0,
                );
            }

            WID_GL_WATER_PULLDOWN => {
                // Water quantity
                let mut hidden_mask = 0_u32;
                /* Disable custom water level when the original map generator is active. */
                if settings.game_creation.land_generator.get() == LandscapeGenerator::LG_ORIGINAL {
                    hidden_mask |= 1_u32 << CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY;
                }
                show_drop_down_menu(
                    w,
                    &SEA_LAKES,
                    i32::from(settings.difficulty.quantity_sea_lakes.get()),
                    WID_GL_WATER_PULLDOWN,
                    0,
                    hidden_mask,
                    0,
                );
            }

            WID_GL_RIVER_PULLDOWN => {
                // Amount of rivers
                show_drop_down_menu(
                    w,
                    &RIVERS,
                    i32::from(settings.game_creation.amount_of_rivers.get()),
                    WID_GL_RIVER_PULLDOWN,
                    0,
                    0,
                    0,
                );
            }

            WID_GL_SMOOTHNESS_PULLDOWN => {
                // Map smoothness
                show_drop_down_menu(
                    w,
                    &SMOOTHNESS,
                    i32::from(settings.game_creation.tgen_smoothness.get()),
                    WID_GL_SMOOTHNESS_PULLDOWN,
                    0,
                    0,
                    0,
                );
            }

            WID_GL_VARIETY_PULLDOWN => {
                // Map variety
                show_drop_down_menu(
                    w,
                    &VARIETY,
                    i32::from(settings.game_creation.variety.get()),
                    WID_GL_VARIETY_PULLDOWN,
                    0,
                    0,
                    0,
                );
            }

            /* Map borders */
            WID_GL_BORDERS_PULLDOWN => {
                /* When loading a heightmap, hide the first option "Random". */
                let hidden_mask = if self.mode.get() == GenerateLandscapeWindowMode::GLWM_HEIGHTMAP
                {
                    1_u32 << 0
                } else {
                    0
                };
                show_drop_down_menu(
                    w,
                    &BORDERS,
                    i32::from(settings.game_creation.water_border_presets.get()),
                    WID_GL_BORDERS_PULLDOWN,
                    0,
                    hidden_mask,
                    0,
                );
            }

            WID_GL_WATER_NW => {
                let borders = settings.game_creation.water_borders.get();
                settings
                    .game_creation
                    .water_borders
                    .set(borders.flip(BorderFlag::NorthWest));
                snd_click_beep();
                w.invalidate_data(0, true);
            }

            WID_GL_WATER_NE => {
                let borders = settings.game_creation.water_borders.get();
                settings
                    .game_creation
                    .water_borders
                    .set(borders.flip(BorderFlag::NorthEast));
                snd_click_beep();
                w.invalidate_data(0, true);
            }

            WID_GL_WATER_SE => {
                let borders = settings.game_creation.water_borders.get();
                settings
                    .game_creation
                    .water_borders
                    .set(borders.flip(BorderFlag::SouthEast));
                snd_click_beep();
                w.invalidate_data(0, true);
            }

            WID_GL_WATER_SW => {
                let borders = settings.game_creation.water_borders.get();
                settings
                    .game_creation
                    .water_borders
                    .set(borders.flip(BorderFlag::SouthWest));
                snd_click_beep();
                w.invalidate_data(0, true);
            }

            WID_GL_AI_BUTTON => {
                // AI Settings
                show_ai_config_window();
            }

            WID_GL_GS_BUTTON => {
                // Game Script Settings
                show_gs_config_window();
            }

            WID_GL_NEWGRF_BUTTON => {
                // NewGRF Settings
                show_newgrf_settings(true, true, false, grfconfig_newgame());
            }

            _ => {}
        }
    }

    fn on_timeout(&self, w: WindowRef) {
        if self.mode.get() == GenerateLandscapeWindowMode::GLWM_HEIGHTMAP {
            for wid in [
                WID_GL_HEIGHTMAP_HEIGHT_DOWN,
                WID_GL_HEIGHTMAP_HEIGHT_UP,
                WID_GL_START_DATE_DOWN,
                WID_GL_START_DATE_UP,
                WID_GL_SNOW_COVERAGE_UP,
                WID_GL_SNOW_COVERAGE_DOWN,
                WID_GL_DESERT_COVERAGE_UP,
                WID_GL_DESERT_COVERAGE_DOWN,
            ] {
                w.raise_widget_when_lowered(wid);
            }
        } else {
            for wid in [
                WID_GL_START_DATE_DOWN,
                WID_GL_START_DATE_UP,
                WID_GL_SNOW_COVERAGE_UP,
                WID_GL_SNOW_COVERAGE_DOWN,
                WID_GL_DESERT_COVERAGE_UP,
                WID_GL_DESERT_COVERAGE_DOWN,
            ] {
                w.raise_widget_when_lowered(wid);
            }
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "dropdown indices fit in u8 settings fields"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        let settings = settings_newgame();
        match widget {
            WID_GL_MAPSIZE_X_PULLDOWN => settings.game_creation.map_x.set(index as u8),
            WID_GL_MAPSIZE_Y_PULLDOWN => settings.game_creation.map_y.set(index as u8),
            WID_GL_RIVER_PULLDOWN => settings.game_creation.amount_of_rivers.set(index as u8),
            WID_GL_SMOOTHNESS_PULLDOWN => settings.game_creation.tgen_smoothness.set(index as u8),
            WID_GL_VARIETY_PULLDOWN => settings.game_creation.variety.set(index as u8),

            WID_GL_HEIGHTMAP_ROTATION_PULLDOWN => settings
                .game_creation
                .heightmap_rotation
                .set(HeightmapRotation::from_underlying(index as u8)),

            WID_GL_TOWN_PULLDOWN => {
                if index.cast_unsigned() == CUSTOM_TOWN_NUMBER_DIFFICULTY {
                    self.show_number_query(
                        w,
                        widget,
                        u64::from(settings.game_creation.custom_town_number.get()),
                        STR_MAPGEN_NUMBER_OF_TOWNS,
                        5,
                        QueryStringFlags::EMPTY,
                    );
                }
                settings.difficulty.number_towns.set(index as u8);
            }

            WID_GL_TOWNNAME_DROPDOWN => {
                // Town names
                if game_mode() == GameMode::GM_MENU || town_pool_num_items() == 0 {
                    settings.game_creation.town_name.set(index as u8);
                    set_window_dirty(
                        WindowClass::WC_GAME_OPTIONS,
                        WindowNumber::from(WindowNumberEnum::WN_GAME_OPTIONS_GAME_OPTIONS),
                    );
                }
            }

            WID_GL_INDUSTRY_PULLDOWN => {
                if index.cast_unsigned() == u32::from(IndustryDensity::ID_CUSTOM.to_underlying()) {
                    self.show_number_query(
                        w,
                        widget,
                        u64::from(settings.game_creation.custom_industry_number.get()),
                        STR_MAPGEN_NUMBER_OF_INDUSTRIES,
                        5,
                        QueryStringFlags::EMPTY,
                    );
                }
                settings
                    .difficulty
                    .industry_density
                    .set(IndustryDensity::from_underlying(index as u8));
            }

            WID_GL_TERRAIN_PULLDOWN => {
                if index.cast_unsigned() == CUSTOM_TERRAIN_TYPE_NUMBER_DIFFICULTY {
                    self.show_number_query(
                        w,
                        widget,
                        u64::from(settings.game_creation.custom_terrain_type.get()),
                        STR_MAPGEN_TERRAIN_TYPE_QUERY_CAPT,
                        4,
                        QueryStringFlags::EMPTY,
                    );
                }
                settings.difficulty.terrain_type.set(index as u8);
            }

            WID_GL_BORDERS_PULLDOWN => {
                match BorderFlagPresets::from_underlying(index as u8) {
                    BorderFlagPresets::BFP_RANDOM => {
                        settings
                            .game_creation
                            .water_borders
                            .set(BorderFlags::from_element(BorderFlag::Random));
                        settings.construction.freeform_edges.set(true);
                    }
                    BorderFlagPresets::BFP_MANUAL => {
                        settings.game_creation.water_borders.set(BorderFlags::EMPTY);
                        settings.construction.freeform_edges.set(true);
                    }
                    BorderFlagPresets::BFP_INFINITE_WATER => {
                        settings.game_creation.water_borders.set(BORDERFLAGS_ALL);
                        settings.construction.freeform_edges.set(false);
                    }
                    _ => {}
                }
                settings.game_creation.water_border_presets.set(index as u8);
            }

            WID_GL_WATER_PULLDOWN => {
                if index.cast_unsigned() == CUSTOM_SEA_LEVEL_NUMBER_DIFFICULTY {
                    self.show_number_query(
                        w,
                        widget,
                        u64::from(settings.game_creation.custom_sea_level.get()),
                        STR_MAPGEN_SEA_LEVEL,
                        3,
                        QueryStringFlags::EMPTY,
                    );
                }
                settings.difficulty.quantity_sea_lakes.set(index as u8);
            }

            _ => {}
        }
        w.invalidate_data(0, true);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped query values fit in their target setting widths"
    )]
    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        /* Was 'cancel' pressed? */
        let Some(str) = str else {
            return;
        };

        let widget_id = self.widget_id.get();
        let value = if str.is_empty() {
            /* An empty string means revert to the default */
            match widget_id {
                WID_GL_HEIGHTMAP_HEIGHT_TEXT => MAP_HEIGHT_LIMIT_AUTO_MINIMUM.cast_signed(),
                WID_GL_START_DATE_TEXT => CalendarTime::DEF_START_YEAR.base(),
                WID_GL_SNOW_COVERAGE_TEXT => DEF_SNOW_COVERAGE.cast_signed(),
                WID_GL_DESERT_COVERAGE_TEXT => DEF_DESERT_COVERAGE.cast_signed(),
                WID_GL_TOWN_PULLDOWN | WID_GL_INDUSTRY_PULLDOWN => 1,
                WID_GL_TERRAIN_PULLDOWN => MIN_MAP_HEIGHT_LIMIT.cast_signed(),
                WID_GL_WATER_PULLDOWN => CUSTOM_SEA_LEVEL_MIN_PERCENTAGE.cast_signed(),
                _ => not_reached(),
            }
        } else {
            let Some(val) = parse_signed_integer_clamped(str, 10) else {
                return;
            };
            val
        };

        let settings = settings_newgame();
        match widget_id {
            WID_GL_HEIGHTMAP_HEIGHT_TEXT => {
                w.set_widget_dirty(WID_GL_HEIGHTMAP_HEIGHT_TEXT);
                settings.game_creation.heightmap_height.set(clamp(
                    value,
                    MIN_HEIGHTMAP_HEIGHT.cast_signed(),
                    get_map_height_limit().cast_signed(),
                ) as u8);
            }

            WID_GL_START_DATE_TEXT => {
                w.set_widget_dirty(WID_GL_START_DATE_TEXT);
                settings.game_creation.starting_year.set(clamp(
                    CalendarYear::from_base(value),
                    CalendarTime::MIN_YEAR,
                    CalendarTime::MAX_YEAR,
                ));
            }

            WID_GL_SNOW_COVERAGE_TEXT => {
                w.set_widget_dirty(WID_GL_SNOW_COVERAGE_TEXT);
                settings
                    .game_creation
                    .snow_coverage
                    .set(clamp(value, 0, 100) as u8);
            }

            WID_GL_DESERT_COVERAGE_TEXT => {
                w.set_widget_dirty(WID_GL_DESERT_COVERAGE_TEXT);
                settings
                    .game_creation
                    .desert_coverage
                    .set(clamp(value, 0, 100) as u8);
            }

            WID_GL_TOWN_PULLDOWN => {
                settings.game_creation.custom_town_number.set(clamp(
                    value,
                    1,
                    CUSTOM_TOWN_MAX_NUMBER.cast_signed(),
                ) as u16);
            }

            WID_GL_INDUSTRY_PULLDOWN => {
                settings.game_creation.custom_industry_number.set(clamp(
                    value,
                    1,
                    i32::from(IndustryID::End.base()),
                ) as u16);
            }

            WID_GL_TERRAIN_PULLDOWN => {
                settings.game_creation.custom_terrain_type.set(clamp(
                    value,
                    MIN_CUSTOM_TERRAIN_TYPE.cast_signed(),
                    get_map_height_limit().cast_signed(),
                ) as u8);
            }

            WID_GL_WATER_PULLDOWN => {
                settings.game_creation.custom_sea_level.set(clamp(
                    value,
                    CUSTOM_SEA_LEVEL_MIN_PERCENTAGE.cast_signed(),
                    CUSTOM_SEA_LEVEL_MAX_PERCENTAGE.cast_signed(),
                ) as u8);
            }

            _ => {}
        }

        w.invalidate_data(0, true);
    }
}

/// `_generate_landscape_desc` (`genworld_gui.cpp` 0).
pub(crate) static GENERATE_LANDSCAPE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_GENERATE_LANDSCAPE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_GENERATE_LANDSCAPE_WIDGETS,
);

/// `_heightmap_load_desc` (`genworld_gui.cpp` 1).
pub(crate) static HEIGHTMAP_LOAD_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_GENERATE_LANDSCAPE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_HEIGHTMAP_LOAD_WIDGETS,
);

fn show_generate_landscape_mode(mode: GenerateLandscapeWindowMode) {
    let mut x = 0_u32;
    let mut y = 0_u32;
    let mut title = EncodedString::default();

    close_window_by_class(WindowClass::WC_GENERATE_LANDSCAPE, 0);

    /* Generate a new seed when opening the window */
    settings_newgame()
        .game_creation
        .generation_seed
        .set(interactive_random());

    if mode == GenerateLandscapeWindowMode::GLWM_HEIGHTMAP {
        let (dft, filename, file_title) = file_to_saveload(|file| {
            (
                file.ftype.detailed,
                file.name.as_slice().to_vec(),
                EncodedString::from_native(file.title.as_slice()),
            )
        });
        /* If the function returns None, it means there was a problem loading the heightmap */
        let Some((hx, hy)) = get_heightmap_dimensions(dft, &filename) else {
            return;
        };
        x = hx;
        y = hy;
        title = file_title;
    }

    let desc = if mode == GenerateLandscapeWindowMode::GLWM_HEIGHTMAP {
        &HEIGHTMAP_LOAD_DESC
    } else {
        &GENERATE_LANDSCAPE_DESC
    };
    let number = WindowNumber::from_base(i32::from(mode.to_underlying()));
    let w = allocate_window_desc_front(desc, number, |n| GenerateLandscapeWindow::open(desc, n));

    if mode == GenerateLandscapeWindowMode::GLWM_HEIGHTMAP
        && let Some(w) = w
    {
        w.with_state(|this: &GenerateLandscapeWindow| {
            this.x.set(x);
            this.y.set(y);
            this.name.with_mut(|name| *name = title);
        });
    }

    set_window_dirty(WindowClass::WC_GENERATE_LANDSCAPE, number);
}

/// Start with a normal game (`ShowGenerateLandscape`).
pub(crate) fn show_generate_landscape() {
    show_generate_landscape_mode(GenerateLandscapeWindowMode::GLWM_GENERATE);
}

/// Start with loading a heightmap (`ShowHeightmapLoad`).
pub(crate) fn show_heightmap_load() {
    show_generate_landscape_mode(GenerateLandscapeWindowMode::GLWM_HEIGHTMAP);
}

/// [`show_heightmap_load`] for `src/fios_gui.cpp` until #1517 PR 3 ports it.
#[expect(unsafe_code, reason = "a C ABI export for fios_gui.cpp (#1517 PR 3)")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_heightmap_load() {
    show_heightmap_load();
}

/// `CreateScenarioWindow` (`genworld_gui.cpp`).
struct CreateScenarioWindow {
    widget_id: Cell<WidgetID>,
}

impl CreateScenarioWindow {
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &CREATE_SCENARIO_DESC,
            |_| Self {
                widget_id: Cell::new(0),
            },
            |_, w| {
                w.init_nested(window_number);
                w.lower_widget(
                    i32::from(
                        settings_newgame()
                            .game_creation
                            .landscape
                            .get()
                            .to_underlying(),
                    ) + WID_CS_TEMPERATE,
                );
            },
        )
    }
}

impl WindowHandler for CreateScenarioWindow {
    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let settings = settings_newgame();
        match widget {
            WID_CS_START_DATE_TEXT => get_string(
                STR_JUST_DATE_LONG,
                [Integer(u64::from(
                    convert_ymd_to_date(settings.game_creation.starting_year.get(), 0, 1)
                        .base()
                        .cast_unsigned(),
                ))],
            ),

            WID_CS_MAPSIZE_X_PULLDOWN => get_string(
                STR_JUST_INT,
                [Integer(1_u64.wrapping_shl(u32::from(
                    settings.game_creation.map_x.get(),
                )))],
            ),

            WID_CS_MAPSIZE_Y_PULLDOWN => get_string(
                STR_JUST_INT,
                [Integer(1_u64.wrapping_shl(u32::from(
                    settings.game_creation.map_y.get(),
                )))],
            ),

            WID_CS_FLAT_LAND_HEIGHT_TEXT => get_string(
                STR_JUST_INT,
                [Integer(u64::from(
                    settings.game_creation.se_flat_world_height.get(),
                ))],
            ),

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_paint(&self, w: WindowRef) {
        let settings = settings_newgame();
        let year = settings.game_creation.starting_year.get();
        let height = u32::from(settings.game_creation.se_flat_world_height.get());
        let landscape = settings.game_creation.landscape.get();

        w.set_widget_disabled_state(WID_CS_START_DATE_DOWN, year <= CalendarTime::MIN_YEAR);
        w.set_widget_disabled_state(WID_CS_START_DATE_UP, year >= CalendarTime::MAX_YEAR);
        w.set_widget_disabled_state(WID_CS_FLAT_LAND_HEIGHT_DOWN, height == 0);
        w.set_widget_disabled_state(WID_CS_FLAT_LAND_HEIGHT_UP, height >= get_map_height_limit());

        w.set_widget_lowered_state(WID_CS_TEMPERATE, landscape == LandscapeType::Temperate);
        w.set_widget_lowered_state(WID_CS_ARCTIC, landscape == LandscapeType::Arctic);
        w.set_widget_lowered_state(WID_CS_TROPICAL, landscape == LandscapeType::Tropic);
        w.set_widget_lowered_state(WID_CS_TOYLAND, landscape == LandscapeType::Toyland);

        w.draw_widgets();
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, s: &mut WidgetSize) {
        let str = match widget {
            WID_CS_TEMPERATE | WID_CS_ARCTIC | WID_CS_TROPICAL | WID_CS_TOYLAND => {
                let bevel = widget_dimensions().fullbevel;
                s.size.width = s.size.width.wrapping_add(bevel.horizontal());
                s.size.height = s.size.height.wrapping_add(bevel.vertical());
                return;
            }

            WID_CS_START_DATE_TEXT => get_string(
                STR_JUST_DATE_LONG,
                [Integer(u64::from(
                    convert_ymd_to_date(CalendarTime::MAX_YEAR, 0, 1)
                        .base()
                        .cast_unsigned(),
                ))],
            ),

            WID_CS_MAPSIZE_X_PULLDOWN | WID_CS_MAPSIZE_Y_PULLDOWN => get_string(
                STR_JUST_INT,
                [Integer(get_param_max_value(
                    u64::from(MAX_MAP_SIZE),
                    0,
                    FontSize::FS_NORMAL,
                ))],
            ),

            WID_CS_FLAT_LAND_HEIGHT_TEXT => get_string(
                STR_JUST_INT,
                [Integer(get_param_max_value(
                    u64::from(MAX_TILE_HEIGHT),
                    0,
                    FontSize::FS_NORMAL,
                ))],
            ),

            _ => return,
        };
        let mut d = get_string_bounding_box(&str, FontSize::FS_NORMAL);
        d.width = d.width.wrapping_add(s.padding.width);
        d.height = d.height.wrapping_add(s.padding.height);
        s.size = maxdim(s.size, d);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped setting updates fit in u8"
    )]
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let settings = settings_newgame();
        match widget {
            WID_CS_TEMPERATE | WID_CS_ARCTIC | WID_CS_TROPICAL | WID_CS_TOYLAND => {
                w.raise_widget(
                    i32::from(settings.game_creation.landscape.get().to_underlying())
                        + WID_CS_TEMPERATE,
                );
                set_new_landscape_type(LandscapeType::from_underlying(
                    (widget - WID_CS_TEMPERATE) as u8,
                ));
            }

            WID_CS_MAPSIZE_X_PULLDOWN | WID_CS_MAPSIZE_Y_PULLDOWN => {
                // Mapsize X / Y
                let selected = if widget == WID_CS_MAPSIZE_X_PULLDOWN {
                    settings.game_creation.map_x.get()
                } else {
                    settings.game_creation.map_y.get()
                };
                show_drop_down_list(
                    w,
                    build_mapsize_drop_down(),
                    i32::from(selected),
                    widget,
                    0,
                    DropDownOptions::EMPTY,
                );
            }

            WID_CS_EMPTY_WORLD => {
                // Empty world / flat world
                start_generating_landscape(GenerateLandscapeWindowMode::GLWM_SCENARIO);
            }

            WID_CS_RANDOM_WORLD => {
                // Generate
                show_generate_landscape();
            }

            WID_CS_START_DATE_DOWN | WID_CS_START_DATE_UP => {
                // Year buttons
                /* Don't allow too fast scrolling */
                if !w.flags().test(WindowFlag::Timeout) || w.timeout_timer() <= 1 {
                    w.handle_button_click(widget);
                    w.set_dirty();

                    let next = CalendarYear::from_base(
                        settings
                            .game_creation
                            .starting_year
                            .get()
                            .base()
                            .wrapping_add(widget - WID_CS_START_DATE_TEXT),
                    );
                    settings.game_creation.starting_year.set(clamp(
                        next,
                        CalendarTime::MIN_YEAR,
                        CalendarTime::MAX_YEAR,
                    ));
                }
                set_left_button_clicked(false);
            }

            WID_CS_START_DATE_TEXT => {
                // Year text
                self.widget_id.set(WID_CS_START_DATE_TEXT);
                show_query_string(
                    &int_string(u64::from(
                        settings
                            .game_creation
                            .starting_year
                            .get()
                            .base()
                            .cast_unsigned(),
                    )),
                    STR_MAPGEN_START_DATE_QUERY_CAPT,
                    8,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY,
                );
            }

            WID_CS_FLAT_LAND_HEIGHT_DOWN | WID_CS_FLAT_LAND_HEIGHT_UP => {
                // Height level buttons
                /* Don't allow too fast scrolling */
                if !w.flags().test(WindowFlag::Timeout) || w.timeout_timer() <= 1 {
                    w.handle_button_click(widget);
                    w.set_dirty();

                    let next = i32::from(settings.game_creation.se_flat_world_height.get())
                        + (widget - WID_CS_FLAT_LAND_HEIGHT_TEXT);
                    settings.game_creation.se_flat_world_height.set(clamp(
                        next,
                        0,
                        get_map_height_limit().cast_signed(),
                    ) as u8);
                }
                set_left_button_clicked(false);
            }

            WID_CS_FLAT_LAND_HEIGHT_TEXT => {
                // Height level text
                self.widget_id.set(WID_CS_FLAT_LAND_HEIGHT_TEXT);
                show_query_string(
                    &int_string(u64::from(settings.game_creation.se_flat_world_height.get())),
                    STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_QUERY_CAPT,
                    4,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY,
                );
            }

            _ => {}
        }
    }

    fn on_timeout(&self, w: WindowRef) {
        for wid in [
            WID_CS_START_DATE_DOWN,
            WID_CS_START_DATE_UP,
            WID_CS_FLAT_LAND_HEIGHT_DOWN,
            WID_CS_FLAT_LAND_HEIGHT_UP,
        ] {
            w.raise_widget_when_lowered(wid);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "map size dropdown indices fit in u8"
    )]
    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        let settings = settings_newgame();
        match widget {
            WID_CS_MAPSIZE_X_PULLDOWN => settings.game_creation.map_x.set(index as u8),
            WID_CS_MAPSIZE_Y_PULLDOWN => settings.game_creation.map_y.set(index as u8),
            _ => {}
        }
        w.set_dirty();
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped flat world height fits in u8"
    )]
    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else {
            return;
        };

        let Some(value) = parse_signed_integer_clamped(str, 10) else {
            return;
        };

        let settings = settings_newgame();
        match self.widget_id.get() {
            WID_CS_START_DATE_TEXT => {
                w.set_widget_dirty(WID_CS_START_DATE_TEXT);
                settings.game_creation.starting_year.set(clamp(
                    CalendarYear::from_base(value),
                    CalendarTime::MIN_YEAR,
                    CalendarTime::MAX_YEAR,
                ));
            }

            WID_CS_FLAT_LAND_HEIGHT_TEXT => {
                w.set_widget_dirty(WID_CS_FLAT_LAND_HEIGHT_TEXT);
                settings.game_creation.se_flat_world_height.set(clamp(
                    value,
                    0,
                    get_map_height_limit().cast_signed(),
                ) as u8);
            }

            _ => {}
        }

        w.set_dirty();
    }
}

#[rustfmt::skip]
const NESTED_CREATE_SCENARIO_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_BROWN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_BROWN), set_string_tip(STR_SE_MAPGEN_CAPTION, STR_NULL),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_BROWN),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.sparse),
            /* Landscape style selection. */
            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0), set_pip_ratio(1, 1, 1),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_CS_TEMPERATE), set_sprite_tip(SPR_SELECT_TEMPERATE, STR_INTRO_TOOLTIP_TEMPERATE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_CS_ARCTIC), set_sprite_tip(SPR_SELECT_SUB_ARCTIC, STR_INTRO_TOOLTIP_SUB_ARCTIC_LANDSCAPE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_CS_TROPICAL), set_sprite_tip(SPR_SELECT_SUB_TROPICAL, STR_INTRO_TOOLTIP_SUB_TROPICAL_LANDSCAPE),
                nwidget_id(WidgetType::WWT_IMGBTN_2, Colours::COLOUR_ORANGE, WID_CS_TOYLAND), set_sprite_tip(SPR_SELECT_TOYLAND, STR_INTRO_TOOLTIP_TOYLAND_LANDSCAPE),
            end_container(),

            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_wide), 0),
                /* Green generation type buttons: 'Flat land' and 'Random land'. */
                ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_CS_EMPTY_WORLD), set_string_tip(STR_SE_MAPGEN_FLAT_WORLD, STR_SE_MAPGEN_FLAT_WORLD_TOOLTIP), set_fill(1, 1),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREEN, WID_CS_RANDOM_WORLD), set_string_tip(STR_SE_MAPGEN_RANDOM_LAND, STR_TERRAFORM_TOOLTIP_GENERATE_RANDOM_LAND), set_fill(1, 1),
                end_container(),

                /* Labels + setting drop-downs */
                ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                    /* Labels. */
                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_MAPSIZE, STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(0, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_DATE, STR_MAPGEN_DATE_TOOLTIP), set_fill(0, 1),
                        nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_SE_MAPGEN_FLAT_WORLD_HEIGHT, STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_TOOLTIP), set_fill(0, 1),
                    end_container(),

                    ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_sparse), 0),
                        /* Map size. */
                        ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_CS_MAPSIZE_X_PULLDOWN), set_tool_tip(STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(1, 1),
                            nwidget(WidgetType::WWT_TEXT, Colours::INVALID_COLOUR), set_string_tip(STR_MAPGEN_BY, STR_NULL), set_fill(0, 1), set_alignment(StringAlignment::SA_CENTER),
                            nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_ORANGE, WID_CS_MAPSIZE_Y_PULLDOWN), set_tool_tip(STR_MAPGEN_MAPSIZE_TOOLTIP), set_fill(1, 1),
                        end_container(),

                        /* Date. */
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_CS_START_DATE_DOWN), set_fill(0, 1), set_sprite_tip(SPR_ARROW_DOWN, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_BACKWARD_TOOLTIP), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_CS_START_DATE_TEXT), set_fill(1, 1), set_tool_tip(STR_MAPGEN_DATE_TOOLTIP),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_CS_START_DATE_UP), set_fill(0, 1), set_sprite_tip(SPR_ARROW_UP, STR_SCENEDIT_TOOLBAR_MOVE_THE_STARTING_DATE_FORWARD_TOOLTIP), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                        end_container(),

                        /* Flat map height. */
                        ncontainer(WidgetType::NWID_HORIZONTAL),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_CS_FLAT_LAND_HEIGHT_DOWN), set_fill(0, 1), set_sprite_tip(SPR_ARROW_DOWN, STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_DOWN_TOOLTIP), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_ORANGE, WID_CS_FLAT_LAND_HEIGHT_TEXT), set_fill(1, 1), set_tool_tip(STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_TOOLTIP),
                            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_ORANGE, WID_CS_FLAT_LAND_HEIGHT_UP), set_fill(0, 1), set_sprite_tip(SPR_ARROW_UP, STR_SE_MAPGEN_FLAT_WORLD_HEIGHT_UP_TOOLTIP), set_aspect(WidgetDimensions::ASPECT_UP_DOWN_BUTTON, ASPECT_UP_DOWN),
                        end_container(),
                    end_container(),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
];

/// `_create_scenario_desc` (`genworld_gui.cpp` 2).
pub(crate) static CREATE_SCENARIO_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_GENERATE_LANDSCAPE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_CREATE_SCENARIO_WIDGETS,
);

/// Show the window to create a scenario (`ShowCreateScenario`).
pub(crate) fn show_create_scenario() {
    close_window_by_class(WindowClass::WC_GENERATE_LANDSCAPE, 0);
    CreateScenarioWindow::open(WindowNumber::from_base(i32::from(
        GenerateLandscapeWindowMode::GLWM_SCENARIO.to_underlying(),
    )));
}

#[rustfmt::skip]
const NESTED_GENERATE_PROGRESS_WIDGETS: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY), set_string_tip(STR_GENERATION_WORLD, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_wide), 0), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GP_PROGRESS_BAR), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_GP_PROGRESS_TEXT), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_WHITE, WID_GP_ABORT), set_string_tip(STR_GENERATION_ABORT, STR_NULL), set_fill(1, 0),
        end_container(),
    end_container(),
];

/// `_generate_progress_desc` (`genworld_gui.cpp` 3).
pub(crate) static GENERATE_PROGRESS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_CENTER,
    "",
    (0, 0),
    WindowClass::WC_MODAL_PROGRESS,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoClose),
    NESTED_GENERATE_PROGRESS_WIDGETS,
);

static ABORT_GENERATING_WORLD_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    if confirmed {
        abort_generating_world();
    } else if has_modal_progress() && !is_generating_world_aborted() {
        set_mouse_cursor(SPR_CURSOR_ZZZ, PAL_NONE);
    }
});

/// `GenerateProgressWindow` (`genworld_gui.cpp`).
struct GenerateProgressWindow;

impl GenerateProgressWindow {
    fn open() -> WindowRef {
        new_window(
            &GENERATE_PROGRESS_DESC,
            |_| Self,
            |_, w| {
                w.init_nested(WindowNumber::from_base(0));
            },
        )
    }
}

impl WindowHandler for GenerateProgressWindow {
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget == WID_GP_ABORT {
            set_mouse_cursor_busy(false);
            show_query(
                get_encoded_string(STR_GENERATION_ABORT_CAPTION, &[]),
                get_encoded_string(STR_GENERATION_ABORT_MESSAGE, &[]),
                Some(w),
                Some(QueryCallbackProc::Rust(&ABORT_GENERATING_WORLD_CALLBACK)),
                false,
            );
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, s: &mut WidgetSize) {
        match widget {
            WID_GP_PROGRESS_BAR => {
                s.size = get_string_bounding_box(
                    &get_string(
                        STR_GENERATION_PROGRESS,
                        [Integer(get_param_max_value(100, 0, FontSize::FS_NORMAL))],
                    ),
                    FontSize::FS_NORMAL,
                );
                /* We need some spacing for the 'border' (original swaps horizontal/vertical). */
                let frametext = widget_dimensions().frametext;
                s.size.height = s.size.height.wrapping_add(frametext.horizontal());
                s.size.width = s.size.width.wrapping_add(frametext.vertical());
            }

            WID_GP_PROGRESS_TEXT => {
                for &cls in &GENERATION_CLASS_TABLE {
                    s.size.width = s.size.width.max(
                        get_string_bounding_box(&get_string(cls, []), FontSize::FS_NORMAL)
                            .width
                            .wrapping_add(s.padding.width),
                    );
                }
                s.size.height = get_height(FontSize::FS_NORMAL)
                    .cast_unsigned()
                    .wrapping_mul(2)
                    .wrapping_add(widget_dimensions().vsep_normal.cast_unsigned());
            }

            _ => {}
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        let (percent, cls, current, total) = gen_world_status();
        let style = TextStyle {
            align: StringAlignment::SA_HOR_CENTER,
            ..TextStyle::DEFAULT
        };
        match widget {
            WID_GP_PROGRESS_BAR => {
                /* Draw the % complete with a bar and a text */
                draw_frame_rect(
                    r,
                    Colours::COLOUR_GREY,
                    FrameFlags::from_element(FrameFlag::BorderOnly).set(FrameFlag::Lowered),
                );
                let br = r.shrink(widget_dimensions().bevel);
                draw_frame_rect(
                    br.with_width(
                        (br.width().cast_unsigned().wrapping_mul(percent) / 100).cast_signed(),
                        current_text_dir() == TextDirection::TD_RTL,
                    ),
                    Colours::COLOUR_MAUVE,
                    FrameFlags::EMPTY,
                );
                draw_string(
                    br.left,
                    br.right,
                    centre_bounds(br.top, br.bottom, get_height(FontSize::FS_NORMAL)),
                    &get_string(STR_GENERATION_PROGRESS, [Integer(u64::from(percent))]),
                    style,
                );
            }

            WID_GP_PROGRESS_TEXT => {
                /* Tell which class we are generating */
                draw_string(r.left, r.right, r.top, &get_string(cls, []), style);

                /* And say where we are in that class */
                let y = r
                    .top
                    .wrapping_add(get_height(FontSize::FS_NORMAL))
                    .wrapping_add(widget_dimensions().vsep_normal);
                draw_string(
                    r.left,
                    r.right,
                    y,
                    &get_string(
                        STR_GENERATION_PROGRESS_NUM,
                        [Integer(u64::from(current)), Integer(u64::from(total))],
                    ),
                    style,
                );
            }

            _ => {}
        }
    }
}

/// Show the window where a user can follow the process of the map generation
/// (`ShowGenerateWorldProgress`).
pub(crate) fn show_generate_world_progress() {
    if bring_window_to_front_by_id(WindowClass::WC_MODAL_PROGRESS, WindowNumber::from_base(0))
        .is_some()
    {
        return;
    }
    GenerateProgressWindow::open();
}
