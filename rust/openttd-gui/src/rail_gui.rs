/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for railroads (`rail_gui.cpp`): the toolbar, with the pickers of stations, signals, depots and
//! waypoints that it opens, and the list of rail types. The callbacks of the commands and the
//! selections that they read stand in `rail_gui.rs` of the core.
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
use crate::toolbar_gui::{last_built_railtype, set_last_built_railtype};
use openttd_core::bitmath_func::has_bit;
use openttd_kernels::command_type::{DoCommandFlag, DoCommandFlags};
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::direction_type::{Axis, DiagDirection};
use openttd_kernels::gfx_type::{Colours, FontSize, SpriteID, TextColour, WindowKeyCodes};
use openttd_kernels::gui_api::{
    ANIMCURSOR_BUILDSIGNALS, ANIMCURSOR_DEMOLISH, ArrowWidgetValues, AspectFlag, AspectFlags,
    BadgeSpan, CmdBuildRailStation, CmdBuildRailWaypoint, CmdBuildRailroadTrack,
    CmdBuildSignalTrack, CmdBuildSingleRail, CmdBuildSingleSignal, CmdBuildTrainDepot,
    CmdBuildTunnel, CmdConvertRail, CmdRemoveFromRailStation, CmdRemoveFromRailWaypoint,
    CmdRemoveRailroadTrack, CmdRemoveSignalTrack, CmdRemoveSingleRail, CmdRemoveSingleSignal,
    CommandCallback, CompanyRef, Dimension, DropDownList, DropDownOptions, EventState,
    GUIBadgeClasses, GUISettings, GameState, HighLightStyle, Hotkey, HotkeyList, INVALID_WIDGET,
    Map, NWidContainerFlag, NWidContainerFlags, NWidgetPart, PAL_NONE, Picker, PickerItem,
    PickerItems, Point, PostedCommand, Rect, RustWindowDesc, SPR_CURSOR_BRIDGE,
    SPR_CURSOR_RAIL_STATION, SPR_CURSOR_WAYPOINT, SPR_IMG_AUTORAIL, SPR_IMG_BRIDGE,
    SPR_IMG_CONVERT_RAIL, SPR_IMG_DEPOT_RAIL, SPR_IMG_DYNAMITE, SPR_IMG_RAIL_EW, SPR_IMG_RAIL_NE,
    SPR_IMG_RAIL_NS, SPR_IMG_RAIL_NW, SPR_IMG_RAIL_SIGNALS, SPR_IMG_RAIL_STATION, SPR_IMG_REMOVE,
    SPR_IMG_SIGNAL_CONVERT, SPR_IMG_TUNNEL_RAIL, SPR_IMG_WAYPOINT, STATION_CLASS_ITEMS,
    STATION_PICKER, SZSP_NONE, SignalCycleSettings, SignalGUISettings, StationClassID,
    StationCoverageType, StationPickerCmd, StationSpecRef, THD, TileArea, TooltipCloseCondition,
    VehicleType, ViewportDragDropSelectionProcess, ViewportPlaceMethod, WAYPOINT_PICKER,
    WN_GAME_OPTIONS_GAME_SETTINGS, WidgetDimensions, WidgetID, WidgetSize, WidgetType, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition,
    WindowRecord, WindowRef, World, align_initial_construction_toolbar, calendar_year,
    can_build_vehicle_infrastructure, centre_bounds, check_redraw_rail_waypoint_coverage,
    check_redraw_station_coverage, close_window_by_class, close_window_by_id, ctrl_pressed,
    cur_railtype, draw_clipped_to, draw_sprite, draw_station_coverage_area_text, draw_station_tile,
    draw_train_depot_sprite, draw_waypoint_sprite, find_first_track, find_window_by_id, game_mode,
    get_axis_for_new_rail_waypoint, get_build_tunnel_end_tile, get_company_rail_types,
    get_digit_width, get_encoded_string, get_height, get_rail_type_info, get_rail_types,
    get_sprite_size, get_string, get_tile_track_status_in_world, gui_place_proc_drag_xy,
    gui_show_tooltips, gui_zoom, handle_place_push_button, has_rail_type_avail, is_inside_mm,
    is_station_available, is_station_class_for_waypoints, is_valid_axis, is_valid_track,
    local_company, make_drop_down_list_string_item, mark_tile_dirty_by_tile,
    mark_whole_screen_dirty, maxdim, new_window, pack_velocity, place_proc_demolish_area,
    rail_build_cost, reset_object_to_place, scale_gui_trad, set_cur_railtype, set_selection_red,
    set_tile_select_big_size, set_tile_select_size, set_viewport_catchment_station,
    set_viewport_catchment_waypoint, set_window_dirty, settings_client, settings_game,
    show_build_bridge_window, show_select_rail_waypoint_if_needed, show_select_station_if_needed,
    show_terraform_toolbar, snd_click_beep, station_class_index, station_class_name, station_gui,
    station_picker_draw_sprite, tile_fract_coords, tile_virt_xy, track_status_to_track_bits,
    type_availability, used_station_items, used_waypoint_items, val_param_rail_type,
    vp_select_tiles_with_method, vp_set_place_sizing_limit, vp_set_presize_range,
    vp_start_place_sizing, widget_dimensions,
};
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::openttd::GameMode;
use openttd_kernels::rail_type::RailType;
use openttd_kernels::road_type::{RoadTramType, RoadType};
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::signal_type::{SignalType, SignalVariant};
use openttd_kernels::station_type::{CA_TRAIN, CA_UNMODIFIED, StationID, StationType};
use openttd_kernels::strings_type::StringID;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::table::strings::{
    STR_BLACK_1, STR_BLACK_2, STR_BLACK_3, STR_BLACK_4, STR_BLACK_5, STR_BLACK_6, STR_BLACK_7,
    STR_BUILD_DEPOT_TRAIN_ORIENTATION_CAPTION, STR_BUILD_DEPOT_TRAIN_ORIENTATION_TOOLTIP,
    STR_BUILD_SIGNAL_CAPTION, STR_BUILD_SIGNAL_CONVERT_TOOLTIP,
    STR_BUILD_SIGNAL_DRAG_SIGNALS_DENSITY_DECREASE_TOOLTIP,
    STR_BUILD_SIGNAL_DRAG_SIGNALS_DENSITY_INCREASE_TOOLTIP,
    STR_BUILD_SIGNAL_DRAG_SIGNALS_DENSITY_TOOLTIP, STR_BUILD_SIGNAL_ELECTRIC_COMBO_TOOLTIP,
    STR_BUILD_SIGNAL_ELECTRIC_ENTRY_TOOLTIP, STR_BUILD_SIGNAL_ELECTRIC_EXIT_TOOLTIP,
    STR_BUILD_SIGNAL_ELECTRIC_NORM_TOOLTIP, STR_BUILD_SIGNAL_ELECTRIC_PBS_OWAY_TOOLTIP,
    STR_BUILD_SIGNAL_ELECTRIC_PBS_TOOLTIP, STR_BUILD_SIGNAL_SEMAPHORE_COMBO_TOOLTIP,
    STR_BUILD_SIGNAL_SEMAPHORE_ENTRY_TOOLTIP, STR_BUILD_SIGNAL_SEMAPHORE_EXIT_TOOLTIP,
    STR_BUILD_SIGNAL_SEMAPHORE_NORM_TOOLTIP, STR_BUILD_SIGNAL_SEMAPHORE_PBS_OWAY_TOOLTIP,
    STR_BUILD_SIGNAL_SEMAPHORE_PBS_TOOLTIP, STR_ERROR_CAN_T_BUILD_RAIL_WAYPOINT,
    STR_ERROR_CAN_T_BUILD_RAILROAD_STATION, STR_ERROR_CAN_T_BUILD_RAILROAD_TRACK,
    STR_ERROR_CAN_T_BUILD_SIGNALS_HERE, STR_ERROR_CAN_T_BUILD_TRAIN_DEPOT,
    STR_ERROR_CAN_T_BUILD_TUNNEL_HERE, STR_ERROR_CAN_T_CONVERT_RAIL,
    STR_ERROR_CAN_T_REMOVE_PART_OF_STATION, STR_ERROR_CAN_T_REMOVE_RAIL_WAYPOINT,
    STR_ERROR_CAN_T_REMOVE_RAILROAD_TRACK, STR_ERROR_CAN_T_REMOVE_SIGNALS_FROM,
    STR_ERROR_SIGNAL_CAN_T_CONVERT_SIGNALS_HERE, STR_JUST_INT, STR_NONE, STR_NULL,
    STR_PICKER_STATION_CLASS_TOOLTIP, STR_PICKER_STATION_TYPE_TOOLTIP,
    STR_PICKER_WAYPOINT_CLASS_TOOLTIP, STR_PICKER_WAYPOINT_TYPE_TOOLTIP,
    STR_RAIL_TOOLBAR_TOOLTIP_BUILD_AUTORAIL, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_BRIDGE,
    STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_SIGNALS,
    STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_STATION, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_TRACK,
    STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_TUNNEL,
    STR_RAIL_TOOLBAR_TOOLTIP_BUILD_TRAIN_DEPOT_FOR_BUILDING, STR_RAIL_TOOLBAR_TOOLTIP_CONVERT_RAIL,
    STR_RAIL_TOOLBAR_TOOLTIP_CONVERT_RAIL_TO_WAYPOINT,
    STR_RAIL_TOOLBAR_TOOLTIP_TOGGLE_BUILD_REMOVE_FOR, STR_REPLACE_ALL_RAILTYPE,
    STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP, STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP,
    STR_STATION_BUILD_COVERAGE_AREA_TITLE, STR_STATION_BUILD_COVERAGE_OFF,
    STR_STATION_BUILD_COVERAGE_ON, STR_STATION_BUILD_DRAG_DROP,
    STR_STATION_BUILD_DRAG_DROP_TOOLTIP, STR_STATION_BUILD_NUMBER_OF_TRACKS,
    STR_STATION_BUILD_NUMBER_OF_TRACKS_TOOLTIP, STR_STATION_BUILD_ORIENTATION,
    STR_STATION_BUILD_PLATFORM_LENGTH, STR_STATION_BUILD_PLATFORM_LENGTH_TOOLTIP,
    STR_STATION_BUILD_RAIL_CAPTION, STR_STATION_BUILD_RAILROAD_ORIENTATION_TOOLTIP,
    STR_STATION_CLASS_DFLT_STATION, STR_STATION_CLASS_WAYP_WAYPOINT,
    STR_TOOLBAR_DISABLED_NO_VEHICLE_AVAILABLE, STR_TOOLBAR_RAILTYPE_VELOCITY,
    STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS, STR_WAYPOINT_CAPTION,
};
use openttd_kernels::tile_type::{TileIndex, TileType};
use openttd_kernels::track_type::{Track, TrackBits};
use openttd_kernels::transport_type::TransportType;
use openttd_kernels::type_registry::{iterate_sorted_railtypes, railtypes_hidden_mask};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_function, nwidget_id,
    set_arrow_widget_type_tip, set_aspect, set_fill, set_minimal_size, set_minimal_text_lines,
    set_padding_all, set_padding_rect, set_pip, set_pip_ratio, set_resize, set_sprite_tip,
    set_string_tip, set_text_style, set_tool_tip, set_toolbar_minimal_size,
    set_toolbar_spacer_minimal_size,
};
use openttd_kernels::widgets::{
    WID_BRAD_DEPOT_NE, WID_BRAD_DEPOT_NW, WID_BRAD_DEPOT_SE, WID_BRAD_DEPOT_SW,
    WID_BRAS_COVERAGE_TEXTS, WID_BRAS_HIGHLIGHT_OFF, WID_BRAS_HIGHLIGHT_ON,
    WID_BRAS_PLATFORM_DIR_X, WID_BRAS_PLATFORM_DIR_Y, WID_BRAS_PLATFORM_DRAG_N_DROP,
    WID_BRAS_PLATFORM_LEN_1, WID_BRAS_PLATFORM_LEN_2, WID_BRAS_PLATFORM_LEN_3,
    WID_BRAS_PLATFORM_LEN_4, WID_BRAS_PLATFORM_LEN_5, WID_BRAS_PLATFORM_LEN_6,
    WID_BRAS_PLATFORM_LEN_7, WID_BRAS_PLATFORM_LEN_BEGIN, WID_BRAS_PLATFORM_NUM_1,
    WID_BRAS_PLATFORM_NUM_2, WID_BRAS_PLATFORM_NUM_3, WID_BRAS_PLATFORM_NUM_4,
    WID_BRAS_PLATFORM_NUM_5, WID_BRAS_PLATFORM_NUM_6, WID_BRAS_PLATFORM_NUM_7,
    WID_BRAS_PLATFORM_NUM_BEGIN, WID_BS_BLOCK_SEL, WID_BS_BLOCK_SPACER_SEL, WID_BS_CAPTION,
    WID_BS_CONVERT, WID_BS_DRAG_SIGNALS_DENSITY_DECREASE, WID_BS_DRAG_SIGNALS_DENSITY_INCREASE,
    WID_BS_DRAG_SIGNALS_DENSITY_LABEL, WID_BS_ELECTRIC_COMBO, WID_BS_ELECTRIC_ENTRY,
    WID_BS_ELECTRIC_EXIT, WID_BS_ELECTRIC_NORM, WID_BS_ELECTRIC_PBS, WID_BS_ELECTRIC_PBS_OWAY,
    WID_BS_SEMAPHORE_COMBO, WID_BS_SEMAPHORE_ENTRY, WID_BS_SEMAPHORE_EXIT, WID_BS_SEMAPHORE_NORM,
    WID_BS_SEMAPHORE_PBS, WID_BS_SEMAPHORE_PBS_OWAY, WID_RAT_AUTORAIL, WID_RAT_BUILD_BRIDGE,
    WID_RAT_BUILD_DEPOT, WID_RAT_BUILD_EW, WID_RAT_BUILD_NS, WID_RAT_BUILD_SIGNALS,
    WID_RAT_BUILD_STATION, WID_RAT_BUILD_TUNNEL, WID_RAT_BUILD_WAYPOINT, WID_RAT_BUILD_X,
    WID_RAT_BUILD_Y, WID_RAT_CAPTION, WID_RAT_CONVERT_RAIL, WID_RAT_DEMOLISH, WID_RAT_REMOVE,
};
use openttd_kernels::zoom_func::scale_sprite_trad;
use std::cell::Cell;
use std::rc::Rc;

