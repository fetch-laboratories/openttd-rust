/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI related to terraforming the map (`terraform_gui.cpp`): the landscaping toolbar of the game,
//! the land generation window of the scenario editor, and what every toolbar shares for dragged
//! areas. The callback of the commands and what the editor does to a whole area or landscape stand
//! in `terraform_gui.rs` of the core.
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store each.

use crate::misc_gui::show_query;
use crate::object_gui::show_build_object_picker;
use crate::tree_gui::show_build_trees_toolbar;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, WindowKeyCodes};
use openttd_kernels::gui_api::{
    ANIMCURSOR_DEMOLISH, ANIMCURSOR_LOWERLAND, ANIMCURSOR_RAISELAND, CmdBuildObjectArea,
    CmdClearArea, CmdLevelLand, CmdTerraformLand, CommandCallback, CompanyRef, CursorID,
    EventState, GameState, HighLightStyle, Hotkey, HotkeyList, INVALID_WIDGET, LevelMode,
    NWidgetPart, PAL_NONE, Point, PostedCommand, QueryCallback, QueryCallbackProc, Rect,
    RustWindowDesc, SPR_ARROW_DOWN, SPR_ARROW_UP, SPR_CURSOR_BUY_LAND, SPR_CURSOR_DESERT,
    SPR_CURSOR_LEVEL_LAND, SPR_CURSOR_ROCKY_AREA, SPR_CURSOR_SIGN, SPR_IMG_BUY_LAND,
    SPR_IMG_DESERT, SPR_IMG_DYNAMITE, SPR_IMG_LEVEL_LAND, SPR_IMG_PLANTTREES, SPR_IMG_ROCKS,
    SPR_IMG_SIGN, SPR_IMG_TERRAFORM_DOWN, SPR_IMG_TERRAFORM_UP, SPR_IMG_TRANSMITTER,
    SPR_WHITE_POINT, SZSP_NONE, TileArea, ViewportDragDropSelectionProcess, ViewportPlaceMethod,
    WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags,
    WindowHandler, WindowNumber, WindowPosition, WindowRef, World, allocate_window_desc_front,
    close_window_by_id, ctrl_pressed, draw_sprite, find_window_by_class, game_mode,
    generate_desert_area, generate_rocky_area, get_encoded_string,
    get_toolbar_aligned_window_position, gui_zoom, handle_place_push_button, is_inside_mm,
    local_company, new_window, object_class_ui_count, place_proc_demolish_area, place_proc_sign,
    play_terraform_sound, reset_landscape, round_div_su, scale_gui_trad, set_tile_select_size,
    settings_client, settings_game, show_create_scenario, vp_select_tiles_with_method,
    vp_start_place_sizing,
};
use openttd_kernels::landscape_type::LandscapeType;
use openttd_kernels::language::current_text_dir;
use openttd_kernels::object_type::ObjectType;
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::slope_type::Slope;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::table::strings::{
    STR_EMPTY, STR_ERROR_CAN_T_CLEAR_THIS_AREA, STR_ERROR_CAN_T_LEVEL_LAND_HERE,
    STR_ERROR_CAN_T_LOWER_LAND_HERE, STR_ERROR_CAN_T_PURCHASE_THIS_LAND,
    STR_ERROR_CAN_T_RAISE_LAND_HERE, STR_LANDSCAPING_LEVEL_LAND_TOOLTIP, STR_LANDSCAPING_TOOLBAR,
    STR_LANDSCAPING_TOOLTIP_LOWER_A_CORNER_OF_LAND, STR_LANDSCAPING_TOOLTIP_PURCHASE_LAND,
    STR_LANDSCAPING_TOOLTIP_RAISE_A_CORNER_OF_LAND, STR_NULL, STR_QUERY_RESET_LANDSCAPE_CAPTION,
    STR_RESET_LANDSCAPE_CONFIRMATION_TEXT, STR_SCENEDIT_TOOLBAR_PLACE_OBJECT_TOOLTIP,
    STR_SCENEDIT_TOOLBAR_PLACE_SIGN_TOOLTIP, STR_SCENEDIT_TOOLBAR_PLANT_TREES_TOOLTIP,
    STR_TERRAFORM_RESET_LANDSCAPE, STR_TERRAFORM_RESET_LANDSCAPE_TOOLTIP,
    STR_TERRAFORM_SE_NEW_WORLD, STR_TERRAFORM_TOOLBAR_LAND_GENERATION_CAPTION,
    STR_TERRAFORM_TOOLTIP_DECREASE_SIZE_OF_LAND_AREA, STR_TERRAFORM_TOOLTIP_DEFINE_DESERT_AREA,
    STR_TERRAFORM_TOOLTIP_GENERATE_RANDOM_LAND, STR_TERRAFORM_TOOLTIP_INCREASE_SIZE_OF_LAND_AREA,
    STR_TERRAFORM_TOOLTIP_PLACE_ROCKY_AREAS_ON_LANDSCAPE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::{MAX_TILE_HEIGHT, TileIndex};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_padding,
    set_sprite_tip, set_string_tip, set_toolbar_minimal_size, set_toolbar_spacer_minimal_size,
};
use openttd_kernels::widgets::{
    WID_ETT_BUTTONS_START, WID_ETT_DECREASE_SIZE, WID_ETT_DEMOLISH, WID_ETT_DOTS,
    WID_ETT_INCREASE_SIZE, WID_ETT_LEVEL_LAND, WID_ETT_LOWER_LAND, WID_ETT_NEW_SCENARIO,
    WID_ETT_PLACE_DESERT, WID_ETT_PLACE_OBJECT, WID_ETT_PLACE_ROCKS, WID_ETT_RAISE_LAND,
    WID_ETT_RESET_LANDSCAPE, WID_ETT_SHOW_PLACE_DESERT, WID_TT_BUTTONS_START, WID_TT_BUY_LAND,
    WID_TT_DEMOLISH, WID_TT_LEVEL_LAND, WID_TT_LOWER_LAND, WID_TT_PLACE_OBJECT, WID_TT_PLACE_SIGN,
    WID_TT_PLANT_TREES, WID_TT_RAISE_LAND, WID_TT_SHOW_PLACE_OBJECT,
};
use std::cell::Cell;

