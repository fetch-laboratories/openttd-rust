/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI to create amazing water objects (`dock_gui.cpp`): the toolbar of the game and that of the
//! scenario editor, and the pickers of docks and ship depots. The callbacks of the commands stand in
//! `dock_gui.rs` of the core.
//!
//! One class serves both toolbars. That of the editor lacks the depot, the dock and the buoy, that
//! of the game the river.
//!
//! # Safety
//! The static of this module is read and written on the thread that holds the game state alone, by
//! one load or store each.

use crate::airport_gui::show_coverage_area;
use crate::picker_gui::{close_select_station_window, picker_window_base_close};
use crate::rail_gui::{pip, preview_size};
use crate::station_gui::{
    StationCoverageType, StationPickerCmd, check_redraw_station_coverage,
    draw_station_coverage_area_text, show_select_station_if_needed,
};
use crate::terraform_gui::{gui_place_proc_drag_xy, show_terraform_toolbar};
use openttd_kernels::direction_type::{Axis, DiagDirection};
use openttd_kernels::gfx_type::{Colours, FontSize};
use openttd_kernels::gui_api::{
    ANIMCURSOR_DEMOLISH, CmdBuildBridge, CmdBuildBuoy, CmdBuildCanal, CmdBuildDock, CmdBuildLock,
    CmdBuildShipDepot, CommandCallback, CompanyRef, DepotPart, EventState, GameState,
    HighLightStyle, Hotkey, HotkeyList, INVALID_WIDGET, NWidContainerFlag, NWidContainerFlags,
    NWidgetPart, Point, PostedCommand, Priority, Rect, RustWindowDesc, SPR_CURSOR_AQUEDUCT,
    SPR_CURSOR_BUOY, SPR_CURSOR_CANAL, SPR_CURSOR_DOCK, SPR_CURSOR_LOCK, SPR_CURSOR_RIVER,
    SPR_CURSOR_SHIP_DEPOT, SPR_IMG_AQUEDUCT, SPR_IMG_BUILD_CANAL, SPR_IMG_BUILD_LOCK,
    SPR_IMG_BUILD_RIVER, SPR_IMG_BUOY, SPR_IMG_DYNAMITE, SPR_IMG_SHIP_DEPOT, SPR_IMG_SHIP_DOCK,
    TPeriod, TileArea, Trigger, VehicleType, ViewportDragDropSelectionProcess, ViewportPlaceMethod,
    WaterClass, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowCalendarTimer,
    WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, World, align_initial_construction_toolbar,
    allocate_window_desc_front, can_build_vehicle_infrastructure, close_window_by_class,
    close_window_by_id, ctrl_pressed, draw_clipped_to, draw_ship_depot_sprite, game_mode,
    get_inclined_slope_direction, handle_place_push_button, is_valid_diag_direction, local_company,
    new_window, place_proc_demolish_area, resize_window, reverse_diag_dir, set_tile_select_size,
    set_viewport_catchment_station, settings_client, settings_game, snd_click_beep,
    vp_select_tiles_with_method, vp_set_presize_range, vp_start_place_sizing, widget_dimensions,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::road_type::RoadTramType;
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::station_type::{CA_DOCK, CA_UNMODIFIED, StationID};
use openttd_kernels::table::strings::{
    STR_DEPOT_BUILD_SHIP_CAPTION, STR_DEPOT_BUILD_SHIP_ORIENTATION_TOOLTIP,
    STR_ERROR_CAN_T_BUILD_AQUEDUCT_HERE, STR_ERROR_CAN_T_BUILD_CANALS,
    STR_ERROR_CAN_T_BUILD_DOCK_HERE, STR_ERROR_CAN_T_BUILD_LOCKS, STR_ERROR_CAN_T_BUILD_SHIP_DEPOT,
    STR_ERROR_CAN_T_PLACE_RIVERS, STR_ERROR_CAN_T_POSITION_BUOY_HERE, STR_NULL,
    STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP, STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP,
    STR_STATION_BUILD_COVERAGE_AREA_TITLE, STR_STATION_BUILD_COVERAGE_OFF,
    STR_STATION_BUILD_COVERAGE_ON, STR_STATION_BUILD_DOCK_CAPTION,
    STR_TOOLBAR_DISABLED_NO_VEHICLE_AVAILABLE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_WATERWAYS_TOOLBAR_BUILD_AQUEDUCT_TOOLTIP,
    STR_WATERWAYS_TOOLBAR_BUILD_CANALS_TOOLTIP, STR_WATERWAYS_TOOLBAR_BUILD_DEPOT_TOOLTIP,
    STR_WATERWAYS_TOOLBAR_BUILD_DOCK_TOOLTIP, STR_WATERWAYS_TOOLBAR_BUILD_LOCKS_TOOLTIP,
    STR_WATERWAYS_TOOLBAR_BUOY_TOOLTIP, STR_WATERWAYS_TOOLBAR_CAPTION,
    STR_WATERWAYS_TOOLBAR_CAPTION_SE, STR_WATERWAYS_TOOLBAR_CREATE_LAKE_TOOLTIP,
    STR_WATERWAYS_TOOLBAR_CREATE_RIVER_TOOLTIP,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::transport_type::TransportType;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_minimal_size,
    set_minimal_text_lines, set_padding_rect, set_pip, set_pip_ratio, set_resize, set_sprite_tip,
    set_string_tip, set_tool_tip, set_toolbar_minimal_size, set_toolbar_spacer_minimal_size,
};
use openttd_kernels::widgets::{
    WID_BDD_BACKGROUND, WID_BDD_X, WID_BDD_Y, WID_BDSW_ACCEPTANCE, WID_BDSW_BACKGROUND,
    WID_BDSW_INFO, WID_BDSW_LT_OFF, WID_BDSW_LT_ON, WID_DT_BUILD_AQUEDUCT, WID_DT_BUOY,
    WID_DT_CANAL, WID_DT_DEMOLISH, WID_DT_DEPOT, WID_DT_LOCK, WID_DT_RIVER, WID_DT_STATION,
};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;

/// `_ship_depot_direction`.
static SHIP_DEPOT_DIRECTION: GameState<Cell<Axis>> = GameState::new(Cell::new(Axis::AXIS_X));

/// `_ship_depot_direction`, which is loaded and stored as a whole.
#[expect(unsafe_code, reason = "names the module's static")]
fn ship_depot_direction() -> &'static Cell<Axis> {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*SHIP_DEPOT_DIRECTION.get() }
}