/// `NWidContainerFlag::EqualSize`.
const EQUAL_SIZE: NWidContainerFlags =
    NWidContainerFlags::from_element(NWidContainerFlag::EqualSize);

/* The statics of the file that no callback of a command reads. */

/// `WaypointPickerSelection`.
struct WaypointPickerSelection {
    /// `sel_class`: selected station class.
    class: Cell<StationClassID>,
    /// `sel_type`: selected station type within the class.
    r#type: Cell<u16>,
}

/// The statics of the original's file. `_cur_railtype` and `_station_gui` stand in the core.
struct RailGui {
    /// `_remove_button_clicked`: flag whether 'remove' toggle-button is currently enabled.
    remove_button_clicked: Cell<bool>,
    /// `_build_depot_direction`: currently selected depot direction.
    build_depot_direction: Cell<DiagDirection>,
    /// `_convert_signal_button`: convert signal button in the signal GUI pressed.
    convert_signal_button: Cell<bool>,
    /// `_cur_signal_variant`: set the signal variant (for signal GUI).
    cur_signal_variant: Cell<SignalVariant>,
    /// `_cur_signal_type`: set the signal type (for signal GUI).
    cur_signal_type: Cell<SignalType>,
    /// `_waypoint_gui`: settings of the waypoint picker.
    waypoint_gui: WaypointPickerSelection,
}

static RAIL_GUI: GameState<RailGui> = GameState::new(RailGui {
    remove_button_clicked: Cell::new(false),
    build_depot_direction: Cell::new(DiagDirection::DIAGDIR_NE),
    convert_signal_button: Cell::new(false),
    cur_signal_variant: Cell::new(SignalVariant::SIG_ELECTRIC),
    cur_signal_type: Cell::new(SignalType::SIGTYPE_BLOCK),
    waypoint_gui: WaypointPickerSelection {
        class: Cell::new(StationClassID::STAT_CLASS_DFLT),
        r#type: Cell::new(0),
    },
});

/// The statics, whose members are loaded and stored one by one.
#[expect(unsafe_code, reason = "names the module's static")]
fn rail_gui() -> &'static RailGui {
    // SAFETY: The module's contract; nothing borrows the static mutably.
    unsafe { &*RAIL_GUI.get() }
}

/// `TRANSPORT_RAIL`, the number of the windows of this file.
const RAIL_WINDOW: WindowNumber =
    WindowNumber::from_base(TransportType::TRANSPORT_RAIL.to_underlying() as i32);

/// `CloseWindowById(cls, number)`.
fn close_window(cls: WindowClass, number: WindowNumber) {
    close_window_by_id(cls, number, true, 0);
}

/// `FindWindowById(WC_BUILD_TOOLBAR, TRANSPORT_RAIL)`.
fn rail_toolbar() -> Option<WindowRef> {
    find_window_by_id(WindowClass::WC_BUILD_TOOLBAR, RAIL_WINDOW)
}

/// `FindWindowById(WC_BUILD_SIGNAL, 0)`.
fn signal_window() -> Option<WindowRef> {
    find_window_by_id(WindowClass::WC_BUILD_SIGNAL, WindowNumber::from_base(0))
}

/// The variant of the signals that are built without the signal window.
fn signal_variant_of_year() -> SignalVariant {
    if calendar_year() < settings_client().gui.semaphore_build_before.get() {
        SignalVariant::SIG_SEMAPHORE
    } else {
        SignalVariant::SIG_ELECTRIC
    }
}

/// `CcPlaySound_CONSTRUCTION_RAIL`, with which most commands of this file are posted.
const PLAY_SOUND: CommandCallback = CommandCallback::CcPlaySound_CONSTRUCTION_RAIL;

/// `GenericPlaceRail`.
fn generic_place_rail(tile: TileIndex, track: Track) {
    if rail_gui().remove_button_clicked.get() {
        CmdRemoveSingleRail { tile, track }.post(STR_ERROR_CAN_T_REMOVE_RAILROAD_TRACK, PLAY_SOUND);
    } else {
        CmdBuildSingleRail {
            tile,
            railtype: cur_railtype(),
            track,
            auto_remove_signals: settings_client().gui.auto_remove_signals.get(),
        }
        .post(STR_ERROR_CAN_T_BUILD_RAILROAD_TRACK, PLAY_SOUND);
    }
}

/// `PlaceRail_Waypoint`: place a rail waypoint. `tile` is the position to start dragging a waypoint.
fn place_rail_waypoint(tile: TileIndex) {
    if rail_gui().remove_button_clicked.get() {
        vp_start_place_sizing(
            tile,
            ViewportPlaceMethod::VPM_X_AND_Y,
            ViewportDragDropSelectionProcess::DDSP_REMOVE_STATION,
        );
        return;
    }

    let axis = get_axis_for_new_rail_waypoint(tile);
    if is_valid_axis(axis) {
        /* Valid tile for waypoints */
        let method = if axis == Axis::AXIS_X {
            ViewportPlaceMethod::VPM_X_LIMITED
        } else {
            ViewportPlaceMethod::VPM_Y_LIMITED
        };
        vp_start_place_sizing(
            tile,
            method,
            ViewportDragDropSelectionProcess::DDSP_BUILD_STATION,
        );
        vp_set_place_sizing_limit(settings_game().station.station_spread.get().into());
    } else {
        /* Tile where we can't build rail waypoints. This is always going to fail,
         * but provides the user with a proper error message. */
        CmdBuildRailWaypoint {
            start_tile: tile,
            axis: Axis::AXIS_X,
            width: 1,
            height: 1,
            spec_class: StationClassID::STAT_CLASS_WAYP,
            spec_index: 0,
            station_to_join: StationID::Invalid,
            adjacent: false,
        }
        .post(STR_ERROR_CAN_T_BUILD_RAIL_WAYPOINT, CommandCallback::NONE);
    }
}

/// The command that builds a station, with the selection of when it was placed.
#[derive(Clone, Copy)]
struct BuildRailStation {
    tile: TileIndex,
    rt: RailType,
    axis: Axis,
    numtracks: u8,
    platlength: u8,
    spec_class: StationClassID,
    spec_index: u16,
    adjacent: bool,
}

impl BuildRailStation {
    /// The captures of the original's lambdas, for this size.
    fn new(tile: TileIndex, numtracks: u8, platlength: u8) -> Self {
        let params = station_gui();
        Self {
            tile,
            rt: cur_railtype(),
            axis: params.axis.get(),
            numtracks,
            platlength,
            spec_class: params.class.get(),
            spec_index: params.r#type.get(),
            adjacent: ctrl_pressed(),
        }
    }
}

impl StationPickerCmd for BuildRailStation {
    fn call(self, test: bool, to_join: StationID) -> bool {
        let command = CmdBuildRailStation {
            tile_org: self.tile,
            rt: self.rt,
            axis: self.axis,
            numtracks: self.numtracks,
            plat_len: self.platlength,
            spec_class: self.spec_class,
            spec_index: self.spec_index,
            station_to_join: if test { StationID::Invalid } else { to_join },
            adjacent: self.adjacent,
        };
        if test {
            command.would_succeed()
        } else {
            command.post(
                STR_ERROR_CAN_T_BUILD_RAILROAD_STATION,
                CommandCallback::CcStation,
            )
        }
    }
}

/// The command that builds a waypoint. The selection is not among the captures: the original's
/// lambda reads `_waypoint_gui` when it runs, which can be after another choice.
#[derive(Clone, Copy)]
struct BuildRailWaypoint {
    ta: TileArea,
    axis: Axis,
    adjacent: bool,
}

impl StationPickerCmd for BuildRailWaypoint {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the command takes the uint16_t extents as uint8_t"
    )]
    fn call(self, test: bool, to_join: StationID) -> bool {
        let selection = &rail_gui().waypoint_gui;
        let command = CmdBuildRailWaypoint {
            start_tile: self.ta.tile,
            axis: self.axis,
            width: self.ta.w as u8,
            height: self.ta.h as u8,
            spec_class: selection.class.get(),
            spec_index: selection.r#type.get(),
            station_to_join: if test { StationID::Invalid } else { to_join },
            adjacent: self.adjacent,
        };
        if test {
            command.would_succeed()
        } else {
            command.post(STR_ERROR_CAN_T_BUILD_RAIL_WAYPOINT, PLAY_SOUND)
        }
    }
}

/// `PlaceRail_Station`: place a rail station. `tile` is the position to place or start dragging a
/// station.
fn place_rail_station(tile: TileIndex) {
    let gui = &settings_client().gui;
    let limited = ViewportPlaceMethod::VPM_X_AND_Y_LIMITED;
    if rail_gui().remove_button_clicked.get() {
        vp_start_place_sizing(
            tile,
            limited,
            ViewportDragDropSelectionProcess::DDSP_REMOVE_STATION,
        );
        vp_set_place_sizing_limit(-1);
    } else if gui.station_dragdrop.get() {
        vp_start_place_sizing(
            tile,
            limited,
            ViewportDragDropSelectionProcess::DDSP_BUILD_STATION,
        );
        vp_set_place_sizing_limit(settings_game().station.station_spread.get().into());
    } else {
        let numtracks = gui.station_numtracks.get();
        let platlength = gui.station_platlength.get();
        let (w, h) = station_extent(numtracks, platlength);

        let proc = BuildRailStation::new(tile, numtracks, platlength);
        show_select_station_if_needed(TileArea::new(tile, w.into(), h.into()), proc);
    }
}

/// The extents along the X and the Y axis of a station of the selected orientation.
fn station_extent(numtracks: u8, platlength: u8) -> (u8, u8) {
    if station_gui().axis.get() == Axis::AXIS_X {
        (platlength, numtracks)
    } else {
        (numtracks, platlength)
    }
}

/// `GenericPlaceSignals`: build a new signal or edit/remove a present signal, use
/// `CmdBuildSingleSignal()` or `CmdRemoveSingleSignal()` in `rail_cmd.rs`.
///
/// `tile` is the tile where the signal will build or edit.
fn generic_place_signals(tile: TileIndex) {
    let world = World::new(shared());
    let mut trackbits = track_status_to_track_bits(get_tile_track_status_in_world(
        shared(),
        &world,
        tile,
        TransportType::TRANSPORT_RAIL,
        0,
        DiagDirection::INVALID_DIAGDIR,
    ));

    let fract = tile_fract_coords();
    if trackbits & TrackBits::TRACK_BIT_VERT != TrackBits::TRACK_BIT_NONE {
        // N-S direction
        trackbits = if fract.x <= fract.y {
            TrackBits::TRACK_BIT_RIGHT
        } else {
            TrackBits::TRACK_BIT_LEFT
        };
    }

    if trackbits & TrackBits::TRACK_BIT_HORZ != TrackBits::TRACK_BIT_NONE {
        // E-W direction
        trackbits = if fract.x + fract.y <= 15 {
            TrackBits::TRACK_BIT_UPPER
        } else {
            TrackBits::TRACK_BIT_LOWER
        };
    }

    let track = find_first_track(trackbits);

    if rail_gui().remove_button_clicked.get() {
        CmdRemoveSingleSignal { tile, track }.post(STR_ERROR_CAN_T_REMOVE_SIGNALS_FROM, PLAY_SOUND);
        return;
    }

    let gui = &settings_client().gui;
    let state = rail_gui();
    /* Which signals should we cycle through? */
    let tile_has_signal = world.is_plain_rail_tile(tile)
        && is_valid_track(track)
        && world.has_signal_on_track(tile, track);
    let cur_signal_on_tile = if tile_has_signal {
        world.get_signal_type(tile, track)
    } else {
        state.cur_signal_type.get()
    };

    /* Start with the least restrictive case: the player wants to cycle through all signals they can see. */
    let cycle_all = SignalCycleSettings::SIGNAL_CYCLE_ALL.to_underlying();
    let (cycle_start, cycle_stop) = if gui.cycle_signal_types.get() == cycle_all {
        let show_all = SignalGUISettings::SIGNAL_GUI_ALL.to_underlying();
        let start = if gui.signal_gui_mode.get() == show_all {
            SignalType::SIGTYPE_BLOCK
        } else {
            SignalType::SIGTYPE_PBS
        };
        (start, SignalType::SIGTYPE_LAST)
    } else {
        /* Only cycle through signals of the same group (block or path) as the current signal on the tile. */
        if cur_signal_on_tile <= SignalType::SIGTYPE_LAST_NOPBS {
            /* Block signals only. */
            (SignalType::SIGTYPE_BLOCK, SignalType::SIGTYPE_LAST_NOPBS)
        } else {
            /* Path signals only. */
            (SignalType::SIGTYPE_PBS, SignalType::SIGTYPE_LAST)
        }
    };

    let signal = |sigtype, sigvar, convert_signal| CmdBuildSingleSignal {
        tile,
        track,
        sigtype,
        sigvar,
        convert_signal,
        skip_existing_signals: false,
        ctrl_pressed: ctrl_pressed(),
        cycle_start,
        cycle_stop,
        num_dir_cycle: 0,
        signals_copy: 0,
    };
    if signal_window().is_some() {
        /* signal GUI is used */
        let convert = state.convert_signal_button.get();
        let err_message = if convert {
            STR_ERROR_SIGNAL_CAN_T_CONVERT_SIGNALS_HERE
        } else {
            STR_ERROR_CAN_T_BUILD_SIGNALS_HERE
        };
        let (sigtype, sigvar) = (state.cur_signal_type.get(), state.cur_signal_variant.get());
        signal(sigtype, sigvar, convert).post(err_message, PLAY_SOUND);
    } else {
        signal(
            gui.default_signal_type.get(),
            signal_variant_of_year(),
            false,
        )
        .post(STR_ERROR_CAN_T_BUILD_SIGNALS_HERE, PLAY_SOUND);
    }
}