/// The window number of both windows.
const LAND_WINDOW: WindowNumber = WindowNumber::from_base(0);

/// The end of a dragged area, moved inward from a southern border of the map unless that has free
/// edges.
fn end_within_edges(end_tile: TileIndex) -> TileIndex {
    if settings_game().construction.freeform_edges.get() {
        return end_tile;
    }
    let world = World::new(shared());
    let map = world.dimensions;
    let mut end_tile = end_tile;
    /* When end_tile is MP_VOID, the error tile will not be visible to the
     * user. This happens when terraforming at the southern border. */
    if map.tile_x(end_tile) == map.max_x() {
        end_tile = map.tile_add_xy(end_tile, -1, 0);
    }
    if map.tile_y(end_tile) == world.size_y() - 1 {
        end_tile = map.tile_add_xy(end_tile, 0, -1);
    }
    end_tile
}

/// `GUIPlaceProcDragXY`: a central place to handle all `X_AND_Y` dragged GUI functions.
///
/// `proc` is the procedure related to the dragging, `start_tile` the begin of the dragging and
/// `end_tile` its end. Returns true if the action was found and handled, and false otherwise. This
/// allows for additional implements that are more local. For example `X_Y` drag of convertrail which
/// belongs in `rail_gui.rs` and not here.
pub(crate) fn gui_place_proc_drag_xy(
    proc: ViewportDragDropSelectionProcess,
    start_tile: TileIndex,
    end_tile: TileIndex,
) -> bool {
    let tile = end_within_edges(end_tile);
    let level = |err_message, lm| {
        CmdLevelLand {
            tile,
            start_tile,
            diagonal: ctrl_pressed(),
            lm,
        }
        .post(err_message, CommandCallback::CcTerraform);
    };

    match proc {
        ViewportDragDropSelectionProcess::DDSP_DEMOLISH_AREA => {
            CmdClearArea {
                tile,
                start_tile,
                diagonal: ctrl_pressed(),
            }
            .post(
                STR_ERROR_CAN_T_CLEAR_THIS_AREA,
                CommandCallback::CcPlaySound_EXPLOSION,
            );
        }
        ViewportDragDropSelectionProcess::DDSP_RAISE_AND_LEVEL_AREA => {
            level(STR_ERROR_CAN_T_RAISE_LAND_HERE, LevelMode::LM_RAISE);
        }
        ViewportDragDropSelectionProcess::DDSP_LOWER_AND_LEVEL_AREA => {
            level(STR_ERROR_CAN_T_LOWER_LAND_HERE, LevelMode::LM_LOWER);
        }
        ViewportDragDropSelectionProcess::DDSP_LEVEL_AREA => {
            level(STR_ERROR_CAN_T_LEVEL_LAND_HERE, LevelMode::LM_LEVEL);
        }
        ViewportDragDropSelectionProcess::DDSP_CREATE_ROCKS => {
            generate_rocky_area(tile, start_tile);
        }
        ViewportDragDropSelectionProcess::DDSP_CREATE_DESERT => {
            generate_desert_area(tile, start_tile);
        }
        _ => return false,
    }

    true
}