/// `TRANSPORT_WATER`, the number of the windows of this file.
const WATER_WINDOW: WindowNumber =
    WindowNumber::from_base(TransportType::TRANSPORT_WATER.to_underlying() as i32);

/// `GetOtherAqueductEnd`: gets the other end of the aqueduct, if possible.
///
/// `tile_from` is the begin tile for the aqueduct. Returns the other end of the aqueduct, or
/// otherwise a tile in line with the aqueduct to cause the right error message; and the tile till
/// where to show a selection for the aqueduct, if there is an end.
fn get_other_aqueduct_end(tile_from: TileIndex) -> (TileIndex, Option<TileIndex>) {
    let world = World::new(shared());
    let map = world.dimensions;
    let (slope, z) = world.tile_slope_z(tile_from);
    let dir = get_inclined_slope_direction(slope);

    /* If the direction isn't right, just return the next tile so the command
     * complains about the wrong slope instead of the ends not matching up.
     * Make sure the coordinate is always a valid tile within the map, so we
     * don't go "off" the map. That would cause the wrong error message. */
    if !is_valid_diag_direction(dir) {
        let x = if map.tile_x(tile_from) > 2 { -1 } else { 1 };
        return (map.tile_add_xy(tile_from, x, 0), None);
    }

    /* Direction the aqueduct is built to. */
    let dir = reverse_diag_dir(dir);
    let offset = map.tile_offs_by_diag_dir(dir);
    /* The maximum length of the aqueduct. */
    let from_edge = world.distance_from_edge_dir(tile_from, dir).wrapping_sub(1);
    let max_bridge_length = settings_game().construction.max_bridge_length.get();
    let max_length = i32::from(max_bridge_length).min(from_edge.cast_signed());

    let mut endtile = tile_from;
    let mut length = 0;
    while world.is_valid_tile(endtile) && map.tile_x(endtile) != 0 && map.tile_y(endtile) != 0 {
        endtile = map.tile_add(endtile, offset);

        if length > max_length {
            break;
        }

        if world.tile_max_z(endtile) > z {
            return (endtile, Some(endtile));
        }
        length += 1;
    }

    (endtile, None)
}