/// `ToggleRailButton_Remove`: toggles state of the Remove button of Build rail toolbar. `w` is the
/// window the button belongs to.
fn toggle_rail_button_remove(w: WindowRef) {
    close_select_station_window();
    w.toggle_widget_lowered_state(WID_RAT_REMOVE);
    w.set_widget_dirty(WID_RAT_REMOVE);
    let clicked = w.is_widget_lowered(WID_RAT_REMOVE);
    rail_gui().remove_button_clicked.set(clicked);
    set_selection_red(clicked);
}

/// `RailToolbar_CtrlChanged`: updates the Remove button because of Ctrl state change. `w` is the
/// window the button belongs to. Returns true iff the remove button was changed.
fn rail_toolbar_ctrl_changed(w: WindowRef) -> bool {
    if w.is_widget_disabled(WID_RAT_REMOVE) {
        return false;
    }

    /* allow ctrl to switch remove mode only for these widgets */
    let switches = |i| i <= WID_RAT_AUTORAIL || i >= WID_RAT_BUILD_WAYPOINT;
    let mut widgets = WID_RAT_BUILD_NS..=WID_RAT_BUILD_STATION;
    if widgets.any(|i| switches(i) && w.is_widget_lowered(i)) {
        toggle_rail_button_remove(w);
        return true;
    }

    false
}

/// `BuildRailClick_Remove`: the "remove"-button click proc of the build-rail toolbar. `w` is the
/// build-rail toolbar window. See [`BuildRailToolbarWindow::on_click`].
fn build_rail_click_remove(w: WindowRef) {
    if w.is_widget_disabled(WID_RAT_REMOVE) {
        return;
    }
    toggle_rail_button_remove(w);
    snd_click_beep();

    /* handle station builder */
    if w.is_widget_lowered(WID_RAT_BUILD_STATION) {
        let gui = &settings_client().gui;
        if rail_gui().remove_button_clicked.get() {
            /* starting drag & drop remove */
            if gui.station_dragdrop.get() {
                vp_set_place_sizing_limit(-1);
            } else {
                set_tile_select_size(1, 1);
            }
        } else {
            /* starting station build mode */
            if gui.station_dragdrop.get() {
                vp_set_place_sizing_limit(settings_game().station.station_spread.get().into());
            } else {
                select_station_size();
            }
        }
    }
}

/// `SetTileSelectSize` for a station of the chosen size.
fn select_station_size() {
    let gui = &settings_client().gui;
    let (x, y) = station_extent(gui.station_numtracks.get(), gui.station_platlength.get());
    set_tile_select_size(x.into(), y.into());
}

/// `DoRailroadTrack`.
fn do_railroad_track(track: Track) {
    let end_tile = tile_virt_xy(THD.selend());
    let start_tile = tile_virt_xy(THD.selstart());
    if rail_gui().remove_button_clicked.get() {
        CmdRemoveRailroadTrack {
            end_tile,
            start_tile,
            track,
        }
        .post(STR_ERROR_CAN_T_REMOVE_RAILROAD_TRACK, PLAY_SOUND);
    } else {
        CmdBuildRailroadTrack {
            end_tile,
            start_tile,
            railtype: cur_railtype(),
            track,
            auto_remove_signals: settings_client().gui.auto_remove_signals.get(),
            fail_on_obstacle: false,
        }
        .post(STR_ERROR_CAN_T_BUILD_RAILROAD_TRACK, PLAY_SOUND);
    }
}

/// The track of the selection: the direction in the lower bits of `_thd.drawstyle`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the mask leaves the three bits of a Track"
)]
fn selected_track() -> Track {
    let direction = THD.drawstyle() & HighLightStyle::HT_DIR_MASK;
    Track::from_underlying(direction.to_underlying() as u8) // 0..5
}

/// `HandleAutodirPlacement`.
fn handle_autodir_placement() {
    let trackstat = selected_track();

    if THD.drawstyle() & HighLightStyle::HT_RAIL != HighLightStyle::HT_NONE {
        // one tile case
        generic_place_rail(tile_virt_xy(THD.selend()), trackstat);
        return;
    }

    do_railroad_track(trackstat);
}

/// `HandleAutoSignalPlacement`: build new signals or remove signals or (if only one tile marked)
/// edit a signal.
///
/// If one tile marked abort and use [`generic_place_signals`], else use `CmdBuildSingleSignal()` or
/// `CmdRemoveSingleSignal()` in `rail_cmd.rs` to build many signals.
fn handle_auto_signal_placement() {
    let track = selected_track();

    if THD.drawstyle() & HighLightStyle::HT_DRAG_MASK == HighLightStyle::HT_RECT {
        // one tile case
        generic_place_signals(tile_virt_xy(THD.selend()));
        return;
    }

    let tile = tile_virt_xy(THD.selstart());
    let end_tile = tile_virt_xy(THD.selend());
    /* _settings_client.gui.drag_signals_density is given as a parameter such that each user
     * in a network game can specify their own signal density */
    if rail_gui().remove_button_clicked.get() {
        CmdRemoveSignalTrack {
            tile,
            end_tile,
            track,
            autofill: ctrl_pressed(),
        }
        .post(STR_ERROR_CAN_T_REMOVE_SIGNALS_FROM, PLAY_SOUND);
    } else {
        let gui = &settings_client().gui;
        let (sigtype, sigvar) = if signal_window().is_some() {
            let state = rail_gui();
            (state.cur_signal_type.get(), state.cur_signal_variant.get())
        } else {
            (gui.default_signal_type.get(), signal_variant_of_year())
        };
        CmdBuildSignalTrack {
            tile,
            end_tile,
            track,
            sigtype,
            sigvar,
            mode: false,
            autofill: ctrl_pressed(),
            minimise_gaps: !gui.drag_signals_fixed_distance.get(),
            signal_density: gui.drag_signals_density.get(),
        }
        .post(STR_ERROR_CAN_T_BUILD_SIGNALS_HERE, PLAY_SOUND);
    }
}

/// `BuildRailToolbarWindow::can_build_widgets`: list of widgets to be disabled if infrastructure
/// limit prevents building.
const CAN_BUILD_WIDGETS: [WidgetID; 12] = [
    WID_RAT_BUILD_NS,
    WID_RAT_BUILD_X,
    WID_RAT_BUILD_EW,
    WID_RAT_BUILD_Y,
    WID_RAT_AUTORAIL,
    WID_RAT_BUILD_DEPOT,
    WID_RAT_BUILD_WAYPOINT,
    WID_RAT_BUILD_STATION,
    WID_RAT_BUILD_SIGNALS,
    WID_RAT_BUILD_BRIDGE,
    WID_RAT_BUILD_TUNNEL,
    WID_RAT_CONVERT_RAIL,
];

/// `CanBuildVehicleInfrastructure(VEH_TRAIN)`.
fn can_build_rail() -> bool {
    can_build_vehicle_infrastructure(VehicleType::VEH_TRAIN, RoadTramType::RTT_ROAD, shared())
}

/// `BuildRailToolbarWindow`: rail toolbar management class.
struct BuildRailToolbarWindow {
    /// Rail type to build.
    railtype: Cell<RailType>,
    /// Last started user action.
    last_user_action: Cell<WidgetID>,
}

impl BuildRailToolbarWindow {
    /// The constructor.
    fn open(railtype: RailType) -> WindowRef {
        new_window(
            &BUILD_RAIL_DESC,
            |_| Self {
                railtype: Cell::new(railtype),
                last_user_action: Cell::new(INVALID_WIDGET),
            },
            |this, w| {
                w.create_nested_tree();
                w.finish_init_nested(RAIL_WINDOW);
                w.disable_widget(WID_RAT_REMOVE);
                this.on_invalidate_data(w, 0, true);

                if settings_client().gui.link_terraform_toolbar.get() {
                    show_terraform_toolbar(Some(w));
                }
            },
        )
    }

    /// Close the pickers of this toolbar and the window that asks what to join.
    fn close_pickers() {
        for cls in [
            WindowClass::WC_BUILD_SIGNAL,
            WindowClass::WC_BUILD_STATION,
            WindowClass::WC_BUILD_DEPOT,
            WindowClass::WC_BUILD_WAYPOINT,
        ] {
            close_window(cls, RAIL_WINDOW);
        }
        close_select_station_window();
    }

    /// Show the coverage of a station or a waypoint no more, if its tool is chosen.
    fn clear_catchment(w: WindowRef) {
        if w.is_widget_lowered(WID_RAT_BUILD_STATION) {
            set_viewport_catchment_station(None, true);
        }
        if w.is_widget_lowered(WID_RAT_BUILD_WAYPOINT) {
            set_viewport_catchment_waypoint(None, true);
        }
    }

    /// `ModifyRailType`: switch to another rail type.
    fn modify_rail_type(&self, w: WindowRef, railtype: RailType) {
        self.railtype.set(railtype);
        w.re_init(0, 0, false);
    }

    /// `UpdateRemoveWidgetStatus`.
    fn update_remove_widget_status(w: WindowRef, clicked_widget: WidgetID) {
        match clicked_widget {
            /* If it is the removal button that has been clicked, do nothing,
             * as it is up to the other buttons to drive removal status */
            WID_RAT_REMOVE => {}

            WID_RAT_BUILD_NS
            | WID_RAT_BUILD_X
            | WID_RAT_BUILD_EW
            | WID_RAT_BUILD_Y
            | WID_RAT_AUTORAIL
            | WID_RAT_BUILD_WAYPOINT
            | WID_RAT_BUILD_STATION
            | WID_RAT_BUILD_SIGNALS => {
                /* Removal button is enabled only if the rail/signal/waypoint/station
                 * button is still lowered.  Once raised, it has to be disabled */
                w.set_widget_disabled_state(WID_RAT_REMOVE, !w.is_widget_lowered(clicked_widget));
            }

            _ => {
                /* When any other buttons than rail/signal/waypoint/station, raise and
                 * disable the removal button */
                w.disable_widget(WID_RAT_REMOVE);
                w.set_widget_lowered_state(WID_RAT_REMOVE, false);
            }
        }
    }

