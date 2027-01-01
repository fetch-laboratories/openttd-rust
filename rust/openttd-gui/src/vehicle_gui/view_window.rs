/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The window of a vehicle (`VehicleViewWindow` of `vehicle_gui.cpp`): a view that follows it, what
//! it does, and the buttons that change it. Two pairs of buttons share a place, as a vehicle that is
//! stopped in a depot can be cloned and refitted, and any other sent to a depot and turned round.

use super::refit_window::show_vehicle_refit_window;
use super::{integer, line_height, show_vehicle_details_window, vehicle_of};
use crate::group_gui::show_company_group_for_vehicle;
use crate::misc_gui::show_query_string;
use crate::timetable_gui::show_timetable_window;
use crate::vehicle_gui_base::for_type;
use crate::viewport_gui::show_extra_viewport_window;
use openttd_core::bitmath_func::has_bit;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::depot_type::DepotID;
use openttd_kernels::gfx_type::{Colours, FontSize, SpriteID, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AirVehicleFlags, AircraftRef, AspectFlag, AspectFlags, CmdCloneVehicle, CmdForceTrainProceed,
    CmdRenameVehicle, CmdReverseTrainDirection, CmdSendVehicleToDepot, CmdTurnRoadVeh,
    CommandCallback, DepotCommandFlag, DepotCommandFlags, Dimension, EventState, Hotkey,
    HotkeyList, MAX_LENGTH_VEHICLE_NAME_CHARS, NWidgetPart, PAL_NONE, Point, PostedCommand,
    QueryStringFlag, QueryStringFlags, Rect, RustWindowDesc, SPR_CLONE_AIRCRAFT, SPR_CLONE_ROADVEH,
    SPR_CLONE_SHIP, SPR_CLONE_TRAIN, SPR_EMPTY, SPR_FLAG_VEH_RUNNING, SPR_FLAG_VEH_STOPPED,
    SPR_FORCE_VEHICLE_TURN, SPR_GOTO_LOCATION, SPR_IGNORE_SIGNALS, SPR_REFIT_VEHICLE, SPR_RENAME,
    SPR_SEND_AIRCRAFT_TODEPOT, SPR_SEND_ROADVEH_TODEPOT, SPR_SEND_SHIP_TODEPOT,
    SPR_SEND_TRAIN_TODEPOT, SPR_SHOW_ORDERS, SPR_SHOW_VEHICLE_DETAILS, SPR_WARNING_SIGN, SZSP_NONE,
    ScrollWheelScrollingSetting, TextStyle, VehState, VehicleFlag, VehicleID,
    VehicleInvalidateWindowData, VehicleRef, VehicleType, ViewportFocus, WidgetDimensions,
    WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowFlag, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, ZoomStateChange, allocate_window_desc_front,
    centre_bounds, close_window_by_id, ctrl_pressed, do_zoom_in_out_window,
    draw_sprite_ignore_padding, draw_string, engine_capabilities, get_cmd_send_to_depot_msg,
    get_display_speed, get_grf_spec_feature, get_height, get_location, get_main_window,
    get_scaled_sprite_size, get_string, ground_vehicles, is_engine_refittable, is_in_depot,
    is_newgrf_inspectable, is_stopped_in_depot, is_waiting_for_unbunching, local_company,
    new_window, num_manual_orders, order_list, pack_velocity, play_leave_station_sound,
    scroll_main_window_to, scroll_main_window_to_tile, settings_client, show_newgrf_inspect_window,
    show_orders_window, start_stop_vehicle, tile_virt_xy, train, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::newgrf::GrfSpecFeature;
use openttd_kernels::order_type::{
    OrderDepotActionFlag, OrderDepotActionFlags, OrderType, VehicleOrderID,
};
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::table::strings::{
    STR_ERROR_CAN_T_BUY_AIRCRAFT, STR_ERROR_CAN_T_BUY_ROAD_VEHICLE, STR_ERROR_CAN_T_BUY_SHIP,
    STR_ERROR_CAN_T_BUY_TRAIN, STR_ERROR_CAN_T_MAKE_ROAD_VEHICLE_TURN,
    STR_ERROR_CAN_T_MAKE_TRAIN_PASS_SIGNAL, STR_ERROR_CAN_T_RENAME_TRAIN,
    STR_ERROR_CAN_T_REVERSE_DIRECTION_TRAIN, STR_NULL, STR_QUERY_RENAME_TRAIN_CAPTION,
    STR_VEHICLE_DETAILS_TRAIN_RENAME, STR_VEHICLE_NAME, STR_VEHICLE_STATUS_AIRCRAFT_TOO_FAR,
    STR_VEHICLE_STATUS_BROKEN_DOWN, STR_VEHICLE_STATUS_CANNOT_REACH_DEPOT_SERVICE_VEL,
    STR_VEHICLE_STATUS_CANNOT_REACH_DEPOT_VEL, STR_VEHICLE_STATUS_CANNOT_REACH_STATION_VEL,
    STR_VEHICLE_STATUS_CANNOT_REACH_WAYPOINT_VEL, STR_VEHICLE_STATUS_CRASHED,
    STR_VEHICLE_STATUS_HEADING_FOR_DEPOT_SERVICE_VEL,
    STR_VEHICLE_STATUS_HEADING_FOR_DEPOT_UNBUNCH_VEL, STR_VEHICLE_STATUS_HEADING_FOR_DEPOT_VEL,
    STR_VEHICLE_STATUS_HEADING_FOR_STATION_VEL, STR_VEHICLE_STATUS_HEADING_FOR_WAYPOINT_VEL,
    STR_VEHICLE_STATUS_LEAVING, STR_VEHICLE_STATUS_LOADING_UNLOADING,
    STR_VEHICLE_STATUS_NO_ORDERS_VEL, STR_VEHICLE_STATUS_STOPPED,
    STR_VEHICLE_STATUS_TRAIN_NO_POWER, STR_VEHICLE_STATUS_TRAIN_STOPPING_VEL,
    STR_VEHICLE_STATUS_TRAIN_STUCK, STR_VEHICLE_STATUS_WAITING_UNBUNCHING,
    STR_VEHICLE_VIEW_CAPTION, STR_VEHICLE_VIEW_CLONE_TRAIN_INFO,
    STR_VEHICLE_VIEW_ORDER_LOCATION_TOOLTIP, STR_VEHICLE_VIEW_ROAD_VEHICLE_REVERSE_TOOLTIP,
    STR_VEHICLE_VIEW_TRAIN_CENTER_TOOLTIP, STR_VEHICLE_VIEW_TRAIN_IGNORE_SIGNAL_TOOLTIP,
    STR_VEHICLE_VIEW_TRAIN_ORDERS_TOOLTIP, STR_VEHICLE_VIEW_TRAIN_REFIT_TOOLTIP,
    STR_VEHICLE_VIEW_TRAIN_REVERSE_TOOLTIP, STR_VEHICLE_VIEW_TRAIN_SEND_TO_DEPOT_TOOLTIP,
    STR_VEHICLE_VIEW_TRAIN_SHOW_DETAILS_TOOLTIP, STR_VEHICLE_VIEW_TRAIN_STATUS_START_STOP_TOOLTIP,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::vehiclelist::VehicleListIdentifier;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_aspect, set_fill, set_minimal_size,
    set_padding, set_resize, set_sprite_tip,
};
use openttd_kernels::widgets::{
    WID_VV_CAPTION, WID_VV_CLONE, WID_VV_FORCE_PROCEED, WID_VV_FORCE_PROCEED_SEL,
    WID_VV_GOTO_DEPOT, WID_VV_HONK_HORN, WID_VV_LOCATION, WID_VV_ORDER_LOCATION, WID_VV_REFIT,
    WID_VV_RENAME, WID_VV_SELECT_DEPOT_CLONE, WID_VV_SELECT_REFIT_TURN, WID_VV_SHOW_DETAILS,
    WID_VV_SHOW_ORDERS, WID_VV_START_STOP, WID_VV_TURN_AROUND, WID_VV_VIEWPORT,
};
use openttd_kernels::zoom_func::scale_zoom_gui;
use openttd_kernels::zoom_type::ZoomLevel;
use std::cell::Cell;

/// `_nested_vehicle_view_widgets`: vehicle view widgets.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_VEHICLE_VIEW_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_RENAME), set_aspect(WidgetDimensions::ASPECT_RENAME, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_RENAME, STR_NULL),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_VV_CAPTION),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_LOCATION), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_NULL),
        nwidget(WidgetType::WWT_DEBUGBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
            nwidget(WidgetType::WWT_INSET, Colours::COLOUR_GREY), set_padding(2, 2, 2, 2),
                nwidget_id(WidgetType::NWID_VIEWPORT, Colours::INVALID_COLOUR, WID_VV_VIEWPORT), set_minimal_size(226, 84), set_resize(1, 1),
            end_container(),
        end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VV_SELECT_DEPOT_CLONE),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_GOTO_DEPOT), set_minimal_size(18, 18), set_sprite_tip(SPR_EMPTY /* filled later */, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_CLONE), set_minimal_size(18, 18), set_sprite_tip(SPR_EMPTY /* filled later */, STR_NULL),
            end_container(),
            // For trains only, 'ignore signal' button.
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VV_FORCE_PROCEED_SEL),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_FORCE_PROCEED), set_minimal_size(18, 18),
                                            set_sprite_tip(SPR_IGNORE_SIGNALS, STR_VEHICLE_VIEW_TRAIN_IGNORE_SIGNAL_TOOLTIP),
            end_container(),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VV_SELECT_REFIT_TURN),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_REFIT), set_minimal_size(18, 18), set_sprite_tip(SPR_REFIT_VEHICLE, STR_NULL),
                nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_TURN_AROUND), set_minimal_size(18, 18),
                                                set_sprite_tip(SPR_FORCE_VEHICLE_TURN, STR_VEHICLE_VIEW_ROAD_VEHICLE_REVERSE_TOOLTIP),
            end_container(),
            nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_SHOW_ORDERS), set_minimal_size(18, 18), set_sprite_tip(SPR_SHOW_ORDERS, STR_NULL),
            nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_SHOW_DETAILS), set_minimal_size(18, 18), set_sprite_tip(SPR_SHOW_VEHICLE_DETAILS, STR_NULL),
            nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(18, 0), set_resize(0, 1), end_container(),
        end_container(),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHBTN, Colours::COLOUR_GREY, WID_VV_START_STOP), set_resize(1, 0), set_fill(1, 0),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VV_ORDER_LOCATION), set_aspect(WidgetDimensions::ASPECT_LOCATION, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_GOTO_LOCATION, STR_VEHICLE_VIEW_ORDER_LOCATION_TOOLTIP),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_vehicle_view_zoom_levels`: the zoom level of the view for a vehicle type.
fn vehicle_view_zoom_level(r#type: VehicleType) -> ZoomLevel {
    match r#type {
        VehicleType::VEH_TRAIN => ZoomLevel::Train,
        VehicleType::VEH_ROAD => ZoomLevel::RoadVehicle,
        VehicleType::VEH_SHIP => ZoomLevel::Ship,
        VehicleType::VEH_AIRCRAFT => ZoomLevel::Aircraft,
        _ => not_reached(),
    }
}

// Constants for geometry of vehicle view viewport
const VV_INITIAL_VIEWPORT_WIDTH: u32 = 226;
const VV_INITIAL_VIEWPORT_HEIGHT: u32 = 84;
const VV_INITIAL_VIEWPORT_HEIGHT_TRAIN: u32 = 102;

/// The row `VCT_CMD_CLONE_VEH` of `_vehicle_msg_translation_table`.
fn clone_message(r#type: VehicleType) -> StringID {
    match r#type {
        VehicleType::VEH_TRAIN => STR_ERROR_CAN_T_BUY_TRAIN,
        VehicleType::VEH_ROAD => STR_ERROR_CAN_T_BUY_ROAD_VEHICLE,
        VehicleType::VEH_SHIP => STR_ERROR_CAN_T_BUY_SHIP,
        VehicleType::VEH_AIRCRAFT => STR_ERROR_CAN_T_BUY_AIRCRAFT,
        _ => not_reached(),
    }
}

/// The sprites of the 'send to depot' and the 'clone vehicle' buttons for a vehicle type.
fn depot_sprites(r#type: VehicleType) -> (SpriteID, SpriteID) {
    match r#type {
        VehicleType::VEH_TRAIN => (SPR_SEND_TRAIN_TODEPOT, SPR_CLONE_TRAIN),
        VehicleType::VEH_ROAD => (SPR_SEND_ROADVEH_TODEPOT, SPR_CLONE_ROADVEH),
        VehicleType::VEH_SHIP => (SPR_SEND_SHIP_TODEPOT, SPR_CLONE_SHIP),
        VehicleType::VEH_AIRCRAFT => (SPR_SEND_AIRCRAFT_TODEPOT, SPR_CLONE_AIRCRAFT),
        _ => not_reached(),
    }
}

/// `IsVehicleRefittable`: checks whether the vehicle may be refitted at the moment.
fn is_vehicle_refittable(v: VehicleRef) -> bool {
    if !is_stopped_in_depot(v, ground_vehicles()) {
        return false;
    }

    let mut part = Some(v);
    while let Some(v) = part {
        if is_engine_refittable(engine_capabilities(), v.engine_type()) {
            return true;
        }
        part = v.is_ground_vehicle().then(|| v.next()).flatten();
    }

    false
}

/// `VehicleViewWindow::PlaneSelections`: display planes available in the vehicle view window, each
/// with its stacked widget and its place in that.
type PlaneSelection = (WidgetID, i32);

/// Display 'goto depot' button in `WID_VV_SELECT_DEPOT_CLONE` stacked widget.
const SEL_DC_GOTO_DEPOT: PlaneSelection = (WID_VV_SELECT_DEPOT_CLONE, 0);
/// Display 'clone vehicle' button in `WID_VV_SELECT_DEPOT_CLONE` stacked widget.
const SEL_DC_CLONE: PlaneSelection = (WID_VV_SELECT_DEPOT_CLONE, 1);
/// Display 'refit' button in `WID_VV_SELECT_REFIT_TURN` stacked widget.
const SEL_RT_REFIT: PlaneSelection = (WID_VV_SELECT_REFIT_TURN, 0);
/// Display 'turn around' button in `WID_VV_SELECT_REFIT_TURN` stacked widget.
const SEL_RT_TURN_AROUND: PlaneSelection = (WID_VV_SELECT_REFIT_TURN, 1);

/// `SelectPlane`: display a plane in the window. Returns whether another one was shown.
fn select_plane(w: WindowRef, (widget, plane): PlaneSelection) -> bool {
    w.set_displayed_plane(widget, plane)
}

/// `VehicleViewWindow`: window manager class for viewing a vehicle.
struct VehicleViewWindow {
    mouse_over_start_stop: Cell<bool>,
}

impl VehicleViewWindow {
    /// The constructor.
    fn open(desc: &'static RustWindowDesc, window_number: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                mouse_over_start_stop: Cell::new(false),
            },
            |_, w| {
                w.set_flag(WindowFlag::DisableVpScroll);
                w.create_nested_tree();

                let v = VehicleRef::get(VehicleID::from_base(window_number.base().cast_unsigned()));
                let vtype = v.r#type();
                let (goto_depot, clone) = depot_sprites(vtype);
                w.core_widget(WID_VV_GOTO_DEPOT).set_sprite(goto_depot);
                w.core_widget(WID_VV_CLONE).set_sprite(clone);

                match vtype {
                    VehicleType::VEH_TRAIN => {
                        w.core_widget(WID_VV_TURN_AROUND)
                            .set_tool_tip(STR_VEHICLE_VIEW_TRAIN_REVERSE_TOOLTIP);
                        w.set_displayed_plane(WID_VV_FORCE_PROCEED_SEL, 0);
                    }

                    VehicleType::VEH_ROAD => {
                        w.set_displayed_plane(WID_VV_FORCE_PROCEED_SEL, SZSP_NONE);
                    }

                    VehicleType::VEH_SHIP | VehicleType::VEH_AIRCRAFT => {
                        w.set_displayed_plane(WID_VV_FORCE_PROCEED_SEL, SZSP_NONE);
                        select_plane(w, SEL_RT_REFIT);
                    }

                    _ => not_reached(),
                }
                w.finish_init_nested(window_number);
                w.set_owner(v.owner());
                w.viewport_widget(WID_VV_VIEWPORT).initialize_viewport(
                    w,
                    ViewportFocus::Vehicle(v.index()),
                    scale_zoom_gui(vehicle_view_zoom_level(vtype)),
                );

                for (widget, tooltip) in [
                    (
                        WID_VV_START_STOP,
                        STR_VEHICLE_VIEW_TRAIN_STATUS_START_STOP_TOOLTIP,
                    ),
                    (WID_VV_RENAME, STR_VEHICLE_DETAILS_TRAIN_RENAME),
                    (WID_VV_LOCATION, STR_VEHICLE_VIEW_TRAIN_CENTER_TOOLTIP),
                    (WID_VV_REFIT, STR_VEHICLE_VIEW_TRAIN_REFIT_TOOLTIP),
                    (
                        WID_VV_GOTO_DEPOT,
                        STR_VEHICLE_VIEW_TRAIN_SEND_TO_DEPOT_TOOLTIP,
                    ),
                    (WID_VV_SHOW_ORDERS, STR_VEHICLE_VIEW_TRAIN_ORDERS_TOOLTIP),
                    (
                        WID_VV_SHOW_DETAILS,
                        STR_VEHICLE_VIEW_TRAIN_SHOW_DETAILS_TOOLTIP,
                    ),
                    (WID_VV_CLONE, STR_VEHICLE_VIEW_CLONE_TRAIN_INFO),
                ] {
                    w.core_widget(widget).set_tool_tip(for_type(tooltip, vtype));
                }

                Self::update_button_status(w);
            },
        )
    }

    /// `UpdateButtonStatus`: show the buttons for where the vehicle is.
    fn update_button_status(w: WindowRef) {
        let v = vehicle_of(w);
        let veh_stopped = is_stopped_in_depot(v, ground_vehicles());

        // Widget WID_VV_GOTO_DEPOT must be hidden if the vehicle is already stopped in depot.
        // Widget WID_VV_CLONE_VEH should then be shown, since cloning is allowed only while in depot
        // and stopped.
        let plane = if veh_stopped {
            SEL_DC_CLONE
        } else {
            SEL_DC_GOTO_DEPOT
        };
        if select_plane(w, plane) {
            w.set_widget_dirty(WID_VV_SELECT_DEPOT_CLONE);
        }
        // The same system applies to widget WID_VV_REFIT_VEH and VVW_WIDGET_TURN_AROUND.
        if v.is_ground_vehicle() {
            let plane = if veh_stopped {
                SEL_RT_REFIT
            } else {
                SEL_RT_TURN_AROUND
            };
            if select_plane(w, plane) {
                w.set_widget_dirty(WID_VV_SELECT_REFIT_TURN);
            }
        }
    }

    /// `GetVehicleStatusString`: what the vehicle does, and the colour of the text.
    fn get_vehicle_status_string(&self, v: VehicleRef) -> (Vec<u8>, TextColour) {
        let r#type = v.r#type();
        let is_train = r#type == VehicleType::VEH_TRAIN;
        let current_order = v.current_order();
        let stopped = v.vehstatus().test(VehState::Stopped);
        let mouse_over = self.mouse_over_start_stop.get();
        let velocity = || integer(pack_velocity(get_display_speed(v).cast_unsigned(), r#type));
        let black = |text| (get_string(text, []), TextColour::TC_BLACK);

        if v.vehstatus().test(VehState::Crashed) {
            return black(STR_VEHICLE_STATUS_CRASHED);
        }

        if r#type != VehicleType::VEH_AIRCRAFT && v.breakdown_ctr() == 1 {
            return black(STR_VEHICLE_STATUS_BROKEN_DOWN);
        }

        if stopped && (!mouse_over || is_stopped_in_depot(v, ground_vehicles())) {
            if !is_train {
                return black(STR_VEHICLE_STATUS_STOPPED);
            }
            if v.cur_speed() != 0 {
                let text = get_string(STR_VEHICLE_STATUS_TRAIN_STOPPING_VEL, [velocity()]);
                return (text, TextColour::TC_BLACK);
            }
            if v.get_ground_vehicle_cache().cached_power() == 0 {
                return black(STR_VEHICLE_STATUS_TRAIN_NO_POWER);
            }
            return black(STR_VEHICLE_STATUS_STOPPED);
        }

        if is_in_depot(v) && is_waiting_for_unbunching(v, || is_in_depot(v)) {
            return black(STR_VEHICLE_STATUS_WAITING_UNBUNCHING);
        }

        let loading = current_order.is_type(OrderType::OT_LOADING);
        let stuck = is_train
            && train::Handle::from_vehicle(v)
                .flags()
                .test(train::VehicleRailFlag::Stuck)
            && !loading;
        if stuck {
            return black(STR_VEHICLE_STATUS_TRAIN_STUCK);
        }

        if r#type == VehicleType::VEH_AIRCRAFT
            && has_bit(
                AircraftRef::from_vehicle(v).flags(),
                AirVehicleFlags::VAF_DEST_TOO_FAR.to_underlying(),
            )
            && !loading
        {
            return black(STR_VEHICLE_STATUS_AIRCRAFT_TOO_FAR);
        }

        // Vehicle is in a "normal" state, show current order.
        let text_colour = match (mouse_over, stopped) {
            (true, true) => TextColour::TC_RED.with_flag(TextColour::TC_FORCED),
            // The original never gets here: it has returned the text of a stuck train already.
            (true, false) if stuck => TextColour::TC_ORANGE.with_flag(TextColour::TC_FORCED),
            _ => TextColour::TC_BLACK,
        };

        let lost = v.vehicle_flags().test(VehicleFlag::PathfinderLost);
        let destination = integer(current_order.get_destination().base());
        let text = match current_order.get_type() {
            OrderType::OT_GOTO_STATION => {
                let text = if lost {
                    STR_VEHICLE_STATUS_CANNOT_REACH_STATION_VEL
                } else {
                    STR_VEHICLE_STATUS_HEADING_FOR_STATION_VEL
                };
                get_string(text, [destination, velocity()])
            }

            OrderType::OT_GOTO_DEPOT => {
                // This case *only* happens when multiple nearest depot orders
                // follow each other (including an order list only one order: a
                // nearest depot order) and there are no reachable depots.
                // It is primarily to guard for the case that there is no
                // depot with index 0, which would be used as fallback for
                // evaluating the string in the status bar.
                if current_order.get_destination().to_depot_id() == DepotID::Invalid {
                    return (Vec::new(), text_colour);
                }

                let text = depot_status(current_order.get_depot_action_type(), lost);
                let vtype = integer(r#type.to_underlying());
                get_string(text, [vtype, destination, velocity()])
            }

            OrderType::OT_LOADING => get_string(STR_VEHICLE_STATUS_LOADING_UNLOADING, []),

            OrderType::OT_GOTO_WAYPOINT => {
                native_assert!(
                    r#type == VehicleType::VEH_TRAIN
                        || r#type == VehicleType::VEH_ROAD
                        || r#type == VehicleType::VEH_SHIP
                );
                let text = if lost {
                    STR_VEHICLE_STATUS_CANNOT_REACH_WAYPOINT_VEL
                } else {
                    STR_VEHICLE_STATUS_HEADING_FOR_WAYPOINT_VEL
                };
                get_string(text, [destination, velocity()])
            }

            OrderType::OT_LEAVESTATION if r#type != VehicleType::VEH_AIRCRAFT => {
                get_string(STR_VEHICLE_STATUS_LEAVING, [])
            }

            _ => {
                if num_manual_orders(order_list(v)).base() == 0 {
                    get_string(STR_VEHICLE_STATUS_NO_ORDERS_VEL, [velocity()])
                } else {
                    Vec::new()
                }
            }
        };
        (text, text_colour)
    }

    /// `WID_VV_LOCATION`: center main view
    fn show_location(v: VehicleRef, click_count: i32) {
        let (x, y) = (v.x_pos(), v.y_pos());
        if ctrl_pressed() {
            show_extra_viewport_window(tile_virt_xy(Point { x, y }));
            return;
        }

        let viewport = get_main_window().viewport_data();
        if click_count > 1 {
            // main window 'follows' vehicle
            viewport.set_follow_vehicle(v.index());
        } else {
            if viewport.follow_vehicle() == v.index() {
                viewport.set_follow_vehicle(VehicleID::Invalid);
            }
            scroll_main_window_to(x, y, v.z_pos(), false);
        }
    }
}

/// The status text of a vehicle on its way to a depot, by what it does there.
fn depot_status(action: OrderDepotActionFlags, lost: bool) -> StringID {
    let (cannot_reach, heading) = if action.test(OrderDepotActionFlag::Halt) {
        (
            STR_VEHICLE_STATUS_CANNOT_REACH_DEPOT_VEL,
            STR_VEHICLE_STATUS_HEADING_FOR_DEPOT_VEL,
        )
    } else if action.test(OrderDepotActionFlag::Unbunch) {
        (
            STR_VEHICLE_STATUS_CANNOT_REACH_DEPOT_SERVICE_VEL,
            STR_VEHICLE_STATUS_HEADING_FOR_DEPOT_UNBUNCH_VEL,
        )
    } else {
        (
            STR_VEHICLE_STATUS_CANNOT_REACH_DEPOT_SERVICE_VEL,
            STR_VEHICLE_STATUS_HEADING_FOR_DEPOT_SERVICE_VEL,
        )
    };
    if lost { cannot_reach } else { heading }
}

/// `v->current_order.GetLocation(v)`.
fn order_location(v: VehicleRef) -> TileIndex {
    get_location(v.current_order(), v, false, shared().vehicles().orders())
}

/// The scaled sizes of the sprites that show what the vehicle does.
fn status_sprite_sizes() -> [Dimension; 3] {
    [SPR_WARNING_SIGN, SPR_FLAG_VEH_STOPPED, SPR_FLAG_VEH_RUNNING].map(get_scaled_sprite_size)
}

impl WindowHandler for VehicleViewWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        for cls in [
            WindowClass::WC_VEHICLE_ORDERS,
            WindowClass::WC_VEHICLE_REFIT,
            WindowClass::WC_VEHICLE_DETAILS,
            WindowClass::WC_VEHICLE_TIMETABLE,
        ] {
            close_window_by_id(cls, w.window_number(), false, 0);
        }
        w.base_close();
    }

    fn update_widget_size(&self, w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        let v = vehicle_of(w);
        match widget {
            WID_VV_START_STOP => {
                let sprites = status_sprite_sizes().map(|size| size.height);
                let height = size.size.height.max(line_height());
                size.size.height = sprites.into_iter().fold(height, u32::max) + size.padding.height;
            }

            WID_VV_FORCE_PROCEED => {
                if v.r#type() != VehicleType::VEH_TRAIN {
                    size.size = Dimension::default();
                }
            }

            WID_VV_VIEWPORT => {
                size.size = Dimension {
                    width: VV_INITIAL_VIEWPORT_WIDTH,
                    height: if v.r#type() == VehicleType::VEH_TRAIN {
                        VV_INITIAL_VIEWPORT_HEIGHT_TRAIN
                    } else {
                        VV_INITIAL_VIEWPORT_HEIGHT
                    },
                };
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        let v = vehicle_of(w);
        let is_localcompany = v.owner() == local_company(shared());
        let refittable_and_stopped_in_depot = is_vehicle_refittable(v);

        w.set_widget_disabled_state(WID_VV_RENAME, !is_localcompany);
        w.set_widget_disabled_state(WID_VV_GOTO_DEPOT, !is_localcompany);
        w.set_widget_disabled_state(
            WID_VV_REFIT,
            !refittable_and_stopped_in_depot || !is_localcompany,
        );
        w.set_widget_disabled_state(WID_VV_CLONE, !is_localcompany);

        if v.r#type() == VehicleType::VEH_TRAIN {
            let force_proceed = train::Handle::from_vehicle(v).force_proceed();
            w.set_widget_lowered_state(
                WID_VV_FORCE_PROCEED,
                force_proceed == train::TrainForceProceeding::TFP_SIGNAL,
            );
            w.set_widget_disabled_state(WID_VV_FORCE_PROCEED, !is_localcompany);
        }

        if v.r#type() == VehicleType::VEH_TRAIN || v.r#type() == VehicleType::VEH_ROAD {
            w.set_widget_disabled_state(WID_VV_TURN_AROUND, !is_localcompany);
        }

        let destination = order_location(v);
        w.set_widget_disabled_state(
            WID_VV_ORDER_LOCATION,
            destination == TileIndex::INVALID_TILE,
        );

        if get_main_window().viewport_data().follow_vehicle() == v.index() {
            w.lower_widget(WID_VV_LOCATION);
        }

        w.draw_widgets();
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget != WID_VV_CAPTION {
            return WindowRef::base_get_widget_string(stringid);
        }

        let index = integer(vehicle_of(w).index().base());
        get_string(STR_VEHICLE_VIEW_CAPTION, [index])
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_VV_START_STOP {
            return;
        }

        // Draw the flag plus orders.
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let icon_width = status_sprite_sizes()
            .into_iter()
            .fold(0, |width, size| size.width.max(width))
            .cast_signed();
        let tr = r.shrink(widget_dimensions().framerect);

        let v = vehicle_of(w);
        let image = if v.vehstatus().test(VehState::Stopped) {
            SPR_FLAG_VEH_STOPPED
        } else if v.vehicle_flags().test(VehicleFlag::PathfinderLost) {
            SPR_WARNING_SIGN
        } else {
            SPR_FLAG_VEH_RUNNING
        };
        draw_sprite_ignore_padding(
            image,
            PAL_NONE,
            tr.with_width(icon_width, rtl),
            StringAlignment::SA_CENTER,
        );

        let imgbtn = widget_dimensions().imgbtn.horizontal().cast_signed();
        let tr = tr.indent(icon_width + imgbtn, rtl);

        let (str, colour) = self.get_vehicle_status_string(v);
        let top = centre_bounds(tr.top, tr.bottom, get_height(FontSize::FS_NORMAL));
        let style = TextStyle {
            colour,
            align: StringAlignment::SA_HOR_CENTER,
            ..TextStyle::DEFAULT
        };
        draw_string(tr.left, tr.right, top, &str, style);
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, click_count: i32) {
        let v = vehicle_of(w);
        let (veh_id, vtype) = (v.index(), v.r#type());

        match widget {
            // rename
            WID_VV_RENAME => show_query_string(
                &get_string(STR_VEHICLE_NAME, [integer(veh_id.base())]),
                for_type(STR_QUERY_RENAME_TRAIN_CAPTION, vtype),
                MAX_NAME_CHARS,
                w,
                CharSetFilter::CS_ALPHANUMERAL,
                QueryStringFlags::EMPTY
                    .set(QueryStringFlag::EnableDefault)
                    .set(QueryStringFlag::LengthIsInChars),
            ),

            // start stop
            WID_VV_START_STOP => start_stop_vehicle(v, false),

            WID_VV_ORDER_LOCATION => {
                // Scroll to current order destination
                let tile = order_location(v);
                if tile == TileIndex::INVALID_TILE {
                    return;
                }

                if ctrl_pressed() {
                    show_extra_viewport_window(tile);
                } else {
                    scroll_main_window_to_tile(tile, false);
                }
            }

            WID_VV_LOCATION => Self::show_location(v, click_count),

            // goto hangar
            WID_VV_GOTO_DEPOT => {
                let depot_cmd = if ctrl_pressed() {
                    DepotCommandFlags::from_element(DepotCommandFlag::Service)
                } else {
                    DepotCommandFlags::EMPTY
                };
                CmdSendVehicleToDepot {
                    veh_id,
                    depot_cmd,
                    vli: VehicleListIdentifier::default(),
                }
                .post(get_cmd_send_to_depot_msg(vtype), CommandCallback::NONE);
            }

            // refit
            WID_VV_REFIT => {
                show_vehicle_refit_window(v, VehicleOrderID::INVALID_VEH_ORDER_ID, Some(w), false);
            }

            // show orders
            WID_VV_SHOW_ORDERS => {
                if ctrl_pressed() {
                    show_timetable_window(v);
                } else {
                    show_orders_window(v);
                }
            }

            // show details
            WID_VV_SHOW_DETAILS => {
                if ctrl_pressed() {
                    show_company_group_for_vehicle(v);
                } else {
                    show_vehicle_details_window(v);
                }
            }

            // clone vehicle
            WID_VV_CLONE => {
                // Suppress the vehicle GUI when share-cloning.
                // There is no point to it except for starting the vehicle.
                // For starting the vehicle the player has to open the depot GUI, which is
                // most likely already open, but is also visible in the vehicle viewport.
                let share_orders = ctrl_pressed();
                let callback = if share_orders {
                    CommandCallback::NONE
                } else {
                    CommandCallback::CcCloneVehicle
                };
                CmdCloneVehicle {
                    tile: v.tile(),
                    veh_id,
                    share_orders,
                }
                .post(clone_message(vtype), callback);
            }

            // turn around
            WID_VV_TURN_AROUND => {
                native_assert!(v.is_ground_vehicle());
                if vtype == VehicleType::VEH_ROAD {
                    CmdTurnRoadVeh { veh_id }.post_at(
                        v.tile(),
                        STR_ERROR_CAN_T_MAKE_ROAD_VEHICLE_TURN,
                        CommandCallback::NONE,
                    );
                } else {
                    CmdReverseTrainDirection {
                        veh_id,
                        reverse_single_veh: false,
                    }
                    .post_at(
                        v.tile(),
                        STR_ERROR_CAN_T_REVERSE_DIRECTION_TRAIN,
                        CommandCallback::NONE,
                    );
                }
            }

            // force proceed
            WID_VV_FORCE_PROCEED => {
                native_assert!(vtype == VehicleType::VEH_TRAIN);
                CmdForceTrainProceed { veh_id }.post_at(
                    v.tile(),
                    STR_ERROR_CAN_T_MAKE_TRAIN_PASS_SIGNAL,
                    CommandCallback::NONE,
                );
            }

            _ => {}
        }
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        // If the hotkey is not for any widget in the UI (i.e. for honking)
        if hotkey == WID_VV_HONK_HORN {
            let v = vehicle_of(w);
            // Only play the sound if we're following this vehicle
            if get_main_window().viewport_data().follow_vehicle() == v.index() {
                play_leave_station_sound(shared().vehicles(), v, true);
            }
        }
        w.base_on_hotkey(hotkey)
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(text) = str else {
            return;
        };

        let v = vehicle_of(w);
        CmdRenameVehicle {
            veh_id: v.index(),
            text,
        }
        .post(
            for_type(STR_ERROR_CAN_T_RENAME_TRAIN, v.r#type()),
            CommandCallback::NONE,
        );
    }

    fn on_mouse_over(&self, w: WindowRef, _pt: Point, widget: WidgetID) {
        let start_stop = widget == WID_VV_START_STOP;
        if start_stop != self.mouse_over_start_stop.get() {
            self.mouse_over_start_stop.set(start_stop);
            w.set_widget_dirty(WID_VV_START_STOP);
        }
    }

    fn on_mouse_wheel(&self, w: WindowRef, wheel: i32, widget: WidgetID) {
        if widget != WID_VV_VIEWPORT {
            return;
        }
        let scrolling = settings_client().gui.scrollwheel_scrolling.get();
        if scrolling != ScrollWheelScrollingSetting::SWS_OFF.to_underlying() {
            let how = if wheel < 0 {
                ZoomStateChange::ZOOM_IN
            } else {
                ZoomStateChange::ZOOM_OUT
            };
            do_zoom_in_out_window(how, w);
        }
    }

    fn on_resize(&self, w: WindowRef) {
        if w.viewport().is_some() {
            w.viewport_widget(WID_VV_VIEWPORT)
                .update_viewport_coordinates(w);
        }
    }

    /// Some data on this window has become invalid.
    fn on_invalidate_data(&self, w: WindowRef, data: i32, _gui_scope: bool) {
        if data == VehicleInvalidateWindowData::VIWD_AUTOREPLACE.to_underlying() {
            // Autoreplace replaced the vehicle.
            // Nothing to do for this window.
            return;
        }

        Self::update_button_status(w);
    }

    fn is_newgrf_inspectable(&self, w: WindowRef) -> bool {
        let (feature, index) = inspected(w);
        is_newgrf_inspectable(feature, index)
    }

    fn show_newgrf_inspect_window(&self, w: WindowRef) {
        let (feature, index) = inspected(w);
        show_newgrf_inspect_window(feature, index);
    }
}

/// `MAX_LENGTH_VEHICLE_NAME_CHARS`, as the `uint` that `ShowQueryString` takes.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion of the constant 32"
)]
const MAX_NAME_CHARS: u32 = MAX_LENGTH_VEHICLE_NAME_CHARS as u32;

/// What the inspect window of the vehicle shows: the feature of its type, and its index.
fn inspected(w: WindowRef) -> (GrfSpecFeature, u32) {
    let v = vehicle_of(w);
    (get_grf_spec_feature(v.r#type()), v.index().base())
}

/// `VehicleViewWindow::hotkeys`.
static VEHICLE_VIEW_HOTKEYS: HotkeyList = HotkeyList::new(
    "vehicleview",
    &[Hotkey::new(&[b'H' as u16], "honk", WID_VV_HONK_HORN)],
    None,
);

/// `_vehicle_view_desc`: vehicle view window descriptor for all vehicles but trains.
pub(crate) static VEHICLE_VIEW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle",
    (250, 116),
    WindowClass::WC_VEHICLE_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_VEHICLE_VIEW_WIDGETS,
)
.with_hotkeys(&VEHICLE_VIEW_HOTKEYS);

/// `_train_view_desc`: vehicle view window descriptor for trains. Only `minimum_height` and
/// `default_height` are different for train view.
pub(crate) static TRAIN_VIEW_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle_train",
    (250, 134),
    WindowClass::WC_VEHICLE_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_VEHICLE_VIEW_WIDGETS,
)
.with_hotkeys(&VEHICLE_VIEW_HOTKEYS);

/// `ShowVehicleViewWindow`: shows the vehicle view window of the given vehicle.
pub(crate) fn show_vehicle_view_window(v: VehicleRef) {
    let desc = if v.r#type() == VehicleType::VEH_TRAIN {
        &TRAIN_VIEW_DESC
    } else {
        &VEHICLE_VIEW_DESC
    };
    allocate_window_desc_front(desc, WindowNumber::from(v.index()), |number| {
        VehicleViewWindow::open(desc, number)
    });
}

/// `ShowVehicleViewWindow`, for the C++ windows of news and depots. It goes with the later of #1510
/// and #1511 PR 4.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_show_vehicle_view_window(v: VehicleRef) {
    show_vehicle_view_window(v);
}