/// The command that builds a dock, with the state of Ctrl of when it was placed.
#[derive(Clone, Copy)]
struct BuildDock {
    tile: TileIndex,
    adjacent: bool,
}

impl StationPickerCmd for BuildDock {
    fn call(self, test: bool, to_join: StationID) -> bool {
        let command = CmdBuildDock {
            tile: self.tile,
            station_to_join: if test { StationID::Invalid } else { to_join },
            adjacent: self.adjacent,
        };
        if test {
            command.would_succeed()
        } else {
            command.post(
                STR_ERROR_CAN_T_BUILD_DOCK_HERE,
                CommandCallback::CcBuildDocks,
            )
        }
    }
}

/// Place a dock whose part on land is at `tile`.
fn place_dock(tile: TileIndex) {
    /* Determine the watery part of the dock. */
    let world = World::new(shared());
    let map = world.dimensions;
    let dir = get_inclined_slope_direction(world.tile_slope(tile));
    let tile_to = if dir == DiagDirection::INVALID_DIAGDIR {
        tile
    } else {
        map.tile_add_by_diag_dir(tile, reverse_diag_dir(dir))
    };

    let proc = BuildDock {
        tile,
        adjacent: ctrl_pressed(),
    };

    let area = TileArea::from_corners(map, world.map_size(), tile, tile_to);
    show_select_station_if_needed(area, proc);
}

/// The tools that build what ships use, which only the toolbar of the game has.
const CAN_BUILD_WIDGETS: [WidgetID; 3] = [WID_DT_DEPOT, WID_DT_STATION, WID_DT_BUOY];

/// `BuildDocksToolbarWindow`: toolbar window for constructing water infrastructure.
struct BuildDocksToolbarWindow {
    /// Contains the last widget that has been clicked on this toolbar.
    last_clicked_widget: Cell<WidgetID>,
}

impl BuildDocksToolbarWindow {
    /// The constructor.
    fn open(desc: &'static RustWindowDesc, window_number: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                last_clicked_widget: Cell::new(INVALID_WIDGET),
            },
            |this, w| {
                w.init_nested(window_number);
                this.on_invalidate_data(w, 0, true);
                if settings_client().gui.link_terraform_toolbar.get() {
                    show_terraform_toolbar(Some(w));
                }
            },
        )
    }

    /// Close the pickers of this toolbar.
    fn close_pickers() {
        for cls in [WindowClass::WC_BUILD_STATION, WindowClass::WC_BUILD_DEPOT] {
            close_window_by_id(cls, WATER_WINDOW, true, 0);
        }
    }

    /// `DockToolbarGlobalHotkeys`: handler for global hotkeys of the window. Returns `ES_HANDLED` if
    /// hotkey was accepted.
    extern "C" fn dock_toolbar_global_hotkeys(hotkey: i32) -> EventState {
        if game_mode() != GameMode::GM_NORMAL {
            return EventState::ES_NOT_HANDLED;
        }
        show_build_docks_toolbar().map_or(EventState::ES_NOT_HANDLED, |w| w.on_hotkey(hotkey))
    }
}

