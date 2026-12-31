/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for building roads (`road_gui.cpp`): the toolbars for roads and trams, in the game and in the
//! scenario editor, with the pickers of depots, stations and waypoints that they open, and the lists
//! of road and tram types. The callbacks of the commands and the road type that they read stand in
//! `road_gui.rs` of the core.
//!
//! # Safety
//! The statics of this module are read and written on the thread that holds the game state alone, by
//! one load or store of a member each.

use crate::dropdown::show_drop_down_list;
use crate::newgrf_badge_gui::{
    BadgedType, draw_badge_name_list, make_drop_down_list_badge_icon_item,
    make_drop_down_list_badge_item,
};
use crate::picker_gui::{
    HasPicker, PCWHK_FOCUS_FILTER_BOX, PREVIEW_BOTTOM, PREVIEW_HEIGHT, PREVIEW_LEFT, PREVIEW_WIDTH,
    PickerCallbacks, PickerTimers, PickerWindow, close_select_station_window,
    make_picker_class_widgets, make_picker_type_widgets, picker_window_base_close,
};
use crate::toolbar_gui::{last_built_roadtype, last_built_tramtype};
use openttd_kernels::command_type::{DoCommandFlag, DoCommandFlags};
use openttd_kernels::direction_type::{Axis, DiagDirection};
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    ANIMCURSOR_DEMOLISH, BUS_PICKER, BadgeSpan, CmdBuildLongRoad, CmdBuildRoadDepot,
    CmdBuildRoadStop, CmdBuildRoadWaypoint, CmdBuildTunnel, CmdConvertRoad,
    CmdRemoveFromRoadWaypoint, CmdRemoveLongRoad, CmdRemoveRoadStop, CommandCallback, CompanyRef,
    Dimension, DropDownList, DropDownListItem, DropDownOptions, EventState, GUIBadgeClasses,
    GameState, HighLightStyle, Hotkey, HotkeyList, INVALID_WIDGET, NWidgetPart, Picker, PickerItem,
    PickerItems, Point, PostedCommand, ROAD_WAYPOINT_PICKER, ROADSTOP_CLASS_ITEMS, Rect,
    RoadStopClassID, RoadStopSpecFlag, RoadStopSpecRef, RustWindowDesc, SPR_CURSOR_BRIDGE,
    SPR_CURSOR_BUS_STATION, SPR_CURSOR_TRUCK_STATION, SPR_CURSOR_WAYPOINT, SPR_IMG_AUTOROAD,
    SPR_IMG_AUTOTRAM, SPR_IMG_BRIDGE, SPR_IMG_BUS_STATION, SPR_IMG_CONVERT_ROAD, SPR_IMG_DYNAMITE,
    SPR_IMG_REMOVE, SPR_IMG_ROAD_DEPOT, SPR_IMG_ROAD_ONE_WAY, SPR_IMG_ROAD_TUNNEL,
    SPR_IMG_ROAD_X_DIR, SPR_IMG_ROAD_Y_DIR, SPR_IMG_TRAMWAY_X_DIR, SPR_IMG_TRAMWAY_Y_DIR,
    SPR_IMG_TRUCK_BAY, SPR_IMG_WAYPOINT, StationCoverageType, StationPickerCmd, THD, TRUCK_PICKER,
    TileArea, VehicleType, ViewportDragDropSelectionProcess, ViewportPlaceMethod, WidgetDimensions,
    WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags,
    WindowHandler, WindowNumber, WindowPosition, WindowRecord, WindowRef, World,
    add_date_introduced_road_types, align_initial_construction_toolbar, allocate_window_desc_front,
    calendar_date, can_build_vehicle_infrastructure, check_redraw_road_waypoint_coverage,
    check_redraw_station_coverage, close_window_by_class, close_window_by_id, ctrl_pressed,
    cur_roadtype, diag_dir_to_axis, draw_clipped_to, draw_road_depot_sprite, draw_road_stop_tile,
    draw_station_coverage_area_text, find_window_by_id, game_mode, get_axis_for_new_road_waypoint,
    get_build_tunnel_end_tile, get_company_road_types, get_height,
    get_if_class_has_new_stops_by_type, get_mask_for_road_tram_type, get_road_tram_type,
    get_road_type_info, get_road_types, get_sprite_size, get_string, gui_place_proc_drag_xy,
    gui_zoom, handle_place_push_button, is_for_stop_type, is_inside_mm, is_road_stop_available,
    is_road_stop_class_for_waypoints, is_road_stop_ever_available, is_valid_axis, local_company,
    make_drop_down_list_string_item, mark_tile_dirty_by_tile, maxdim, new_window, pack_velocity,
    place_proc_demolish_area, reset_object_to_place, road_build_cost, road_stop_class_index,
    road_stop_class_name, road_type_is_road, road_type_is_tram, scale_gui_trad, set_cur_roadtype,
    set_selection_red, set_tile_select_big_size, set_tile_select_size,
    set_viewport_catchment_station, settings_client, settings_game, show_build_bridge_window,
    show_select_road_waypoint_if_needed, show_select_station_if_needed, show_terraform_toolbar,
    snd_click_beep, station_picker_draw_sprite, tile_fract_coords, tile_virt_xy, type_availability,
    used_road_stop_items, used_road_waypoint_items, val_param_road_type,
    vp_select_tiles_with_method, vp_set_place_sizing_limit, vp_set_presize_range,
    vp_start_place_sizing, widget_dimensions,
};
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::openttd::GameMode;
use openttd_kernels::rail_type::RailType;
use openttd_kernels::road_type::{
    DisallowedRoadDirections, RoadTramType, RoadTramTypes, RoadType, RoadTypes,
};
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::station_type::{
    CA_BUS, CA_TRUCK, CA_UNMODIFIED, RoadStopType, StationID, StationType,
};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_BUILD_DEPOT_ROAD_ORIENTATION_CAPTION, STR_BUILD_DEPOT_ROAD_ORIENTATION_SELECT_TOOLTIP,
    STR_BUILD_DEPOT_TRAM_ORIENTATION_CAPTION, STR_BUILD_DEPOT_TRAM_ORIENTATION_SELECT_TOOLTIP,
    STR_ERROR_CAN_T_BUILD_ROAD_WAYPOINT, STR_ERROR_CAN_T_BUILD_TUNNEL_HERE,
    STR_ERROR_CAN_T_REMOVE_ROAD_WAYPOINT, STR_NONE, STR_NULL,
    STR_PICKER_ROADSTOP_BUS_CLASS_TOOLTIP, STR_PICKER_ROADSTOP_BUS_TYPE_TOOLTIP,
    STR_PICKER_ROADSTOP_TRUCK_CLASS_TOOLTIP, STR_PICKER_ROADSTOP_TRUCK_TYPE_TOOLTIP,
    STR_PICKER_WAYPOINT_CLASS_TOOLTIP, STR_PICKER_WAYPOINT_TYPE_TOOLTIP, STR_REPLACE_ALL_ROADTYPE,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_AUTOROAD, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_AUTOTRAM,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_BUS_STATION, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_CARGO_TRAM_STATION,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_PASSENGER_TRAM_STATION,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_BRIDGE, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_SECTION,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_TUNNEL, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_VEHICLE_DEPOT,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAM_VEHICLE_DEPOT,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_BRIDGE, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_SECTION,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_TUNNEL,
    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRUCK_LOADING_BAY, STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_ROAD,
    STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_ROAD_TO_WAYPOINT, STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_TRAM,
    STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_TRAM_TO_WAYPOINT,
    STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_BUILD_REMOVE_FOR_ROAD,
    STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_BUILD_REMOVE_FOR_TRAMWAYS,
    STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_ONE_WAY_ROAD, STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP,
    STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP, STR_STATION_BUILD_COVERAGE_AREA_TITLE,
    STR_STATION_BUILD_COVERAGE_OFF, STR_STATION_BUILD_COVERAGE_ON, STR_STATION_CLASS_DFLT_ROADSTOP,
    STR_STATION_CLASS_WAYP_WAYPOINT, STR_TOOLBAR_DISABLED_NO_VEHICLE_AVAILABLE,
    STR_TOOLBAR_RAILTYPE_VELOCITY, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC,
    STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_WAYPOINT_CAPTION,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::transport_type::TransportType;
use openttd_kernels::type_registry::{iterate_sorted_roadtypes, roadtypes_hidden_mask};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_function, nwidget_id, set_fill, set_minimal_size,
    set_minimal_text_lines, set_padding_rect, set_pip, set_pip_ratio, set_resize, set_sprite_tip,
    set_string_tip, set_text_style, set_tool_tip, set_toolbar_minimal_size,
};
use openttd_kernels::widgets::{
    WID_BROD_CAPTION, WID_BROD_DEPOT_NE, WID_BROD_DEPOT_NW, WID_BROD_DEPOT_SE, WID_BROD_DEPOT_SW,
    WID_BROS_ACCEPTANCE, WID_BROS_AVAILABLE_ORIENTATIONS, WID_BROS_CAPTION, WID_BROS_LT_OFF,
    WID_BROS_LT_ON, WID_BROS_STATION_NE, WID_BROS_STATION_NW, WID_BROS_STATION_SE,
    WID_BROS_STATION_SW, WID_BROS_STATION_X, WID_BROS_STATION_Y, WID_ROT_AUTOROAD,
    WID_ROT_BUILD_BRIDGE, WID_ROT_BUILD_TUNNEL, WID_ROT_BUILD_WAYPOINT, WID_ROT_BUS_STATION,
    WID_ROT_CAPTION, WID_ROT_CONVERT_ROAD, WID_ROT_DEMOLISH, WID_ROT_DEPOT, WID_ROT_ONE_WAY,
    WID_ROT_REMOVE, WID_ROT_ROAD_X, WID_ROT_ROAD_Y, WID_ROT_TRUCK_STATION,
};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;
use std::rc::Rc;

/// `RoadWaypointPickerSelection`, and the members of `RoadStopPickerSelection` that it has too.
struct RoadStopSelection {
    /// `sel_class`: selected road stop class.
    class: Cell<RoadStopClassID>,
    /// `sel_type`: selected road stop type within the class.
    r#type: Cell<u16>,
}

impl RoadStopSelection {
    const fn new() -> Self {
        Self {
            class: Cell::new(RoadStopClassID::ROADSTOP_CLASS_DFLT),
            r#type: Cell::new(0),
        }
    }

    /// `RoadStopClass::Get(sel_class)->GetSpec(sel_type)`.
    fn spec(&self) -> Option<RoadStopSpecRef> {
        RoadStopSpecRef::in_class(self.class.get(), self.r#type.get().into())
    }

    /// `sel_class = GetClassIndex(id)`.
    fn set_class(&self, id: i32) {
        self.class.set(road_stop_class_index(id));
    }

    /// `sel_type = id`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "sel_type is a uint16_t"
    )]
    fn set_type(&self, id: i32) {
        self.r#type.set(id as u16);
    }
}

/// `DIAGDIR_END`: from here on, the orientation of a road stop is that of a drive-through stop, first
/// along the X axis and then along the Y axis. The original keeps both in a `DiagDirection`.
const DRIVE_THROUGH: u8 = DiagDirection::DIAGDIR_END.to_underlying();

/// The statics of the original's file. `_cur_roadtype` stands in the core.
struct RoadGui {
    /// `_remove_button_clicked`.
    remove_button_clicked: Cell<bool>,
    /// `_one_way_button_clicked`.
    one_way_button_clicked: Cell<bool>,
    /// `_place_road_dir`.
    place_road_dir: Cell<Axis>,
    /// `_place_road_start_half_x`.
    place_road_start_half_x: Cell<bool>,
    /// `_place_road_start_half_y`.
    place_road_start_half_y: Cell<bool>,
    /// `_place_road_end_half`.
    place_road_end_half: Cell<bool>,
    /// `_road_depot_orientation`.
    road_depot_orientation: Cell<DiagDirection>,
    /// `_waypoint_gui`: settings of the road waypoint picker.
    waypoint_gui: RoadStopSelection,
    /// `_roadstop_gui`: the class and the type.
    roadstop_gui: RoadStopSelection,
    /// `_roadstop_gui.orientation`: selected orientation of the road stop.
    roadstop_orientation: Cell<u8>,
}