/// `VpStartPlaceSizing(tile, VPM_X_AND_Y, process)`.
fn start_area(tile: TileIndex, process: ViewportDragDropSelectionProcess) {
    vp_start_place_sizing(tile, ViewportPlaceMethod::VPM_X_AND_Y, process);
}

/// `HT_POINT | HT_DIAGONAL`: the corners of an area that can be diagonal.
const CORNERS: HighLightStyle = HighLightStyle::HT_POINT.with(HighLightStyle::HT_DIAGONAL);
/// `HT_RECT | HT_DIAGONAL`: the tiles of an area that can be diagonal.
const TILES: HighLightStyle = HighLightStyle::HT_RECT.with(HighLightStyle::HT_DIAGONAL);

/// `TerraformToolbarWindow`: terra form toolbar managing class.
struct TerraformToolbarWindow {
    /// Last started user action.
    last_user_action: Cell<WidgetID>,
}

impl TerraformToolbarWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &TERRAFORM_DESC,
            |_| Self {
                last_user_action: Cell::new(INVALID_WIDGET),
            },
            |_, w| {
                /* This is needed as we like to have the tree available on OnInit. */
                w.create_nested_tree();
                w.finish_init_nested(window_number);
            },
        )
    }

    /// `TerraformToolbarGlobalHotkeys`: handler for global hotkeys of the window. Returns
    /// `ES_HANDLED` if hotkey was accepted.
    extern "C" fn terraform_toolbar_global_hotkeys(hotkey: i32) -> EventState {
        if game_mode() != GameMode::GM_NORMAL {
            return EventState::ES_NOT_HANDLED;
        }
        show_terraform_toolbar(None).map_or(EventState::ES_NOT_HANDLED, |w| w.on_hotkey(hotkey))
    }
}

/// `key | WKC_GLOBAL_HOTKEY`.
const fn global(key: u8) -> u16 {
    key as u16 | WindowKeyCodes::WKC_GLOBAL_HOTKEY.to_underlying()
}

/// `TerraformToolbarWindow::hotkeys`.
static TERRAFORM_HOTKEYS: HotkeyList = HotkeyList::new(
    "terraform",
    &[
        Hotkey::new(&[global(b'Q')], "lower", WID_TT_LOWER_LAND),
        Hotkey::new(&[global(b'W')], "raise", WID_TT_RAISE_LAND),
        Hotkey::new(&[global(b'E')], "level", WID_TT_LEVEL_LAND),
        Hotkey::new(&[global(b'D')], "dynamite", WID_TT_DEMOLISH),
        Hotkey::new(&[b'U' as u16], "buyland", WID_TT_BUY_LAND),
        Hotkey::new(&[b'I' as u16], "trees", WID_TT_PLANT_TREES),
        Hotkey::new(&[b'O' as u16], "placesign", WID_TT_PLACE_SIGN),
        Hotkey::new(&[b'P' as u16], "placeobject", WID_TT_PLACE_OBJECT),
    ],
    Some(TerraformToolbarWindow::terraform_toolbar_global_hotkeys),
);

impl WindowHandler for TerraformToolbarWindow {
    fn on_init(&self, w: WindowRef) {
        /* Don't show the place object button when there are no objects to place. */
        let plane = if object_class_ui_count() != 0 {
            0
        } else {
            SZSP_NONE
        };
        w.set_displayed_plane(WID_TT_SHOW_PLACE_OBJECT, plane);
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget < WID_TT_BUTTONS_START {
            return;
        }

        let choose = |cursor: CursorID, mode| {
            handle_place_push_button(w, widget, cursor, mode);
            self.last_user_action.set(widget);
        };
        match widget {
            // Lower land button
            WID_TT_LOWER_LAND => choose(ANIMCURSOR_LOWERLAND, CORNERS),

            // Raise land button
            WID_TT_RAISE_LAND => choose(ANIMCURSOR_RAISELAND, CORNERS),

            // Level land button
            WID_TT_LEVEL_LAND => choose(SPR_CURSOR_LEVEL_LAND, CORNERS),

            // Demolish aka dynamite button
            WID_TT_DEMOLISH => choose(ANIMCURSOR_DEMOLISH, TILES),

            // Buy land button
            WID_TT_BUY_LAND => choose(SPR_CURSOR_BUY_LAND, TILES),

            // Plant trees button
            WID_TT_PLANT_TREES => show_build_trees_toolbar(),

            // Place sign button
            WID_TT_PLACE_SIGN => choose(SPR_CURSOR_SIGN, HighLightStyle::HT_RECT),

            // Place object button
            WID_TT_PLACE_OBJECT => {
                show_build_object_picker();
            }

            _ => not_reached(),
        }
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        match self.last_user_action.get() {
            // Lower land button
            WID_TT_LOWER_LAND => start_area(
                tile,
                ViewportDragDropSelectionProcess::DDSP_LOWER_AND_LEVEL_AREA,
            ),

            // Raise land button
            WID_TT_RAISE_LAND => start_area(
                tile,
                ViewportDragDropSelectionProcess::DDSP_RAISE_AND_LEVEL_AREA,
            ),

            // Level land button
            WID_TT_LEVEL_LAND => {
                start_area(tile, ViewportDragDropSelectionProcess::DDSP_LEVEL_AREA);
            }

            // Demolish aka dynamite button
            WID_TT_DEMOLISH => place_proc_demolish_area(tile),

            // Buy land button
            WID_TT_BUY_LAND => {
                start_area(tile, ViewportDragDropSelectionProcess::DDSP_BUILD_OBJECT);
            }

            // Place sign button
            WID_TT_PLACE_SIGN => place_proc_sign(tile),

            _ => not_reached(),
        }
    }