/// `BuildDocksToolbarWindow::hotkeys`.
static DOCKS_TOOLBAR_HOTKEYS: HotkeyList = HotkeyList::new(
    "dockstoolbar",
    &[
        Hotkey::new(&[b'1' as u16], "canal", WID_DT_CANAL),
        Hotkey::new(&[b'2' as u16], "lock", WID_DT_LOCK),
        Hotkey::new(&[b'3' as u16], "demolish", WID_DT_DEMOLISH),
        Hotkey::new(&[b'4' as u16], "depot", WID_DT_DEPOT),
        Hotkey::new(&[b'5' as u16], "dock", WID_DT_STATION),
        Hotkey::new(&[b'6' as u16], "buoy", WID_DT_BUOY),
        Hotkey::new(&[b'7' as u16], "river", WID_DT_RIVER),
        Hotkey::new(
            &[b'B' as u16, b'8' as u16],
            "aqueduct",
            WID_DT_BUILD_AQUEDUCT,
        ),
    ],
    Some(BuildDocksToolbarWindow::dock_toolbar_global_hotkeys),
);

impl WindowHandler for BuildDocksToolbarWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        if game_mode() == GameMode::GM_NORMAL && w.is_widget_lowered(WID_DT_STATION) {
            set_viewport_catchment_station(None, true);
        }
        if settings_client().gui.link_terraform_toolbar.get() {
            let landscaping = WindowClass::WC_SCEN_LAND_GEN;
            close_window_by_id(landscaping, WindowNumber::from_base(0), false, 0);
        }
        w.base_close();
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        let can_build = can_build_vehicle_infrastructure(
            VehicleType::VEH_SHIP,
            RoadTramType::RTT_ROAD,
            shared(),
        );
        w.set_widgets_disabled_state(!can_build, &CAN_BUILD_WIDGETS);
        if !can_build {
            Self::close_pickers();
        }

        if game_mode() != GameMode::GM_EDITOR {
            let tool_tips = if can_build {
                [
                    STR_WATERWAYS_TOOLBAR_BUILD_DEPOT_TOOLTIP,
                    STR_WATERWAYS_TOOLBAR_BUILD_DOCK_TOOLTIP,
                    STR_WATERWAYS_TOOLBAR_BUOY_TOOLTIP,
                ]
            } else {
                /* Show in the tooltip why this button is disabled. */
                [STR_TOOLBAR_DISABLED_NO_VEHICLE_AVAILABLE; 3]
            };
            for (widget, tool_tip) in CAN_BUILD_WIDGETS.into_iter().zip(tool_tips) {
                w.core_widget(widget).set_tool_tip(tool_tip);
            }
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let rect = HighLightStyle::HT_RECT;
        let area = rect.with(HighLightStyle::HT_DIAGONAL);
        let special = HighLightStyle::HT_SPECIAL;
        let choose = |cursor, mode| handle_place_push_button(w, widget, cursor, mode);
        match widget {
            // Build canal button
            WID_DT_CANAL => {
                let is_editor = game_mode() == GameMode::GM_EDITOR;
                choose(SPR_CURSOR_CANAL, if is_editor { rect } else { area });
            }

            // Build lock button
            WID_DT_LOCK => {
                choose(SPR_CURSOR_LOCK, special);
            }

            // Demolish aka dynamite button
            WID_DT_DEMOLISH => {
                choose(ANIMCURSOR_DEMOLISH, area);
            }

            // Build depot button
            WID_DT_DEPOT => {
                if choose(SPR_CURSOR_SHIP_DEPOT, rect) {
                    show_build_docks_depot_picker(w);
                }
            }

            // Build station button
            WID_DT_STATION => {
                if choose(SPR_CURSOR_DOCK, special) {
                    show_build_dock_station_picker(w);
                }
            }

            // Build buoy button
            WID_DT_BUOY => {
                choose(SPR_CURSOR_BUOY, rect);
            }

            // Build river button (in scenario editor)
            WID_DT_RIVER => {
                if game_mode() != GameMode::GM_EDITOR {
                    return;
                }
                choose(SPR_CURSOR_RIVER, area);
            }

            // Build aqueduct button
            WID_DT_BUILD_AQUEDUCT => {
                choose(SPR_CURSOR_AQUEDUCT, special);
            }

            _ => return,
        }
        self.last_clicked_widget.set(widget);
    }

    fn on_place_object(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        let build_docks = CommandCallback::CcBuildDocks;
        match self.last_clicked_widget.get() {
            // Build canal button
            WID_DT_CANAL => vp_start_place_sizing(
                tile,
                ViewportPlaceMethod::VPM_X_AND_Y,
                ViewportDragDropSelectionProcess::DDSP_CREATE_WATER,
            ),

            // Build lock button
            WID_DT_LOCK => {
                CmdBuildLock { tile }.post(STR_ERROR_CAN_T_BUILD_LOCKS, build_docks);
            }

            // Demolish aka dynamite button
            WID_DT_DEMOLISH => place_proc_demolish_area(tile),

            // Build depot button
            WID_DT_DEPOT => {
                let axis = ship_depot_direction().get();
                CmdBuildShipDepot { tile, axis }
                    .post(STR_ERROR_CAN_T_BUILD_SHIP_DEPOT, build_docks);
            }

            // Build station button
            WID_DT_STATION => place_dock(tile),

            // Build buoy button
            WID_DT_BUOY => {
                CmdBuildBuoy { tile }.post(STR_ERROR_CAN_T_POSITION_BUOY_HERE, build_docks);
            }

            // Build river button (in scenario editor)
            WID_DT_RIVER => vp_start_place_sizing(
                tile,
                ViewportPlaceMethod::VPM_X_AND_Y,
                ViewportDragDropSelectionProcess::DDSP_CREATE_RIVER,
            ),

            // Build aqueduct button
            WID_DT_BUILD_AQUEDUCT => {
                CmdBuildBridge {
                    tile_end: tile,
                    tile_start: get_other_aqueduct_end(tile).0,
                    transport_type: TransportType::TRANSPORT_WATER,
                    bridge_type: 0,
                    road_rail_type: 0,
                }
                .post(
                    STR_ERROR_CAN_T_BUILD_AQUEDUCT_HERE,
                    CommandCallback::CcBuildBridge,
                );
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

    fn on_initial_position(
        &self,
        _w: WindowRef,
        sm_width: i16,
        _sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        align_initial_construction_toolbar(sm_width.into())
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

        let (wc, diagonal, error) = match select_proc {
            ViewportDragDropSelectionProcess::DDSP_DEMOLISH_AREA => {
                gui_place_proc_drag_xy(select_proc, start_tile, end_tile);
                return;
            }
            ViewportDragDropSelectionProcess::DDSP_CREATE_WATER => {
                let error = STR_ERROR_CAN_T_BUILD_CANALS;
                if game_mode() != GameMode::GM_EDITOR {
                    (WaterClass::Canal, ctrl_pressed(), error)
                } else if ctrl_pressed() {
                    (WaterClass::Sea, false, error)
                } else {
                    (WaterClass::Canal, false, error)
                }
            }
            ViewportDragDropSelectionProcess::DDSP_CREATE_RIVER => {
                let error = STR_ERROR_CAN_T_PLACE_RIVERS;
                (WaterClass::River, ctrl_pressed(), error)
            }

            _ => return,
        };
        CmdBuildCanal {
            tile: end_tile,
            start_tile,
            wc,
            diagonal,
        }
        .post(error, CommandCallback::CcPlaySound_CONSTRUCTION_WATER);
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        if game_mode() != GameMode::GM_EDITOR && w.is_widget_lowered(WID_DT_STATION) {
            set_viewport_catchment_station(None, true);
        }

        w.raise_buttons(false);

        Self::close_pickers();
        close_select_station_window();
        close_window_by_class(WindowClass::WC_BUILD_BRIDGE, 0);
    }

    fn on_place_presize(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        let mut tile_from = tile;
        let mut tile_to = tile_from;

        if self.last_clicked_widget.get() == WID_DT_BUILD_AQUEDUCT {
            if let (_, Some(end)) = get_other_aqueduct_end(tile_from) {
                tile_to = end;
            }
        } else {
            let world = World::new(shared());
            let map = world.dimensions;
            let dir = get_inclined_slope_direction(world.tile_slope(tile_from));
            if is_valid_diag_direction(dir) {
                /* Locks and docks always select the tile "down" the slope. */
                tile_to = map.tile_add_by_diag_dir(tile_from, reverse_diag_dir(dir));
                /* Locks also select the tile "up" the slope. */
                if self.last_clicked_widget.get() == WID_DT_LOCK {
                    tile_from = map.tile_add_by_diag_dir(tile_from, dir);
                }
            }
        }

        vp_set_presize_range(tile_from, tile_to);
    }
}

/// Nested widget parts of docks toolbar, game version.
/// Position of `WID_DT_RIVER` widget has changed.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_DOCKS_TOOLBAR_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_WATERWAYS_TOOLBAR_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL_LTR),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_CANAL), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_BUILD_CANAL, STR_WATERWAYS_TOOLBAR_BUILD_CANALS_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_LOCK), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_BUILD_LOCK, STR_WATERWAYS_TOOLBAR_BUILD_LOCKS_TOOLTIP),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_toolbar_spacer_minimal_size(), set_fill(1, 1), end_container(),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_DEMOLISH), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_DEPOT), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_SHIP_DEPOT, STR_WATERWAYS_TOOLBAR_BUILD_DEPOT_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_STATION), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_SHIP_DOCK, STR_WATERWAYS_TOOLBAR_BUILD_DOCK_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_BUOY), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_BUOY, STR_WATERWAYS_TOOLBAR_BUOY_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_BUILD_AQUEDUCT), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_AQUEDUCT, STR_WATERWAYS_TOOLBAR_BUILD_AQUEDUCT_TOOLTIP),
    end_container(),
];

/// `_build_docks_toolbar_desc`.
pub(crate) static BUILD_DOCKS_TOOLBAR_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "toolbar_water",
    (0, 0),
    WindowClass::WC_BUILD_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_DOCKS_TOOLBAR_WIDGETS,
)
.with_hotkeys(&DOCKS_TOOLBAR_HOTKEYS);