static ROAD_GUI: GameState<RoadGui> = GameState::new(RoadGui {
    remove_button_clicked: Cell::new(false),
    one_way_button_clicked: Cell::new(false),
    place_road_dir: Cell::new(Axis::AXIS_X),
    place_road_start_half_x: Cell::new(false),
    place_road_start_half_y: Cell::new(false),
    place_road_end_half: Cell::new(false),
    road_depot_orientation: Cell::new(DiagDirection::DIAGDIR_NE),
    waypoint_gui: RoadStopSelection::new(),
    roadstop_gui: RoadStopSelection::new(),
    roadstop_orientation: Cell::new(0),
});

/// The statics, whose members are loaded and stored one by one.
#[expect(unsafe_code, reason = "names the module's static")]
fn road_gui() -> &'static RoadGui {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*ROAD_GUI.get() }
}

/// `TRANSPORT_ROAD`, the number of the windows of this file.
const ROAD_WINDOW: WindowNumber =
    WindowNumber::from_base(TransportType::TRANSPORT_ROAD.to_underlying() as i32);

/// `CcPlaySound_CONSTRUCTION_OTHER`, with which most commands of this file are posted.
const PLAY_SOUND: CommandCallback = CommandCallback::CcPlaySound_CONSTRUCTION_OTHER;

/// `TileArea(start, end)`.
fn area_between(start: TileIndex, end: TileIndex) -> TileArea {
    let map = World::new(shared()).dimensions;
    TileArea::from_corners(map, shared().map_size(), start, end)
}

/// An extent of an area, as the commands take it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the commands take the uint16_t extents as uint8_t"
)]
const fn extent(tiles: u16) -> u8 {
    tiles as u8
}

/// The place of a kind of road stop in the texts of a road type: `to_underlying(rs)`.
fn text_of(rs: RoadStopType) -> usize {
    rs.to_underlying().into()
}

/// The type of the stations with this kind of road stop.
fn station_type_of(rs: RoadStopType) -> StationType {
    if rs == RoadStopType::Bus {
        StationType::Bus
    } else {
        StationType::Truck
    }
}

/// The command that builds a road stop, with the selection of when it was placed: the captures of the
/// original's lambda.
#[derive(Clone, Copy)]
struct BuildRoadStop {
    tile: TileIndex,
    err_msg: StringID,
    spec_class: RoadStopClassID,
    spec_index: u16,
    width: u8,
    length: u8,
    stop_type: RoadStopType,
    drive_through: bool,
    ddir: DiagDirection,
    rt: RoadType,
    adjacent: bool,
}

impl StationPickerCmd for BuildRoadStop {
    fn call(self, test: bool, to_join: StationID) -> bool {
        let command = CmdBuildRoadStop {
            tile: self.tile,
            width: self.width,
            length: self.length,
            stop_type: self.stop_type,
            is_drive_through: self.drive_through,
            ddir: self.ddir,
            rt: self.rt,
            spec_class: self.spec_class,
            spec_index: self.spec_index,
            station_to_join: if test { StationID::Invalid } else { to_join },
            adjacent: self.adjacent,
        };
        if test {
            command.would_succeed()
        } else {
            command.post(self.err_msg, CommandCallback::CcRoadStop)
        }
    }
}

/// `PlaceRoadStop`: place a new road stop.
///
/// `start_tile` is the first tile of the area and `end_tile` the last, and `stop_type` the type of
/// stop (bus/truck). `adjacent` allows stations directly adjacent to other stations. `rt` is the road
/// type and `err_msg` the error message to show. See `cc_road_stop` in the core.
fn place_road_stop(
    start_tile: TileIndex,
    end_tile: TileIndex,
    stop_type: RoadStopType,
    adjacent: bool,
    rt: RoadType,
    err_msg: StringID,
) {
    let ta = area_between(start_tile, end_tile);
    let orientation = road_gui().roadstop_orientation.get();
    let drive_through = orientation >= DRIVE_THROUGH;
    // Adjust picker result to actual direction.
    let ddir = if drive_through {
        orientation - DRIVE_THROUGH
    } else {
        orientation
    };
    let selection = &road_gui().roadstop_gui;

    let proc = BuildRoadStop {
        tile: ta.tile,
        err_msg,
        spec_class: selection.class.get(),
        spec_index: selection.r#type.get(),
        width: extent(ta.w),
        length: extent(ta.h),
        stop_type,
        drive_through,
        ddir: DiagDirection::from_underlying(ddir),
        rt,
        adjacent,
    };
    show_select_station_if_needed(ta, proc);
}

/// The command that builds a waypoint. It reads the selected type when it runs, as the original's
/// lambda does.
#[derive(Clone, Copy)]
struct BuildRoadWaypoint {
    ta: TileArea,
    axis: Axis,
    adjacent: bool,
}

impl StationPickerCmd for BuildRoadWaypoint {
    fn call(self, test: bool, to_join: StationID) -> bool {
        let selection = &road_gui().waypoint_gui;
        let command = CmdBuildRoadWaypoint {
            start_tile: self.ta.tile,
            axis: self.axis,
            width: extent(self.ta.w),
            height: extent(self.ta.h),
            spec_class: selection.class.get(),
            spec_index: selection.r#type.get(),
            station_to_join: if test { StationID::Invalid } else { to_join },
            adjacent: self.adjacent,
        };
        if test {
            command.would_succeed()
        } else {
            command.post(STR_ERROR_CAN_T_BUILD_ROAD_WAYPOINT, PLAY_SOUND)
        }
    }
}

/// `PlaceRoad_Waypoint`: place a road waypoint. `tile` is the position to start dragging a waypoint.
fn place_road_waypoint(tile: TileIndex) {
    if road_gui().remove_button_clicked.get() {
        vp_start_place_sizing(
            tile,
            ViewportPlaceMethod::VPM_X_AND_Y,
            ViewportDragDropSelectionProcess::DDSP_REMOVE_ROAD_WAYPOINT,
        );
        return;
    }

    let axis = get_axis_for_new_road_waypoint(tile);
    if is_valid_axis(axis) {
        /* Valid tile for waypoints */
        vp_start_place_sizing(
            tile,
            limited_along(axis),
            ViewportDragDropSelectionProcess::DDSP_BUILD_ROAD_WAYPOINT,
        );
        vp_set_place_sizing_limit(settings_game().station.station_spread.get().into());
    } else {
        /* Tile where we can't build road waypoints. This is always going to fail,
         * but provides the user with a proper error message. */
        CmdBuildRoadWaypoint {
            start_tile: tile,
            axis: Axis::AXIS_X,
            width: 1,
            height: 1,
            spec_class: RoadStopClassID::ROADSTOP_CLASS_WAYP,
            spec_index: 0,
            station_to_join: StationID::Invalid,
            adjacent: false,
        }
        .post(STR_ERROR_CAN_T_BUILD_ROAD_WAYPOINT, CommandCallback::NONE);
    }
}

/// The method that drags along an axis, up to a limit.
fn limited_along(axis: Axis) -> ViewportPlaceMethod {
    if axis == Axis::AXIS_X {
        ViewportPlaceMethod::VPM_X_LIMITED
    } else {
        ViewportPlaceMethod::VPM_Y_LIMITED
    }
}

/// `PlaceRoad_BusStation` and `PlaceRoad_TruckStation`: callback for placing a bus or a truck
/// station. `tile` is the position to place the station, and the last two are what the drag then does.
fn place_road_station(
    tile: TileIndex,
    build: ViewportDragDropSelectionProcess,
    remove: ViewportDragDropSelectionProcess,
) {
    if road_gui().remove_button_clicked.get() {
        vp_start_place_sizing(tile, ViewportPlaceMethod::VPM_X_AND_Y, remove);
    } else {
        let orientation = road_gui().roadstop_orientation.get();
        let method = if orientation < DRIVE_THROUGH {
            // Not a drive-through stop.
            limited_along(diag_dir_to_axis(DiagDirection::from_underlying(
                orientation,
            )))
        } else {
            ViewportPlaceMethod::VPM_X_AND_Y_LIMITED
        };
        vp_start_place_sizing(tile, method, build);
        vp_set_place_sizing_limit(settings_game().station.station_spread.get().into());
    }
}

/// `ToggleRoadButton_Remove`: toggles state of the Remove button of Build road toolbar. `w` is the
/// window the button belongs to.
fn toggle_road_button_remove(w: WindowRef) {
    w.toggle_widget_lowered_state(WID_ROT_REMOVE);
    w.set_widget_dirty(WID_ROT_REMOVE);
    let clicked = w.is_widget_lowered(WID_ROT_REMOVE);
    road_gui().remove_button_clicked.set(clicked);
    set_selection_red(clicked);
}

/// `RoadToolbar_CtrlChanged`: updates the Remove button because of Ctrl state change. `w` is the
/// window the button belongs to. Returns true iff the remove button was changed.
fn road_toolbar_ctrl_changed(w: WindowRef) -> bool {
    if w.is_widget_disabled(WID_ROT_REMOVE) {
        return false;
    }

    /* allow ctrl to switch remove mode only for these widgets */
    let mut widgets = WID_ROT_ROAD_X..=WID_ROT_AUTOROAD;
    if widgets.any(|i| w.is_widget_lowered(i)) {
        toggle_road_button_remove(w);
        return true;
    }

    false
}

/// The buttons for what road vehicles use, which the scenario editor does not have.
const CAN_BUILD_WIDGETS: [WidgetID; 4] = [
    WID_ROT_DEPOT,
    WID_ROT_BUILD_WAYPOINT,
    WID_ROT_BUS_STATION,
    WID_ROT_TRUCK_STATION,
];

/// `BuildRoadToolbarWindow`: road toolbar window handler.
struct BuildRoadToolbarWindow {
    /// Road type to build.
    roadtype: Cell<RoadType>,
    /// Last started user action.
    last_started_action: Cell<WidgetID>,
}