    fn on_place_drag(
        &self,
        _w: WindowRef,
        select_method: ViewportPlaceMethod,
        _select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
    ) {
        vp_select_tiles_with_method(pt.x, pt.y, select_method);
    }

    fn on_initial_position(
        &self,
        _w: WindowRef,
        sm_width: i16,
        sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        let mut pt = get_toolbar_aligned_window_position(sm_width.into());
        if find_window_by_class(WindowClass::WC_BUILD_TOOLBAR).is_some()
            && !settings_client().gui.link_terraform_toolbar.get()
        {
            pt.y += i32::from(sm_height);
        }

        pt
    }

    fn on_place_mouse_up(
        &self,
        _w: WindowRef,
        _select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        if pt.x == -1 {
            return;
        }

        match select_proc {
            ViewportDragDropSelectionProcess::DDSP_DEMOLISH_AREA
            | ViewportDragDropSelectionProcess::DDSP_RAISE_AND_LEVEL_AREA
            | ViewportDragDropSelectionProcess::DDSP_LOWER_AND_LEVEL_AREA
            | ViewportDragDropSelectionProcess::DDSP_LEVEL_AREA => {
                gui_place_proc_drag_xy(select_proc, start_tile, end_tile);
            }
            ViewportDragDropSelectionProcess::DDSP_BUILD_OBJECT => {
                CmdBuildObjectArea {
                    tile: end_within_edges(end_tile),
                    start_tile,
                    r#type: ObjectType::OBJECT_OWNED_LAND,
                    view: 0,
                    diagonal: ctrl_pressed(),
                }
                .post(
                    STR_ERROR_CAN_T_PURCHASE_THIS_LAND,
                    CommandCallback::CcPlaySound_CONSTRUCTION_RAIL,
                );
            }
            _ => not_reached(),
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        w.raise_buttons(false);
    }
}

/// `_nested_terraform_widgets`.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TERRAFORM_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_LANDSCAPING_TOOLBAR, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_LOWER_LAND), set_toolbar_minimal_size(1),
                                set_fill(0, 1), set_sprite_tip(SPR_IMG_TERRAFORM_DOWN, STR_LANDSCAPING_TOOLTIP_LOWER_A_CORNER_OF_LAND),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_RAISE_LAND), set_toolbar_minimal_size(1),
                                set_fill(0, 1), set_sprite_tip(SPR_IMG_TERRAFORM_UP, STR_LANDSCAPING_TOOLTIP_RAISE_A_CORNER_OF_LAND),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_LEVEL_LAND), set_toolbar_minimal_size(1),
                                set_fill(0, 1), set_sprite_tip(SPR_IMG_LEVEL_LAND, STR_LANDSCAPING_LEVEL_LAND_TOOLTIP),

        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_toolbar_spacer_minimal_size(), end_container(),

        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_DEMOLISH), set_toolbar_minimal_size(1),
                                set_fill(0, 1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_BUY_LAND), set_toolbar_minimal_size(1),
                                set_fill(0, 1), set_sprite_tip(SPR_IMG_BUY_LAND, STR_LANDSCAPING_TOOLTIP_PURCHASE_LAND),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_PLANT_TREES), set_toolbar_minimal_size(1),
                                set_fill(0, 1), set_sprite_tip(SPR_IMG_PLANTTREES, STR_SCENEDIT_TOOLBAR_PLANT_TREES_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_PLACE_SIGN), set_toolbar_minimal_size(1),
                                set_fill(0, 1), set_sprite_tip(SPR_IMG_SIGN, STR_SCENEDIT_TOOLBAR_PLACE_SIGN_TOOLTIP),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_TT_SHOW_PLACE_OBJECT),
            nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_DARK_GREEN, WID_TT_PLACE_OBJECT), set_toolbar_minimal_size(1),
                                set_fill(0, 1), set_sprite_tip(SPR_IMG_TRANSMITTER, STR_SCENEDIT_TOOLBAR_PLACE_OBJECT_TOOLTIP),
        end_container(),
    end_container(),
];