/// `ShowBuildDocksToolbar`: open the build water toolbar window.
///
/// If the terraform toolbar is linked to the toolbar, that window is also opened. Returns the newly
/// opened water toolbar, or none if the toolbar could not be opened.
pub(crate) fn show_build_docks_toolbar() -> Option<WindowRef> {
    if !CompanyRef::is_valid_id(local_company(shared())) {
        return None;
    }

    close_window_by_class(WindowClass::WC_BUILD_TOOLBAR, 0);
    allocate_window_desc_front(&BUILD_DOCKS_TOOLBAR_DESC, WATER_WINDOW, |number| {
        BuildDocksToolbarWindow::open(&BUILD_DOCKS_TOOLBAR_DESC, number)
    })
}

/// Nested widget parts of docks toolbar, scenario editor version.
/// Positions of `WID_DT_DEPOT`, `WID_DT_STATION`, and `WID_DT_BUOY` widgets have changed.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_DOCKS_SCEN_TOOLBAR_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_WATERWAYS_TOOLBAR_CAPTION_SE, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_CANAL), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_BUILD_CANAL, STR_WATERWAYS_TOOLBAR_CREATE_LAKE_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_LOCK), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_BUILD_LOCK, STR_WATERWAYS_TOOLBAR_BUILD_LOCKS_TOOLTIP),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_toolbar_spacer_minimal_size(), set_fill(1, 1), end_container(),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_DEMOLISH), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_RIVER), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_BUILD_RIVER, STR_WATERWAYS_TOOLBAR_CREATE_RIVER_TOOLTIP),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_DT_BUILD_AQUEDUCT), set_toolbar_minimal_size(1), set_fill(0, 1), set_sprite_tip(SPR_IMG_AQUEDUCT, STR_WATERWAYS_TOOLBAR_BUILD_AQUEDUCT_TOOLTIP),
    end_container(),
];