impl BuildRoadToolbarWindow {
    /// The constructor.
    fn open(desc: &'static RustWindowDesc, window_number: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                roadtype: Cell::new(cur_roadtype()),
                last_started_action: Cell::new(INVALID_WIDGET),
            },
            |this, w| {
                w.create_nested_tree();
                w.finish_init_nested(window_number);
                w.disable_widget(WID_ROT_REMOVE);

                if this.is_road() {
                    w.disable_widget(WID_ROT_ONE_WAY);
                }

                this.on_invalidate_data(w, 0, true);

                if settings_client().gui.link_terraform_toolbar.get() {
                    show_terraform_toolbar(Some(w));
                }
            },
        )
    }

    /// `RoadTypeIsRoad(this->roadtype)`: only these toolbars have the one way button.
    fn is_road(&self) -> bool {
        road_type_is_road(self.roadtype.get())
    }

    /// Close the pickers of this toolbar.
    fn close_pickers() {
        for cls in [
            WindowClass::WC_BUS_STATION,
            WindowClass::WC_TRUCK_STATION,
            WindowClass::WC_BUILD_DEPOT,
            WindowClass::WC_BUILD_WAYPOINT,
        ] {
            close_window_by_id(cls, ROAD_WINDOW, true, 0);
        }
    }

    /// Show the coverage of a station no more, if the tool for one is chosen.
    fn clear_catchment(w: WindowRef) {
        if w.is_widget_lowered(WID_ROT_BUS_STATION) || w.is_widget_lowered(WID_ROT_TRUCK_STATION) {
            set_viewport_catchment_station(None, true);
        }
    }

    /// `ModifyRoadType`: switch to another road type.
    fn modify_road_type(&self, w: WindowRef, roadtype: RoadType) {
        self.roadtype.set(roadtype);
        w.re_init(0, 0, false);
    }

    /// `UpdateOptionWidgetStatus`: update the remove button lowered state of the road toolbar.
    /// `clicked_widget` is the widget which the client clicked just now.
    fn update_option_widget_status(&self, w: WindowRef, clicked_widget: WidgetID) {
        /* The remove and the one way button state is driven
         * by the other buttons so they don't act on themselves.
         * Both are only valid if they are able to apply as options. */
        match clicked_widget {
            WID_ROT_REMOVE => {
                if self.is_road() {
                    w.set_widget_lowered_state(WID_ROT_ONE_WAY, false);
                    w.set_widget_dirty(WID_ROT_ONE_WAY);
                }
            }

            WID_ROT_ONE_WAY => {
                w.set_widget_lowered_state(WID_ROT_REMOVE, false);
                w.set_widget_dirty(WID_ROT_REMOVE);
            }

            WID_ROT_BUS_STATION | WID_ROT_TRUCK_STATION | WID_ROT_BUILD_WAYPOINT => {
                if self.is_road() {
                    w.disable_widget(WID_ROT_ONE_WAY);
                }
                w.set_widget_disabled_state(WID_ROT_REMOVE, !w.is_widget_lowered(clicked_widget));
            }

            WID_ROT_ROAD_X | WID_ROT_ROAD_Y | WID_ROT_AUTOROAD => {
                let raised = !w.is_widget_lowered(clicked_widget);
                w.set_widget_disabled_state(WID_ROT_REMOVE, raised);
                if self.is_road() {
                    w.set_widget_disabled_state(WID_ROT_ONE_WAY, raised);
                }
            }

            _ => {
                /* When any other buttons than road/station, raise and
                 * disable the removal button */
                w.disable_widget(WID_ROT_REMOVE);
                w.set_widget_lowered_state(WID_ROT_REMOVE, false);

                if self.is_road() {
                    w.disable_widget(WID_ROT_ONE_WAY);
                    w.set_widget_lowered_state(WID_ROT_ONE_WAY, false);
                }
            }
        }
    }

    /// `PlaceRoad_Bridge`: callback to start placing a bridge. `tile` is the start tile of the bridge.
    fn place_road_bridge(&self, w: WindowRef, tile: TileIndex) {
        let world = World::new(shared());
        if world.is_bridge_tile(tile) {
            let other_tile = world.get_other_tunnel_bridge_end(tile);
            self.on_place_mouse_up(
                w,
                ViewportPlaceMethod::VPM_X_OR_Y,
                ViewportDragDropSelectionProcess::DDSP_BUILD_BRIDGE,
                Point { x: 0, y: 0 },
                other_tile,
                tile,
            );
        } else {
            vp_start_place_sizing(
                tile,
                ViewportPlaceMethod::VPM_X_OR_Y,
                ViewportDragDropSelectionProcess::DDSP_BUILD_BRIDGE,
            );
        }
    }

    /// A road was dragged: build it, or remove what is there.
    fn place_or_remove_road(&self, start_tile: TileIndex, end_tile: TileIndex) {
        let state = road_gui();
        let axis = state.place_road_dir.get();
        let start_half = if axis == Axis::AXIS_Y {
            state.place_road_start_half_y.get()
        } else {
            state.place_road_start_half_x.get()
        };
        let end_half = state.place_road_end_half.get();
        let rt = cur_roadtype();
        let rti = get_road_type_info(self.roadtype.get());

        if state.remove_button_clicked.get() {
            CmdRemoveLongRoad {
                end_tile,
                start_tile,
                rt,
                axis,
                start_half,
                end_half,
            }
            .post(rti.err_remove_road(), PLAY_SOUND);
        } else {
            CmdBuildLongRoad {
                end_tile,
                start_tile,
                rt,
                axis,
                drd: if state.one_way_button_clicked.get() {
                    DisallowedRoadDirections::DRD_NORTHBOUND
                } else {
                    DisallowedRoadDirections::DRD_NONE
                },
                start_half,
                end_half,
                is_ai: false,
            }
            .post(rti.err_build_road(), PLAY_SOUND);
        }
    }

    /// A waypoint was dragged: build it, or remove what is there.
    fn place_or_remove_waypoint(
        w: WindowRef,
        select_method: ViewportPlaceMethod,
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        if !w.is_widget_lowered(WID_ROT_BUILD_WAYPOINT) {
            return;
        }
        if road_gui().remove_button_clicked.get() {
            CmdRemoveFromRoadWaypoint {
                start: end_tile,
                end: start_tile,
            }
            .post(STR_ERROR_CAN_T_REMOVE_ROAD_WAYPOINT, PLAY_SOUND);
        } else {
            let ta = area_between(start_tile, end_tile);
            let axis = if select_method == ViewportPlaceMethod::VPM_X_LIMITED {
                Axis::AXIS_X
            } else {
                Axis::AXIS_Y
            };
            let adjacent = ctrl_pressed();

            show_select_road_waypoint_if_needed(ta, BuildRoadWaypoint { ta, axis, adjacent });
        }
    }

    /// A station of the kind `rs`, whose button is `widget`, was dragged: build it, or remove what is
    /// there.
    fn place_or_remove_station(
        &self,
        w: WindowRef,
        (widget, rs): (WidgetID, RoadStopType),
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        let class = road_gui().roadstop_gui.class.get().to_underlying().into();
        if !w.is_widget_lowered(widget)
            || !get_if_class_has_new_stops_by_type(class, rs, cur_roadtype())
        {
            return;
        }
        let rti = get_road_type_info(self.roadtype.get());
        if road_gui().remove_button_clicked.get() {
            let ta = area_between(start_tile, end_tile);
            CmdRemoveRoadStop {
                tile: ta.tile,
                width: extent(ta.w),
                height: extent(ta.h),
                stop_type: rs,
                remove_road: ctrl_pressed(),
            }
            .post(rti.err_remove_station()[text_of(rs)], PLAY_SOUND);
        } else {
            let str = rti.err_build_station()[text_of(rs)];
            place_road_stop(
                start_tile,
                end_tile,
                rs,
                ctrl_pressed(),
                cur_roadtype(),
                str,
            );
        }
    }
}

/// `RoadTramToolbarGlobalHotkeys`: handler for global hotkeys of the [`BuildRoadToolbarWindow`].
///
/// `last_build` is the last build road type. Returns `ES_HANDLED` if hotkey was accepted.
fn road_tram_toolbar_global_hotkeys(
    hotkey: i32,
    last_build: RoadType,
    rtt: RoadTramType,
) -> EventState {
    let w = match game_mode() {
        GameMode::GM_NORMAL => show_build_road_toolbar(last_build),

        GameMode::GM_EDITOR => {
            let roadtypes = get_road_types(type_availability(shared()), true);
            if !roadtypes.any(get_mask_for_road_tram_type(rtt)) {
                return EventState::ES_NOT_HANDLED;
            }
            show_build_road_scen_toolbar(last_build)
        }

        _ => None,
    };

    w.map_or(EventState::ES_NOT_HANDLED, |w| w.on_hotkey(hotkey))
}

/// `RoadToolbarGlobalHotkeys`.
extern "C" fn road_toolbar_global_hotkeys(hotkey: i32) -> EventState {
    road_tram_toolbar_global_hotkeys(hotkey, last_built_roadtype(), RoadTramType::RTT_ROAD)
}

/// `TramToolbarGlobalHotkeys`.
extern "C" fn tram_toolbar_global_hotkeys(hotkey: i32) -> EventState {
    road_tram_toolbar_global_hotkeys(hotkey, last_built_tramtype(), RoadTramType::RTT_TRAM)
}

/// `BuildRoadToolbarWindow::road_hotkeys`.
static ROAD_HOTKEYS: HotkeyList = HotkeyList::new(
    "roadtoolbar",
    &[
        Hotkey::new(&[b'1' as u16], "build_x", WID_ROT_ROAD_X),
        Hotkey::new(&[b'2' as u16], "build_y", WID_ROT_ROAD_Y),
        Hotkey::new(&[b'3' as u16], "autoroad", WID_ROT_AUTOROAD),
        Hotkey::new(&[b'4' as u16], "demolish", WID_ROT_DEMOLISH),
        Hotkey::new(&[b'5' as u16], "depot", WID_ROT_DEPOT),
        Hotkey::new(&[b'6' as u16], "bus_station", WID_ROT_BUS_STATION),
        Hotkey::new(&[b'7' as u16], "truck_station", WID_ROT_TRUCK_STATION),
        Hotkey::new(&[b'8' as u16], "oneway", WID_ROT_ONE_WAY),
        Hotkey::new(&[b'9' as u16], "waypoint", WID_ROT_BUILD_WAYPOINT),
        Hotkey::new(&[b'B' as u16], "bridge", WID_ROT_BUILD_BRIDGE),
        Hotkey::new(&[b'T' as u16], "tunnel", WID_ROT_BUILD_TUNNEL),
        Hotkey::new(&[b'R' as u16], "remove", WID_ROT_REMOVE),
        Hotkey::new(&[b'C' as u16], "convert", WID_ROT_CONVERT_ROAD),
    ],
    Some(road_toolbar_global_hotkeys),
);

/// `BuildRoadToolbarWindow::tram_hotkeys`.
static TRAM_HOTKEYS: HotkeyList = HotkeyList::new(
    "tramtoolbar",
    &[
        Hotkey::new(&[b'1' as u16], "build_x", WID_ROT_ROAD_X),
        Hotkey::new(&[b'2' as u16], "build_y", WID_ROT_ROAD_Y),
        Hotkey::new(&[b'3' as u16], "autoroad", WID_ROT_AUTOROAD),
        Hotkey::new(&[b'4' as u16], "demolish", WID_ROT_DEMOLISH),
        Hotkey::new(&[b'5' as u16], "depot", WID_ROT_DEPOT),
        Hotkey::new(&[b'6' as u16], "bus_station", WID_ROT_BUS_STATION),
        Hotkey::new(&[b'7' as u16], "truck_station", WID_ROT_TRUCK_STATION),
        Hotkey::new(&[b'9' as u16], "waypoint", WID_ROT_BUILD_WAYPOINT),
        Hotkey::new(&[b'B' as u16], "bridge", WID_ROT_BUILD_BRIDGE),
        Hotkey::new(&[b'T' as u16], "tunnel", WID_ROT_BUILD_TUNNEL),
        Hotkey::new(&[b'R' as u16], "remove", WID_ROT_REMOVE),
        Hotkey::new(&[b'C' as u16], "convert", WID_ROT_CONVERT_ROAD),
    ],
    Some(tram_toolbar_global_hotkeys),
);

impl WindowHandler for BuildRoadToolbarWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        if game_mode() == GameMode::GM_NORMAL {
            Self::clear_catchment(w);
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

        if !val_param_road_type(shared(), self.roadtype.get()) {
            /* Close toolbar if road type is not available. */
            w.close(0);
            return;
        }

        let rtt = get_road_tram_type(self.roadtype.get());

        let can_build = can_build_vehicle_infrastructure(VehicleType::VEH_ROAD, rtt, shared());
        w.set_widgets_disabled_state(!can_build, &CAN_BUILD_WIDGETS);
        if !can_build {
            Self::close_pickers();
        }