/// `_terraform_desc`.
pub(crate) static TERRAFORM_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "toolbar_landscape",
    (0, 0),
    WindowClass::WC_SCEN_LAND_GEN,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_TERRAFORM_WIDGETS,
)
.with_hotkeys(&TERRAFORM_HOTKEYS);

/// `ShowTerraformToolbar`: show the toolbar for terraforming in the game.
///
/// `link` is the toolbar we might want to link to. Returns the toolbar, or none if there is no
/// company to landscape for.
pub(crate) fn show_terraform_toolbar(link: Option<WindowRef>) -> Option<WindowRef> {
    if !CompanyRef::is_valid_id(local_company(shared())) {
        return None;
    }

    /* Delete the terraform toolbar to place it again. */
    close_window_by_id(WindowClass::WC_SCEN_LAND_GEN, LAND_WINDOW, true, 0);

    let w = allocate_window_desc_front(&TERRAFORM_DESC, LAND_WINDOW, TerraformToolbarWindow::open)?;
    if let Some(link) = link {
        /* Put the linked toolbar to the left / right of the main toolbar. */
        let beside = if current_text_dir() == TextDirection::TD_RTL {
            w.width()
        } else {
            -link.width()
        };
        link.set_left(w.left() + beside);
        link.set_top(w.top());
        link.set_dirty();
    }

    Some(w)
}

/// `_terraform_size`.
static TERRAFORM_SIZE: GameState<Cell<u8>> = GameState::new(Cell::new(1));

/// `_terraform_size`, which is loaded and stored as a whole.
#[expect(unsafe_code, reason = "names the module's static")]
fn terraform_size() -> &'static Cell<u8> {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*TERRAFORM_SIZE.get() }
}

/// `CommonRaiseLowerBigLand`: raise/lower a bigger chunk of land at the same time in the editor. When
/// raising get the lowest point, when lowering the highest point, and set all tiles in the selection
/// to that height.
///
/// `tile` is the top-left tile where the terraforming will start, and `mode` true for raising, false
/// for lowering land.
fn common_raise_lower_big_land(tile: TileIndex, mode: bool) {
    let terraform = |tile| CmdTerraformLand {
        tile,
        slope: Slope::SLOPE_N,
        dir_up: mode,
    };
    let size = terraform_size().get();
    if size == 1 {
        let msg = if mode {
            STR_ERROR_CAN_T_RAISE_LAND_HERE
        } else {
            STR_ERROR_CAN_T_LOWER_LAND_HERE
        };

        terraform(tile).post(msg, CommandCallback::CcTerraform);
        return;
    }

    native_assert!(size != 0);
    let world = World::new(shared());
    let map = world.dimensions;
    let mut ta = TileArea::new(tile, size.into(), size.into());
    ta.clamp_to_map(map, world.map_size());

    if ta.w == 0 || ta.h == 0 {
        return;
    }

    play_terraform_sound(tile);

    let height = |tile| world.tile_height(tile);
    let h = if mode {
        /* Raise land */
        let highest = MAX_TILE_HEIGHT.cast_signed();
        ta.tiles(map).map(height).fold(highest, i32::min)
    } else {
        /* Lower land */
        ta.tiles(map).map(height).fold(0, i32::max)
    };

    for tile2 in ta.tiles(map) {
        if height(tile2) == h {
            terraform(tile2).post(StringID::from_base(0), CommandCallback::NONE);
        }
    }
}

/// `_multi_terraform_coords`: where the dots are that show the size.
#[rustfmt::skip] // The rows of the original: those that each size adds.
const MULTI_TERRAFORM_COORDS: [(i32, i32); 64] = [
    (  0, -2),
    (  4,  0), ( -4,  0), (  0,  2),
    ( -8,  2), ( -4,  4), (  0,  6), (  4,  4), (  8,  2),
    (-12,  0), ( -8, -2), ( -4, -4), (  0, -6), (  4, -4), (  8, -2), ( 12,  0),
    (-16,  2), (-12,  4), ( -8,  6), ( -4,  8), (  0, 10), (  4,  8), (  8,  6), ( 12,  4), ( 16,  2),
    (-20,  0), (-16, -2), (-12, -4), ( -8, -6), ( -4, -8), (  0,-10), (  4, -8), (  8, -6), ( 12, -4), ( 16, -2), ( 20,  0),
    (-24,  2), (-20,  4), (-16,  6), (-12,  8), ( -8, 10), ( -4, 12), (  0, 14), (  4, 12), (  8, 10), ( 12,  8), ( 16,  6), ( 20,  4), ( 24,  2),
    (-28,  0), (-24, -2), (-20, -4), (-16, -6), (-12, -8), ( -8,-10), ( -4,-12), (  0,-14), (  4,-12), (  8,-10), ( 12, -8), ( 16, -6), ( 20, -4), ( 24, -2), ( 28,  0),
];