    /// `PlaceRail_Bridge`: start placing a rail bridge. `tile` is the position of the first tile of
    /// the bridge, and `w` the rail toolbar window.
    fn place_rail_bridge(&self, w: WindowRef, tile: TileIndex) {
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

    /// A station or a waypoint was dragged: build it, or remove what is there.
    fn place_or_remove_station(
        w: WindowRef,
        select_method: ViewportPlaceMethod,
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        let remove = rail_gui().remove_button_clicked.get();
        let keep_rail = !ctrl_pressed();
        if w.is_widget_lowered(WID_RAT_BUILD_STATION) {
            /* Station */
            if remove {
                CmdRemoveFromRailStation {
                    start: end_tile,
                    end: start_tile,
                    keep_rail,
                }
                .post(STR_ERROR_CAN_T_REMOVE_PART_OF_STATION, PLAY_SOUND);
            } else {
                handle_station_placement(start_tile, end_tile);
            }
        } else {
            /* Waypoint */
            if remove {
                CmdRemoveFromRailWaypoint {
                    start: end_tile,
                    end: start_tile,
                    keep_rail,
                }
                .post(STR_ERROR_CAN_T_REMOVE_RAIL_WAYPOINT, PLAY_SOUND);
            } else {
                let ta = area_between(start_tile, end_tile);
                let axis = if select_method == ViewportPlaceMethod::VPM_X_LIMITED {
                    Axis::AXIS_X
                } else {
                    Axis::AXIS_Y
                };
                let adjacent = ctrl_pressed();

                let proc = BuildRailWaypoint { ta, axis, adjacent };
                show_select_rail_waypoint_if_needed(ta, proc);
            }
        }
    }

    /// `RailToolbarGlobalHotkeys`: handler for global hotkeys of the window. Returns `ES_HANDLED` if
    /// hotkey was accepted.
    extern "C" fn rail_toolbar_global_hotkeys(hotkey: i32) -> EventState {
        if game_mode() != GameMode::GM_NORMAL {
            return EventState::ES_NOT_HANDLED;
        }
        show_build_rail_toolbar(last_built_railtype())
            .map_or(EventState::ES_NOT_HANDLED, |w| w.on_hotkey(hotkey))
    }
}

/// `BuildRailToolbarWindow::hotkeys`.
static BUILD_RAIL_HOTKEYS: HotkeyList = HotkeyList::new(
    "railtoolbar",
    &[
        Hotkey::new(&[b'1' as u16], "build_ns", WID_RAT_BUILD_NS),
        Hotkey::new(&[b'2' as u16], "build_x", WID_RAT_BUILD_X),
        Hotkey::new(&[b'3' as u16], "build_ew", WID_RAT_BUILD_EW),
        Hotkey::new(&[b'4' as u16], "build_y", WID_RAT_BUILD_Y),
        Hotkey::new(
            &[
                b'5' as u16,
                b'A' as u16 | WindowKeyCodes::WKC_GLOBAL_HOTKEY.to_underlying(),
            ],
            "autorail",
            WID_RAT_AUTORAIL,
        ),
        Hotkey::new(&[b'6' as u16], "demolish", WID_RAT_DEMOLISH),
        Hotkey::new(&[b'7' as u16], "depot", WID_RAT_BUILD_DEPOT),
        Hotkey::new(&[b'8' as u16], "waypoint", WID_RAT_BUILD_WAYPOINT),
        Hotkey::new(&[b'9' as u16], "station", WID_RAT_BUILD_STATION),
        Hotkey::new(&[b'S' as u16], "signal", WID_RAT_BUILD_SIGNALS),
        Hotkey::new(&[b'B' as u16], "bridge", WID_RAT_BUILD_BRIDGE),
        Hotkey::new(&[b'T' as u16], "tunnel", WID_RAT_BUILD_TUNNEL),
        Hotkey::new(&[b'R' as u16], "remove", WID_RAT_REMOVE),
        Hotkey::new(&[b'C' as u16], "convert", WID_RAT_CONVERT_RAIL),
    ],
    Some(BuildRailToolbarWindow::rail_toolbar_global_hotkeys),
);

impl WindowHandler for BuildRailToolbarWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        Self::clear_catchment(w);
        if settings_client().gui.link_terraform_toolbar.get() {
            let landscaping = WindowClass::WC_SCEN_LAND_GEN;
            close_window_by_id(landscaping, WindowNumber::from_base(0), false, 0);
        }
        close_select_station_window();
        w.base_close();
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }

        if !val_param_rail_type(shared(), self.railtype.get()) {
            /* Close toolbar if rail type is not available. */
            w.close(0);
            return;
        }

        let can_build = can_build_rail();
        for widget in CAN_BUILD_WIDGETS {
            w.set_widget_disabled_state(widget, !can_build);
        }
        if !can_build {
            Self::close_pickers();
        }
    }

    fn on_tooltip(
        &self,
        w: WindowRef,
        _pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        if can_build_rail() {
            return false;
        }

        if !CAN_BUILD_WIDGETS.contains(&widget) {
            return false;
        }

        let text = get_encoded_string(STR_TOOLBAR_DISABLED_NO_VEHICLE_AVAILABLE, &[]);
        gui_show_tooltips(Some(w), &text, close_cond);
        true
    }

    fn on_init(&self, w: WindowRef) {
        /* Configure the rail toolbar for the railtype. */
        let rti = get_rail_type_info(self.railtype.get());
        for (widget, sprite) in [
            (WID_RAT_BUILD_NS, rti.build_ns_rail()),
            (WID_RAT_BUILD_X, rti.build_x_rail()),
            (WID_RAT_BUILD_EW, rti.build_ew_rail()),
            (WID_RAT_BUILD_Y, rti.build_y_rail()),
            (WID_RAT_AUTORAIL, rti.auto_rail()),
            (WID_RAT_BUILD_DEPOT, rti.build_depot()),
            (WID_RAT_CONVERT_RAIL, rti.convert_rail()),
            (WID_RAT_BUILD_TUNNEL, rti.build_tunnel()),
        ] {
            w.core_widget(widget).set_sprite(sprite);
        }
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_RAT_CAPTION {
            let rti = get_rail_type_info(self.railtype.get());
            if rti.max_speed() > 0 {
                let name = Integer(rti.toolbar_caption().base().into());
                let speed = pack_velocity(rti.max_speed().into(), VehicleType::VEH_TRAIN);
                return get_string(STR_TOOLBAR_RAILTYPE_VELOCITY, [name, Integer(speed)]);
            }
            return get_string(rti.toolbar_caption(), []);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget < WID_RAT_BUILD_NS {
            return;
        }

        rail_gui().remove_button_clicked.set(false);
        let cursor = get_rail_type_info(cur_railtype()).cursor();
        let line = |direction| HighLightStyle::HT_LINE.with(direction);
        let area = HighLightStyle::HT_RECT.with(HighLightStyle::HT_DIAGONAL);
        /* Choose a tool that opens no window. */
        let choose = |cursor, mode| {
            handle_place_push_button(w, widget, cursor, mode);
            self.last_user_action.set(widget);
        };
        match widget {
            WID_RAT_BUILD_NS => choose(cursor.rail_ns(), line(HighLightStyle::HT_DIR_VL)),
            WID_RAT_BUILD_X => choose(cursor.rail_swne(), line(HighLightStyle::HT_DIR_X)),
            WID_RAT_BUILD_EW => choose(cursor.rail_ew(), line(HighLightStyle::HT_DIR_HL)),
            WID_RAT_BUILD_Y => choose(cursor.rail_nwse(), line(HighLightStyle::HT_DIR_Y)),
            WID_RAT_AUTORAIL => choose(cursor.autorail(), HighLightStyle::HT_RAIL),
            WID_RAT_DEMOLISH => choose(ANIMCURSOR_DEMOLISH, area),

            WID_RAT_BUILD_DEPOT => {
                let depot = cursor.depot();
                if handle_place_push_button(w, widget, depot, HighLightStyle::HT_RECT) {
                    show_build_train_depot_picker(w);
                    self.last_user_action.set(widget);
                }
            }

            WID_RAT_BUILD_WAYPOINT => {
                self.last_user_action.set(widget);
                let mode = HighLightStyle::HT_RECT;
                if handle_place_push_button(w, widget, SPR_CURSOR_WAYPOINT, mode) {
                    show_build_waypoint_picker(w);
                }
            }

            WID_RAT_BUILD_STATION => {
                let mode = HighLightStyle::HT_RECT;
                if handle_place_push_button(w, widget, SPR_CURSOR_RAIL_STATION, mode) {
                    show_station_builder(Some(w));
                    self.last_user_action.set(widget);
                }
            }

            WID_RAT_BUILD_SIGNALS => {
                self.last_user_action.set(widget);
                let mode = HighLightStyle::HT_RECT;
                let started = handle_place_push_button(w, widget, ANIMCURSOR_BUILDSIGNALS, mode);
                if started != ctrl_pressed() {
                    show_signal_builder(w);
                }
            }

            WID_RAT_BUILD_BRIDGE => choose(SPR_CURSOR_BRIDGE, HighLightStyle::HT_RECT),
            WID_RAT_BUILD_TUNNEL => choose(cursor.tunnel(), HighLightStyle::HT_SPECIAL),
            WID_RAT_REMOVE => build_rail_click_remove(w),
            WID_RAT_CONVERT_RAIL => choose(cursor.convert(), area),

            _ => not_reached(),
        }
        Self::update_remove_widget_status(w, widget);
        if ctrl_pressed() {
            rail_toolbar_ctrl_changed(w);
        }
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        mark_tile_dirty_by_tile(shared(), tile_virt_xy(THD.pos())); // redraw tile selection
        w.base_on_hotkey(hotkey)
    }

    fn on_place_object(&self, w: WindowRef, _pt: Point, tile: TileIndex) {
        let rail = |fixed: ViewportPlaceMethod| {
            vp_start_place_sizing(
                tile,
                fixed.with(ViewportPlaceMethod::VPM_RAILDIRS),
                ViewportDragDropSelectionProcess::DDSP_PLACE_RAIL,
            );
        };
        match self.last_user_action.get() {
            WID_RAT_BUILD_NS => rail(ViewportPlaceMethod::VPM_FIX_VERTICAL),
            WID_RAT_BUILD_X => rail(ViewportPlaceMethod::VPM_FIX_Y),
            WID_RAT_BUILD_EW => rail(ViewportPlaceMethod::VPM_FIX_HORIZONTAL),
            WID_RAT_BUILD_Y => rail(ViewportPlaceMethod::VPM_FIX_X),
            WID_RAT_AUTORAIL => rail(ViewportPlaceMethod::VPM_RAILDIRS),

            WID_RAT_DEMOLISH => place_proc_demolish_area(tile),

            WID_RAT_BUILD_DEPOT => {
                CmdBuildTrainDepot {
                    tile,
                    railtype: cur_railtype(),
                    dir: rail_gui().build_depot_direction.get(),
                }
                .post(
                    STR_ERROR_CAN_T_BUILD_TRAIN_DEPOT,
                    CommandCallback::CcRailDepot,
                );
            }

            WID_RAT_BUILD_WAYPOINT => place_rail_waypoint(tile),

            WID_RAT_BUILD_STATION => place_rail_station(tile),

            WID_RAT_BUILD_SIGNALS => vp_start_place_sizing(
                tile,
                ViewportPlaceMethod::VPM_SIGNALDIRS,
                ViewportDragDropSelectionProcess::DDSP_BUILD_SIGNALS,
            ),

            WID_RAT_BUILD_BRIDGE => self.place_rail_bridge(w, tile),

            WID_RAT_BUILD_TUNNEL => {
                rail_tunnel(tile).post(
                    STR_ERROR_CAN_T_BUILD_TUNNEL_HERE,
                    CommandCallback::CcBuildRailTunnel,
                );
            }

            WID_RAT_CONVERT_RAIL => vp_start_place_sizing(
                tile,
                ViewportPlaceMethod::VPM_X_AND_Y,
                ViewportDragDropSelectionProcess::DDSP_CONVERT_RAIL,
            ),

            _ => not_reached(),
        }
    }

    fn on_place_drag(
        &self,
        w: WindowRef,
        select_method: ViewportPlaceMethod,
        _select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
    ) {
        /* no dragging if you have pressed the convert button */
        if signal_window().is_some()
            && rail_gui().convert_signal_button.get()
            && w.is_widget_lowered(WID_RAT_BUILD_SIGNALS)
        {
            return;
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
                    TransportType::TRANSPORT_RAIL,
                    cur_railtype().to_underlying(),
                );
            }

            ViewportDragDropSelectionProcess::DDSP_PLACE_RAIL => handle_autodir_placement(),

            ViewportDragDropSelectionProcess::DDSP_BUILD_SIGNALS => handle_auto_signal_placement(),

            ViewportDragDropSelectionProcess::DDSP_DEMOLISH_AREA => {
                gui_place_proc_drag_xy(select_proc, start_tile, end_tile);
            }

            ViewportDragDropSelectionProcess::DDSP_CONVERT_RAIL => {
                CmdConvertRail {
                    tile: end_tile,
                    area_start: start_tile,
                    totype: cur_railtype(),
                    diagonal: ctrl_pressed(),
                }
                .post(STR_ERROR_CAN_T_CONVERT_RAIL, PLAY_SOUND);
            }

            ViewportDragDropSelectionProcess::DDSP_REMOVE_STATION
            | ViewportDragDropSelectionProcess::DDSP_BUILD_STATION => {
                Self::place_or_remove_station(w, select_method, start_tile, end_tile);
            }

            _ => not_reached(),
        }
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        Self::clear_catchment(w);

        w.raise_buttons(false);
        w.disable_widget(WID_RAT_REMOVE);
        w.set_widget_dirty(WID_RAT_REMOVE);

        Self::close_pickers();
        close_window_by_class(WindowClass::WC_BUILD_BRIDGE, 0);
    }

    fn on_place_presize(&self, _w: WindowRef, _pt: Point, tile: TileIndex) {
        let auto = DoCommandFlags::from_element(DoCommandFlag::Auto);
        rail_tunnel(tile).run(auto, |_, ()| ());
        let end_tile = get_build_tunnel_end_tile();
        let has_end = end_tile != TileIndex::from_base(0);
        vp_set_presize_range(tile, if has_end { end_tile } else { tile });
    }

    fn on_ctrl_state_change(&self, w: WindowRef) -> EventState {
        /* do not toggle Remove button by Ctrl when placing station */
        if !w.is_widget_lowered(WID_RAT_BUILD_STATION)
            && !w.is_widget_lowered(WID_RAT_BUILD_WAYPOINT)
            && rail_toolbar_ctrl_changed(w)
        {
            return EventState::ES_HANDLED;
        }
        EventState::ES_NOT_HANDLED
    }

    fn on_realtime_tick(&self, w: WindowRef, _delta_ms: u32) {
        if w.is_widget_lowered(WID_RAT_BUILD_WAYPOINT) {
            check_redraw_rail_waypoint_coverage(w);
        }
    }
}

/// The command that builds a tunnel of the toolbar's rail type.
fn rail_tunnel(start_tile: TileIndex) -> CmdBuildTunnel {
    CmdBuildTunnel {
        start_tile,
        transport_type: TransportType::TRANSPORT_RAIL,
        road_rail_type: cur_railtype().to_underlying(),
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_RAIL_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_RAT_CAPTION), set_text_style(TextColour::TC_WHITE, FontSize::FS_NORMAL),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_NS),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_RAIL_NS, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_TRACK),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_X),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_RAIL_NE, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_TRACK),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_EW),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_RAIL_EW, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_TRACK),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_Y),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_RAIL_NW, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_TRACK),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_AUTORAIL),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_AUTORAIL, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_AUTORAIL),

        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_toolbar_spacer_minimal_size(), end_container(),

        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_DEMOLISH),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_DYNAMITE, STR_TOOLTIP_DEMOLISH_BUILDINGS_ETC),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_DEPOT),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_DEPOT_RAIL, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_TRAIN_DEPOT_FOR_BUILDING),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_WAYPOINT),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_WAYPOINT, STR_RAIL_TOOLBAR_TOOLTIP_CONVERT_RAIL_TO_WAYPOINT),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_STATION),
                        set_fill(0, 1), set_toolbar_minimal_size(2), set_sprite_tip(SPR_IMG_RAIL_STATION, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_STATION),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_SIGNALS),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_RAIL_SIGNALS, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_SIGNALS),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_BRIDGE),
                        set_fill(0, 1), set_toolbar_minimal_size(2), set_sprite_tip(SPR_IMG_BRIDGE, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_BRIDGE),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_BUILD_TUNNEL),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_TUNNEL_RAIL, STR_RAIL_TOOLBAR_TOOLTIP_BUILD_RAILROAD_TUNNEL),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_REMOVE),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_REMOVE, STR_RAIL_TOOLBAR_TOOLTIP_TOGGLE_BUILD_REMOVE_FOR),
        nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_RAT_CONVERT_RAIL),
                        set_fill(0, 1), set_toolbar_minimal_size(1), set_sprite_tip(SPR_IMG_CONVERT_RAIL, STR_RAIL_TOOLBAR_TOOLTIP_CONVERT_RAIL),
    end_container(),
];