        if game_mode() != GameMode::GM_EDITOR {
            let tooltips = if !can_build {
                /* Show in the tooltip why this button is disabled. */
                [STR_TOOLBAR_DISABLED_NO_VEHICLE_AVAILABLE; 4]
            } else if rtt == RoadTramType::RTT_ROAD {
                [
                    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_VEHICLE_DEPOT,
                    STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_ROAD_TO_WAYPOINT,
                    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_BUS_STATION,
                    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRUCK_LOADING_BAY,
                ]
            } else {
                [
                    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAM_VEHICLE_DEPOT,
                    STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_TRAM_TO_WAYPOINT,
                    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_PASSENGER_TRAM_STATION,
                    STR_ROAD_TOOLBAR_TOOLTIP_BUILD_CARGO_TRAM_STATION,
                ]
            };
            for (widget, tooltip) in CAN_BUILD_WIDGETS.into_iter().zip(tooltips) {
                w.core_widget(widget).set_tool_tip(tooltip);
            }
        }
    }

    fn on_init(&self, w: WindowRef) {
        /* Configure the road toolbar for the roadtype. */
        let rti = get_road_type_info(self.roadtype.get());
        w.core_widget(WID_ROT_ROAD_X).set_sprite(rti.build_x_road());
        w.core_widget(WID_ROT_ROAD_Y).set_sprite(rti.build_y_road());
        w.core_widget(WID_ROT_AUTOROAD).set_sprite(rti.auto_road());
        if game_mode() != GameMode::GM_EDITOR {
            w.core_widget(WID_ROT_DEPOT).set_sprite(rti.build_depot());
        }
        let convert = w.core_widget(WID_ROT_CONVERT_ROAD);
        convert.set_sprite(rti.convert_road());
        let tunnel = w.core_widget(WID_ROT_BUILD_TUNNEL);
        tunnel.set_sprite(rti.build_tunnel());
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_ROT_CAPTION {
            let rti = get_road_type_info(self.roadtype.get());
            if rti.max_speed() > 0 {
                let name = Integer(rti.toolbar_caption().base().into());
                let speed = pack_velocity((rti.max_speed() / 2).into(), VehicleType::VEH_ROAD);
                return get_string(STR_TOOLBAR_RAILTYPE_VELOCITY, [name, Integer(speed)]);
            }
            return get_string(rti.toolbar_caption(), []);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        road_gui().remove_button_clicked.set(false);
        road_gui().one_way_button_clicked.set(false);
        let cursor = get_road_type_info(self.roadtype.get()).cursor();
        let rect = HighLightStyle::HT_RECT;
        let area = rect.with(HighLightStyle::HT_DIAGONAL);
        /* Choose a tool that opens no window. */
        let choose = |cursor, mode| {
            handle_place_push_button(w, widget, cursor, mode);
            self.last_started_action.set(widget);
        };
        match widget {
            WID_ROT_ROAD_X => choose(cursor.road_nwse(), rect),
            WID_ROT_ROAD_Y => choose(cursor.road_swne(), rect),
            WID_ROT_AUTOROAD => choose(cursor.autoroad(), rect),
            WID_ROT_DEMOLISH => choose(ANIMCURSOR_DEMOLISH, area),

            WID_ROT_DEPOT => {
                if handle_place_push_button(w, widget, cursor.depot(), rect) {
                    show_road_depot_picker(w);
                    self.last_started_action.set(widget);
                }
            }

            WID_ROT_BUILD_WAYPOINT => {
                self.last_started_action.set(widget);
                if handle_place_push_button(w, widget, SPR_CURSOR_WAYPOINT, rect) {
                    show_build_road_waypoint_picker(w);
                }
            }

            WID_ROT_BUS_STATION => {
                if handle_place_push_button(w, widget, SPR_CURSOR_BUS_STATION, rect) {
                    show_rv_station_picker(w, RoadStopType::Bus);
                    self.last_started_action.set(widget);
                }
            }

            WID_ROT_TRUCK_STATION => {
                if handle_place_push_button(w, widget, SPR_CURSOR_TRUCK_STATION, rect) {
                    show_rv_station_picker(w, RoadStopType::Truck);
                    self.last_started_action.set(widget);
                }
            }

            WID_ROT_ONE_WAY => {
                if w.is_widget_disabled(WID_ROT_ONE_WAY) {
                    return;
                }
                w.set_dirty();
                w.toggle_widget_lowered_state(WID_ROT_ONE_WAY);
                set_selection_red(false);
            }

            WID_ROT_BUILD_BRIDGE => choose(SPR_CURSOR_BRIDGE, rect),
            WID_ROT_BUILD_TUNNEL => choose(cursor.tunnel(), HighLightStyle::HT_SPECIAL),

            WID_ROT_REMOVE => {
                if w.is_widget_disabled(WID_ROT_REMOVE) {
                    return;
                }

                close_select_station_window();
                toggle_road_button_remove(w);
                snd_click_beep();
            }

            WID_ROT_CONVERT_ROAD => choose(cursor.convert_road(), area),

            _ => not_reached(),
        }
        self.update_option_widget_status(w, widget);
        if ctrl_pressed() {
            road_toolbar_ctrl_changed(w);
        }
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        mark_tile_dirty_by_tile(shared(), tile_virt_xy(THD.pos())); // redraw tile selection
        w.base_on_hotkey(hotkey)
    }

    fn on_place_object(&self, w: WindowRef, _pt: Point, tile: TileIndex) {
        let state = road_gui();
        let remove = w.is_widget_lowered(WID_ROT_REMOVE);
        state.remove_button_clicked.set(remove);
        let one_way = self.is_road() && w.is_widget_lowered(WID_ROT_ONE_WAY);
        state.one_way_button_clicked.set(one_way);
        let fract = tile_fract_coords();
        match self.last_started_action.get() {
            WID_ROT_ROAD_X => {
                state.place_road_dir.set(Axis::AXIS_X);
                state.place_road_start_half_x.set(fract.x >= 8);
                vp_start_place_sizing(
                    tile,
                    ViewportPlaceMethod::VPM_FIX_Y,
                    ViewportDragDropSelectionProcess::DDSP_PLACE_ROAD_X_DIR,
                );
            }

            WID_ROT_ROAD_Y => {
                state.place_road_dir.set(Axis::AXIS_Y);
                state.place_road_start_half_y.set(fract.y >= 8);
                vp_start_place_sizing(
                    tile,
                    ViewportPlaceMethod::VPM_FIX_X,
                    ViewportDragDropSelectionProcess::DDSP_PLACE_ROAD_Y_DIR,
                );
            }

            WID_ROT_AUTOROAD => {
                state.place_road_dir.set(Axis::INVALID_AXIS);
                state.place_road_start_half_x.set(fract.x >= 8);
                state.place_road_start_half_y.set(fract.y >= 8);
                vp_start_place_sizing(
                    tile,
                    ViewportPlaceMethod::VPM_X_OR_Y,
                    ViewportDragDropSelectionProcess::DDSP_PLACE_AUTOROAD,
                );
            }

            WID_ROT_DEMOLISH => place_proc_demolish_area(tile),

            WID_ROT_DEPOT => {
                CmdBuildRoadDepot {
                    tile,
                    rt: cur_roadtype(),
                    dir: state.road_depot_orientation.get(),
                }
                .post(
                    get_road_type_info(self.roadtype.get()).err_depot(),
                    CommandCallback::CcRoadDepot,
                );
            }

            WID_ROT_BUILD_WAYPOINT => place_road_waypoint(tile),

            WID_ROT_BUS_STATION => place_road_station(
                tile,
                ViewportDragDropSelectionProcess::DDSP_BUILD_BUSSTOP,
                ViewportDragDropSelectionProcess::DDSP_REMOVE_BUSSTOP,
            ),

            WID_ROT_TRUCK_STATION => place_road_station(
                tile,
                ViewportDragDropSelectionProcess::DDSP_BUILD_TRUCKSTOP,
                ViewportDragDropSelectionProcess::DDSP_REMOVE_TRUCKSTOP,
            ),

            WID_ROT_BUILD_BRIDGE => self.place_road_bridge(w, tile),

            WID_ROT_BUILD_TUNNEL => {
                road_tunnel(tile).post(
                    STR_ERROR_CAN_T_BUILD_TUNNEL_HERE,
                    CommandCallback::CcBuildRoadTunnel,
                );
            }

            WID_ROT_CONVERT_ROAD => vp_start_place_sizing(
                tile,
                ViewportPlaceMethod::VPM_X_AND_Y,
                ViewportDragDropSelectionProcess::DDSP_CONVERT_ROAD,
            ),

            _ => not_reached(),
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        if game_mode() != GameMode::GM_EDITOR {
            Self::clear_catchment(w);
        }

        w.raise_buttons(false);
        w.disable_widget(WID_ROT_REMOVE);
        w.set_widget_dirty(WID_ROT_REMOVE);

        if self.is_road() {
            w.disable_widget(WID_ROT_ONE_WAY);
            w.set_widget_dirty(WID_ROT_ONE_WAY);
        }

        Self::close_pickers();
        close_select_station_window();
        close_window_by_class(WindowClass::WC_BUILD_BRIDGE, 0);
    }

    fn on_place_drag(
        &self,
        _w: WindowRef,
        select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
    ) {
        /* Here we update the end tile flags
         * of the road placement actions.
         * At first we reset the end halfroad
         * bits and if needed we set them again. */
        let end_half = &road_gui().place_road_end_half;
        match select_proc {
            ViewportDragDropSelectionProcess::DDSP_PLACE_ROAD_X_DIR => end_half.set(pt.x & 8 != 0),

            ViewportDragDropSelectionProcess::DDSP_PLACE_ROAD_Y_DIR => end_half.set(pt.y & 8 != 0),

            ViewportDragDropSelectionProcess::DDSP_PLACE_AUTOROAD => {
                /* For autoroad we need to update the
                 * direction of the road */
                let size = THD.size();
                let fract = tile_fract_coords();
                let towards_x = (fract.x < fract.y && fract.x + fract.y < 16)
                    || (fract.x > fract.y && fract.x + fract.y > 16);
                if size.x > size.y || (size.x == size.y && towards_x) {
                    /* Set dir = X */
                    road_gui().place_road_dir.set(Axis::AXIS_X);
                    end_half.set(pt.x & 8 != 0);
                } else {
                    /* Set dir = Y */
                    road_gui().place_road_dir.set(Axis::AXIS_Y);
                    end_half.set(pt.y & 8 != 0);
                }
            }

            _ => {}
        }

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
        w: WindowRef,
        select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        if pt.x == -1 {
            return;
        }

        match select_proc {
            ViewportDragDropSelectionProcess::DDSP_BUILD_BRIDGE => {
                if !settings_client().gui.persistent_buildingtools.get() {
                    reset_object_to_place();
                }
                show_build_bridge_window(
                    start_tile,
                    end_tile,
                    TransportType::TRANSPORT_ROAD,
                    cur_roadtype().to_underlying(),
                );
            }

            ViewportDragDropSelectionProcess::DDSP_DEMOLISH_AREA => {
                gui_place_proc_drag_xy(select_proc, start_tile, end_tile);
            }

            ViewportDragDropSelectionProcess::DDSP_PLACE_ROAD_X_DIR
            | ViewportDragDropSelectionProcess::DDSP_PLACE_ROAD_Y_DIR
            | ViewportDragDropSelectionProcess::DDSP_PLACE_AUTOROAD => {
                self.place_or_remove_road(start_tile, end_tile);
            }

            ViewportDragDropSelectionProcess::DDSP_BUILD_ROAD_WAYPOINT
            | ViewportDragDropSelectionProcess::DDSP_REMOVE_ROAD_WAYPOINT => {
                Self::place_or_remove_waypoint(w, select_method, start_tile, end_tile);
            }

            ViewportDragDropSelectionProcess::DDSP_BUILD_BUSSTOP
            | ViewportDragDropSelectionProcess::DDSP_REMOVE_BUSSTOP => {
                let tool = (WID_ROT_BUS_STATION, RoadStopType::Bus);
                self.place_or_remove_station(w, tool, start_tile, end_tile);
            }

            ViewportDragDropSelectionProcess::DDSP_BUILD_TRUCKSTOP
            | ViewportDragDropSelectionProcess::DDSP_REMOVE_TRUCKSTOP => {
                let tool = (WID_ROT_TRUCK_STATION, RoadStopType::Truck);
                self.place_or_remove_station(w, tool, start_tile, end_tile);
            }

            ViewportDragDropSelectionProcess::DDSP_CONVERT_ROAD => {
                CmdConvertRoad {
                    tile: end_tile,
                    area_start: start_tile,
                    to_type: cur_roadtype(),
                    diagonal: ctrl_pressed(),
                }
                .post(
                    get_road_type_info(self.roadtype.get()).err_convert_road(),
                    PLAY_SOUND,
                );
            }

            _ => not_reached(),
        }
    }

    fn on_place_presize(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        let auto = DoCommandFlags::from_element(DoCommandFlag::Auto);
        road_tunnel(tile).run(auto, |_, ()| ());
        let end_tile = get_build_tunnel_end_tile();
        let has_end = end_tile != TileIndex::from_base(0);
        vp_set_presize_range(tile, if has_end { end_tile } else { tile });
    }

    fn on_ctrl_state_change(&self, w: WindowRef) -> EventState {
        if road_toolbar_ctrl_changed(w) {
            EventState::ES_HANDLED
        } else {
            EventState::ES_NOT_HANDLED
        }
    }

    fn on_realtime_tick(&self, w: WindowRef, _delta_ms: u32) {
        if game_mode() == GameMode::GM_NORMAL && w.is_widget_lowered(WID_ROT_BUILD_WAYPOINT) {
            check_redraw_road_waypoint_coverage(w);
        }
    }
}

/// The command that builds a tunnel of the toolbar's road type.
fn road_tunnel(start_tile: TileIndex) -> CmdBuildTunnel {
    CmdBuildTunnel {
        start_tile,
        transport_type: TransportType::TRANSPORT_ROAD,
        road_rail_type: cur_roadtype().to_underlying(),
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_ROAD_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_ROT_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ROAD_X),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_X_DIR, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_SECTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ROAD_Y),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_Y_DIR, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_SECTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_AUTOROAD),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_AUTOROAD, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_AUTOROAD),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_DEMOLISH),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_DEPOT),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_DEPOT, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_VEHICLE_DEPOT),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_WAYPOINT),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_WAYPOINT, STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_ROAD_TO_WAYPOINT),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUS_STATION),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_BUS_STATION, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_BUS_STATION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_TRUCK_STATION),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_TRUCK_BAY, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRUCK_LOADING_BAY),

        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_fill(1, 1), end_container(),

        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ONE_WAY),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_ONE_WAY, STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_ONE_WAY_ROAD),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_BRIDGE),
                        set_fill(0, 1), set_toolbar_minimal_size(2), set_sprite_tip(SPR_IMG_BRIDGE, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_BRIDGE),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_TUNNEL),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_TUNNEL, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_TUNNEL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_REMOVE),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_REMOVE, STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_BUILD_REMOVE_FOR_ROAD),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_CONVERT_ROAD),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_CONVERT_ROAD, STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_ROAD),
    end_container(),
];