/// `_build_docks_scen_toolbar_desc`: window definition for the build docks in scenario editor window.
pub(crate) static BUILD_DOCKS_SCEN_TOOLBAR_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "toolbar_water_scen",
    (0, 0),
    WindowClass::WC_SCEN_BUILD_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_DOCKS_SCEN_TOOLBAR_WIDGETS,
);

/// `ShowBuildDocksScenToolbar`: open the build water toolbar window for the scenario editor.
///
/// Returns the newly opened water toolbar, or none if the toolbar could not be opened.
pub(crate) fn show_build_docks_scen_toolbar() -> Option<WindowRef> {
    allocate_window_desc_front(&BUILD_DOCKS_SCEN_TOOLBAR_DESC, WATER_WINDOW, |number| {
        BuildDocksToolbarWindow::open(&BUILD_DOCKS_SCEN_TOOLBAR_DESC, number)
    })
}

/// `BuildDocksStationWindow`.
struct BuildDocksStationWindow {
    _yearly_interval: WindowCalendarTimer<Self>,
}

/// The button for whether to show the coverage, by the setting.
fn coverage_button() -> WidgetID {
    WID_BDSW_LT_OFF + WidgetID::from(settings_client().gui.station_show_coverage.get())
}

impl BuildDocksStationWindow {
    /// The constructor.
    fn open(parent: WindowRef) -> WindowRef {
        new_window(
            &BUILD_DOCK_STATION_DESC,
            |w| Self {
                _yearly_interval: WindowCalendarTimer::new(
                    w,
                    TPeriod {
                        trigger: Trigger::YEAR,
                        priority: Priority::NONE,
                    },
                    |_, w| w.invalidate_data(0, true),
                ),
            },
            |_, w| {
                w.set_parent(Some(parent));
                w.init_nested(WATER_WINDOW);
                w.lower_widget(coverage_button());
            },
        )
    }
}