/// `_build_rail_desc`.
pub(crate) static BUILD_RAIL_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "toolbar_rail",
    (0, 0),
    WindowClass::WC_BUILD_TOOLBAR,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_RAIL_WIDGETS,
)
.with_hotkeys(&BUILD_RAIL_HOTKEYS);

/// `ShowBuildRailToolbar`: open the build rail toolbar window for a specific rail type.
///
/// If the terraform toolbar is linked to the toolbar, that window is also opened. `railtype` is the
/// rail type to open the window for. Returns the newly opened rail toolbar, or none if the toolbar
/// could not be opened.
pub(crate) fn show_build_rail_toolbar(railtype: RailType) -> Option<WindowRef> {
    if !CompanyRef::is_valid_id(local_company(shared())) {
        return None;
    }
    if !val_param_rail_type(shared(), railtype) {
        return None;
    }

    close_window_by_class(WindowClass::WC_BUILD_TOOLBAR, 0);
    set_cur_railtype(railtype);
    rail_gui().remove_button_clicked.set(false);
    Some(BuildRailToolbarWindow::open(railtype))
}

/// `TileArea(start, end)`.
pub(crate) fn area_between(start: TileIndex, end: TileIndex) -> TileArea {
    let map = World::new(shared()).dimensions;
    TileArea::from_corners(map, shared().map_size(), start, end)
}

/* TODO: For custom stations, respect their allowed platforms/lengths bitmasks!
 * --pasky */

/// `HandleStationPlacement`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the command takes the uint extents as uint8_t"
)]
fn handle_station_placement(start: TileIndex, end: TileIndex) {
    let ta = area_between(start, end);
    let mut numtracks = ta.w;
    let mut platlength = ta.h;

    if station_gui().axis.get() == Axis::AXIS_X {
        std::mem::swap(&mut numtracks, &mut platlength);
    }

    let proc = BuildRailStation::new(ta.tile, numtracks as u8, platlength as u8);
    show_select_station_if_needed(ta, proc);
}

/// `StationPickerCallbacks` and `WaypointPickerCallbacks`: what they have in common, for the
/// classes that `offers` accepts.
trait StationSpecCallbacks {
    /// Whether the picker offers a class: `IsWaypointClass(cls)`, or its negation.
    fn offers(cls_id: i32) -> bool;

    /// `IsActive`.
    fn has_active_class() -> bool {
        (0..(STATION_CLASS_ITEMS.get_class_count)()).any(|cls_id| {
            Self::offers(cls_id) && StationSpecRef::iterate_class(cls_id).any(|_| true)
        })
    }

    /// `HasClassChoice`.
    fn has_choice_of_classes() -> bool {
        let classes = 0..(STATION_CLASS_ITEMS.get_class_count)();
        classes.filter(|&cls_id| Self::offers(cls_id)).count() > 1
    }

    /// `GetClassName`.
    fn offered_class_name(id: i32) -> StringID {
        if Self::offers(id) {
            station_class_name(id)
        } else {
            StringID::INVALID_STRING_ID
        }
    }
}

/// `sel_type = id`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "sel_type is a uint16_t"
)]
const fn station_type_index(id: i32) -> u16 {
    id as u16
}

/// `StationPickerCallbacks`.
struct StationPickerCallbacks;

impl StationSpecCallbacks for StationPickerCallbacks {
    fn offers(cls_id: i32) -> bool {
        !is_station_class_for_waypoints(cls_id)
    }
}

impl PickerCallbacks for StationPickerCallbacks {
    fn picker(&self) -> &'static Picker {
        &STATION_PICKER
    }

    fn get_feature(&self) -> GrfSpecFeature {
        GrfSpecFeature::GSF_STATIONS
    }

    fn get_class_tooltip(&self) -> StringID {
        STR_PICKER_STATION_CLASS_TOOLTIP
    }
    fn get_type_tooltip(&self) -> StringID {
        STR_PICKER_STATION_TYPE_TOOLTIP
    }

    fn is_active(&self) -> bool {
        Self::has_active_class()
    }

    fn has_class_choice(&self) -> bool {
        Self::has_choice_of_classes()
    }
    fn get_class_count(&self) -> i32 {
        (STATION_CLASS_ITEMS.get_class_count)()
    }

    fn get_selected_class(&self) -> i32 {
        station_gui().class.get().to_underlying().into()
    }
    fn set_selected_class(&self, id: i32) {
        station_gui().class.set(station_class_index(id));
    }

    fn get_class_name(&self, id: i32) -> StringID {
        Self::offered_class_name(id)
    }

    fn get_selected_type(&self) -> i32 {
        station_gui().r#type.get().into()
    }
    fn set_selected_type(&self, id: i32) {
        station_gui().r#type.set(station_type_index(id));
    }

    fn get_type_count(&self, cls_id: i32) -> i32 {
        (STATION_CLASS_ITEMS.get_type_count)(cls_id)
    }
    fn get_picker_item(&self, cls_id: i32, id: i32) -> PickerItem {
        (STATION_CLASS_ITEMS.get_picker_item)(cls_id, id)
    }

    fn get_type_name(&self, cls_id: i32, id: i32) -> StringID {
        StationSpecRef::of_class(cls_id, id)
            .map_or(STR_STATION_CLASS_DFLT_STATION, StationSpecRef::name)
    }

    fn get_type_badges(&self, cls_id: i32, id: i32) -> BadgeSpan {
        StationSpecRef::of_class(cls_id, id).map_or(BadgeSpan::EMPTY, StationSpecRef::badges)
    }

    fn is_type_available(&self, cls_id: i32, id: i32) -> bool {
        is_station_available(StationSpecRef::of_class(cls_id, id))
    }

    fn draw_type(&self, x: i32, y: i32, cls_id: i32, id: i32) {
        let axis = station_gui().axis.get();
        let class = station_class_index(cls_id);
        draw_station(x, y, axis, class, station_type_index(id));
    }

    fn used_items(&self) -> PickerItems {
        used_station_items()
    }

    fn update_saved_items(&self, src: &PickerItems) -> PickerItems {
        (STATION_CLASS_ITEMS.update_saved_items)(src)
    }
}

/// Draw a type of station of the toolbar's rail type, or that of the original.
fn draw_station(x: i32, y: i32, axis: Axis, class: StationClassID, spec_index: u16) {
    if !draw_station_tile(x, y, cur_railtype(), axis, class, spec_index.into()) {
        station_picker_draw_sprite(
            x,
            y,
            StationType::Rail,
            cur_railtype(),
            RoadType::INVALID_ROADTYPE,
            2 + axis.to_underlying(),
        );
    }
}

/// `StationClass::Get(_station_gui.sel_class)->GetSpec(_station_gui.sel_type)`.
fn selected_station_spec() -> Option<StationSpecRef> {
    let selection = station_gui();
    StationSpecRef::of_class(
        selection.class.get().to_underlying().into(),
        selection.r#type.get().into(),
    )
}

/// One of the two sizes of a station, a row of buttons in the station picker.
struct StationSize {
    /// The setting that holds the chosen number.
    setting: fn(&GUISettings) -> &Cell<u8>,
    /// The bitmask of the numbers that a spec does not allow.
    disallowed: fn(StationSpecRef) -> u8,
    /// The widget before the button of the number 1.
    begin: WidgetID,
}

/// `station_numtracks`, the number of tracks.
const NUM_TRACKS: StationSize = StationSize {
    setting: |gui| &gui.station_numtracks,
    disallowed: StationSpecRef::disallowed_platforms,
    begin: WID_BRAS_PLATFORM_NUM_BEGIN,
};

/// `station_platlength`, the length of the platforms.
const PLATFORM_LENGTH: StationSize = StationSize {
    setting: |gui| &gui.station_platlength,
    disallowed: StationSpecRef::disallowed_lengths,
    begin: WID_BRAS_PLATFORM_LEN_BEGIN,
};

impl StationSize {
    /// The setting.
    fn number(&self) -> &'static Cell<u8> {
        (self.setting)(&settings_client().gui)
    }

    /// The button of the chosen number.
    fn button(&self) -> WidgetID {
        WidgetID::from(self.number().get()) + self.begin
    }

    /// Whether the spec does not allow the chosen number.
    fn is_disallowed(&self, statspec: StationSpecRef) -> bool {
        has_bit(
            (self.disallowed)(statspec),
            self.number().get().wrapping_sub(1),
        )
    }

    /// If the current number is not allowed after selecting a new station class/type, take the first
    /// one that is. If none is, take 1 and lower no button.
    fn check_selected(&self, w: WindowRef, statspec: StationSpecRef) {
        if self.is_disallowed(statspec) {
            w.set_widget_lowered_state(self.button(), false);
            self.number().set(1);
            if (self.disallowed)(statspec) != u8::MAX {
                while self.is_disallowed(statspec) {
                    self.number().set(self.number().get().wrapping_add(1));
                }
                w.lower_widget(self.button());
            }
        }
    }

    /// If the previously selected number is invalid, take the first allowed one of the seven
    /// buttons, if there is one.
    fn correct(&self, w: WindowRef, statspec: Option<StationSpecRef>) {
        let Some(statspec) = statspec.filter(|&statspec| self.is_disallowed(statspec)) else {
            return;
        };
        let allowed = (0..7).find(|&i| !has_bit((self.disallowed)(statspec), i));
        if let Some(i) = allowed {
            w.set_widget_lowered_state(self.button(), false);
            self.number().set(i + 1);
        }
    }

    /// A click on the button `widget` of this size, which corrects the `other`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the number of a button is 1 to 7"
    )]
    fn choose(&self, w: WindowRef, widget: WidgetID, other: &Self) {
        w.set_widget_lowered_state(self.button(), false);
        w.set_widget_lowered_state(WID_BRAS_PLATFORM_DRAG_N_DROP, false);

        self.number().set((widget - self.begin) as u8);
        settings_client().gui.station_dragdrop.set(false);

        other.correct(w, selected_station_spec());

        w.lower_widget(NUM_TRACKS.button());
        w.lower_widget(PLATFORM_LENGTH.button());
    }
}

/// `BuildRailStationWindow`.
struct BuildRailStationWindow {
    picker: PickerWindow,
    _timers: PickerTimers<Self>,
    /// Height of the coverage texts.
    coverage_height: Cell<u32>,
}

impl HasPicker for BuildRailStationWindow {
    fn picker(&self) -> &PickerWindow {
        &self.picker
    }
}

impl BuildRailStationWindow {
    /// `CheckSelectedSize`: verify whether the currently selected station size is allowed after
    /// selecting a new station class/type. If not, change the station size variables
    /// (`station_numtracks` and `station_platlength`). `statspec` is the specification of the new
    /// station class/type.
    fn check_selected_size(w: WindowRef, statspec: Option<StationSpecRef>) {
        let Some(statspec) = statspec else {
            return;
        };
        if settings_client().gui.station_dragdrop.get() {
            return;
        }

        /* If current number of tracks is not allowed, make it as big as possible */
        NUM_TRACKS.check_selected(w, statspec);
        PLATFORM_LENGTH.check_selected(w, statspec);
    }

    /// The constructor.
    fn open(parent: Option<WindowRef>) -> WindowRef {
        new_window(
            &STATION_BUILDER_DESC,
            |w| Self {
                picker: PickerWindow::new(&StationPickerCallbacks),
                _timers: PickerTimers::new(w),
                coverage_height: Cell::new(
                    (2 * get_height(FontSize::FS_NORMAL) + widget_dimensions().vsep_normal)
                        .cast_unsigned(),
                ),
            },
            |this, w| {
                if let Some(parent) = parent {
                    w.set_parent(Some(parent));
                }
                this.picker.construct_window::<Self>(w, RAIL_WINDOW);
            },
        )
    }

    /// Lower the button for whether to show the coverage.
    fn show_coverage_buttons(w: WindowRef) {
        let show = settings_client().gui.station_show_coverage.get();
        w.set_widget_lowered_state(WID_BRAS_HIGHLIGHT_OFF, !show);
        w.set_widget_lowered_state(WID_BRAS_HIGHLIGHT_ON, show);
    }

    /// The end of a click that changes where a station goes.
    fn changed(w: WindowRef) {
        snd_click_beep();
        w.set_dirty();
        close_select_station_window();
    }

    /// A click on the button for dragging.
    fn on_click_drag_n_drop(w: WindowRef) {
        let dragdrop = &settings_client().gui.station_dragdrop;
        dragdrop.set(!dragdrop.get());

        w.toggle_widget_lowered_state(WID_BRAS_PLATFORM_DRAG_N_DROP);

        /* get the first allowed length/number of platforms */
        let statspec = selected_station_spec();
        PLATFORM_LENGTH.correct(w, statspec);
        NUM_TRACKS.correct(w, statspec);

        w.set_widget_lowered_state(NUM_TRACKS.button(), !dragdrop.get());
        w.set_widget_lowered_state(PLATFORM_LENGTH.button(), !dragdrop.get());
        Self::changed(w);
    }