/// `_nested_scen_edit_land_gen_widgets`.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SCEN_EDIT_LAND_GEN_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_TERRAFORM_TOOLBAR_LAND_GENERATION_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
        ncontainer(WidgetType::NWID_HORIZONTAL), set_padding(2, 2, 7, 2),
            nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_ETT_DEMOLISH), set_toolbar_minimal_size(1),
                                        set_fill(0, 1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_ETT_LOWER_LAND), set_toolbar_minimal_size(1),
                                        set_fill(0, 1), set_sprite_tip(SPR_IMG_TERRAFORM_DOWN, STR_LANDSCAPING_TOOLTIP_LOWER_A_CORNER_OF_LAND),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_ETT_RAISE_LAND), set_toolbar_minimal_size(1),
                                        set_fill(0, 1), set_sprite_tip(SPR_IMG_TERRAFORM_UP, STR_LANDSCAPING_TOOLTIP_RAISE_A_CORNER_OF_LAND),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_ETT_LEVEL_LAND), set_toolbar_minimal_size(1),
                                        set_fill(0, 1), set_sprite_tip(SPR_IMG_LEVEL_LAND, STR_LANDSCAPING_LEVEL_LAND_TOOLTIP),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_ETT_PLACE_ROCKS), set_toolbar_minimal_size(1),
                                        set_fill(0, 1), set_sprite_tip(SPR_IMG_ROCKS, STR_TERRAFORM_TOOLTIP_PLACE_ROCKY_AREAS_ON_LANDSCAPE),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_ETT_SHOW_PLACE_DESERT),
                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_ETT_PLACE_DESERT), set_toolbar_minimal_size(1),
                                            set_fill(0, 1), set_sprite_tip(SPR_IMG_DESERT, STR_TERRAFORM_TOOLTIP_DEFINE_DESERT_AREA),
            end_container(),
            nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_ETT_PLACE_OBJECT), set_toolbar_minimal_size(1),
                                        set_fill(0, 1), set_sprite_tip(SPR_IMG_TRANSMITTER, STR_SCENEDIT_TOOLBAR_PLACE_OBJECT_TOOLTIP),
            nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_fill(1, 0),
        end_container(),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_fill(1, 0),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_ETT_DOTS), set_minimal_size(59, 31), set_string_tip(STR_EMPTY, STR_NULL),
            nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_fill(1, 0),
            ncontainer(WidgetType::NWID_VERTICAL),
                nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_fill(0, 1),
                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_ETT_INCREASE_SIZE), set_minimal_size(12, 12), set_sprite_tip(SPR_ARROW_UP, STR_TERRAFORM_TOOLTIP_INCREASE_SIZE_OF_LAND_AREA),
                nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_minimal_size(0, 1),
                nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_GREY, WID_ETT_DECREASE_SIZE), set_minimal_size(12, 12), set_sprite_tip(SPR_ARROW_DOWN, STR_TERRAFORM_TOOLTIP_DECREASE_SIZE_OF_LAND_AREA),
                nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_fill(0, 1),
            end_container(),
            nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_minimal_size(2, 0),
        end_container(),
        nwidget(WidgetType::NWID_SPACER, Colours::INVALID_COLOUR), set_minimal_size(0, 6),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_ETT_NEW_SCENARIO), set_minimal_size(160, 12),
                                set_fill(1, 0), set_string_tip(STR_TERRAFORM_SE_NEW_WORLD, STR_TERRAFORM_TOOLTIP_GENERATE_RANDOM_LAND), set_padding(0, 2, 0, 2),
        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_ETT_RESET_LANDSCAPE), set_minimal_size(160, 12),
                                set_fill(1, 0), set_string_tip(STR_TERRAFORM_RESET_LANDSCAPE, STR_TERRAFORM_RESET_LANDSCAPE_TOOLTIP), set_padding(1, 2, 2, 2),
    end_container(),
];

/// `ResetLandscapeConfirmationCallback`: callback function for the scenario editor 'reset landscape'
/// confirmation window. `confirmed` is true when yes was clicked, false otherwise.
static RESET_LANDSCAPE_CONFIRMATION_CALLBACK: QueryCallback = QueryCallback(|_, confirmed| {
    if confirmed {
        reset_landscape();
    }
});

/// `ScenarioEditorLandscapeGenerationWindow`: landscape generation window handler in the scenario
/// editor.
struct ScenarioEditorLandscapeGenerationWindow {
    /// Last started user action.
    last_user_action: Cell<WidgetID>,
}