impl WindowHandler for BuildDocksStationWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        close_select_station_window();
        picker_window_base_close(w);
    }

    fn on_paint(&self, w: WindowRef) {
        let rad = if settings_game().station.modified_catchment.get() {
            CA_DOCK
        } else {
            CA_UNMODIFIED
        }
        .cast_signed();

        w.draw_widgets();

        if settings_client().gui.station_show_coverage.get() {
            show_coverage_area(rad);
        } else {
            set_tile_select_size(1, 1);
        }

        /* strings such as 'Size' and 'Coverage Area' */
        let acceptance = w.widget(WID_BDSW_ACCEPTANCE);
        let mut r = acceptance
            .expect("the window has the box of texts")
            .get_current_rect();
        let bottom = r.bottom;
        r.bottom = i32::MAX; // Allow overflow as we want to know the required height.
        let all = StationCoverageType::SCT_ALL;
        r.top =
            draw_station_coverage_area_text(r, all, rad, false) + widget_dimensions().vsep_normal;
        r.top = draw_station_coverage_area_text(r, all, rad, true);
        /* Resize background if the window is too small.
         * Never make the window smaller to avoid oscillating if the size change affects the acceptance.
         * (This is the case, if making the window bigger moves the mouse into the window.) */
        if r.top > bottom {
            resize_window(w, 0, r.top - bottom, false, true);
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_BDSW_LT_OFF | WID_BDSW_LT_ON => {
                w.raise_widget(coverage_button());
                let show = widget != WID_BDSW_LT_OFF;
                settings_client().gui.station_show_coverage.set(show);
                w.lower_widget(coverage_button());
                snd_click_beep();
                w.set_dirty();
                set_viewport_catchment_station(None, true);
            }

            _ => {}
        }
    }

    fn on_realtime_tick(&self, w: WindowRef, _delta_ms: u32) {
        check_redraw_station_coverage(w);
    }
}

/// `NWidContainerFlag::EqualSize`.
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

/// Nested widget parts of a build dock station window.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_DOCK_STATION_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_STATION_BUILD_DOCK_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BDSW_BACKGROUND),
        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_picker), 0),
                nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_BDSW_INFO), set_string_tip(STR_STATION_BUILD_COVERAGE_AREA_TITLE, STR_NULL), set_fill(1, 0),
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE), set_pip(14, 0, 14),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BDSW_LT_OFF), set_minimal_size(60, 12), set_fill(1, 0), set_string_tip(STR_STATION_BUILD_COVERAGE_OFF, STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP),
                    nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BDSW_LT_ON), set_minimal_size(60, 12), set_fill(1, 0), set_string_tip(STR_STATION_BUILD_COVERAGE_ON, STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP),
                end_container(),
            end_container(),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_BDSW_ACCEPTANCE), set_resize(0, 1), set_minimal_text_lines(2, pip(WidgetDimensions::UNSCALED.vsep_normal), FontSize::FS_NORMAL),
        end_container(),
    end_container(),
];