    /// `BuildRailStationGlobalHotkeys`: handler for global hotkeys of the window. Returns
    /// `ES_HANDLED` if hotkey was accepted.
    extern "C" fn build_rail_station_global_hotkeys(hotkey: i32) -> EventState {
        if game_mode() == GameMode::GM_MENU {
            return EventState::ES_NOT_HANDLED;
        }
        show_station_builder(rail_toolbar()).on_hotkey(hotkey)
    }
}

/// `BuildRailStationWindow::hotkeys`.
static BUILD_RAIL_STATION_HOTKEYS: HotkeyList = HotkeyList::new(
    "buildrailstation",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        PCWHK_FOCUS_FILTER_BOX,
    )],
    Some(BuildRailStationWindow::build_rail_station_global_hotkeys),
);

impl WindowHandler for BuildRailStationWindow {
    fn on_init(&self, w: WindowRef) {
        let axis = station_gui().axis.get();
        w.lower_widget(WID_BRAS_PLATFORM_DIR_X + WidgetID::from(axis.to_underlying()));
        if settings_client().gui.station_dragdrop.get() {
            w.lower_widget(WID_BRAS_PLATFORM_DRAG_N_DROP);
        } else {
            w.lower_widget(NUM_TRACKS.button());
            w.lower_widget(PLATFORM_LENGTH.button());
        }
        Self::show_coverage_buttons(w);

        self.picker.on_init(w);
    }

    fn close(&self, w: WindowRef, _data: i32) {
        close_select_station_window();
        self.picker.close(w, 0);
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if gui_scope {
            Self::check_selected_size(w, selected_station_spec());
        }

        self.picker.on_invalidate_data(w, data, gui_scope);
    }

    fn on_paint(&self, w: WindowRef) {
        let statspec = selected_station_spec();
        let gui = &settings_client().gui;

        if gui.station_dragdrop.get() {
            set_tile_select_size(1, 1);
        } else if !rail_gui().remove_button_clicked.get() {
            select_station_size();
        }

        let station = &settings_game().station;
        let rad = if station.modified_catchment.get() {
            CA_TRAIN
        } else {
            CA_UNMODIFIED
        }
        .cast_signed();

        if gui.station_show_coverage.get() {
            let offs = Point { x: -rad, y: -rad };
            let size = Point {
                x: 2 * rad,
                y: 2 * rad,
            };
            set_tile_select_big_size(offs, size);
        }

        for bits in 0..7 {
            let disable = bits >= station.station_spread.get();
            for (size, first) in [
                (&NUM_TRACKS, WID_BRAS_PLATFORM_NUM_1),
                (&PLATFORM_LENGTH, WID_BRAS_PLATFORM_LEN_1),
            ] {
                let disallowed =
                    statspec.is_some_and(|statspec| has_bit((size.disallowed)(statspec), bits));
                w.set_widget_disabled_state(WidgetID::from(bits) + first, disallowed || disable);
            }
        }

        w.draw_widgets();

        if w.is_shaded() {
            return;
        }
        /* 'Accepts' and 'Supplies' texts. */
        let texts = w.widget(WID_BRAS_COVERAGE_TEXTS);
        let mut r = texts
            .expect("the window has the box of texts")
            .get_current_rect();
        let bottom = r.bottom;
        r.bottom = i32::MAX; // Allow overflow as we want to know the required height.
        if let Some(statspec) = statspec {
            r.top = draw_badge_name_list(r, statspec.badges());
        }
        let all = StationCoverageType::SCT_ALL;
        r.top =
            draw_station_coverage_area_text(r, all, rad, false) + widget_dimensions().vsep_normal;
        r.top = draw_station_coverage_area_text(r, all, rad, true);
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

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_BRAS_PLATFORM_DIR_X | WID_BRAS_PLATFORM_DIR_Y => {
                size.size = preview_size(PREVIEW_WIDTH, PREVIEW_HEIGHT);
            }

            WID_BRAS_COVERAGE_TEXTS => size.size.height = self.coverage_height.get(),

            _ => self.picker.update_widget_size(widget, size),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        let axis = match widget {
            /* Set up a clipping area for the '/' station preview */
            WID_BRAS_PLATFORM_DIR_X => Axis::AXIS_X,
            /* Set up a clipping area for the '\' station preview */
            WID_BRAS_PLATFORM_DIR_Y => Axis::AXIS_Y,
            _ => return self.picker.draw_widget(w, r, widget),
        };
        let ir = r.shrink(widget_dimensions().bevel);
        draw_clipped_to(ir, || {
            let x = (ir.width() - scale_sprite_trad(PREVIEW_WIDTH)) / 2
                + scale_sprite_trad(PREVIEW_LEFT);
            let y = i32::midpoint(ir.height(), scale_sprite_trad(PREVIEW_HEIGHT))
                - scale_sprite_trad(PREVIEW_BOTTOM);
            let selection = station_gui();
            draw_station(x, y, axis, selection.class.get(), selection.r#type.get());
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
            WID_BRAS_PLATFORM_DIR_X | WID_BRAS_PLATFORM_DIR_Y => {
                let axis = &station_gui().axis;
                let button =
                    |axis: Axis| WID_BRAS_PLATFORM_DIR_X + WidgetID::from(axis.to_underlying());
                w.set_widget_lowered_state(button(axis.get()), false);
                axis.set(if widget == WID_BRAS_PLATFORM_DIR_X {
                    Axis::AXIS_X
                } else {
                    Axis::AXIS_Y
                });
                w.lower_widget(button(axis.get()));
                Self::changed(w);
            }

            WID_BRAS_PLATFORM_NUM_1..=WID_BRAS_PLATFORM_NUM_7 => {
                NUM_TRACKS.choose(w, widget, &PLATFORM_LENGTH);
                Self::changed(w);
            }

            WID_BRAS_PLATFORM_LEN_1..=WID_BRAS_PLATFORM_LEN_7 => {
                PLATFORM_LENGTH.choose(w, widget, &NUM_TRACKS);
                Self::changed(w);
            }

            WID_BRAS_PLATFORM_DRAG_N_DROP => Self::on_click_drag_n_drop(w),

            WID_BRAS_HIGHLIGHT_OFF | WID_BRAS_HIGHLIGHT_ON => {
                let show = widget != WID_BRAS_HIGHLIGHT_OFF;
                settings_client().gui.station_show_coverage.set(show);

                Self::show_coverage_buttons(w);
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

/// The size of a button with a picture of this size.
pub(crate) fn preview_size(width: i32, height: i32) -> Dimension {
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

/// A distance of `WidgetDimensions::unscaled`, as `SetPIP` takes it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original's conversion of the distance to uint8_t"
)]
pub(crate) const fn pip(distance: i32) -> u8 {
    distance as u8
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_STATION_BUILDER_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_STATION_BUILD_RAIL_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_DARK_GREEN),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_function(|| Some(make_picker_class_widgets())),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
                ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_picker), 0), set_padding_rect(WidgetDimensions::UNSCALED.picker),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_minimal_size(144, 11), set_fill(1, 0), set_string_tip(STR_STATION_BUILD_ORIENTATION, STR_NULL),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_DIR_X), set_fill(0, 0), set_tool_tip(STR_STATION_BUILD_RAILROAD_ORIENTATION_TOOLTIP), end_container(),
                        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_DIR_Y), set_fill(0, 0), set_tool_tip(STR_STATION_BUILD_RAILROAD_ORIENTATION_TOOLTIP), end_container(),
                    end_container(),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_minimal_size(144, 11), set_fill(1, 0), set_string_tip(STR_STATION_BUILD_NUMBER_OF_TRACKS, STR_NULL),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_NUM_1), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_1, STR_STATION_BUILD_NUMBER_OF_TRACKS_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_NUM_2), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_2, STR_STATION_BUILD_NUMBER_OF_TRACKS_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_NUM_3), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_3, STR_STATION_BUILD_NUMBER_OF_TRACKS_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_NUM_4), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_4, STR_STATION_BUILD_NUMBER_OF_TRACKS_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_NUM_5), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_5, STR_STATION_BUILD_NUMBER_OF_TRACKS_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_NUM_6), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_6, STR_STATION_BUILD_NUMBER_OF_TRACKS_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_NUM_7), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_7, STR_STATION_BUILD_NUMBER_OF_TRACKS_TOOLTIP),
                    end_container(),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_minimal_size(144, 11), set_fill(1, 0), set_string_tip(STR_STATION_BUILD_PLATFORM_LENGTH, STR_NULL),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_LEN_1), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_1, STR_STATION_BUILD_PLATFORM_LENGTH_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_LEN_2), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_2, STR_STATION_BUILD_PLATFORM_LENGTH_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_LEN_3), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_3, STR_STATION_BUILD_PLATFORM_LENGTH_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_LEN_4), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_4, STR_STATION_BUILD_PLATFORM_LENGTH_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_LEN_5), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_5, STR_STATION_BUILD_PLATFORM_LENGTH_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_LEN_6), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_6, STR_STATION_BUILD_PLATFORM_LENGTH_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_LEN_7), set_aspect(1.25, AspectFlags::from_element(AspectFlag::ResizeX)), set_string_tip(STR_BLACK_7, STR_STATION_BUILD_PLATFORM_LENGTH_TOOLTIP),
                    end_container(),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_PLATFORM_DRAG_N_DROP), set_minimal_size(75, 12), set_string_tip(STR_STATION_BUILD_DRAG_DROP, STR_STATION_BUILD_DRAG_DROP_TOOLTIP),
                    end_container(),
                    nwidget(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR), set_string_tip(STR_STATION_BUILD_COVERAGE_AREA_TITLE, STR_NULL), set_fill(1, 0),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_HIGHLIGHT_OFF), set_minimal_size(60, 12), set_string_tip(STR_STATION_BUILD_COVERAGE_OFF, STR_STATION_BUILD_COVERAGE_AREA_OFF_TOOLTIP),
                        nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAS_HIGHLIGHT_ON), set_minimal_size(60, 12), set_string_tip(STR_STATION_BUILD_COVERAGE_ON, STR_STATION_BUILD_COVERAGE_AREA_ON_TOOLTIP),
                    end_container(),
                    nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_BRAS_COVERAGE_TEXTS), set_fill(1, 1), set_resize(1, 0), set_minimal_text_lines(2, 0, FontSize::FS_NORMAL),
                end_container(),
            end_container(),
        end_container(),
        nwidget_function(|| Some(make_picker_type_widgets())),
    end_container(),
];

/// `_station_builder_desc`: high level window description of the station-build window (default &
/// newGRF).
pub(crate) static STATION_BUILDER_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_station_rail",
    (0, 0),
    WindowClass::WC_BUILD_STATION,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_STATION_BUILDER_WIDGETS,
)
.with_hotkeys(&BUILD_RAIL_STATION_HOTKEYS);

/// `ShowStationBuilder`: open station build window.
fn show_station_builder(parent: Option<WindowRef>) -> WindowRef {
    BuildRailStationWindow::open(parent)
}

/// `SIGTYPE_END`, the number of signals in a row of the signal window.
const SIGNALS_IN_ROW: WidgetID = SignalType::SIGTYPE_END.to_underlying() as WidgetID;

/// `IsInsideMM(widget, min, max)`.
#[expect(
    clippy::cast_sign_loss,
    reason = "IsInsideMM takes the int widgets as size_t"
)]
pub(crate) const fn is_widget_inside(widget: WidgetID, min: WidgetID, max: WidgetID) -> bool {
    is_inside_mm(widget as usize, min as usize, max as usize)
}

/// Whether a widget is the button of a signal: first the semaphores by their type, then the light
/// signals.
const fn is_signal_widget(widget: WidgetID) -> bool {
    is_widget_inside(widget, WID_BS_SEMAPHORE_NORM, WID_BS_ELECTRIC_PBS_OWAY + 1)
}

/// Whether a widget is the button of a depot.
const fn is_depot_widget(widget: WidgetID) -> bool {
    is_widget_inside(widget, WID_BRAD_DEPOT_NE, WID_BRAD_DEPOT_NW + 1)
}