/// `_build_road_desc`.
pub(crate) static BUILD_ROAD_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "toolbar_road",
    (0, 0),
    WindowClass::WC_BUILD_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_ROAD_WIDGETS,
)
.with_hotkeys(&ROAD_HOTKEYS);

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_TRAMWAY_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_ROT_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ROAD_X),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_TRAMWAY_X_DIR, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_SECTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ROAD_Y),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_TRAMWAY_Y_DIR, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_SECTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_AUTOROAD),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_AUTOTRAM, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_AUTOTRAM),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_DEMOLISH),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_DEPOT),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_DEPOT, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAM_VEHICLE_DEPOT),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_WAYPOINT),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_WAYPOINT, STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_TRAM_TO_WAYPOINT),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUS_STATION),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_BUS_STATION, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_PASSENGER_TRAM_STATION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_TRUCK_STATION),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_TRUCK_BAY, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_CARGO_TRAM_STATION),

        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_fill(1, 1), end_container(),

        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_BRIDGE),
                        set_fill(0, 1), set_toolbar_minimal_size(2), set_sprite_tip(SPR_IMG_BRIDGE, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_BRIDGE),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_TUNNEL),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_TUNNEL, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_TUNNEL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_REMOVE),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_REMOVE, STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_BUILD_REMOVE_FOR_TRAMWAYS),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_CONVERT_ROAD),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_CONVERT_ROAD, STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_TRAM),
    end_container(),
];

/// `_build_tramway_desc`.
pub(crate) static BUILD_TRAMWAY_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "toolbar_tramway",
    (0, 0),
    WindowClass::WC_BUILD_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_TRAMWAY_WIDGETS,
)
.with_hotkeys(&TRAM_HOTKEYS);

/// `ShowBuildRoadToolbar`: open the build road toolbar window.
///
/// If the terraform toolbar is linked to the toolbar, that window is also opened. Returns the newly
/// opened road toolbar, or none if the toolbar could not be opened.
pub(crate) fn show_build_road_toolbar(roadtype: RoadType) -> Option<WindowRef> {
    if !CompanyRef::is_valid_id(local_company(shared())) {
        return None;
    }
    if !val_param_road_type(shared(), roadtype) {
        return None;
    }

    close_window_by_class(WindowClass::WC_BUILD_TOOLBAR, 0);
    set_cur_roadtype(roadtype);

    let desc = if road_type_is_road(roadtype) {
        &BUILD_ROAD_DESC
    } else {
        &BUILD_TRAMWAY_DESC
    };
    open_toolbar(desc)
}

/// `AllocateWindowDescFront<BuildRoadToolbarWindow>(desc, TRANSPORT_ROAD)`.
fn open_toolbar(desc: &'static RustWindowDesc) -> Option<WindowRef> {
    allocate_window_desc_front(desc, ROAD_WINDOW, |number| {
        BuildRoadToolbarWindow::open(desc, number)
    })
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_ROAD_SCEN_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_ROT_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ROAD_X),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_X_DIR, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_SECTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ROAD_Y),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_Y_DIR, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_SECTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_AUTOROAD),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_AUTOROAD, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_AUTOROAD),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_DEMOLISH),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),

        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_fill(1, 1), end_container(),

        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ONE_WAY),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_ONE_WAY, STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_ONE_WAY_ROAD),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_BRIDGE),
                        set_fill(0, 1), set_toolbar_minimal_size(2), set_sprite_tip(SPR_IMG_BRIDGE, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_BRIDGE),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_TUNNEL),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_TUNNEL, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_ROAD_TUNNEL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_REMOVE),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_REMOVE, STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_BUILD_REMOVE_FOR_ROAD),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_CONVERT_ROAD),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_CONVERT_ROAD, STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_ROAD),
    end_container(),
];

/// `_build_road_scen_desc`.
pub(crate) static BUILD_ROAD_SCEN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "toolbar_road_scen",
    (0, 0),
    WindowClass::WC_SCEN_BUILD_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_ROAD_SCEN_WIDGETS,
)
.with_hotkeys(&ROAD_HOTKEYS);

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_TRAMWAY_SCEN_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_ROT_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ROAD_X),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_TRAMWAY_X_DIR, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_SECTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_ROAD_Y),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_TRAMWAY_Y_DIR, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_SECTION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_AUTOROAD),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_AUTOTRAM, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_AUTOTRAM),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_DEMOLISH),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),

        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_fill(1, 1), end_container(),

        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_BRIDGE),
                        set_fill(0, 1), set_toolbar_minimal_size(2), set_sprite_tip(SPR_IMG_BRIDGE, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_BRIDGE),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_BUILD_TUNNEL),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_ROAD_TUNNEL, STR_ROAD_TOOLBAR_TOOLTIP_BUILD_TRAMWAY_TUNNEL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_REMOVE),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_REMOVE, STR_ROAD_TOOLBAR_TOOLTIP_TOGGLE_BUILD_REMOVE_FOR_TRAMWAYS),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_ROT_CONVERT_ROAD),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_CONVERT_ROAD, STR_ROAD_TOOLBAR_TOOLTIP_CONVERT_TRAM),
    end_container(),
];

/// `_build_tramway_scen_desc`.
pub(crate) static BUILD_TRAMWAY_SCEN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "toolbar_tram_scen",
    (0, 0),
    WindowClass::WC_SCEN_BUILD_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_TRAMWAY_SCEN_WIDGETS,
)
.with_hotkeys(&TRAM_HOTKEYS);

/// `ShowBuildRoadScenToolbar`: show the road building toolbar in the scenario editor. Returns the
/// just opened toolbar, or none if the toolbar was already open.
pub(crate) fn show_build_road_scen_toolbar(roadtype: RoadType) -> Option<WindowRef> {
    let cls = WindowClass::WC_SCEN_BUILD_TOOLBAR;
    close_window_by_id(cls, ROAD_WINDOW, true, 0);
    set_cur_roadtype(roadtype);

    let desc = if road_type_is_road(roadtype) {
        &BUILD_ROAD_SCEN_DESC
    } else {
        &BUILD_TRAMWAY_SCEN_DESC
    };
    open_toolbar(desc)
}

/// The size of a button with a picture of this size.
fn preview_size(width: i32, height: i32) -> Dimension {
    let fullbevel = widget_dimensions().fullbevel;
    Dimension {
        width: scale_gui_trad(width)
            .cast_unsigned()
            .wrapping_add(fullbevel.horizontal()),
        height: scale_gui_trad(height)
            .cast_unsigned()
            .wrapping_add(fullbevel.vertical()),
    }
}

/// The button of the selected direction of a depot.
fn selected_depot_widget() -> WidgetID {
    let orientation = road_gui().road_depot_orientation.get();
    WID_BROD_DEPOT_NE + WidgetID::from(orientation.to_underlying())
}

/// The direction of a depot on a button.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the four buttons are in the order of the directions"
)]
const fn depot_direction_of_widget(widget: WidgetID) -> DiagDirection {
    DiagDirection::from_underlying((widget - WID_BROD_DEPOT_NE) as u8)
}

/// Whether a widget is the button of a depot.
#[expect(
    clippy::cast_sign_loss,
    reason = "IsInsideMM takes the int widgets as size_t"
)]
const fn is_depot_widget(widget: WidgetID) -> bool {
    is_inside_mm(
        widget as usize,
        WID_BROD_DEPOT_NE as usize,
        WID_BROD_DEPOT_NW as usize + 1,
    )
}

/// `BuildRoadDepotWindow`.
struct BuildRoadDepotWindow;

impl BuildRoadDepotWindow {
    /// The constructor.
    fn open(parent: WindowRef) -> WindowRef {
        new_window(
            &BUILD_ROAD_DEPOT_DESC,
            |_| Self,
            |_, w| {
                w.set_parent(parent);
                w.create_nested_tree();

                w.lower_widget(selected_depot_widget());
                if road_type_is_tram(cur_roadtype()) {
                    w.core_widget(WID_BROD_CAPTION)
                        .set_string(STR_BUILD_DEPOT_TRAM_ORIENTATION_CAPTION);
                    for i in WID_BROD_DEPOT_NE..=WID_BROD_DEPOT_NW {
                        w.core_widget(i)
                            .set_tool_tip(STR_BUILD_DEPOT_TRAM_ORIENTATION_SELECT_TOOLTIP);
                    }
                }

                w.finish_init_nested(ROAD_WINDOW);
            },
        )
    }
}