impl ScenarioEditorLandscapeGenerationWindow {
    /// The constructor.
    fn open(window_number: WindowNumber) -> WindowRef {
        new_window(
            &SCEN_EDIT_LAND_GEN_DESC,
            |_| Self {
                last_user_action: Cell::new(INVALID_WIDGET),
            },
            |_, w| {
                w.create_nested_tree();
                let landscape = settings_game().game_creation.landscape.get();
                let plane = if landscape == LandscapeType::Tropic {
                    0
                } else {
                    SZSP_NONE
                };
                w.set_displayed_plane(WID_ETT_SHOW_PLACE_DESERT, plane);
                w.finish_init_nested(window_number);
            },
        )
    }

    /// Increase/Decrease terraform size.
    fn change_size(w: WindowRef, widget: WidgetID) {
        let size = terraform_size();
        w.handle_button_click(widget);

        let changed = if widget == WID_ETT_INCREASE_SIZE {
            size.get() + 1
        } else {
            size.get() - 1
        };
        if !is_inside_mm(changed.into(), 1, 8 + 1) {
            return;
        }
        size.set(changed);

        w.set_dirty();
    }

    /// `TerraformToolbarEditorGlobalHotkeys`: handler for global hotkeys of the window. Returns
    /// `ES_HANDLED` if hotkey was accepted.
    extern "C" fn terraform_toolbar_editor_global_hotkeys(hotkey: i32) -> EventState {
        if game_mode() != GameMode::GM_EDITOR {
            return EventState::ES_NOT_HANDLED;
        }
        show_editor_terraform_toolbar().map_or(EventState::ES_NOT_HANDLED, |w| w.on_hotkey(hotkey))
    }
}

/// `ScenarioEditorLandscapeGenerationWindow::hotkeys`.
static TERRAFORM_EDITOR_HOTKEYS: HotkeyList = HotkeyList::new(
    "terraform_editor",
    &[
        Hotkey::new(&[global(b'D')], "dynamite", WID_ETT_DEMOLISH),
        Hotkey::new(&[global(b'Q')], "lower", WID_ETT_LOWER_LAND),
        Hotkey::new(&[global(b'W')], "raise", WID_ETT_RAISE_LAND),
        Hotkey::new(&[global(b'E')], "level", WID_ETT_LEVEL_LAND),
        Hotkey::new(&[b'R' as u16], "rocky", WID_ETT_PLACE_ROCKS),
        Hotkey::new(&[b'T' as u16], "desert", WID_ETT_PLACE_DESERT),
        Hotkey::new(&[b'O' as u16], "object", WID_ETT_PLACE_OBJECT),
    ],
    Some(ScenarioEditorLandscapeGenerationWindow::terraform_toolbar_editor_global_hotkeys),
);