/// The type and the variant of the signal on a button.
#[expect(clippy::cast_sign_loss, reason = "the remainder is a type of signal")]
fn signal_of_widget(widget: WidgetID) -> (SignalType, SignalVariant) {
    let r#type = (widget - WID_BS_SEMAPHORE_NORM) % SIGNALS_IN_ROW;
    // SignalVariant order is reversed compared to the widgets.
    let variant = if widget >= WID_BS_ELECTRIC_NORM {
        SignalVariant::SIG_ELECTRIC
    } else {
        SignalVariant::SIG_SEMAPHORE
    };
    (SignalType::from_underlying(r#type as u8), variant)
}

/// The button of the selected signal.
fn selected_signal_widget() -> WidgetID {
    let state = rail_gui();
    let row = if state.cur_signal_variant.get() == SignalVariant::SIG_ELECTRIC {
        WID_BS_ELECTRIC_NORM
    } else {
        WID_BS_SEMAPHORE_NORM
    };
    row + WidgetID::from(state.cur_signal_type.get().to_underlying())
}

/// `BuildSignalWindow`.
struct BuildSignalWindow {
    /// Maximum size of signal GUI sprites.
    sig_sprite_size: Cell<Dimension>,
    /// Maximum extent of signal GUI sprite from reference point towards bottom.
    sig_sprite_bottom_offset: Cell<i32>,
}

impl BuildSignalWindow {
    /// The constructor.
    fn open(parent: WindowRef) -> WindowRef {
        new_window(
            &SIGNAL_BUILDER_DESC,
            |_| Self {
                sig_sprite_size: Cell::new(Dimension::default()),
                sig_sprite_bottom_offset: Cell::new(0),
            },
            |this, w| {
                w.set_parent(Some(parent));
                w.create_nested_tree();
                Self::set_signal_ui_mode(w);
                w.finish_init_nested(RAIL_WINDOW);
                this.on_invalidate_data(w, 0, true);
            },
        )
    }

    /// `DrawSignalSprite`: draw dynamic a signal-sprite in a button in the signal GUI. `image` is
    /// the sprite to draw.
    fn draw_signal_sprite(&self, r: Rect, image: SpriteID) {
        let (sprite_size, offset) = get_sprite_size(image, gui_zoom());
        let ir = r.shrink(widget_dimensions().imgbtn);
        let width = sprite_size
            .width
            .wrapping_add_signed(offset.x.wrapping_neg());
        // centered
        let x = centre_bounds(ir.left, ir.right, width.cast_signed()) - offset.x;
        // aligned to bottom
        let height = ir
            .height()
            .cast_unsigned()
            .wrapping_add(self.sig_sprite_size.get().height);
        let y = (ir.top - self.sig_sprite_bottom_offset.get()).wrapping_add_unsigned(height / 2);

        draw_sprite(image, PAL_NONE, x, y, None, gui_zoom());
    }

    /// `SetSignalUIMode`: show or hide buttons for non-path signals in the signal GUI.
    fn set_signal_ui_mode(w: WindowRef) {
        let show_all = SignalGUISettings::SIGNAL_GUI_ALL.to_underlying();
        let show_non_path_signals = settings_client().gui.signal_gui_mode.get() == show_all;

        let plane = if show_non_path_signals { 0 } else { SZSP_NONE };
        w.set_displayed_plane(WID_BS_BLOCK_SEL, plane);
        w.set_displayed_plane(WID_BS_BLOCK_SPACER_SEL, plane);
    }

    /// A click on a signal.
    fn on_click_signal(w: WindowRef, widget: WidgetID) {
        w.set_widget_lowered_state(selected_signal_widget(), false);

        let state = rail_gui();
        let (sigtype, variant) = signal_of_widget(widget);
        state.cur_signal_type.set(sigtype);
        state.cur_signal_variant.set(variant);

        /* Update default (last-used) signal type in config file. */
        settings_client().gui.default_signal_type.set(sigtype);

        /* If 'remove' button of rail build toolbar is active, disable it. */
        if state.remove_button_clicked.get()
            && let Some(w) = rail_toolbar()
        {
            toggle_rail_button_remove(w);
        }

        snd_click_beep();
    }

    /// Change the distance of signals that are dragged, which the game options show.
    fn set_density(density: u8) {
        settings_client().gui.drag_signals_density.set(density);
        set_window_dirty(WindowClass::WC_GAME_OPTIONS, WN_GAME_OPTIONS_GAME_SETTINGS);
    }
}

impl WindowHandler for BuildSignalWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        rail_gui().convert_signal_button.set(false);
        picker_window_base_close(w);
    }

    fn on_init(&self, _w: WindowRef) {
        /* Calculate maximum signal sprite size. */
        let mut size = Dimension::default();
        let mut bottom_offset = 0;
        let rti = get_rail_type_info(cur_railtype());
        let types =
            SignalType::SIGTYPE_BLOCK.to_underlying()..SignalType::SIGTYPE_END.to_underlying();
        for r#type in types {
            for variant in [SignalVariant::SIG_ELECTRIC, SignalVariant::SIG_SEMAPHORE] {
                for lowered in [false, true] {
                    let image =
                        rti.signal_sprite(SignalType::from_underlying(r#type), variant, lowered);
                    let (sprite_size, offset) = get_sprite_size(image, gui_zoom());
                    // The original compares the sizes as `int`.
                    let larger = |size: u32, extent: u32, offset: i32| {
                        let extent = extent.wrapping_add_signed(offset.wrapping_neg());
                        size.cast_signed().max(extent.cast_signed()).cast_unsigned()
                    };
                    bottom_offset = bottom_offset.max(sprite_size.height.cast_signed());
                    size.width = larger(size.width, sprite_size.width, offset.x);
                    size.height = larger(size.height, sprite_size.height, offset.y);
                }
            }
        }
        self.sig_sprite_size.set(size);
        self.sig_sprite_bottom_offset.set(bottom_offset);
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_BS_DRAG_SIGNALS_DENSITY_LABEL {
            /* Two digits for signals density. */
            let digits = 2 * u32::from(get_digit_width(FontSize::FS_NORMAL));
            let framerect = widget_dimensions().framerect.horizontal();
            let width = digits
                .wrapping_add(size.padding.width)
                .wrapping_add(framerect);
            size.size.width = size.size.width.max(width);
        } else if is_signal_widget(widget) {
            let sprite = self.sig_sprite_size.get();
            let width = sprite.width.wrapping_add(size.padding.width);
            let height = sprite.height.wrapping_add(size.padding.height);
            size.size.width = size.size.width.max(width);
            size.size.height = size.size.height.max(height);
        }
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_BS_DRAG_SIGNALS_DENSITY_LABEL {
            let density = settings_client().gui.drag_signals_density.get();
            return get_string(STR_JUST_INT, [Integer(density.into())]);
        }
        WindowRef::base_get_widget_string(stringid)
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if is_signal_widget(widget) {
            /* Extract signal from widget number. */
            let (r#type, var) = signal_of_widget(widget);
            let rti = get_rail_type_info(cur_railtype());
            let sprite = rti.signal_sprite(r#type, var, w.is_widget_lowered(widget));

            self.draw_signal_sprite(r, sprite);
        }
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        let density = settings_client().gui.drag_signals_density.get();
        match widget {
            WID_BS_SEMAPHORE_NORM..=WID_BS_ELECTRIC_PBS_OWAY => Self::on_click_signal(w, widget),

            WID_BS_CONVERT => {
                let convert = &rail_gui().convert_signal_button;
                convert.set(!convert.get());
                snd_click_beep();
            }

            WID_BS_DRAG_SIGNALS_DENSITY_DECREASE if density > 1 => Self::set_density(density - 1),
            WID_BS_DRAG_SIGNALS_DENSITY_INCREASE if density < 20 => Self::set_density(density + 1),

            _ => {}
        }

        w.invalidate_data(0, true);
    }

    /// Some data on this window has become invalid.
    fn on_invalidate_data(&self, w: WindowRef, _data: i32, gui_scope: bool) {
        if !gui_scope {
            return;
        }
        w.lower_widget(selected_signal_widget());

        let convert = rail_gui().convert_signal_button.get();
        w.set_widget_lowered_state(WID_BS_CONVERT, convert);

        let density = settings_client().gui.drag_signals_density.get();
        w.set_widget_disabled_state(WID_BS_DRAG_SIGNALS_DENSITY_DECREASE, density == 1);
        w.set_widget_disabled_state(WID_BS_DRAG_SIGNALS_DENSITY_INCREASE, density == 20);
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_SIGNAL_BUILDER_WIDGETS: &[NWidgetPart] = &[
    /* Title bar and buttons. */
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN, WID_BS_CAPTION), set_string_tip(STR_BUILD_SIGNAL_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),

    /* Container for both signal groups, spacers, and convert/autofill buttons. */
    ncontainer(WidgetType::NWID_HORIZONTAL),
        /* Block signals (can be hidden). */
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_BS_BLOCK_SEL),
            ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
                /* Semaphore block signals. */
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_SEMAPHORE_NORM), set_tool_tip(STR_BUILD_SIGNAL_SEMAPHORE_NORM_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_SEMAPHORE_ENTRY), set_tool_tip(STR_BUILD_SIGNAL_SEMAPHORE_ENTRY_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_SEMAPHORE_EXIT), set_tool_tip(STR_BUILD_SIGNAL_SEMAPHORE_EXIT_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_SEMAPHORE_COMBO), set_tool_tip(STR_BUILD_SIGNAL_SEMAPHORE_COMBO_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                end_container(),
                /* Electric block signals. */
                ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_ELECTRIC_NORM), set_tool_tip(STR_BUILD_SIGNAL_ELECTRIC_NORM_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_ELECTRIC_ENTRY), set_tool_tip(STR_BUILD_SIGNAL_ELECTRIC_ENTRY_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_ELECTRIC_EXIT), set_tool_tip(STR_BUILD_SIGNAL_ELECTRIC_EXIT_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_ELECTRIC_COMBO), set_tool_tip(STR_BUILD_SIGNAL_ELECTRIC_COMBO_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                end_container(),
            end_container(),
        end_container(),

        /* Divider (only shown if block signals visible). */
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_BS_BLOCK_SPACER_SEL),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_fill(0, 0), set_toolbar_spacer_minimal_size(), end_container(),
        end_container(),

        /* Path signals. */
        ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
            /* Semaphore path signals. */
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_SEMAPHORE_PBS), set_tool_tip(STR_BUILD_SIGNAL_SEMAPHORE_PBS_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_SEMAPHORE_PBS_OWAY), set_tool_tip(STR_BUILD_SIGNAL_SEMAPHORE_PBS_OWAY_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
            end_container(),
            /* Electric path signals. */
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, EQUAL_SIZE),
                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_ELECTRIC_PBS), set_tool_tip(STR_BUILD_SIGNAL_ELECTRIC_PBS_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
                nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN, WID_BS_ELECTRIC_PBS_OWAY), set_tool_tip(STR_BUILD_SIGNAL_ELECTRIC_PBS_OWAY_TOOLTIP), set_toolbar_minimal_size(1), end_container(),
            end_container(),
        end_container(),

        /* Convert/autofill buttons. */
        ncontainer_flags(WidgetType::NWID_VERTICAL, EQUAL_SIZE),
            nwidget_id(WidgetType::WWT_IMGBTN, Colours::COLOUR_DARK_GREEN, WID_BS_CONVERT), set_sprite_tip(SPR_IMG_SIGNAL_CONVERT, STR_BUILD_SIGNAL_CONVERT_TOOLTIP), set_fill(0, 1),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN), set_tool_tip(STR_BUILD_SIGNAL_DRAG_SIGNALS_DENSITY_TOOLTIP), set_fill(0, 1),
                ncontainer(WidgetType::NWID_VERTICAL), set_padding_all(2), set_pip_ratio(1, 0, 1),
                    nwidget_id(WidgetType::WWT_LABEL, Colours::INVALID_COLOUR, WID_BS_DRAG_SIGNALS_DENSITY_LABEL), set_tool_tip(STR_BUILD_SIGNAL_DRAG_SIGNALS_DENSITY_TOOLTIP), set_text_style(TextColour::TC_ORANGE, FontSize::FS_NORMAL), set_fill(1, 1),
                    ncontainer(WidgetType::NWID_HORIZONTAL), set_pip_ratio(1, 0, 1),
                        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_BS_DRAG_SIGNALS_DENSITY_DECREASE), set_minimal_size(9, 12), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_DECREASE, STR_BUILD_SIGNAL_DRAG_SIGNALS_DENSITY_DECREASE_TOOLTIP),
                        nwidget_id(WidgetType::WWT_PUSHARROWBTN, Colours::COLOUR_GREY, WID_BS_DRAG_SIGNALS_DENSITY_INCREASE), set_minimal_size(9, 12), set_arrow_widget_type_tip(ArrowWidgetValues::AWV_INCREASE, STR_BUILD_SIGNAL_DRAG_SIGNALS_DENSITY_INCREASE_TOOLTIP),
                    end_container(),
                end_container(),
            end_container(),
        end_container(),
    end_container(),
];

/// `_signal_builder_desc`: signal selection window description.
pub(crate) static SIGNAL_BUILDER_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_BUILD_SIGNAL,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_SIGNAL_BUILDER_WIDGETS,
);

/// `ShowSignalBuilder`: open the signal selection window.
fn show_signal_builder(parent: WindowRef) {
    BuildSignalWindow::open(parent);
}

/// The direction on a button of the depot window.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the difference is a direction"
)]
const fn depot_direction_of_widget(widget: WidgetID) -> DiagDirection {
    DiagDirection::from_underlying((widget - WID_BRAD_DEPOT_NE) as u8)
}

/// The button of the selected direction.
fn selected_depot_widget() -> WidgetID {
    let direction = rail_gui().build_depot_direction.get();
    WID_BRAD_DEPOT_NE + WidgetID::from(direction.to_underlying())
}

/// `BuildRailDepotWindow`.
struct BuildRailDepotWindow;

impl BuildRailDepotWindow {
    /// The constructor.
    fn open(parent: WindowRef) -> WindowRef {
        new_window(
            &BUILD_DEPOT_DESC,
            |_| Self,
            |_, w| {
                w.set_parent(Some(parent));
                w.init_nested(RAIL_WINDOW);
                w.lower_widget(selected_depot_widget());
            },
        )
    }
}

impl WindowHandler for BuildRailDepotWindow {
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
            draw_train_depot_sprite(x, y, depot_direction_of_widget(widget), cur_railtype());
        });
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if is_depot_widget(widget) {
            w.set_widget_lowered_state(selected_depot_widget(), false);
            let direction = depot_direction_of_widget(widget);
            rail_gui().build_depot_direction.set(direction);
            w.lower_widget(selected_depot_widget());
            snd_click_beep();
            w.set_dirty();
        }
    }
}

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_DEPOT_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_DARK_GREEN),
        nwidget(WidgetType::WWT_CAPTION, Colours::COLOUR_DARK_GREEN), set_string_tip(STR_BUILD_DEPOT_TRAIN_ORIENTATION_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_DARK_GREEN),
        ncontainer(WidgetType::NWID_HORIZONTAL_LTR), set_pip(0, pip(WidgetDimensions::UNSCALED.hsep_normal), 0), set_pip_ratio(1, 0, 1), set_padding_rect(WidgetDimensions::UNSCALED.picker),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAD_DEPOT_NW), set_tool_tip(STR_BUILD_DEPOT_TRAIN_ORIENTATION_TOOLTIP),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAD_DEPOT_SW), set_tool_tip(STR_BUILD_DEPOT_TRAIN_ORIENTATION_TOOLTIP),
            end_container(),
            ncontainer(WidgetType::NWID_VERTICAL), set_pip(0, pip(WidgetDimensions::UNSCALED.vsep_normal), 0),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAD_DEPOT_NE), set_tool_tip(STR_BUILD_DEPOT_TRAIN_ORIENTATION_TOOLTIP),
                nwidget_id(WidgetType::WWT_TEXTBTN, Colours::COLOUR_GREY, WID_BRAD_DEPOT_SE), set_tool_tip(STR_BUILD_DEPOT_TRAIN_ORIENTATION_TOOLTIP),
            end_container(),
        end_container(),
    end_container(),
];