impl WindowHandler for BuildRoadDepotWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        picker_window_base_close(w);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if !is_depot_widget(widget) {
            return;
        }

        size.size = preview_size(64, 48);
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        if !is_depot_widget(widget) {
            return;
        }

        let ir = r.shrink(widget_dimensions().bevel);
        draw_clipped_to(ir, || {
            let x = (ir.width() - scale_sprite_trad(64)) / 2 + scale_sprite_trad(31);
            let y = i32::midpoint(ir.height(), scale_sprite_trad(48)) - scale_sprite_trad(31);
            draw_road_depot_sprite(x, y, depot_direction_of_widget(widget), cur_roadtype());
        });
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if is_depot_widget(widget) {
            w.set_widget_lowered_state(selected_depot_widget(), false);
            let direction = depot_direction_of_widget(widget);
            road_gui().road_depot_orientation.set(direction);
            w.lower_widget(selected_depot_widget());
            snd_click_beep();
            w.set_dirty();
        }
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_ROAD_DEPOT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_BROD_CAPTION), set_string_tip(STR_BUILD_DEPOT_ROAD_ORIENTATION_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
        ncontainer(WidgetType::NWID_HORIZONTAL_LTR), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 1), set_padding_rect(WidgetDimensions::UNSCALED.picker),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BROD_DEPOT_NW), set_fill(0, 0), set_tool_tip(STR_BUILD_DEPOT_ROAD_ORIENTATION_SELECT_TOOLTIP),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BROD_DEPOT_SW), set_fill(0, 0), set_tool_tip(STR_BUILD_DEPOT_ROAD_ORIENTATION_SELECT_TOOLTIP),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BROD_DEPOT_NE), set_fill(0, 0), set_tool_tip(STR_BUILD_DEPOT_ROAD_ORIENTATION_SELECT_TOOLTIP),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BROD_DEPOT_SE), set_fill(0, 0), set_tool_tip(STR_BUILD_DEPOT_ROAD_ORIENTATION_SELECT_TOOLTIP),
            end_container(),
        end_container(),
    end_container(),
];

/// `_build_road_depot_desc`.
pub(crate) static BUILD_ROAD_DEPOT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_BUILD_DEPOT,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_ROAD_DEPOT_WIDGETS,
);

/// `ShowRoadDepotPicker`.
fn show_road_depot_picker(parent: WindowRef) {
    BuildRoadDepotWindow::open(parent);
}

/// The badges of a spec, or none.
fn badges_of(spec: Option<RoadStopSpecRef>) -> BadgeSpan {
    spec.map_or(BadgeSpan::EMPTY, RoadStopSpecRef::badges)
}

/// `RoadStopPickerCallbacks`, which the original has once for each kind of road stop.
struct RoadStopPickerCallbacks(RoadStopType);

/// `_bus_callback_instance`.
static BUS_CALLBACK_INSTANCE: RoadStopPickerCallbacks = RoadStopPickerCallbacks(RoadStopType::Bus);
/// `_truck_callback_instance`.
static TRUCK_CALLBACK_INSTANCE: RoadStopPickerCallbacks =
    RoadStopPickerCallbacks(RoadStopType::Truck);

impl RoadStopPickerCallbacks {
    /// `IsClassChoice`.
    fn is_class_choice(&self, cls_id: i32) -> bool {
        !is_road_stop_class_for_waypoints(cls_id)
            && get_if_class_has_new_stops_by_type(cls_id, self.0, cur_roadtype())
    }

    /// The spec of a type, and whether a station of this kind could ever have it.
    fn spec(&self, cls_id: i32, id: i32) -> (Option<RoadStopSpecRef>, bool) {
        let spec = RoadStopSpecRef::of_class(cls_id, id);
        let ever = is_road_stop_ever_available(spec, station_type_of(self.0), cur_roadtype());
        (spec, ever)
    }
}

impl PickerCallbacks for RoadStopPickerCallbacks {
    fn picker(&self) -> &'static Picker {
        if self.0 == RoadStopType::Bus {
            &BUS_PICKER
        } else {
            &TRUCK_PICKER
        }
    }

    fn get_feature(&self) -> GrfSpecFeature {
        GrfSpecFeature::GSF_ROADSTOPS
    }

    fn get_class_tooltip(&self) -> StringID {
        if self.0 == RoadStopType::Bus {
            STR_PICKER_ROADSTOP_BUS_CLASS_TOOLTIP
        } else {
            STR_PICKER_ROADSTOP_TRUCK_CLASS_TOOLTIP
        }
    }
    fn get_type_tooltip(&self) -> StringID {
        if self.0 == RoadStopType::Bus {
            STR_PICKER_ROADSTOP_BUS_TYPE_TOOLTIP
        } else {
            STR_PICKER_ROADSTOP_TRUCK_TYPE_TOOLTIP
        }
    }

    fn is_active(&self) -> bool {
        (0..self.get_class_count()).any(|cls_id| {
            !is_road_stop_class_for_waypoints(cls_id)
                && RoadStopSpecRef::iterate_class(cls_id)
                    .any(|spec| is_for_stop_type(spec.stop_type(), self.0))
        })
    }

    fn has_class_choice(&self) -> bool {
        // The original counts these classes and takes the number as a bool, so that one is enough.
        (0..self.get_class_count()).any(|cls_id| self.is_class_choice(cls_id))
    }
    fn get_class_count(&self) -> i32 {
        (ROADSTOP_CLASS_ITEMS.get_class_count)()
    }

    fn get_selected_class(&self) -> i32 {
        road_gui().roadstop_gui.class.get().to_underlying().into()
    }
    fn set_selected_class(&self, id: i32) {
        road_gui().roadstop_gui.set_class(id);
    }

    fn get_class_name(&self, id: i32) -> StringID {
        if self.is_class_choice(id) {
            road_stop_class_name(id)
        } else {
            StringID::INVALID_STRING_ID
        }
    }

    fn get_selected_type(&self) -> i32 {
        road_gui().roadstop_gui.r#type.get().into()
    }
    fn set_selected_type(&self, id: i32) {
        road_gui().roadstop_gui.set_type(id);
    }

    fn get_type_count(&self, cls_id: i32) -> i32 {
        (ROADSTOP_CLASS_ITEMS.get_type_count)(cls_id)
    }
    fn get_picker_item(&self, cls_id: i32, id: i32) -> PickerItem {
        (ROADSTOP_CLASS_ITEMS.get_picker_item)(cls_id, id)
    }

    fn get_type_name(&self, cls_id: i32, id: i32) -> StringID {
        match self.spec(cls_id, id) {
            (_, false) => StringID::INVALID_STRING_ID,
            (None, true) => STR_STATION_CLASS_DFLT_ROADSTOP,
            (Some(spec), true) => spec.name(),
        }
    }

    fn get_type_badges(&self, cls_id: i32, id: i32) -> BadgeSpan {
        let (spec, ever_available) = self.spec(cls_id, id);
        badges_of(spec.filter(|_| ever_available))
    }

    fn is_type_available(&self, cls_id: i32, id: i32) -> bool {
        let spec = RoadStopSpecRef::of_class(cls_id, id);
        is_road_stop_available(spec, station_type_of(self.0), cur_roadtype())
    }

    fn draw_type(&self, x: i32, y: i32, cls_id: i32, id: i32) {
        let spec = RoadStopSpecRef::of_class(cls_id, id);
        let mut orientation = road_gui().roadstop_orientation.get();
        if orientation < DRIVE_THROUGH && is_drive_through_only(spec) {
            orientation = DRIVE_THROUGH;
        }
        draw_road_stop(x, y, spec, station_type_of(self.0), orientation);
    }

    fn used_items(&self) -> PickerItems {
        used_road_stop_items(self.0)
    }

    fn update_saved_items(&self, src: &PickerItems) -> PickerItems {
        (ROADSTOP_CLASS_ITEMS.update_saved_items)(src)
    }
}

/// Draw a type of road stop of the toolbar's road type, or that of the original.
fn draw_road_stop(x: i32, y: i32, spec: Option<RoadStopSpecRef>, st: StationType, view: u8) {
    if let Some(spec) = spec {
        draw_road_stop_tile(x, y, cur_roadtype(), spec, st, view);
    } else {
        let railtype = RailType::INVALID_RAILTYPE;
        station_picker_draw_sprite(x, y, st, railtype, cur_roadtype(), view);
    }
}

/// `spec != nullptr && spec->flags.Test(RoadStopSpecFlag::DriveThroughOnly)`.
fn is_drive_through_only(spec: Option<RoadStopSpecRef>) -> bool {
    spec.is_some_and(|spec| spec.flags().test(RoadStopSpecFlag::DriveThroughOnly))
}

/// The button of the selected orientation of a road stop.
fn selected_orientation_widget() -> WidgetID {
    WID_BROS_STATION_NE + WidgetID::from(road_gui().roadstop_orientation.get())
}

/// The orientation on a button.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the six buttons are in the order of the orientations"
)]
const fn orientation_of_widget(widget: WidgetID) -> u8 {
    (widget - WID_BROS_STATION_NE) as u8
}

/// The button for whether to show the coverage, as it is set.
fn coverage_widget() -> WidgetID {
    let show = settings_client().gui.station_show_coverage.get();
    WID_BROS_LT_OFF + WidgetID::from(show)
}

/// `BuildRoadStationWindow`.
struct BuildRoadStationWindow {
    picker: PickerWindow,
    _timers: PickerTimers<Self>,
    /// Height of the coverage texts.
    coverage_height: Cell<u32>,
}

impl HasPicker for BuildRoadStationWindow {
    fn picker(&self) -> &PickerWindow {
        &self.picker
    }
}

impl BuildRoadStationWindow {
    /// `CheckOrientationValid`.
    fn check_orientation_valid(w: WindowRef) {
        let drive_through_only = is_drive_through_only(road_gui().roadstop_gui.spec());

        /* Raise and lower to ensure the correct widget is lowered after changing displayed orientation plane. */
        if road_type_is_road(cur_roadtype()) {
            w.set_widget_lowered_state(selected_orientation_widget(), false);
            w.set_displayed_plane(
                WID_BROS_AVAILABLE_ORIENTATIONS,
                i32::from(drive_through_only),
            );
            w.lower_widget(selected_orientation_widget());
        }

        if road_gui().roadstop_orientation.get() >= DRIVE_THROUGH {
            return;
        }

        if drive_through_only {
            w.set_widget_lowered_state(selected_orientation_widget(), false);
            road_gui().roadstop_orientation.set(DRIVE_THROUGH);
            w.lower_widget(selected_orientation_widget());
            w.set_dirty();
            close_select_station_window();
        }
    }

    /// The constructor.
    fn open(desc: &'static RustWindowDesc, parent: WindowRef, rs: RoadStopType) -> WindowRef {
        let callbacks = if rs == RoadStopType::Bus {
            &BUS_CALLBACK_INSTANCE
        } else {
            &TRUCK_CALLBACK_INSTANCE
        };
        new_window(
            desc,
            |w| Self {
                picker: PickerWindow::new(callbacks),
                _timers: PickerTimers::new(w),
                coverage_height: Cell::new(
                    (2 * get_height(FontSize::FS_NORMAL) + widget_dimensions().vsep_normal)
                        .cast_unsigned(),
                ),
            },
            |this, w| {
                w.set_parent(parent);

                /* Trams don't have non-drivethrough stations */
                let is_tram = road_type_is_tram(cur_roadtype());
                let orientation = &road_gui().roadstop_orientation;
                if is_tram && orientation.get() < DRIVE_THROUGH {
                    orientation.set(DRIVE_THROUGH);
                }
                this.picker.construct_window::<Self>(w, ROAD_WINDOW);

                let rti = get_road_type_info(cur_roadtype());
                w.core_widget(WID_BROS_CAPTION)
                    .set_string(rti.picker_title()[text_of(rs)]);

                let first = if is_tram {
                    WID_BROS_STATION_X
                } else {
                    WID_BROS_STATION_NE
                };
                for i in first..WID_BROS_LT_OFF {
                    w.core_widget(i)
                        .set_tool_tip(rti.picker_tooltip()[text_of(rs)]);
                }

                w.lower_widget(selected_orientation_widget());
                w.lower_widget(coverage_widget());

                w.set_window_class(if rs == RoadStopType::Bus {
                    WindowClass::WC_BUS_STATION
                } else {
                    WindowClass::WC_TRUCK_STATION
                });
            },
        )
    }

    /// `GetRoadStationTypeByWindowClass`: simply to have a easier way to get the `StationType` for
    /// bus, truck and trams from the `WindowClass`.
    fn get_road_station_type_by_window_class(window_class: WindowClass) -> StationType {
        match window_class {
            WindowClass::WC_BUS_STATION => StationType::Bus,
            WindowClass::WC_TRUCK_STATION => StationType::Truck,
            _ => not_reached(),
        }
    }