impl WindowHandler for ScenarioEditorLandscapeGenerationWindow {
    fn on_paint(&self, w: WindowRef) {
        w.draw_widgets();

        // change area-size if raise/lower corner is selected
        if w.is_widget_lowered(WID_ETT_LOWER_LAND) || w.is_widget_lowered(WID_ETT_RAISE_LAND) {
            let size = terraform_size().get().into();
            set_tile_select_size(size, size);
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget != WID_ETT_DOTS {
            return;
        }

        let least = |scaled| scale_gui_trad(scaled).cast_unsigned();
        size.size.width = size.size.width.max(least(59));
        size.size.height = size.size.height.max(least(31));
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_ETT_DOTS {
            return;
        }

        let center_x = round_div_su(r.left + r.right, 2);
        let center_y = round_div_su(r.top + r.bottom, 2);

        let size = usize::from(terraform_size().get());

        native_assert!(size != 0);
        for &(x, y) in &MULTI_TERRAFORM_COORDS[..size * size] {
            draw_sprite(
                SPR_WHITE_POINT,
                PAL_NONE,
                center_x + scale_gui_trad(x),
                center_y + scale_gui_trad(y),
                None,
                gui_zoom(),
            );
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget < WID_ETT_BUTTONS_START {
            return;
        }

        let choose = |cursor: CursorID, mode| {
            handle_place_push_button(w, widget, cursor, mode);
            self.last_user_action.set(widget);
        };
        match widget {
            // Demolish aka dynamite button
            WID_ETT_DEMOLISH => choose(ANIMCURSOR_DEMOLISH, TILES),

            // Lower land button
            WID_ETT_LOWER_LAND => choose(ANIMCURSOR_LOWERLAND, HighLightStyle::HT_POINT),

            // Raise land button
            WID_ETT_RAISE_LAND => choose(ANIMCURSOR_RAISELAND, HighLightStyle::HT_POINT),

            // Level land button
            WID_ETT_LEVEL_LAND => choose(SPR_CURSOR_LEVEL_LAND, CORNERS),

            // Place rocks button
            WID_ETT_PLACE_ROCKS => choose(SPR_CURSOR_ROCKY_AREA, HighLightStyle::HT_RECT),

            // Place desert button (in tropical climate)
            WID_ETT_PLACE_DESERT => choose(SPR_CURSOR_DESERT, HighLightStyle::HT_RECT),

            // Place transmitter button
            WID_ETT_PLACE_OBJECT => {
                show_build_object_picker();
            }

            WID_ETT_INCREASE_SIZE | WID_ETT_DECREASE_SIZE => Self::change_size(w, widget),

            // gen random land
            WID_ETT_NEW_SCENARIO => {
                w.handle_button_click(widget);
                show_create_scenario();
            }

            // Reset landscape
            WID_ETT_RESET_LANDSCAPE => {
                let callback = &RESET_LANDSCAPE_CONFIRMATION_CALLBACK;
                show_query(
                    get_encoded_string(STR_QUERY_RESET_LANDSCAPE_CAPTION, &[]),
                    get_encoded_string(STR_RESET_LANDSCAPE_CONFIRMATION_TEXT, &[]),
                    None,
                    Some(QueryCallbackProc::Rust(callback)),
                    false,
                );
            }

            _ => not_reached(),
        }
    }

    fn on_timeout(&self, w: WindowRef) {
        /* The buttons of the tools stay, and the selector of the desert's button is none. The widget
         * with the dots is never lowered. */
        for widget in [
            WID_ETT_INCREASE_SIZE,
            WID_ETT_DECREASE_SIZE,
            WID_ETT_NEW_SCENARIO,
            WID_ETT_RESET_LANDSCAPE,
        ] {
            w.raise_widget_when_lowered(widget);
        }
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        match self.last_user_action.get() {
            // Demolish aka dynamite button
            WID_ETT_DEMOLISH => place_proc_demolish_area(tile),

            // Lower land button
            WID_ETT_LOWER_LAND => common_raise_lower_big_land(tile, false),

            // Raise land button
            WID_ETT_RAISE_LAND => common_raise_lower_big_land(tile, true),

            // Level land button
            WID_ETT_LEVEL_LAND => {
                start_area(tile, ViewportDragDropSelectionProcess::DDSP_LEVEL_AREA);
            }

            // Place rocks button
            WID_ETT_PLACE_ROCKS => {
                start_area(tile, ViewportDragDropSelectionProcess::DDSP_CREATE_ROCKS);
            }

            // Place desert button (in tropical climate)
            WID_ETT_PLACE_DESERT => {
                start_area(tile, ViewportDragDropSelectionProcess::DDSP_CREATE_DESERT);
            }

            _ => not_reached(),
        }
    }

    fn on_place_drag(
        &self,
        _w: WindowRef,
        select_method: ViewportPlaceMethod,
        _select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
    ) {
        vp_select_tiles_with_method(pt.x, pt.y, select_method);
    }

    fn on_place_mouse_up(
        &self,
        _w: WindowRef,
        _select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        if pt.x == -1 {
            return;
        }

        match select_proc {
            ViewportDragDropSelectionProcess::DDSP_CREATE_ROCKS
            | ViewportDragDropSelectionProcess::DDSP_CREATE_DESERT
            | ViewportDragDropSelectionProcess::DDSP_RAISE_AND_LEVEL_AREA
            | ViewportDragDropSelectionProcess::DDSP_LOWER_AND_LEVEL_AREA
            | ViewportDragDropSelectionProcess::DDSP_LEVEL_AREA
            | ViewportDragDropSelectionProcess::DDSP_DEMOLISH_AREA => {
                gui_place_proc_drag_xy(select_proc, start_tile, end_tile);
            }
            _ => not_reached(),
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        w.raise_buttons(false);
        w.set_dirty();
    }
}

/// `_scen_edit_land_gen_desc`.
pub(crate) static SCEN_EDIT_LAND_GEN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "toolbar_landscape_scen",
    (0, 0),
    WindowClass::WC_SCEN_LAND_GEN,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_SCEN_EDIT_LAND_GEN_WIDGETS,
)
.with_hotkeys(&TERRAFORM_EDITOR_HOTKEYS);

/// `ShowEditorTerraformToolbar`: show the toolbar for terraforming in the scenario editor. Returns
/// the toolbar if the window was newly opened.
pub(crate) fn show_editor_terraform_toolbar() -> Option<WindowRef> {
    allocate_window_desc_front(
        &SCEN_EDIT_LAND_GEN_DESC,
        LAND_WINDOW,
        ScenarioEditorLandscapeGenerationWindow::open,
    )
}