/// `_build_depot_desc`.
pub(crate) static BUILD_DEPOT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_BUILD_DEPOT,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_DEPOT_WIDGETS,
);

/// `ShowBuildTrainDepotPicker`.
fn show_build_train_depot_picker(parent: WindowRef) {
    BuildRailDepotWindow::open(parent);
}

/// `WaypointPickerCallbacks`.
struct WaypointPickerCallbacks;

impl StationSpecCallbacks for WaypointPickerCallbacks {
    fn offers(cls_id: i32) -> bool {
        is_station_class_for_waypoints(cls_id)
    }
}

impl PickerCallbacks for WaypointPickerCallbacks {
    fn picker(&self) -> &'static Picker {
        &WAYPOINT_PICKER
    }

    fn close(&self, _data: i32) {
        reset_object_to_place();
    }

    fn get_feature(&self) -> GrfSpecFeature {
        GrfSpecFeature::GSF_STATIONS
    }

    fn get_class_tooltip(&self) -> StringID {
        STR_PICKER_WAYPOINT_CLASS_TOOLTIP
    }
    fn get_type_tooltip(&self) -> StringID {
        STR_PICKER_WAYPOINT_TYPE_TOOLTIP
    }

    fn is_active(&self) -> bool {
        Self::has_active_class()
    }

    fn has_class_choice(&self) -> bool {
        Self::has_choice_of_classes()
    }
    fn get_class_count(&self) -> i32 {
        (STATION_CLASS_ITEMS.get_class_count)()
    }

    fn get_selected_class(&self) -> i32 {
        rail_gui().waypoint_gui.class.get().to_underlying().into()
    }
    fn set_selected_class(&self, id: i32) {
        rail_gui().waypoint_gui.class.set(station_class_index(id));
    }

    fn get_class_name(&self, id: i32) -> StringID {
        Self::offered_class_name(id)
    }

    fn get_selected_type(&self) -> i32 {
        rail_gui().waypoint_gui.r#type.get().into()
    }
    fn set_selected_type(&self, id: i32) {
        rail_gui().waypoint_gui.r#type.set(station_type_index(id));
    }

    fn get_type_count(&self, cls_id: i32) -> i32 {
        (STATION_CLASS_ITEMS.get_type_count)(cls_id)
    }
    fn get_picker_item(&self, cls_id: i32, id: i32) -> PickerItem {
        (STATION_CLASS_ITEMS.get_picker_item)(cls_id, id)
    }

    fn get_type_name(&self, cls_id: i32, id: i32) -> StringID {
        StationSpecRef::of_class(cls_id, id)
            .map_or(STR_STATION_CLASS_WAYP_WAYPOINT, StationSpecRef::name)
    }

    fn get_type_badges(&self, cls_id: i32, id: i32) -> BadgeSpan {
        StationSpecRef::of_class(cls_id, id).map_or(BadgeSpan::EMPTY, StationSpecRef::badges)
    }

    fn is_type_available(&self, cls_id: i32, id: i32) -> bool {
        is_station_available(StationSpecRef::of_class(cls_id, id))
    }

    fn draw_type(&self, x: i32, y: i32, cls_id: i32, id: i32) {
        let class = station_class_index(cls_id);
        draw_waypoint_sprite(x, y, class, station_type_index(id), cur_railtype());
    }

    fn used_items(&self) -> PickerItems {
        used_waypoint_items()
    }

    fn update_saved_items(&self, src: &PickerItems) -> PickerItems {
        (STATION_CLASS_ITEMS.update_saved_items)(src)
    }
}

/// `BuildRailWaypointWindow`.
struct BuildRailWaypointWindow {
    picker: PickerWindow,
    _timers: PickerTimers<Self>,
}

impl HasPicker for BuildRailWaypointWindow {
    fn picker(&self) -> &PickerWindow {
        &self.picker
    }
}

impl BuildRailWaypointWindow {
    /// The constructor.
    fn open(parent: WindowRef) -> WindowRef {
        new_window(
            &BUILD_WAYPOINT_DESC,
            |w| Self {
                picker: PickerWindow::new(&WaypointPickerCallbacks),
                _timers: PickerTimers::new(w),
            },
            |this, w| {
                w.set_parent(Some(parent));
                this.picker.construct_window::<Self>(w, RAIL_WINDOW);
            },
        )
    }
}

/// `BuildRailWaypointWindow::hotkeys`.
static BUILD_RAIL_WAYPOINT_HOTKEYS: HotkeyList = HotkeyList::new(
    "buildrailwaypoint",
    &[Hotkey::new(
        &[b'F' as u16],
        "focus_filter_box",
        PCWHK_FOCUS_FILTER_BOX,
    )],
    None,
);

impl WindowHandler for BuildRailWaypointWindow {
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

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_BUILD_WAYPOINT_WIDGETS: &[NWidgetPart] = &[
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

/// `_build_waypoint_desc`.
pub(crate) static BUILD_WAYPOINT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "build_waypoint",
    (0, 0),
    WindowClass::WC_BUILD_WAYPOINT,
    WindowClass::WC_BUILD_TOOLBAR,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_BUILD_WAYPOINT_WIDGETS,
)
.with_hotkeys(&BUILD_RAIL_WAYPOINT_HOTKEYS);

/// `ShowBuildWaypointPicker`.
fn show_build_waypoint_picker(parent: WindowRef) {
    if !WaypointPickerCallbacks.is_active() {
        return;
    }
    BuildRailWaypointWindow::open(parent);
}

/// `InitializeRailGui`: initialize rail building GUI settings.
pub(crate) fn initialize_rail_gui() {
    let state = rail_gui();
    state.build_depot_direction.set(DiagDirection::DIAGDIR_NW);
    station_gui().class.set(StationClassID::STAT_CLASS_DFLT);
    station_gui().r#type.set(0);
    state
        .waypoint_gui
        .class
        .set(StationClassID::STAT_CLASS_WAYP);
    state.waypoint_gui.r#type.set(0);
}

/// Take a rail type for the toolbar and the menu, also in a toolbar that is open.
fn use_rail_type(railtype: RailType) {
    set_last_built_railtype(railtype);
    set_cur_railtype(railtype);
    if let Some(w) = rail_toolbar() {
        w.with_state(|toolbar: &BuildRailToolbarWindow| toolbar.modify_rail_type(w, railtype));
    }
}

/// `ReinitGuiAfterToggleElrail`: re-initialize rail-build toolbar after toggling support for
/// electric trains. `disable` is whether electric trains are disabled (removed from the game).
pub(crate) fn reinit_gui_after_toggle_elrail(disable: bool) {
    if disable && last_built_railtype() == RailType::RAILTYPE_ELECTRIC {
        use_rail_type(RailType::RAILTYPE_RAIL);
    }
    mark_whole_screen_dirty();
}

/// The rail type of most tiles, if there is any rail.
fn most_used_rail_type() -> Option<RailType> {
    let world = World::new(shared());
    let mut count = [0_u32; RailType::RAILTYPE_END.to_underlying() as usize];
    for t in Map::iterate(shared().map_size()) {
        if world.is_tile_type(t, TileType::MP_RAILWAY)
            || world.is_level_crossing_tile(t)
            || world.has_station_tile_rail(t)
            || (world.is_tile_type(t, TileType::MP_TUNNELBRIDGE)
                && world.get_tunnel_bridge_transport_type(t) == TransportType::TRANSPORT_RAIL)
        {
            count[usize::from(world.get_rail_type(t).to_underlying())] += 1;
        }
    }

    // `std::ranges::max_element` gives the first of equals.
    let max = *count.iter().max().expect("there are rail types");
    let rt = (0..).zip(count).find(|&(_, count)| count == max);
    let (rt, count) = rt.expect("the largest is one of them");
    (count > 0).then_some(RailType::from_underlying(rt))
}

/// `SetDefaultRailGui`: set the initial (default) railtype to use.
fn set_default_rail_gui() {
    let company = local_company(shared());
    let services = type_availability(shared());
    if company == CompanyID::COMPANY_SPECTATOR || !CompanyRef::is_valid_id(company) {
        return;
    }

    let mut available =
        iterate_sorted_railtypes().filter(|&r| has_rail_type_avail(services, company, r));
    let rt = match settings_client().gui.default_rail_type.get() {
        /* Find the most used rail type. If there is no rail, just get the first available one */
        2 => most_used_rail_type().or_else(|| available.next()),
        /* Use first available type */
        0 => available.next(),
        /* Use last available type */
        1 => available.last(),
        _ => not_reached(),
    };

    use_rail_type(rt.unwrap_or(RailType::RAILTYPE_BEGIN));
}

/// `ResetSignalVariant`: updates the current signal variant used in the signal GUI to the one
/// adequate to current year.
pub(crate) fn reset_signal_variant() {
    let new_variant = signal_variant_of_year();
    let variant = &rail_gui().cur_signal_variant;

    if new_variant != variant.get() {
        if let Some(w) = signal_window() {
            w.set_dirty();
            w.set_widget_lowered_state(selected_signal_widget(), false);
        }
        variant.set(new_variant);
    }
}

/// `InitializeRailGUI`: resets the rail GUI - sets default railtype to build and resets the signal
/// GUI. [`initialize_rail_gui`] is the original's `InitializeRailGui`.
pub(crate) fn reset_rail_gui() {
    set_default_rail_gui();

    let state = rail_gui();
    state.convert_signal_button.set(false);
    let default = settings_client().gui.default_signal_type.get();
    state.cur_signal_type.set(default);
    reset_signal_variant();
}

/// `ResetSignalVariant`, for the cheat window, which is C++ (#1510).
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_reset_signal_variant() {
    reset_signal_variant();
}

/// `GetRailTypeDropDownList`: create a drop down list for all the rail types of the local company.
///
/// `for_replacement` is whether this list is for the replacement window, and `all_option` whether to
/// add an 'all types' item; both are off by default in the original.
#[must_use]
pub(crate) fn get_rail_type_drop_down_list(
    for_replacement: bool,
    all_option: bool,
) -> DropDownList {
    let services = type_availability(shared());
    let c = CompanyRef::from_id(local_company(shared()));

    /* Find the used railtypes. */
    let (avail_railtypes, mut used_railtypes) = if for_replacement {
        (
            get_company_rail_types(services, c.index(), false),
            get_rail_types(services, false),
        )
    } else {
        (c.avail_railtypes(), get_rail_types(services, true))
    };

    let mut list = DropDownList::new();
    let no_type = i32::from(RailType::INVALID_RAILTYPE.to_underlying());

    if all_option {
        let all = get_string(STR_REPLACE_ALL_RAILTYPE, []);
        list.push(make_drop_down_list_string_item(all, no_type, false, false));
    }

    let mut d = Dimension::default();
    /* Get largest icon size, to ensure text is aligned on each menu item. */
    if !for_replacement {
        used_railtypes = used_railtypes.reset(railtypes_hidden_mask());
        for rt in iterate_sorted_railtypes().filter(|&rt| used_railtypes.test(rt)) {
            let icon = get_rail_type_info(rt).build_x_rail();
            d = maxdim(d, get_sprite_size(icon, gui_zoom()).0);
        }
    }

    /* Shared list so that each item can take ownership. */
    let badge_class_list = Rc::new(GUIBadgeClasses::new(GrfSpecFeature::GSF_RAILTYPES));

    /* If it's not used ever, don't show it to the user. */
    for rt in iterate_sorted_railtypes().filter(|&rt| used_railtypes.test(rt)) {
        let rti = get_rail_type_info(rt);
        let wearer = BadgedType::Rail(rt);
        let masked = !avail_railtypes.test(rt);

        if for_replacement {
            let str = get_string(rti.replace_text(), []);
            let item = make_drop_down_list_badge_item(&badge_class_list, wearer, str, masked);
            list.push(item);
        } else {
            let str = if rti.max_speed() > 0 {
                let name = Integer(rti.menu_text().base().into());
                let speed = Integer(rti.max_speed().into());
                get_string(STR_TOOLBAR_RAILTYPE_VELOCITY, [name, speed])
            } else {
                get_string(rti.menu_text(), [])
            };
            list.push(make_drop_down_list_badge_icon_item(
                &badge_class_list,
                wearer,
                rail_build_cost(rt),
                (d, rti.build_x_rail()),
                str,
                masked,
            ));
        }
    }

    if list.is_empty() {
        /* Empty dropdowns are not allowed */
        let none = get_string(STR_NONE, []);
        list.push(make_drop_down_list_string_item(none, no_type, true, false));
    }

    list
}

/// `ShowDropDownList(w, GetRailTypeDropDownList(for_replacement, for_replacement), ...)`, for the
/// C++ windows: the replacement window alone offers all types.
///
/// # Safety
/// `w` is a live window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_rail_type_drop_down_list(
    w: *mut WindowRecord,
    for_replacement: bool,
    selected: i32,
    button: WidgetID,
    width: u32,
    options: DropDownOptions,
) {
    let list = get_rail_type_drop_down_list(for_replacement, for_replacement);
    show_drop_down_list(WindowRef::new(w), list, selected, button, width, options);
}