/// `_build_dock_station_desc`.
pub(crate) static BUILD_DOCK_STATION_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_BUILD_STATION,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_DOCK_STATION_WIDGETS,
);

/// `ShowBuildDockStationPicker`.
fn show_build_dock_station_picker(parent: WindowRef) {
    BuildDocksStationWindow::open(parent);
}

/// The button of the selected direction.
fn depot_button() -> WidgetID {
    WID_BDD_X + WidgetID::from(ship_depot_direction().get().to_underlying())
}

/// `BuildDocksDepotWindow`.
struct BuildDocksDepotWindow;

impl BuildDocksDepotWindow {
    /// `UpdateDocksDirection`.
    fn update_docks_direction() {
        if ship_depot_direction().get() == Axis::AXIS_X {
            set_tile_select_size(2, 1);
        } else {
            set_tile_select_size(1, 2);
        }
    }

    /// The constructor.
    fn open(parent: WindowRef) -> WindowRef {
        new_window(
            &BUILD_DOCKS_DEPOT_DESC,
            |_| Self,
            |_, w| {
                w.set_parent(Some(parent));
                w.init_nested(WATER_WINDOW);
                w.lower_widget(depot_button());
                Self::update_docks_direction();
            },
        )
    }
}

/// The direction that a button of the picker chooses, if it is one.
const fn axis_of_widget(widget: WidgetID) -> Option<Axis> {
    match widget {
        WID_BDD_X => Some(Axis::AXIS_X),
        WID_BDD_Y => Some(Axis::AXIS_Y),
        _ => None,
    }
}

impl WindowHandler for BuildDocksDepotWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        picker_window_base_close(w);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if axis_of_widget(widget).is_some() {
            size.size = preview_size(96, 64);
        }
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        let Some(axis) = axis_of_widget(widget) else {
            return;
        };

        let ir = r.shrink(widget_dimensions().bevel);
        draw_clipped_to(ir, || {
            let x = (ir.width() - scale_sprite_trad(96)) / 2;
            let y = (ir.height() - scale_sprite_trad(64)) / 2;
            let mut x1 = scale_sprite_trad(63);
            let mut x2 = scale_sprite_trad(31);
            if axis != Axis::AXIS_X {
                (x1, x2) = (x2, x1);
            }
            draw_ship_depot_sprite(x + x1, y + scale_sprite_trad(17), axis, DepotPart::North);
            draw_ship_depot_sprite(x + x2, y + scale_sprite_trad(33), axis, DepotPart::South);
        });
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if let Some(axis) = axis_of_widget(widget) {
            w.raise_widget(depot_button());
            ship_depot_direction().set(axis);
            w.lower_widget(depot_button());
            snd_click_beep();
            Self::update_docks_direction();
            w.set_dirty();
        }
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_DOCKS_DEPOT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_DEPOT_BUILD_SHIP_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BDD_BACKGROUND),
        ncontainer(WidgetType::NWID_HORIZONTAL_LTR), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 1), set_padding_rect(WidgetDimensions::UNSCALED.picker),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BDD_X), set_tool_tip(STR_DEPOT_BUILD_SHIP_ORIENTATION_TOOLTIP),
            nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BDD_Y), set_tool_tip(STR_DEPOT_BUILD_SHIP_ORIENTATION_TOOLTIP),
        end_container(),
    end_container(),
];

/// `_build_docks_depot_desc`.
pub(crate) static BUILD_DOCKS_DEPOT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_BUILD_DEPOT,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_DOCKS_DEPOT_WIDGETS,
);

/// `ShowBuildDocksDepotPicker`.
fn show_build_docks_depot_picker(parent: WindowRef) {
    BuildDocksDepotWindow::open(parent);
}

/// `InitializeDockGui`: forget the direction that was chosen.
pub(crate) fn initialize_dock_gui() {
    ship_depot_direction().set(Axis::AXIS_X);
}