    /// 'Accepts' and 'Supplies' texts.
    fn draw_texts(&self, w: WindowRef, rad: i32) {
        let sct = if w.window_class() == WindowClass::WC_BUS_STATION {
            StationCoverageType::SCT_PASSENGERS_ONLY
        } else {
            StationCoverageType::SCT_NON_PASSENGERS_ONLY
        };
        let texts = w.widget(WID_BROS_ACCEPTANCE);
        let mut r = texts
            .expect("the window has the box of texts")
            .get_current_rect();
        let bottom = r.bottom;
        r.bottom = i32::MAX; // Allow overflow as we want to know the required height.
        if let Some(spec) = road_gui().roadstop_gui.spec() {
            r.top = draw_badge_name_list(r, spec.badges());
        }
        r.top =
            draw_station_coverage_area_text(r, sct, rad, false) + widget_dimensions().vsep_normal;
        r.top = draw_station_coverage_area_text(r, sct, rad, true);
        /* Resize background if the window is too small.
         * Never make the window smaller to avoid oscillating if the size change affects the acceptance.
         * (This is the case, if making the window bigger moves the mouse into the window.) */
        if r.top > bottom {
            let height = self.coverage_height.get();
            self.coverage_height
                .set(height.wrapping_add_signed(r.top - bottom));
            w.re_init(0, 0, false);
        }
    }
}

/// `BuildRoadStationWindow::road_hotkeys`.
static ROAD_STATION_HOTKEYS: HotkeyList = HotkeyList::new(
    "buildroadstop",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        PCWHK_FOCUS_FILTER_BOX,
    )],
    None,
);

/// `BuildRoadStationWindow::tram_hotkeys`.
static TRAM_STATION_HOTKEYS: HotkeyList = HotkeyList::new(
    "buildtramstop",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        PCWHK_FOCUS_FILTER_BOX,
    )],
    None,
);

impl WindowHandler for BuildRoadStationWindow {
    fn on_init(&self, w: WindowRef) {
        self.picker.on_init(w);
    }

    fn close(&self, w: WindowRef, _data: i32) {
        close_select_station_window();
        self.picker.close(w, 0);
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        self.picker.on_invalidate_data(w, data, gui_scope);

        if gui_scope {
            Self::check_orientation_valid(w);
        }
    }

    fn on_paint(&self, w: WindowRef) {
        w.draw_widgets();

        let rad = if !settings_game().station.modified_catchment.get() {
            CA_UNMODIFIED
        } else if w.window_class() == WindowClass::WC_BUS_STATION {
            CA_BUS
        } else {
            CA_TRUCK
        }
        .cast_signed();
        if settings_client().gui.station_show_coverage.get() {
            let offs = Point { x: -rad, y: -rad };
            let size = Point {
                x: 2 * rad,
                y: 2 * rad,
            };
            set_tile_select_big_size(offs, size);
        } else {
            set_tile_select_size(1, 1);
        }

        if w.is_shaded() {
            return;
        }

        self.draw_texts(w, rad);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_BROS_STATION_NE..=WID_BROS_STATION_Y => {
                size.size = preview_size(PREVIEW_WIDTH, PREVIEW_HEIGHT);
            }

            WID_BROS_ACCEPTANCE => size.size.height = self.coverage_height.get(),

            _ => self.picker.update_widget_size(widget, size),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if !(WID_BROS_STATION_NE..=WID_BROS_STATION_Y).contains(&widget) {
            return self.picker.draw_widget(w, r, widget);
        }
        let st = Self::get_road_station_type_by_window_class(w.window_class());
        let ir = r.shrink(widget_dimensions().bevel);
        draw_clipped_to(ir, || {
            let x = (ir.width() - scale_sprite_trad(PREVIEW_WIDTH)) / 2
                + scale_sprite_trad(PREVIEW_LEFT);
            let y = i32::midpoint(ir.height(), scale_sprite_trad(PREVIEW_HEIGHT))
                - scale_sprite_trad(PREVIEW_BOTTOM);
            let spec = road_gui().roadstop_gui.spec();
            draw_road_stop(x, y, spec, st, orientation_of_widget(widget));
        });
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        self.picker.get_widget_string(widget, stringid)
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, click_result: i32) {
        self.picker
            .on_dropdown_select(w, widget, index, click_result);
    }

    fn on_resize(&self, w: WindowRef) {
        self.picker.on_resize(w);
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        self.picker.on_hotkey(w, hotkey)
    }

    fn on_editbox_changed(&self, w: WindowRef, widget: WidgetID) {
        self.picker.on_editbox_changed(w, widget);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        match widget {
            WID_BROS_STATION_NE..=WID_BROS_STATION_Y => {
                if widget < WID_BROS_STATION_X
                    && is_drive_through_only(road_gui().roadstop_gui.spec())
                {
                    return;
                }
                w.set_widget_lowered_state(selected_orientation_widget(), false);
                let orientation = orientation_of_widget(widget);
                road_gui().roadstop_orientation.set(orientation);
                w.lower_widget(selected_orientation_widget());
                snd_click_beep();
                w.set_dirty();
                close_select_station_window();
            }

            WID_BROS_LT_OFF | WID_BROS_LT_ON => {
                w.set_widget_lowered_state(coverage_widget(), false);
                let show = widget != WID_BROS_LT_OFF;
                settings_client().gui.station_show_coverage.set(show);
                w.lower_widget(coverage_widget());
                snd_click_beep();
                w.set_dirty();
                set_viewport_catchment_station(None, true);
            }

            _ => self.picker.on_click(w, pt, widget),
        }
    }

    fn on_realtime_tick(&self, w: WindowRef, _delta_ms: u32) {
        check_redraw_station_coverage(w);
    }
}

/// A distance of `WidgetDimensions::unscaled`, as `SetPIP` takes it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the distance to uint8_t"
)]
const fn pip(distance: i32) -> u8 {
    distance as u8
}

/// Widget definition of the build road station window.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_ROAD_STATION_PICKER_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_BROS_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_function(|| Some(make_picker_class_widgets())),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_picker), 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
                    nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_BROS_AVAILABLE_ORIENTATIONS),
                        /* 6-orientation plane. */
                        ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 1),
                                ncontainer(WidgetType::NWID_HORIZONTAL_LTR), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_NW), set_fill(0, 0), end_container(),
                                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_NE), set_fill(0, 0), end_container(),
                                end_container(),
                                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_X), set_fill(0, 0), end_container(),
                            end_container(),
                            ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 1),
                                ncontainer(WidgetType::NWID_HORIZONTAL_LTR), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0),
                                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_SW), set_fill(0, 0), end_container(),
                                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_SE), set_fill(0, 0), end_container(),
                                end_container(),
                                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_Y), set_fill(0, 0), end_container(),
                            end_container(),
                        end_container(),
                        /* 2-orientation plane. */
                        ncontainer(WidgetType::NWID_VERTICAL), set_pip_ratio(0, 0, 1),
                            ncontainer(WidgetType::NWID_HORIZONTAL_LTR), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 1),
                                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_X), set_fill(0, 0), end_container(),
                                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_Y), set_fill(0, 0), end_container(),
                            end_container(),
                        end_container(),
                    end_container(),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_STATION_BUILD_COVERAGE_AREA_TITLE, STR_NULL), set_fill(1, 0),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BROS_LT_OFF), set_minimal_size(60, 12),
                                set_string_tip(STR_STATION_BUILD_COVERAGE_OFF, STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BROS_LT_ON), set_minimal_size(60, 12),
                                set_string_tip(STR_STATION_BUILD_COVERAGE_ON, STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP),
                    end_container(),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_BROS_ACCEPTANCE), set_fill(1, 1), set_resize(1, 0), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
                end_container(),
            end_container(),
        end_container(),
        nwidget_function(|| Some(make_picker_type_widgets())),
    end_container(),
];

/// `_road_station_picker_desc`.
pub(crate) static ROAD_STATION_PICKER_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_station_road",
    (0, 0),
    WindowClass::WC_BUS_STATION,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_ROAD_STATION_PICKER_WIDGETS,
)
.with_hotkeys(&ROAD_STATION_HOTKEYS);

/// Widget definition of the build tram station window.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TRAM_STATION_PICKER_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_BROS_CAPTION),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_function(|| Some(make_picker_class_widgets())),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_picker), 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
                    ncontainer(WidgetType::NWID_HORIZONTAL_LTR), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_X), set_fill(0, 0), end_container(),
                        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BROS_STATION_Y), set_fill(0, 0), end_container(),
                    end_container(),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_STATION_BUILD_COVERAGE_AREA_TITLE, STR_NULL), set_fill(1, 0),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BROS_LT_OFF), set_minimal_size(60, 12),
                                set_string_tip(STR_STATION_BUILD_COVERAGE_OFF, STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BROS_LT_ON), set_minimal_size(60, 12),
                                set_string_tip(STR_STATION_BUILD_COVERAGE_ON, STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP),
                    end_container(),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_BROS_ACCEPTANCE), set_fill(1, 1), set_resize(1, 0), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
                end_container(),
            end_container(),
        end_container(),
        nwidget_function(|| Some(make_picker_type_widgets())),
    end_container(),
];

/// `_tram_station_picker_desc`.
pub(crate) static TRAM_STATION_PICKER_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_station_tram",
    (0, 0),
    WindowClass::WC_BUS_STATION,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_TRAM_STATION_PICKER_WIDGETS,
)
.with_hotkeys(&TRAM_STATION_HOTKEYS);

/// `ShowRVStationPicker`.
fn show_rv_station_picker(parent: WindowRef, rs: RoadStopType) {
    let desc = if road_type_is_road(cur_roadtype()) {
        &ROAD_STATION_PICKER_DESC
    } else {
        &TRAM_STATION_PICKER_DESC
    };
    BuildRoadStationWindow::open(desc, parent, rs);
}

/// `RoadWaypointPickerCallbacks`.
struct RoadWaypointPickerCallbacks;

impl PickerCallbacks for RoadWaypointPickerCallbacks {
    fn picker(&self) -> &'static Picker {
        &ROAD_WAYPOINT_PICKER
    }

    fn close(&self, _data: i32) {
        reset_object_to_place();
    }

    fn get_feature(&self) -> GrfSpecFeature {
        GrfSpecFeature::GSF_ROADSTOPS
    }

    fn get_class_tooltip(&self) -> StringID {
        STR_PICKER_WAYPOINT_CLASS_TOOLTIP
    }
    fn get_type_tooltip(&self) -> StringID {
        STR_PICKER_WAYPOINT_TYPE_TOOLTIP
    }

    fn is_active(&self) -> bool {
        (0..self.get_class_count()).any(|cls_id| {
            is_road_stop_class_for_waypoints(cls_id)
                && RoadStopSpecRef::iterate_class(cls_id).next().is_some()
        })
    }

    fn has_class_choice(&self) -> bool {
        let classes = 0..self.get_class_count();
        classes
            .filter(|&cls_id| is_road_stop_class_for_waypoints(cls_id))
            .count()
            > 1
    }
    fn get_class_count(&self) -> i32 {
        (ROADSTOP_CLASS_ITEMS.get_class_count)()
    }

    fn get_selected_class(&self) -> i32 {
        road_gui().waypoint_gui.class.get().to_underlying().into()
    }
    fn set_selected_class(&self, id: i32) {
        road_gui().waypoint_gui.set_class(id);
    }

    fn get_class_name(&self, id: i32) -> StringID {
        if is_road_stop_class_for_waypoints(id) {
            road_stop_class_name(id)
        } else {
            StringID::INVALID_STRING_ID
        }
    }

    fn get_selected_type(&self) -> i32 {
        road_gui().waypoint_gui.r#type.get().into()
    }
    fn set_selected_type(&self, id: i32) {
        road_gui().waypoint_gui.set_type(id);
    }

    fn get_type_count(&self, cls_id: i32) -> i32 {
        (ROADSTOP_CLASS_ITEMS.get_type_count)(cls_id)
    }
    fn get_picker_item(&self, cls_id: i32, id: i32) -> PickerItem {
        (ROADSTOP_CLASS_ITEMS.get_picker_item)(cls_id, id)
    }

    fn get_type_name(&self, cls_id: i32, id: i32) -> StringID {
        RoadStopSpecRef::of_class(cls_id, id)
            .map_or(STR_STATION_CLASS_WAYP_WAYPOINT, RoadStopSpecRef::name)
    }

    fn get_type_badges(&self, cls_id: i32, id: i32) -> BadgeSpan {
        badges_of(RoadStopSpecRef::of_class(cls_id, id))
    }

    fn is_type_available(&self, cls_id: i32, id: i32) -> bool {
        let spec = RoadStopSpecRef::of_class(cls_id, id);
        is_road_stop_available(spec, StationType::RoadWaypoint, cur_roadtype())
    }

    fn draw_type(&self, x: i32, y: i32, cls_id: i32, id: i32) {
        let spec = RoadStopSpecRef::of_class(cls_id, id);
        // `RSV_DRIVE_THROUGH_X`.
        draw_road_stop(x, y, spec, StationType::RoadWaypoint, DRIVE_THROUGH);
    }

    fn used_items(&self) -> PickerItems {
        used_road_waypoint_items()
    }

    fn update_saved_items(&self, src: &PickerItems) -> PickerItems {
        (ROADSTOP_CLASS_ITEMS.update_saved_items)(src)
    }
}

/// `BuildRoadWaypointWindow`.
struct BuildRoadWaypointWindow {
    picker: PickerWindow,
    _timers: PickerTimers<Self>,
}

impl HasPicker for BuildRoadWaypointWindow {
    fn picker(&self) -> &PickerWindow {
        &self.picker
    }
}

impl BuildRoadWaypointWindow {
    /// The constructor.
    fn open(parent: WindowRef) -> WindowRef {
        new_window(
            &BUILD_ROAD_WAYPOINT_DESC,
            |w| Self {
                picker: PickerWindow::new(&RoadWaypointPickerCallbacks),
                _timers: PickerTimers::new(w),
            },
            |this, w| {
                w.set_parent(parent);
                this.picker.construct_window::<Self>(w, ROAD_WINDOW);
            },
        )
    }
}

/// `BuildRoadWaypointWindow::hotkeys`.
static BUILD_ROAD_WAYPOINT_HOTKEYS: HotkeyList = HotkeyList::new(
    "buildroadwaypoint",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        PCWHK_FOCUS_FILTER_BOX,
    )],
    None,
);

impl WindowHandler for BuildRoadWaypointWindow {
    fn on_init(&self, w: WindowRef) {
        self.picker.on_init(w);
    }

    fn close(&self, w: WindowRef, data: i32) {
        self.picker.close(w, data);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        self.picker.update_widget_size(widget, size);
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        self.picker.get_widget_string(widget, stringid)
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        self.picker.draw_widget(w, r, widget);
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, click_result: i32) {
        self.picker
            .on_dropdown_select(w, widget, index, click_result);
    }

    fn on_resize(&self, w: WindowRef) {
        self.picker.on_resize(w);
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        self.picker.on_hotkey(w, hotkey)
    }

    fn on_editbox_changed(&self, w: WindowRef, widget: WidgetID) {
        self.picker.on_editbox_changed(w, widget);
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        self.picker.on_invalidate_data(w, data, gui_scope);
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        self.picker.on_click(w, pt, widget);
    }
}

/// Nested widget definition for the build `NewGRF` road waypoint window.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_ROAD_WAYPOINT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_WAYPOINT_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_function(|| Some(make_picker_class_widgets())),
        nwidget_function(|| Some(make_picker_type_widgets())),
    end_container(),
];

/// `_build_road_waypoint_desc`.
pub(crate) static BUILD_ROAD_WAYPOINT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_road_waypoint",
    (0, 0),
    WindowClass::WC_BUILD_WAYPOINT,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_ROAD_WAYPOINT_WIDGETS,
)
.with_hotkeys(&BUILD_ROAD_WAYPOINT_HOTKEYS);

/// `ShowBuildRoadWaypointPicker`.
fn show_build_road_waypoint_picker(parent: WindowRef) {
    if !RoadWaypointPickerCallbacks.is_active() {
        return;
    }
    BuildRoadWaypointWindow::open(parent);
}

/// `InitializeRoadGui`: initialize the settings of the pickers.
pub(crate) fn initialize_road_gui() {
    let state = road_gui();
    state.road_depot_orientation.set(DiagDirection::DIAGDIR_NW);
    state
        .roadstop_orientation
        .set(DiagDirection::DIAGDIR_NW.to_underlying());
    let waypoint = &state.waypoint_gui;
    waypoint.class.set(RoadStopClassID::ROADSTOP_CLASS_WAYP);
    waypoint.r#type.set(0);
}

/// `InitializeRoadGUI`: give an open toolbar the current road type. [`initialize_road_gui`] is the
/// original's `InitializeRoadGui`.
///
/// I really don't know why `rail_gui.cpp` has this too, shouldn't be included in the other one?
pub(crate) fn reset_road_toolbar() {
    if let Some(w) = find_window_by_id(WindowClass::WC_BUILD_TOOLBAR, ROAD_WINDOW) {
        w.with_state(|toolbar: &BuildRoadToolbarWindow| {
            toolbar.modify_road_type(w, cur_roadtype());
        });
    }
}

/// Filter listed road types: those of the asked kinds.
fn filter_road_tram_types(used_roadtypes: RoadTypes, rtts: RoadTramTypes) -> RoadTypes {
    let kinds = [
        (RoadTramTypes::RTTB_ROAD, RoadTramType::RTT_ROAD),
        (RoadTramTypes::RTTB_TRAM, RoadTramType::RTT_TRAM),
    ];
    kinds
        .into_iter()
        .filter(|&(bit, _)| rtts & bit != bit)
        .fold(used_roadtypes, |used, (_, rtt)| {
            used.reset(get_mask_for_road_tram_type(rtt))
        })
}

/// Get largest icon size, to ensure text is aligned on each menu item.
fn largest_icon(used_roadtypes: RoadTypes) -> Dimension {
    let mut d = Dimension::default();
    for rt in iterate_sorted_roadtypes().filter(|&rt| used_roadtypes.test(rt)) {
        let icon = get_road_type_info(rt).build_x_road();
        d = maxdim(d, get_sprite_size(icon, gui_zoom()).0);
    }
    d
}

/// The item of a type in the lists of the toolbars.
fn make_construction_item(
    badge_class_list: &Rc<GUIBadgeClasses>,
    rt: RoadType,
    d: Dimension,
    avail_roadtypes: RoadTypes,
) -> impl DropDownListItem + 'static {
    let rti = get_road_type_info(rt);
    let str = if rti.max_speed() > 0 {
        let name = Integer(rti.menu_text().base().into());
        let speed = Integer((rti.max_speed() / 2).into());
        get_string(STR_TOOLBAR_RAILTYPE_VELOCITY, [name, speed])
    } else {
        get_string(rti.menu_text(), [])
    };
    make_drop_down_list_badge_icon_item(
        badge_class_list,
        BadgedType::Road(rt),
        road_build_cost(rt),
        (d, rti.build_x_road()),
        str,
        !avail_roadtypes.test(rt),
    )
}

/// `GetRoadTypeDropDownList`: create a drop down list for the road types of the kinds `rtts`, of
/// the local company.
///
/// `for_replacement` is whether this list is for the replacement window, and `all_option` whether to
/// add an 'all types' item; both are off by default in the original.
#[must_use]
pub(crate) fn get_road_type_drop_down_list(
    rtts: RoadTramTypes,
    for_replacement: bool,
    all_option: bool,
) -> DropDownList {
    let services = type_availability(shared());
    let c = CompanyRef::from_id(local_company(shared()));

    /* Find the used roadtypes. */
    let (avail_roadtypes, used_roadtypes) = if for_replacement {
        (
            get_company_road_types(services, c.index(), false),
            get_road_types(services, false),
        )
    } else {
        (c.avail_roadtypes(), get_road_types(services, true))
    };

    let mut used_roadtypes = filter_road_tram_types(used_roadtypes, rtts);

    let mut list = DropDownList::new();
    let no_type = i32::from(RoadType::INVALID_ROADTYPE.to_underlying());

    if all_option {
        let all = get_string(STR_REPLACE_ALL_ROADTYPE, []);
        list.push(make_drop_down_list_string_item(all, no_type, false, false));
    }

    let mut d = Dimension::default();
    if !for_replacement {
        used_roadtypes = used_roadtypes.reset(roadtypes_hidden_mask());
        d = largest_icon(used_roadtypes);
    }

    /* Shared list so that each item can take ownership. */
    let badge_class_list = Rc::new(GUIBadgeClasses::new(GrfSpecFeature::GSF_ROADTYPES));

    /* If it's not used ever, don't show it to the user. */
    for rt in iterate_sorted_roadtypes().filter(|&rt| used_roadtypes.test(rt)) {
        if for_replacement {
            let str = get_string(get_road_type_info(rt).replace_text(), []);
            let wearer = BadgedType::Road(rt);
            let masked = !avail_roadtypes.test(rt);
            let item = make_drop_down_list_badge_item(&badge_class_list, wearer, str, masked);
            list.push(item);
        } else {
            let item = make_construction_item(&badge_class_list, rt, d, avail_roadtypes);
            list.push(item);
        }
    }

    if list.is_empty() {
        /* Empty dropdowns are not allowed */
        let none = get_string(STR_NONE, []);
        list.push(make_drop_down_list_string_item(none, no_type, true, false));
    }

    list
}

/// `GetScenRoadTypeDropDownList`: create a drop down list for the road types of the kinds `rtts`,
/// for the scenario editor.
#[must_use]
pub(crate) fn get_scen_road_type_drop_down_list(rtts: RoadTramTypes) -> DropDownList {
    let services = type_availability(shared());
    let avail_roadtypes = get_road_types(services, false);
    let avail_roadtypes = add_date_introduced_road_types(avail_roadtypes, calendar_date());
    let used_roadtypes = get_road_types(services, true);

    /* Filter listed road types */
    let used_roadtypes = used_roadtypes.reset(roadtypes_hidden_mask());
    let used_roadtypes = filter_road_tram_types(used_roadtypes, rtts);

    let mut list = DropDownList::new();

    /* If it's not used ever, don't show it to the user. */
    let d = largest_icon(used_roadtypes);

    /* Shared list so that each item can take ownership. */
    let badge_class_list = Rc::new(GUIBadgeClasses::new(GrfSpecFeature::GSF_ROADTYPES));

    for rt in iterate_sorted_roadtypes().filter(|&rt| used_roadtypes.test(rt)) {
        let item = make_construction_item(&badge_class_list, rt, d, avail_roadtypes);
        list.push(item);
    }

    if list.is_empty() {
        /* Empty dropdowns are not allowed */
        let none = get_string(STR_NONE, []);
        list.push(make_drop_down_list_string_item(none, -1, true, false));
    }

    list
}

/// `ShowDropDownList(w, GetRoadTypeDropDownList(rtts, for_replacement, for_replacement), ...)`, for
/// the C++ windows: the replacement window alone offers all types.
///
/// # Safety
/// `w` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_road_type_drop_down_list(
    w: *mut WindowRecord,
    rtts: RoadTramTypes,
    for_replacement: bool,
    selected: i32,
    button: WidgetID,
    width: u32,
    options: DropDownOptions,
) {
    let list = get_road_type_drop_down_list(rtts, for_replacement, for_replacement);
    show_drop_down_list(WindowRef::new(w), list, selected, button, width, options);
}
