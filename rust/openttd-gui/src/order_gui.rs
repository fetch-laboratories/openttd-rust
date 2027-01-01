/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI related to orders (`order_gui.cpp`): [`draw_order_string`], [`OrdersWindow`], and
//! [`show_orders_window`].

use crate::dropdown::{show_drop_down_list, show_drop_down_menu};
use crate::error_gui::show_error_message;
use crate::misc_gui::show_query_string;
use crate::timetable_gui::{get_timetable_parameters, show_timetable_window};
use crate::vehicle_gui::list_window::show_vehicle_list_window_of_shared_orders;
use crate::vehicle_gui::refit_window::show_vehicle_refit_window;
use crate::vehicle_gui::vehicle_of;
use openttd_core::bitmath_func::gb;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::CargoType;
use openttd_kernels::company_type::{CompanyID, Owner};
use openttd_kernels::depot_type::DepotID;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    ANIMCURSOR_PICKSTATION, AircraftRef, AspectFlag, AspectFlags, CmdCloneOrder, CmdDeleteOrder,
    CmdInsertOrder, CmdModifyOrder, CmdMoveOrder, CmdOrderRefit, CmdSkipToOrder, ColourShade,
    CommandCallback, Dimension, DropDownList, DropDownOptions, EngineMiscFlag, EngineRef,
    ErrorMessageData, EventState, Fill, HighLightStyle, Hotkey, HotkeyList, IndustryRef,
    NWidContainerFlag, NWidContainerFlags, NWidgetPart, Order, OrderListRef, OrderRef, OrderView,
    PAL_NONE, Point, PostedCommand, QueryStringFlags, Rect, RustWindowDesc, SPR_ARROW_LEFT,
    SPR_ARROW_RIGHT, SPR_CURSOR_MOUSE, SPR_SHARED_ORDERS_ICON, StationRef, TextStyle, VehicleID,
    VehicleInvalidateWindowData, VehicleRef, VehicleType, WarningLevel, WidgetID, WidgetSize,
    WidgetType, WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, World, aircraft_range, all_equal, append_get_string,
    bring_window_to_front_by_id, cargo_spec_get, clamp, close_window_by_id,
    convert_display_speed_to_speed, convert_speed_to_display_speed, ctrl_pressed, cursor,
    draw_sprite, draw_string, engine_capabilities, first_shared, get_colour_gradient,
    get_encoded_string, get_height, get_location, get_num_orders, get_order, get_order_distance,
    get_param_max_value, get_sprite_size, get_string, get_string_bounding_box,
    get_string_id_bounding_box, get_string_list_bounding_box, gfx_fill_rect, gui_zoom,
    is_engine_refittable, is_inside_bs, local_company, make_drop_down_list_string_item, maxdim,
    networking, new_window, next_shared, order_list, parse_integer_clamped, previous_shared,
    reset_object_to_place, scroll_main_window_to_tile, set_object_to_place_wnd, settings_client,
    vehicle_can_use_station, vehicles_have_same_order_list, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::order_type::{
    CloneOptions, DestinationID, ModifyOrderFlags, OrderConditionComparator,
    OrderConditionVariable, OrderDepotAction, OrderDepotActionFlag, OrderDepotActionFlags,
    OrderDepotTypeFlag, OrderDepotTypeFlags, OrderLoadType, OrderNonStopFlag, OrderNonStopFlags,
    OrderStopLocation, OrderType, OrderUnloadType, VehicleOrderID,
};
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::station_type::{StationFacilities, StationFacility};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{EncodedString, StringID, StringParameterData::Integer};
use openttd_kernels::table::strings::{
    STR_EMPTY, STR_ERROR_CAN_T_COPY_ORDER_LIST, STR_ERROR_CAN_T_COPY_ORDER_VEHICLE_LIST,
    STR_ERROR_CAN_T_DELETE_THIS_ORDER, STR_ERROR_CAN_T_INSERT_NEW_ORDER,
    STR_ERROR_CAN_T_MODIFY_THIS_ORDER, STR_ERROR_CAN_T_MOVE_THIS_ORDER,
    STR_ERROR_CAN_T_SHARE_ORDER_LIST, STR_ERROR_CAN_T_SHARE_ORDER_VEHICLE_LIST,
    STR_ERROR_CAN_T_SKIP_ORDER, STR_ERROR_CAN_T_SKIP_TO_ORDER,
    STR_ERROR_CAN_T_STOP_SHARING_ORDER_LIST, STR_INVALID_ORDER, STR_JUST_COMMA, STR_JUST_INT,
    STR_JUST_STRING, STR_NULL, STR_ORDER_AUTO_REFIT, STR_ORDER_AUTO_REFIT_ANY,
    STR_ORDER_CONDITIONAL, STR_ORDER_CONDITIONAL_COMPARATOR_EQUALS,
    STR_ORDER_CONDITIONAL_COMPARATOR_IS_FALSE, STR_ORDER_CONDITIONAL_COMPARATOR_IS_TRUE,
    STR_ORDER_CONDITIONAL_COMPARATOR_LESS_EQUALS, STR_ORDER_CONDITIONAL_COMPARATOR_LESS_THAN,
    STR_ORDER_CONDITIONAL_COMPARATOR_MORE_EQUALS, STR_ORDER_CONDITIONAL_COMPARATOR_MORE_THAN,
    STR_ORDER_CONDITIONAL_COMPARATOR_NOT_EQUALS, STR_ORDER_CONDITIONAL_COMPARATOR_TOOLTIP,
    STR_ORDER_CONDITIONAL_LOAD_PERCENTAGE, STR_ORDER_CONDITIONAL_NUM,
    STR_ORDER_CONDITIONAL_TRUE_FALSE, STR_ORDER_CONDITIONAL_UNCONDITIONAL,
    STR_ORDER_CONDITIONAL_VALUE_CAPT, STR_ORDER_CONDITIONAL_VALUE_TOOLTIP,
    STR_ORDER_CONDITIONAL_VARIABLE_TOOLTIP, STR_ORDER_DROP_FULL_LOAD_ALL,
    STR_ORDER_DROP_FULL_LOAD_ANY, STR_ORDER_DROP_GO_ALWAYS_DEPOT, STR_ORDER_DROP_HALT_DEPOT,
    STR_ORDER_DROP_LOAD_IF_POSSIBLE, STR_ORDER_DROP_NO_LOADING, STR_ORDER_DROP_NO_UNLOADING,
    STR_ORDER_DROP_REFIT_AUTO, STR_ORDER_DROP_REFIT_AUTO_ANY, STR_ORDER_DROP_SERVICE_DEPOT,
    STR_ORDER_DROP_TRANSFER, STR_ORDER_DROP_UNBUNCH, STR_ORDER_DROP_UNLOAD,
    STR_ORDER_DROP_UNLOAD_IF_ACCEPTED, STR_ORDER_FULL_LOAD, STR_ORDER_FULL_LOAD_ANY,
    STR_ORDER_FULL_LOAD_ANY_REFIT, STR_ORDER_FULL_LOAD_REFIT, STR_ORDER_GO_NON_STOP_TO,
    STR_ORDER_GO_NON_STOP_TO_WAYPOINT, STR_ORDER_GO_NON_STOP_VIA, STR_ORDER_GO_TO,
    STR_ORDER_GO_TO_DEPOT_FORMAT, STR_ORDER_GO_TO_NEAREST_DEPOT,
    STR_ORDER_GO_TO_NEAREST_DEPOT_FORMAT, STR_ORDER_GO_TO_NEAREST_HANGAR,
    STR_ORDER_GO_TO_NEAREST_HANGAR_FORMAT, STR_ORDER_GO_TO_STATION,
    STR_ORDER_GO_TO_STATION_CAN_T_USE_STATION, STR_ORDER_GO_TO_WAYPOINT, STR_ORDER_GO_VIA,
    STR_ORDER_IMPLICIT, STR_ORDER_INDEX, STR_ORDER_NO_LOAD, STR_ORDER_NO_UNLOAD,
    STR_ORDER_NO_UNLOAD_FULL_LOAD, STR_ORDER_NO_UNLOAD_FULL_LOAD_ANY,
    STR_ORDER_NO_UNLOAD_FULL_LOAD_ANY_REFIT, STR_ORDER_NO_UNLOAD_FULL_LOAD_REFIT,
    STR_ORDER_NO_UNLOAD_NO_LOAD, STR_ORDER_NO_UNLOAD_REFIT, STR_ORDER_NON_STOP,
    STR_ORDER_OUT_OF_RANGE, STR_ORDER_REFIT, STR_ORDER_REFIT_AUTO, STR_ORDER_REFIT_AUTO_TOOLTIP,
    STR_ORDER_REFIT_ORDER, STR_ORDER_REFIT_STOP_ORDER, STR_ORDER_REFIT_TOOLTIP,
    STR_ORDER_SERVICE_AT, STR_ORDER_SERVICE_NON_STOP_AT, STR_ORDER_SHARE,
    STR_ORDER_STOP_LOCATION_NEAR_END, STR_ORDER_STOP_ORDER, STR_ORDER_TOGGLE_FULL_LOAD,
    STR_ORDER_TOGGLE_UNLOAD, STR_ORDER_TOOLTIP_FULL_LOAD, STR_ORDER_TOOLTIP_NON_STOP,
    STR_ORDER_TOOLTIP_UNLOAD, STR_ORDER_TRAIN_DEPOT, STR_ORDER_TRAIN_DEPOT_ACTION_TOOLTIP,
    STR_ORDER_TRANSFER, STR_ORDER_TRANSFER_FULL_LOAD, STR_ORDER_TRANSFER_FULL_LOAD_ANY,
    STR_ORDER_TRANSFER_FULL_LOAD_ANY_REFIT, STR_ORDER_TRANSFER_FULL_LOAD_REFIT,
    STR_ORDER_TRANSFER_NO_LOAD, STR_ORDER_TRANSFER_REFIT, STR_ORDER_UNLOAD,
    STR_ORDER_UNLOAD_FULL_LOAD, STR_ORDER_UNLOAD_FULL_LOAD_ANY,
    STR_ORDER_UNLOAD_FULL_LOAD_ANY_REFIT, STR_ORDER_UNLOAD_FULL_LOAD_REFIT,
    STR_ORDER_UNLOAD_NO_LOAD, STR_ORDER_UNLOAD_REFIT, STR_ORDER_WAIT_TO_UNBUNCH,
    STR_ORDERS_CAPTION, STR_ORDERS_DELETE_ALL_TOOLTIP, STR_ORDERS_DELETE_BUTTON,
    STR_ORDERS_DELETE_TOOLTIP, STR_ORDERS_END_OF_ORDERS, STR_ORDERS_END_OF_SHARED_ORDERS,
    STR_ORDERS_GO_TO_BUTTON, STR_ORDERS_GO_TO_TOOLTIP, STR_ORDERS_LIST_TOOLTIP,
    STR_ORDERS_SKIP_BUTTON, STR_ORDERS_SKIP_TOOLTIP, STR_ORDERS_STOP_SHARING_BUTTON,
    STR_ORDERS_STOP_SHARING_TOOLTIP, STR_ORDERS_TIMETABLE_VIEW, STR_ORDERS_TIMETABLE_VIEW_TOOLTIP,
    STR_ORDERS_VEH_WITH_SHARED_ORDERS_LIST_TOOLTIP, STR_TIMETABLE_AND_TRAVEL_FOR,
    STR_TIMETABLE_AND_TRAVEL_FOR_ESTIMATED, STR_TIMETABLE_STAY_FOR,
    STR_TIMETABLE_STAY_FOR_ESTIMATED, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use openttd_kernels::tile_type::{TileIndex, TileType};
use openttd_kernels::transport_type::TransportType;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_aspect, set_fill,
    set_minimal_size, set_resize, set_scrollbar, set_sprite_tip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_O_CAPTION, WID_O_COND_COMPARATOR, WID_O_COND_VALUE, WID_O_COND_VARIABLE, WID_O_DELETE,
    WID_O_DEPOT_ACTION, WID_O_FULL_LOAD, WID_O_GOTO, WID_O_NON_STOP, WID_O_ORDER_LIST, WID_O_REFIT,
    WID_O_REFIT_DROPDOWN, WID_O_SCROLLBAR, WID_O_SEL_BOTTOM_MIDDLE, WID_O_SEL_TOP_LEFT,
    WID_O_SEL_TOP_MIDDLE, WID_O_SEL_TOP_RIGHT, WID_O_SEL_TOP_ROW, WID_O_SEL_TOP_ROW_GROUNDVEHICLE,
    WID_O_SHARED_ORDER_LIST, WID_O_SKIP, WID_O_STOP_SHARING, WID_O_TIMETABLE_VIEW, WID_O_UNLOAD,
};
use std::cell::Cell;

/// `_station_load_types`: order load types that could be given to station orders.
const STATION_LOAD_TYPES: [[[StringID; 5]; 5]; 2] = [
    [
        // No refitting.
        [
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
            STR_ORDER_FULL_LOAD,
            STR_ORDER_FULL_LOAD_ANY,
            STR_ORDER_NO_LOAD,
        ],
        [
            STR_ORDER_UNLOAD,
            StringID::INVALID_STRING_ID,
            STR_ORDER_UNLOAD_FULL_LOAD,
            STR_ORDER_UNLOAD_FULL_LOAD_ANY,
            STR_ORDER_UNLOAD_NO_LOAD,
        ],
        [
            STR_ORDER_TRANSFER,
            StringID::INVALID_STRING_ID,
            STR_ORDER_TRANSFER_FULL_LOAD,
            STR_ORDER_TRANSFER_FULL_LOAD_ANY,
            STR_ORDER_TRANSFER_NO_LOAD,
        ],
        [
            // Unload and transfer do not work together.
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
        ],
        [
            STR_ORDER_NO_UNLOAD,
            StringID::INVALID_STRING_ID,
            STR_ORDER_NO_UNLOAD_FULL_LOAD,
            STR_ORDER_NO_UNLOAD_FULL_LOAD_ANY,
            STR_ORDER_NO_UNLOAD_NO_LOAD,
        ],
    ],
    [
        // With auto-refitting. No loading and auto-refitting do not work together.
        [
            STR_ORDER_AUTO_REFIT,
            StringID::INVALID_STRING_ID,
            STR_ORDER_FULL_LOAD_REFIT,
            STR_ORDER_FULL_LOAD_ANY_REFIT,
            StringID::INVALID_STRING_ID,
        ],
        [
            STR_ORDER_UNLOAD_REFIT,
            StringID::INVALID_STRING_ID,
            STR_ORDER_UNLOAD_FULL_LOAD_REFIT,
            STR_ORDER_UNLOAD_FULL_LOAD_ANY_REFIT,
            StringID::INVALID_STRING_ID,
        ],
        [
            STR_ORDER_TRANSFER_REFIT,
            StringID::INVALID_STRING_ID,
            STR_ORDER_TRANSFER_FULL_LOAD_REFIT,
            STR_ORDER_TRANSFER_FULL_LOAD_ANY_REFIT,
            StringID::INVALID_STRING_ID,
        ],
        [
            // Unload and transfer do not work together.
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
            StringID::INVALID_STRING_ID,
        ],
        [
            STR_ORDER_NO_UNLOAD_REFIT,
            StringID::INVALID_STRING_ID,
            STR_ORDER_NO_UNLOAD_FULL_LOAD_REFIT,
            STR_ORDER_NO_UNLOAD_FULL_LOAD_ANY_REFIT,
            StringID::INVALID_STRING_ID,
        ],
    ],
];

/// `GetOrderGoToString`: depot action prefix for a depot order.
fn get_order_go_to_string(order: OrderView<'_>) -> StringID {
    if order
        .get_depot_order_type()
        .test(OrderDepotTypeFlag::Service)
    {
        if order
            .get_non_stop_type()
            .test(OrderNonStopFlag::NoIntermediate)
        {
            STR_ORDER_SERVICE_NON_STOP_AT
        } else {
            STR_ORDER_SERVICE_AT
        }
    } else if order
        .get_non_stop_type()
        .test(OrderNonStopFlag::NoIntermediate)
    {
        STR_ORDER_GO_NON_STOP_TO
    } else {
        STR_ORDER_GO_TO
    }
}

/// Geometry and mode arguments for [`draw_order_string`].
#[derive(Clone, Copy)]
pub(crate) struct OrderStringDraw {
    /// Y position for drawing.
    pub(crate) y: i32,
    /// True if the order is selected.
    pub(crate) selected: bool,
    /// True when drawing in the timetable GUI.
    pub(crate) timetable: bool,
    /// Left border for text drawing.
    pub(crate) left: i32,
    /// X position between order index and order text.
    pub(crate) middle: i32,
    /// Right border for text drawing.
    pub(crate) right: i32,
}

/// Append station-order text to `line`.
fn append_station_order(line: &mut Vec<u8>, v: VehicleRef, order: OrderView<'_>, timetable: bool) {
    let load = order.load_type();
    let unload = order.unload_type();
    let valid_station =
        vehicle_can_use_station(v, StationRef::get(order.get_destination().to_station_id()));

    let non_stop = if v.is_ground_vehicle() {
        order.get_non_stop_type()
    } else {
        OrderNonStopFlags::EMPTY
    };
    append_get_string(
        line,
        if valid_station {
            STR_ORDER_GO_TO_STATION
        } else {
            STR_ORDER_GO_TO_STATION_CAN_T_USE_STATION
        },
        [
            Integer(u64::from(STR_ORDER_GO_TO.base()) + u64::from(non_stop.base())),
            Integer(u64::from(order.get_destination().base())),
        ],
    );
    if timetable {
        // Show only wait time in the timetable window.
        if order.wait_time() > 0 {
            let (str_param, value) = get_timetable_parameters(i32::from(order.wait_time()));
            append_get_string(
                line,
                if order.is_wait_timetabled() {
                    STR_TIMETABLE_STAY_FOR
                } else {
                    STR_TIMETABLE_STAY_FOR_ESTIMATED
                },
                [str_param, value],
            );
        }
        return;
    }

    // Show non-stop, refit and stop location only in the order window.
    if !order
        .get_non_stop_type()
        .test(OrderNonStopFlag::NoDestination)
    {
        let str_id = STATION_LOAD_TYPES[usize::from(order.is_refit())]
            [usize::from(unload.to_underlying())][usize::from(load.to_underlying())];
        if str_id != StringID::INVALID_STRING_ID {
            if order.is_refit() {
                let cargo_name = if order.is_auto_refit() {
                    STR_ORDER_AUTO_REFIT_ANY
                } else {
                    cargo_spec_get(order.refit_cargo()).name()
                };
                append_get_string(line, str_id, [Integer(u64::from(cargo_name.base()))]);
            } else {
                append_get_string(line, str_id, []);
            }
        }
    }

    if v.r#type() == VehicleType::VEH_TRAIN
        && !order
            .get_non_stop_type()
            .test(OrderNonStopFlag::NoDestination)
    {
        // Only show the stopping location if other than the default chosen by the player.
        if order.stop_location() != settings_client().gui.stop_location.get() {
            append_get_string(
                line,
                StringID::from_base(
                    STR_ORDER_STOP_LOCATION_NEAR_END.base()
                        + u32::from(order.stop_location().to_underlying()),
                ),
                [],
            );
        }
    }
}

/// Append depot-order text to `line`.
fn append_depot_order(line: &mut Vec<u8>, v: VehicleRef, order: OrderView<'_>, timetable: bool) {
    if !order
        .get_depot_action_type()
        .test(OrderDepotActionFlag::NearestDepot)
    {
        // Going to a specific depot.
        append_get_string(
            line,
            STR_ORDER_GO_TO_DEPOT_FORMAT,
            [
                Integer(u64::from(get_order_go_to_string(order).base())),
                Integer(u64::from(v.r#type().to_underlying())),
                Integer(u64::from(order.get_destination().base())),
            ],
        );
    } else if v.r#type() == VehicleType::VEH_AIRCRAFT {
        // Going to the nearest hangar.
        append_get_string(
            line,
            STR_ORDER_GO_TO_NEAREST_HANGAR_FORMAT,
            [Integer(u64::from(get_order_go_to_string(order).base()))],
        );
    } else {
        // Going to the nearest depot.
        append_get_string(
            line,
            STR_ORDER_GO_TO_NEAREST_DEPOT_FORMAT,
            [
                Integer(u64::from(get_order_go_to_string(order).base())),
                Integer(
                    u64::from(STR_ORDER_TRAIN_DEPOT.base()) + u64::from(v.r#type().to_underlying()),
                ),
            ],
        );
    }

    // Do not show stopping in the depot in the timetable window.
    if !timetable
        && order
            .get_depot_action_type()
            .test(OrderDepotActionFlag::Halt)
    {
        append_get_string(line, STR_ORDER_STOP_ORDER, []);
    }

    // Do not show refitting in the depot in the timetable window.
    if !timetable && order.is_refit() {
        append_get_string(
            line,
            if order
                .get_depot_action_type()
                .test(OrderDepotActionFlag::Halt)
            {
                STR_ORDER_REFIT_STOP_ORDER
            } else {
                STR_ORDER_REFIT_ORDER
            },
            [Integer(u64::from(
                cargo_spec_get(order.refit_cargo()).name().base(),
            ))],
        );
    }

    // Show unbunching depot in both order and timetable windows.
    if order
        .get_depot_action_type()
        .test(OrderDepotActionFlag::Unbunch)
    {
        append_get_string(line, STR_ORDER_WAIT_TO_UNBUNCH, []);
    }
}

/// Append conditional-order text to `line`.
fn append_conditional_order(
    line: &mut Vec<u8>,
    v: VehicleRef,
    order: OrderView<'_>,
    timetable: bool,
) {
    if order.condition_variable() == OrderConditionVariable::Unconditionally {
        append_get_string(
            line,
            STR_ORDER_CONDITIONAL_UNCONDITIONAL,
            [Integer(
                u64::from(order.condition_skip_to_order().base()) + 1,
            )],
        );
    } else {
        let occ = order.condition_comparator();

        let mut value = u32::from(order.condition_value());
        if order.condition_variable() == OrderConditionVariable::MaxSpeed {
            value = convert_speed_to_display_speed(value, v.r#type());
        }

        append_get_string(
            line,
            if occ == OrderConditionComparator::IsTrue || occ == OrderConditionComparator::IsFalse {
                STR_ORDER_CONDITIONAL_TRUE_FALSE
            } else {
                STR_ORDER_CONDITIONAL_NUM
            },
            [
                Integer(u64::from(order.condition_skip_to_order().base()) + 1),
                Integer(
                    u64::from(STR_ORDER_CONDITIONAL_LOAD_PERCENTAGE.base())
                        + u64::from(order.condition_variable().to_underlying()),
                ),
                Integer(
                    u64::from(STR_ORDER_CONDITIONAL_COMPARATOR_EQUALS.base())
                        + u64::from(occ.to_underlying()),
                ),
                Integer(u64::from(value)),
            ],
        );
    }

    if timetable && order.wait_time() > 0 {
        let (str_param, value) = get_timetable_parameters(i32::from(order.wait_time()));
        append_get_string(
            line,
            if order.is_wait_timetabled() {
                STR_TIMETABLE_AND_TRAVEL_FOR
            } else {
                STR_TIMETABLE_AND_TRAVEL_FOR_ESTIMATED
            },
            [str_param, value],
        );
    }
}

/// Draw the one- or two-arrow active-order indicator and return the arrow sprite width.
#[expect(
    clippy::cast_possible_wrap,
    reason = "sprite dimensions fit int as in the original"
)]
fn draw_order_arrows(
    v: VehicleRef,
    order_index: VehicleOrderID,
    rtl: bool,
    draw: OrderStringDraw,
) -> i32 {
    let sprite = if rtl { SPR_ARROW_LEFT } else { SPR_ARROW_RIGHT };
    let sprite_size = get_sprite_size(sprite, gui_zoom()).0;
    let sprite_w = sprite_size.width as i32;
    let arrow_y = draw.y + (get_height(FontSize::FS_NORMAL) - sprite_size.height as i32) / 2;
    if v.cur_real_order_index() == order_index {
        // Draw two arrows before the next real order.
        draw_sprite(
            sprite,
            PAL_NONE,
            if rtl {
                draw.right - sprite_w
            } else {
                draw.left
            },
            arrow_y,
            None,
            gui_zoom(),
        );
        draw_sprite(
            sprite,
            PAL_NONE,
            if rtl {
                draw.right - 2 * sprite_w
            } else {
                draw.left + sprite_w
            },
            arrow_y,
            None,
            gui_zoom(),
        );
    } else if v.cur_implicit_order_index() == order_index {
        // Draw one arrow before the next implicit order; the next real order will still get two arrows.
        draw_sprite(
            sprite,
            PAL_NONE,
            if rtl {
                draw.right - sprite_w
            } else {
                draw.left
            },
            arrow_y,
            None,
            gui_zoom(),
        );
    }
    sprite_w
}

/// `DrawOrderString`: draws an order in the order or timetable GUI.
pub(crate) fn draw_order_string(
    v: VehicleRef,
    list: OrderListRef,
    order: OrderView<'_>,
    order_index: VehicleOrderID,
    draw: OrderStringDraw,
) {
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let sprite_w = draw_order_arrows(v, order_index, rtl, draw);

    let mut colour = TextColour::TC_BLACK;
    if order.is_type(OrderType::OT_IMPLICIT) {
        colour = (if draw.selected {
            TextColour::TC_SILVER
        } else {
            TextColour::TC_GREY
        })
        .with_flag(TextColour::TC_NO_SHADE);
    } else if draw.selected {
        colour = TextColour::TC_WHITE;
    }

    draw_string(
        draw.left,
        if rtl {
            draw.right - 2 * sprite_w - 3
        } else {
            draw.middle
        },
        draw.y,
        &get_string(
            STR_ORDER_INDEX,
            [Integer(u64::from(order_index.base()) + 1)],
        ),
        TextStyle {
            colour,
            align: StringAlignment::SA_RIGHT.with(StringAlignment::SA_FORCE),
            ..TextStyle::DEFAULT
        },
    );

    let mut line = Vec::new();

    match order.get_type() {
        OrderType::OT_DUMMY => append_get_string(&mut line, STR_INVALID_ORDER, []),

        OrderType::OT_IMPLICIT => {
            append_get_string(
                &mut line,
                STR_ORDER_GO_TO_STATION,
                [
                    Integer(u64::from(STR_ORDER_GO_TO.base())),
                    Integer(u64::from(order.get_destination().base())),
                ],
            );
            if !draw.timetable {
                append_get_string(&mut line, STR_ORDER_IMPLICIT, []);
            }
        }

        OrderType::OT_GOTO_STATION => append_station_order(&mut line, v, order, draw.timetable),

        OrderType::OT_GOTO_DEPOT => append_depot_order(&mut line, v, order, draw.timetable),

        OrderType::OT_GOTO_WAYPOINT => {
            append_get_string(
                &mut line,
                if order
                    .get_non_stop_type()
                    .test(OrderNonStopFlag::NoIntermediate)
                {
                    STR_ORDER_GO_NON_STOP_TO_WAYPOINT
                } else {
                    STR_ORDER_GO_TO_WAYPOINT
                },
                [Integer(u64::from(order.get_destination().base()))],
            );
        }

        OrderType::OT_CONDITIONAL => {
            append_conditional_order(&mut line, v, order, draw.timetable);
        }

        _ => not_reached(),
    }

    // Check range for aircraft.
    if v.r#type() == VehicleType::VEH_AIRCRAFT
        && aircraft_range(v) > 0
        && order.is_goto_order()
        && get_order_distance(
            order_index,
            list.get_next(order_index),
            v,
            Some(list),
            0,
            shared().vehicles().orders(),
        ) > AircraftRef::from_vehicle(v).cached_max_range_sqr()
    {
        append_get_string(&mut line, STR_ORDER_OUT_OF_RANGE, []);
    }

    draw_string(
        if rtl { draw.left } else { draw.middle },
        if rtl { draw.middle } else { draw.right },
        draw.y,
        &line,
        TextStyle {
            colour,
            ..TextStyle::DEFAULT
        },
    );
}

/// `_order_non_stop_dropdown`.
const ORDER_NON_STOP_DROPDOWN: [StringID; 4] = [
    STR_ORDER_GO_TO,
    STR_ORDER_GO_NON_STOP_TO,
    STR_ORDER_GO_VIA,
    STR_ORDER_GO_NON_STOP_VIA,
];

/// `_order_full_load_dropdown`.
const ORDER_FULL_LOAD_DROPDOWN: [StringID; 5] = [
    STR_ORDER_DROP_LOAD_IF_POSSIBLE,
    STR_EMPTY,
    STR_ORDER_DROP_FULL_LOAD_ALL,
    STR_ORDER_DROP_FULL_LOAD_ANY,
    STR_ORDER_DROP_NO_LOADING,
];

/// `_order_unload_dropdown`.
const ORDER_UNLOAD_DROPDOWN: [StringID; 5] = [
    STR_ORDER_DROP_UNLOAD_IF_ACCEPTED,
    STR_ORDER_DROP_UNLOAD,
    STR_ORDER_DROP_TRANSFER,
    STR_EMPTY,
    STR_ORDER_DROP_NO_UNLOADING,
];

/// `_order_goto_dropdown`.
const ORDER_GOTO_DROPDOWN: [StringID; 4] = [
    STR_ORDER_GO_TO,
    STR_ORDER_GO_TO_NEAREST_DEPOT,
    STR_ORDER_CONDITIONAL,
    STR_ORDER_SHARE,
];

/// `_order_goto_dropdown_aircraft`.
const ORDER_GOTO_DROPDOWN_AIRCRAFT: [StringID; 4] = [
    STR_ORDER_GO_TO,
    STR_ORDER_GO_TO_NEAREST_HANGAR,
    STR_ORDER_CONDITIONAL,
    STR_ORDER_SHARE,
];

/// `_order_conditional_variable`: variables for conditional orders; defines dropdown order.
const ORDER_CONDITIONAL_VARIABLE: [OrderConditionVariable; 8] = [
    OrderConditionVariable::LoadPercentage,
    OrderConditionVariable::Reliability,
    OrderConditionVariable::MaxReliability,
    OrderConditionVariable::MaxSpeed,
    OrderConditionVariable::Age,
    OrderConditionVariable::RemainingLifetime,
    OrderConditionVariable::RequiresService,
    OrderConditionVariable::Unconditionally,
];

/// `_order_conditional_condition`.
const ORDER_CONDITIONAL_CONDITION: [StringID; 8] = [
    STR_ORDER_CONDITIONAL_COMPARATOR_EQUALS,
    STR_ORDER_CONDITIONAL_COMPARATOR_NOT_EQUALS,
    STR_ORDER_CONDITIONAL_COMPARATOR_LESS_THAN,
    STR_ORDER_CONDITIONAL_COMPARATOR_LESS_EQUALS,
    STR_ORDER_CONDITIONAL_COMPARATOR_MORE_THAN,
    STR_ORDER_CONDITIONAL_COMPARATOR_MORE_EQUALS,
    STR_ORDER_CONDITIONAL_COMPARATOR_IS_TRUE,
    STR_ORDER_CONDITIONAL_COMPARATOR_IS_FALSE,
];

/// `_order_depot_action_dropdown`.
const ORDER_DEPOT_ACTION_DROPDOWN: [StringID; 4] = [
    STR_ORDER_DROP_GO_ALWAYS_DEPOT,
    STR_ORDER_DROP_SERVICE_DEPOT,
    STR_ORDER_DROP_HALT_DEPOT,
    STR_ORDER_DROP_UNBUNCH,
];

/// `DepotActionStringIndex`.
fn depot_action_string_index(order: OrderView<'_>) -> OrderDepotAction {
    if order
        .get_depot_action_type()
        .test(OrderDepotActionFlag::Halt)
    {
        return OrderDepotAction::Stop;
    }
    if order
        .get_depot_order_type()
        .test(OrderDepotTypeFlag::Service)
    {
        return OrderDepotAction::Service;
    }
    if order
        .get_depot_action_type()
        .test(OrderDepotActionFlag::Unbunch)
    {
        return OrderDepotAction::Unbunch;
    }
    OrderDepotAction::AlwaysGo
}

/// `_order_refit_action_dropdown`.
const ORDER_REFIT_ACTION_DROPDOWN: [StringID; 2] =
    [STR_ORDER_DROP_REFIT_AUTO, STR_ORDER_DROP_REFIT_AUTO_ANY];

/// `GetOrderCmdFromTile`: get the order command a vehicle can do in a given tile (or empty order
/// if the vehicle can do nothing in the tile).
fn get_order_cmd_from_tile(v: VehicleRef, tile: TileIndex) -> Order {
    let world = World::new(shared());
    let mut order = Order::default();

    // check depot first
    let transport = TransportType::from_underlying(v.r#type().to_underlying());
    let local = local_company(shared());
    if world.is_depot_type_tile(tile, transport) && world.is_tile_owner(tile, local) {
        order.make_go_to_depot(
            world.get_depot_destination_index(tile),
            OrderDepotTypeFlags::from_element(OrderDepotTypeFlag::PartOfOrders),
            if settings_client().gui.new_nonstop.get() && v.is_ground_vehicle() {
                OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate)
            } else {
                OrderNonStopFlags::EMPTY
            },
            OrderDepotActionFlags::EMPTY,
            CargoType::CARGO_NO_REFIT,
        );

        if ctrl_pressed() {
            // Now we are allowed to set the action type.
            order.set_depot_action_type(OrderDepotActionFlags::from_element(
                OrderDepotActionFlag::Unbunch,
            ));
        }

        return order;
    }

    // check rail waypoint
    if world.is_rail_waypoint_tile(tile)
        && v.r#type() == VehicleType::VEH_TRAIN
        && world.is_tile_owner(tile, local)
    {
        order.make_go_to_waypoint(world.get_station_index(tile));
        if settings_client().gui.new_nonstop.get() != ctrl_pressed() {
            order.set_non_stop_type(
                OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate).with(
                    OrderNonStopFlags::from_element(OrderNonStopFlag::NoDestination),
                ),
            );
        }
        return order;
    }

    // check road waypoint
    if world.is_road_waypoint_tile(tile)
        && v.r#type() == VehicleType::VEH_ROAD
        && world.is_tile_owner(tile, local)
    {
        order.make_go_to_waypoint(world.get_station_index(tile));
        if settings_client().gui.new_nonstop.get() != ctrl_pressed() {
            order.set_non_stop_type(
                OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate).with(
                    OrderNonStopFlags::from_element(OrderNonStopFlag::NoDestination),
                ),
            );
        }
        return order;
    }

    // check buoy (no ownership)
    if world.is_buoy_tile(tile) && v.r#type() == VehicleType::VEH_SHIP {
        order.make_go_to_waypoint(world.get_station_index(tile));
        return order;
    }

    // check for station or industry with neutral station
    if world.is_tile_type(tile, TileType::MP_STATION)
        || world.is_tile_type(tile, TileType::MP_INDUSTRY)
    {
        let st = if world.is_tile_type(tile, TileType::MP_STATION) {
            StationRef::get_by_tile(&world, tile)
        } else {
            IndustryRef::get_by_tile(&world, tile).neutral_station()
        };
        if let Some(st) = st.filter(|st| st.owner() == local || st.owner() == Owner::OWNER_NONE) {
            let facil = match v.r#type() {
                VehicleType::VEH_SHIP => StationFacilities::from_element(StationFacility::Dock),
                VehicleType::VEH_TRAIN => StationFacilities::from_element(StationFacility::Train),
                VehicleType::VEH_AIRCRAFT => {
                    StationFacilities::from_element(StationFacility::Airport)
                }
                VehicleType::VEH_ROAD => StationFacilities::from_element(StationFacility::BusStop)
                    .with(StationFacilities::from_element(StationFacility::TruckStop)),
                _ => not_reached(),
            };
            if st.facilities().any(facil) {
                order.make_go_to_station(st.index());
                if ctrl_pressed() {
                    order.set_load_type(OrderLoadType::FullLoadAny);
                }
                if settings_client().gui.new_nonstop.get() && v.is_ground_vehicle() {
                    order.set_non_stop_type(OrderNonStopFlags::from_element(
                        OrderNonStopFlag::NoIntermediate,
                    ));
                }
                order.set_stop_location(if v.r#type() == VehicleType::VEH_TRAIN {
                    settings_client().gui.stop_location.get()
                } else {
                    OrderStopLocation::FarEnd
                });
                return order;
            }
        }
    }

    // not found
    order.free();
    order
}

/// `OrderHotKeys`: hotkeys for the order window.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct OrderHotKeys(i32);

impl OrderHotKeys {
    const OHK_SKIP: Self = Self(0);
    const OHK_DELETE: Self = Self(1);
    const OHK_GOTO: Self = Self(2);
    const OHK_NONSTOP: Self = Self(3);
    const OHK_FULLLOAD: Self = Self(4);
    const OHK_UNLOAD: Self = Self(5);
    const OHK_NEAREST_DEPOT: Self = Self(6);
    const OHK_ALWAYS_SERVICE: Self = Self(7);
    const OHK_TRANSFER: Self = Self(8);
    const OHK_NO_UNLOAD: Self = Self(9);
    const OHK_NO_LOAD: Self = Self(10);
}

/// `OrdersWindow::OrderPlaceObjectState`: under what reason we are using the `PlaceObject`
/// functionality.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct OrderPlaceObjectState(u8);

impl OrderPlaceObjectState {
    const OPOS_NONE: Self = Self(0);
    const OPOS_GOTO: Self = Self(1);
    const OPOS_CONDITIONAL: Self = Self(2);
    const OPOS_SHARE: Self = Self(3);
    const OPOS_END: Self = Self(4);
}

/// `OrdersWindow::DisplayPane`: displayed planes of the `NWID_SELECTION` widgets.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct DisplayPane(u8);

impl DisplayPane {
    // WID_O_SEL_TOP_ROW_GROUNDVEHICLE
    /// Display the row for normal/depot orders in the top row of the train/rv order window.
    const DP_GROUNDVEHICLE_ROW_NORMAL: Self = Self(0);
    /// Display the row for conditional orders in the top row of the train/rv order window.
    const DP_GROUNDVEHICLE_ROW_CONDITIONAL: Self = Self(1);

    // WID_O_SEL_TOP_LEFT
    /// Display 'load' in the left button of the top row of the train/rv order window.
    const DP_LEFT_LOAD: Self = Self(0);
    /// Display 'refit' in the left button of the top row of the train/rv order window.
    const DP_LEFT_REFIT: Self = Self(1);

    // WID_O_SEL_TOP_MIDDLE
    /// Display 'unload' in the middle button of the top row of the train/rv order window.
    const DP_MIDDLE_UNLOAD: Self = Self(0);
    /// Display 'service' in the middle button of the top row of the train/rv order window.
    const DP_MIDDLE_SERVICE: Self = Self(1);

    // WID_O_SEL_TOP_RIGHT
    /// Display an empty panel in the right button of the top row of the train/rv order window.
    const DP_RIGHT_EMPTY: Self = Self(0);
    /// Display 'refit' in the right button of the top row of the train/rv order window.
    const DP_RIGHT_REFIT: Self = Self(1);

    // WID_O_SEL_TOP_ROW
    /// Display 'load' / 'unload' / 'refit' buttons in the top row of the ship/airplane order window.
    const DP_ROW_LOAD: Self = Self(0);
    /// Display 'refit' / 'service' buttons in the top row of the ship/airplane order window.
    const DP_ROW_DEPOT: Self = Self(1);
    /// Display the conditional order buttons in the top row of the ship/airplane order window.
    const DP_ROW_CONDITIONAL: Self = Self(2);

    // WID_O_SEL_BOTTOM_MIDDLE
    /// Display 'delete' in the middle button of the bottom row of the vehicle order window.
    const DP_BOTTOM_MIDDLE_DELETE: Self = Self(0);
    /// Display 'stop sharing' in the middle button of the bottom row of the vehicle order window.
    const DP_BOTTOM_MIDDLE_STOP_SHARING: Self = Self(1);
}

/// `OrdersWindow`: order window code for all vehicles (`order_gui.cpp`).
///
/// At the bottom of the window two button rows are located for changing the orders of the vehicle.
///
/// # Top row
///
/// The top-row is for manipulating an individual order. What row is displayed depends on the type
/// of vehicle, and whether or not you are the owner of the vehicle.
///
/// The top-row buttons of one of your trains or road vehicles is one of the following three cases:
/// ```text
/// +-----------------+-----------------+-----------------+-----------------+
/// |    NON-STOP     |    FULL_LOAD    |     UNLOAD      |      REFIT      | (normal)
/// +-----------------+-----+-----------+-----------+-----+-----------------+
/// |       COND_VAR        |    COND_COMPARATOR    |      COND_VALUE       | (for conditional orders)
/// +-----------------+-----+-----------+-----------+-----+-----------------+
/// |    NON-STOP     |      REFIT      |     SERVICE     |     (empty)     | (for depot orders)
/// +-----------------+-----------------+-----------------+-----------------+
/// ```
///
/// Airplanes and ships have one of the following three top-row button rows:
/// ```text
/// +-----------------+-----------------+-----------------+
/// |    FULL_LOAD    |     UNLOAD      |      REFIT      | (normal)
/// +-----------------+-----------------+-----------------+
/// |    COND_VAR     | COND_COMPARATOR |   COND_VALUE    | (for conditional orders)
/// +-----------------+--------+--------+-----------------+
/// |            REFIT         |          SERVICE         | (for depot order)
/// +--------------------------+--------------------------+
/// ```
///
/// # Bottom row
///
/// The second row (the bottom row) is for manipulating the list of orders:
/// ```text
/// +-----------------+-----------------+-----------------+
/// |      SKIP       |     DELETE      |      GOTO       |
/// +-----------------+-----------------+-----------------+
/// ```
///
/// For vehicles of other companies, both button rows are not displayed.
struct OrdersWindow {
    selected_order: Cell<i32>,
    /// Order over which another order is dragged, `INVALID_VEH_ORDER_ID` if none.
    order_over: Cell<VehicleOrderID>,
    goto_type: Cell<OrderPlaceObjectState>,
    /// Vehicle chain can be refitted in depot.
    can_do_refit: Cell<bool>,
    /// Vehicle chain can be auto-refitted.
    can_do_autorefit: Cell<bool>,
}

impl OrdersWindow {
    /// Construct and open an `OrdersWindow` for `v`.
    fn open(desc: &'static RustWindowDesc, v: VehicleRef) -> WindowRef {
        new_window(
            desc,
            |_| Self {
                selected_order: Cell::new(-1),
                order_over: Cell::new(VehicleOrderID::INVALID_VEH_ORDER_ID),
                goto_type: Cell::new(OrderPlaceObjectState::OPOS_NONE),
                can_do_refit: Cell::new(false),
                can_do_autorefit: Cell::new(false),
            },
            |this, w| {
                w.create_nested_tree();
                if let Some(nwid) = w.widget(WID_O_DEPOT_ACTION) {
                    nwid.set_tool_tip(StringID::from_base(
                        STR_ORDER_TRAIN_DEPOT_ACTION_TOOLTIP.base()
                            + u32::from(v.r#type().to_underlying()),
                    ));
                }
                w.finish_init_nested(WindowNumber::from(v.index()));

                w.set_owner(v.owner());

                this.update_auto_refit_state(v);

                if settings_client().gui.quick_goto.get() && v.owner() == local_company(shared()) {
                    // If there are less than 2 station, make Go To active.
                    let station_orders = order_list(v).map_or(0, |list| {
                        (0..list.len())
                            .filter(|&i| list.order(i).view().is_type(OrderType::OT_GOTO_STATION))
                            .count()
                    });

                    if station_orders < 2 {
                        this.order_click_goto(w, OrderPlaceObjectState::OPOS_GOTO);
                    }
                }
                this.on_invalidate_data(
                    w,
                    VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying(),
                    true,
                );
            },
        )
    }

    /// `OrderGetSel`: return the memorised selected order if valid, else the number of orders.
    fn order_get_sel(&self, v: VehicleRef) -> VehicleOrderID {
        let num = self.selected_order.get();
        let num_orders = get_num_orders(v);
        if let Ok(idx) = u8::try_from(num)
            && idx < num_orders.base()
        {
            VehicleOrderID::from_base(idx)
        } else {
            num_orders
        }
    }

    /// `GetOrderFromPt`: calculate the selected order from a window-relative Y coordinate.
    fn get_order_from_pt(w: WindowRef, v: VehicleRef, y: i32) -> VehicleOrderID {
        let sel = w.scrollbar(WID_O_SCROLLBAR).get_scrolled_row_from_widget(
            y,
            w,
            WID_O_ORDER_LIST,
            i32::from(widget_dimensions().framerect.top),
            -1,
        );
        if sel == i32::MAX {
            return VehicleOrderID::INVALID_VEH_ORDER_ID;
        }
        // One past the orders is the 'End of Orders' line.
        native_assert!(is_inside_bs(
            sel.cast_unsigned() as usize,
            0,
            usize::from(get_num_orders(v).base()) + 1
        ));
        VehicleOrderID::from_base(u8::try_from(sel).expect("row index fits in VehicleOrderID"))
    }

    /// `OrderClick_Goto`: handle the click on the goto button.
    fn order_click_goto(&self, w: WindowRef, r#type: OrderPlaceObjectState) {
        native_assert!(
            r#type > OrderPlaceObjectState::OPOS_NONE && r#type < OrderPlaceObjectState::OPOS_END
        );
        let style = match r#type {
            // OPOS_GOTO
            OrderPlaceObjectState::OPOS_GOTO => {
                HighLightStyle::HT_RECT.with(HighLightStyle::HT_VEHICLE)
            }
            // OPOS_CONDITIONAL
            OrderPlaceObjectState::OPOS_CONDITIONAL => HighLightStyle::HT_NONE,
            // OPOS_SHARE
            OrderPlaceObjectState::OPOS_SHARE => HighLightStyle::HT_VEHICLE,
            _ => not_reached(),
        };
        set_object_to_place_wnd(ANIMCURSOR_PICKSTATION, PAL_NONE, style, w);
        self.goto_type.set(r#type);
        w.set_widget_dirty(WID_O_GOTO);
    }

    /// `OrderClick_FullLoad`: handle the click on the full load button.
    fn order_click_full_load(&self, v: VehicleRef, mut load_type: OrderLoadType, toggle: bool) {
        let sel_ord = self.order_get_sel(v);
        let Some(order) = get_order(v, sel_ord) else {
            return;
        };
        let order = order.view();

        if toggle && order.load_type() == load_type {
            load_type = OrderLoadType::LoadIfPossible; // reset to 'default'
        }
        if order.load_type() == load_type {
            return; // If we still match, do nothing
        }

        CmdModifyOrder {
            veh: v.index(),
            sel_ord,
            mof: ModifyOrderFlags::MOF_LOAD,
            data: u16::from(load_type.to_underlying()),
        }
        .post_at(
            v.tile(),
            STR_ERROR_CAN_T_MODIFY_THIS_ORDER,
            CommandCallback::NONE,
        );
    }

    /// `OrderClick_Service`: handle the click on the service / depot action button.
    fn order_click_service(&self, v: VehicleRef, i: Option<OrderDepotAction>) {
        let sel_ord = self.order_get_sel(v);

        let action = if let Some(action) = i {
            action
        } else {
            let Some(order) = get_order(v, sel_ord) else {
                return;
            };
            if order
                .view()
                .get_depot_order_type()
                .test(OrderDepotTypeFlag::Service)
            {
                OrderDepotAction::AlwaysGo
            } else {
                OrderDepotAction::Service
            }
        };
        CmdModifyOrder {
            veh: v.index(),
            sel_ord,
            mof: ModifyOrderFlags::MOF_DEPOT_ACTION,
            data: u16::from(action.to_underlying()),
        }
        .post_at(
            v.tile(),
            STR_ERROR_CAN_T_MODIFY_THIS_ORDER,
            CommandCallback::NONE,
        );
    }

    /// `OrderClick_NearestDepot`: handle the click on the service in nearest depot button.
    fn order_click_nearest_depot(&self, v: VehicleRef) {
        let mut order = Order::default();
        order.make_go_to_depot(
            DestinationID::from(DepotID::Invalid),
            OrderDepotTypeFlags::from_element(OrderDepotTypeFlag::PartOfOrders),
            if settings_client().gui.new_nonstop.get() && v.is_ground_vehicle() {
                OrderNonStopFlags::from_element(OrderNonStopFlag::NoIntermediate)
            } else {
                OrderNonStopFlags::EMPTY
            },
            OrderDepotActionFlags::EMPTY,
            CargoType::CARGO_NO_REFIT,
        );
        order.set_depot_action_type(OrderDepotActionFlags::from_element(
            OrderDepotActionFlag::NearestDepot,
        ));

        CmdInsertOrder {
            veh: v.index(),
            sel_ord: self.order_get_sel(v),
            new_order: order,
        }
        .post_at(
            v.tile(),
            STR_ERROR_CAN_T_INSERT_NEW_ORDER,
            CommandCallback::NONE,
        );
    }

    /// `OrderClick_Unload`: handle the click on the unload button.
    fn order_click_unload(
        &self,
        w: WindowRef,
        v: VehicleRef,
        mut unload_type: OrderUnloadType,
        toggle: bool,
    ) {
        let sel_ord = self.order_get_sel(v);
        let Some(order) = get_order(v, sel_ord) else {
            return;
        };
        let order = order.view();

        if toggle && order.unload_type() == unload_type {
            unload_type = OrderUnloadType::UnloadIfPossible;
        }
        if order.unload_type() == unload_type {
            return; // If we still match, do nothing
        }

        CmdModifyOrder {
            veh: v.index(),
            sel_ord,
            mof: ModifyOrderFlags::MOF_UNLOAD,
            data: u16::from(unload_type.to_underlying()),
        }
        .post_at(
            v.tile(),
            STR_ERROR_CAN_T_MODIFY_THIS_ORDER,
            CommandCallback::NONE,
        );

        // Transfer and unload orders with leave empty as default
        if unload_type == OrderUnloadType::Transfer || unload_type == OrderUnloadType::Unload {
            CmdModifyOrder {
                veh: v.index(),
                sel_ord,
                mof: ModifyOrderFlags::MOF_LOAD,
                data: u16::from(OrderLoadType::NoLoad.to_underlying()),
            }
            .post_at(v.tile(), STR_NULL, CommandCallback::NONE);
            w.set_widget_dirty(WID_O_FULL_LOAD);
        }
    }

    /// `OrderClick_Nonstop`: handle the click on the nonstop button.
    fn order_click_nonstop(
        &self,
        w: WindowRef,
        v: VehicleRef,
        non_stop: Option<OrderNonStopFlags>,
    ) {
        if !v.is_ground_vehicle() {
            return;
        }

        let sel_ord = self.order_get_sel(v);
        let Some(order) = get_order(v, sel_ord) else {
            return;
        };
        let current = order.view().get_non_stop_type();
        if non_stop == Some(current) {
            return;
        }

        // Keypress if no value, so 'toggle' to the next
        let non_stop = non_stop.unwrap_or_else(|| current.flip(OrderNonStopFlag::NoIntermediate));

        w.set_widget_dirty(WID_O_NON_STOP);
        CmdModifyOrder {
            veh: v.index(),
            sel_ord,
            mof: ModifyOrderFlags::MOF_NON_STOP,
            data: u16::from(non_stop.base()),
        }
        .post_at(
            v.tile(),
            STR_ERROR_CAN_T_MODIFY_THIS_ORDER,
            CommandCallback::NONE,
        );
    }

    /// `OrderClick_Skip`: handle the click on the skip button.
    fn order_click_skip(&self, v: VehicleRef) {
        // Don't skip when there's nothing to skip
        let ctrl = ctrl_pressed();
        if ctrl && v.cur_implicit_order_index() == self.order_get_sel(v) {
            return;
        }
        let num_orders = get_num_orders(v).base();
        if num_orders <= 1 {
            return;
        }

        let target = if ctrl {
            self.order_get_sel(v)
        } else {
            let next = (u32::from(v.cur_implicit_order_index().base()) + 1) % u32::from(num_orders);
            VehicleOrderID::from_base(u8::try_from(next).expect("modulo u8 fits in u8"))
        };
        CmdSkipToOrder {
            veh_id: v.index(),
            sel_ord: target,
        }
        .post_at(
            v.tile(),
            if ctrl {
                STR_ERROR_CAN_T_SKIP_TO_ORDER
            } else {
                STR_ERROR_CAN_T_SKIP_ORDER
            },
            CommandCallback::NONE,
        );
    }

    /// `OrderClick_Delete`: handle the click on the delete button.
    fn order_click_delete(&self, w: WindowRef, v: VehicleRef) {
        // When networking, move one order lower
        let selected = self.selected_order.get() + i32::from(networking());

        if (CmdDeleteOrder {
            veh_id: v.index(),
            sel_ord: self.order_get_sel(v),
        })
        .post_at(
            v.tile(),
            STR_ERROR_CAN_T_DELETE_THIS_ORDER,
            CommandCallback::NONE,
        ) {
            self.selected_order
                .set(if selected >= i32::from(get_num_orders(v).base()) {
                    -1
                } else {
                    selected
                });
            self.update_button_state(w);
        }
    }

    /// `OrderClick_StopSharing`: handle the click on the 'stop sharing' button.
    fn order_click_stop_sharing(&self, w: WindowRef, v: VehicleRef) {
        let list = order_list(v);
        let shared_orders = list.is_some_and(OrderListRef::is_shared);
        let num_orders = list.map_or(VehicleOrderID::from_base(0), OrderListRef::get_num_orders);
        // Don't try to stop sharing orders if 'End of Shared Orders' isn't selected.
        if !shared_orders || self.selected_order.get() != i32::from(num_orders.base()) {
            return;
        }
        // If Ctrl is pressed, delete the order list as if we clicked the 'Delete' button.
        if ctrl_pressed() {
            self.order_click_delete(w, v);
            return;
        }

        // Get another vehicle that share orders with this vehicle.
        let other_shared = if first_shared(v) == Some(v) {
            next_shared(v)
        } else {
            previous_shared(v)
        }
        .expect("shared order list has another vehicle");
        // Copy the order list of the other vehicle.
        if (CmdCloneOrder {
            action: CloneOptions::CO_COPY,
            veh_dst: v.index(),
            veh_src: other_shared.index(),
        })
        .post_at(
            v.tile(),
            STR_ERROR_CAN_T_STOP_SHARING_ORDER_LIST,
            CommandCallback::NONE,
        ) {
            self.update_button_state(w);
        }
    }

    /// `OrderClick_Refit`: handle the click on the refit button.
    fn order_click_refit(&self, w: WindowRef, v: VehicleRef, i: i32, auto_refit: bool) {
        if ctrl_pressed() {
            // Cancel refitting
            CmdOrderRefit {
                veh: v.index(),
                order_number: self.order_get_sel(v),
                cargo: CargoType::CARGO_NO_REFIT,
            }
            .post_at(v.tile(), STR_NULL, CommandCallback::NONE);
        } else if i == 1 {
            // Auto-refit to available cargo type.
            CmdOrderRefit {
                veh: v.index(),
                order_number: self.order_get_sel(v),
                cargo: CargoType::CARGO_AUTO_REFIT,
            }
            .post_at(v.tile(), STR_NULL, CommandCallback::NONE);
        } else {
            show_vehicle_refit_window(v, self.order_get_sel(v), Some(w), auto_refit);
        }
    }

    /// `UpdateAutoRefitState`: cache auto-refittability of the vehicle chain.
    fn update_auto_refit_state(&self, v: VehicleRef) {
        let mut can_do_refit = false;
        let mut can_do_autorefit = false;
        let mut cur = Some(v);
        while let Some(part) = cur {
            if is_engine_refittable(engine_capabilities(), part.engine_type()) {
                can_do_refit = true;
            }
            if EngineRef::get(part.engine_type())
                .info()
                .misc_flags()
                .test(EngineMiscFlag::AutoRefit)
            {
                can_do_autorefit = true;
            }
            cur = if part.is_ground_vehicle() {
                part.next()
            } else {
                None
            };
        }
        self.can_do_refit.set(can_do_refit);
        self.can_do_autorefit.set(can_do_autorefit);
    }

    /// Set the displayed planes of the top button row for normal/depot ground-vehicle vs
    /// non-ground orders.
    fn set_top_row_normal_planes(
        w: WindowRef,
        has_row_sel: bool,
        row_plane: DisplayPane,
        left: DisplayPane,
        middle: DisplayPane,
        right: DisplayPane,
    ) {
        if has_row_sel {
            w.set_displayed_plane(WID_O_SEL_TOP_ROW, i32::from(row_plane.0));
        } else {
            w.set_displayed_plane(
                WID_O_SEL_TOP_ROW_GROUNDVEHICLE,
                i32::from(DisplayPane::DP_GROUNDVEHICLE_ROW_NORMAL.0),
            );
            w.set_displayed_plane(WID_O_SEL_TOP_LEFT, i32::from(left.0));
            w.set_displayed_plane(WID_O_SEL_TOP_MIDDLE, i32::from(middle.0));
            w.set_displayed_plane(WID_O_SEL_TOP_RIGHT, i32::from(right.0));
        }
    }

    /// Enable and set the lowered state of `WID_O_NON_STOP` on ground-vehicle windows.
    fn update_ground_nonstop(w: WindowRef, has_row_sel: bool, order: OrderView<'_>) {
        if !has_row_sel {
            w.enable_widget(WID_O_NON_STOP);
            w.set_widget_lowered_state(
                WID_O_NON_STOP,
                order
                    .get_non_stop_type()
                    .test(OrderNonStopFlag::NoIntermediate),
            );
        }
    }

    /// Update the top row for a conditional order.
    fn update_conditional_row_buttons(w: WindowRef, order: OrderView<'_>, has_row_sel: bool) {
        if has_row_sel {
            w.set_displayed_plane(
                WID_O_SEL_TOP_ROW,
                i32::from(DisplayPane::DP_ROW_CONDITIONAL.0),
            );
        } else {
            w.set_displayed_plane(
                WID_O_SEL_TOP_ROW_GROUNDVEHICLE,
                i32::from(DisplayPane::DP_GROUNDVEHICLE_ROW_CONDITIONAL.0),
            );
        }
        let ocv = order.condition_variable();
        // Set the strings for the dropdown boxes.
        w.core_widget(WID_O_COND_VARIABLE)
            .set_string(StringID::from_base(
                STR_ORDER_CONDITIONAL_LOAD_PERCENTAGE.base() + u32::from(ocv.to_underlying()),
            ));
        w.core_widget(WID_O_COND_COMPARATOR).set_string(
            ORDER_CONDITIONAL_CONDITION[usize::from(order.condition_comparator().to_underlying())],
        );
        w.set_widget_disabled_state(
            WID_O_COND_COMPARATOR,
            ocv == OrderConditionVariable::Unconditionally,
        );
        w.set_widget_disabled_state(
            WID_O_COND_VALUE,
            ocv == OrderConditionVariable::RequiresService
                || ocv == OrderConditionVariable::Unconditionally,
        );
    }

    /// `UpdateButtonState`: update the first row of buttons for a selected order.
    fn update_order_row_buttons(&self, w: WindowRef, order: OrderView<'_>, has_row_sel: bool) {
        let no_dest = order
            .get_non_stop_type()
            .test(OrderNonStopFlag::NoDestination);
        w.set_widget_disabled_state(WID_O_FULL_LOAD, no_dest); // full load
        w.set_widget_disabled_state(WID_O_UNLOAD, no_dest); // unload

        match order.get_type() {
            OrderType::OT_GOTO_STATION => {
                Self::set_top_row_normal_planes(
                    w,
                    has_row_sel,
                    DisplayPane::DP_ROW_LOAD,
                    DisplayPane::DP_LEFT_LOAD,
                    DisplayPane::DP_MIDDLE_UNLOAD,
                    DisplayPane::DP_RIGHT_REFIT,
                );
                Self::update_ground_nonstop(w, has_row_sel, order);
                w.set_widget_lowered_state(
                    WID_O_FULL_LOAD,
                    order.load_type() == OrderLoadType::FullLoadAny,
                );
                w.set_widget_lowered_state(
                    WID_O_UNLOAD,
                    order.unload_type() == OrderUnloadType::Unload,
                );

                // Can only do refitting when stopping at the destination and loading cargo.
                // Also enable the button if a refit is already set to allow clearing it.
                w.set_widget_disabled_state(
                    WID_O_REFIT_DROPDOWN,
                    order.load_type() == OrderLoadType::NoLoad
                        || no_dest
                        || ((!self.can_do_refit.get() || !self.can_do_autorefit.get())
                            && !order.is_refit()),
                );
            }

            OrderType::OT_GOTO_WAYPOINT => {
                Self::set_top_row_normal_planes(
                    w,
                    has_row_sel,
                    DisplayPane::DP_ROW_LOAD,
                    DisplayPane::DP_LEFT_LOAD,
                    DisplayPane::DP_MIDDLE_UNLOAD,
                    DisplayPane::DP_RIGHT_EMPTY,
                );
                Self::update_ground_nonstop(w, has_row_sel, order);
                w.disable_widget(WID_O_FULL_LOAD);
                w.disable_widget(WID_O_UNLOAD);
                w.disable_widget(WID_O_REFIT_DROPDOWN);
            }

            OrderType::OT_GOTO_DEPOT => {
                Self::set_top_row_normal_planes(
                    w,
                    has_row_sel,
                    DisplayPane::DP_ROW_DEPOT,
                    DisplayPane::DP_LEFT_REFIT,
                    DisplayPane::DP_MIDDLE_SERVICE,
                    DisplayPane::DP_RIGHT_EMPTY,
                );
                Self::update_ground_nonstop(w, has_row_sel, order);
                // Disable refit button if the order is no 'always go' order.
                // However, keep the service button enabled for refit-orders to allow clearing
                // refits (without knowing about ctrl).
                w.set_widget_disabled_state(
                    WID_O_REFIT,
                    order
                        .get_depot_order_type()
                        .test(OrderDepotTypeFlag::Service)
                        || order
                            .get_depot_action_type()
                            .test(OrderDepotActionFlag::Halt)
                        || (!self.can_do_refit.get() && !order.is_refit()),
                );
            }

            OrderType::OT_CONDITIONAL => {
                Self::update_conditional_row_buttons(w, order, has_row_sel);
            }

            // every other order
            _ => {
                Self::set_top_row_normal_planes(
                    w,
                    has_row_sel,
                    DisplayPane::DP_ROW_LOAD,
                    DisplayPane::DP_LEFT_LOAD,
                    DisplayPane::DP_MIDDLE_UNLOAD,
                    DisplayPane::DP_RIGHT_EMPTY,
                );
                if !has_row_sel {
                    w.disable_widget(WID_O_NON_STOP);
                }
                w.disable_widget(WID_O_FULL_LOAD);
                w.disable_widget(WID_O_UNLOAD);
                w.disable_widget(WID_O_REFIT_DROPDOWN);
            }
        }
    }

    /// `UpdateButtonState`.
    fn update_button_state(&self, w: WindowRef) {
        let v = vehicle_of(w);
        if v.owner() != local_company(shared()) {
            return; // No buttons are displayed with competitor order windows.
        }

        let list = order_list(v);
        let shared_orders = list.is_some_and(OrderListRef::is_shared);
        let num_orders = list.map_or(VehicleOrderID::from_base(0), OrderListRef::get_num_orders);
        let selected = self.selected_order.get();
        let sel = if let Ok(idx) = u8::try_from(selected)
            && idx < num_orders.base()
        {
            VehicleOrderID::from_base(idx)
        } else {
            num_orders
        };
        let order = list.and_then(|l| l.get_order_at(sel)).map(OrderRef::view);

        // Second row.
        // skip
        w.set_widget_disabled_state(WID_O_SKIP, num_orders.base() <= 1);

        // delete / stop sharing
        if shared_orders && selected == i32::from(num_orders.base()) {
            // The 'End of Shared Orders' order is selected, show the 'stop sharing' button.
            w.set_displayed_plane(
                WID_O_SEL_BOTTOM_MIDDLE,
                i32::from(DisplayPane::DP_BOTTOM_MIDDLE_STOP_SHARING.0),
            );
        } else {
            // The 'End of Shared Orders' order isn't selected, show the 'delete' button.
            w.set_displayed_plane(
                WID_O_SEL_BOTTOM_MIDDLE,
                i32::from(DisplayPane::DP_BOTTOM_MIDDLE_DELETE.0),
            );
            let disabled = (u32::from(num_orders.base())
                + u32::from(shared_orders || num_orders.base() != 0))
                <= selected.cast_unsigned();
            w.set_widget_disabled_state(WID_O_DELETE, disabled);

            // Set the tooltip of the 'delete' button depending on whether the
            // 'End of Orders' order or a regular order is selected.
            let nwi = w.core_widget(WID_O_DELETE);
            nwi.set_string(STR_ORDERS_DELETE_BUTTON);
            if selected == i32::from(num_orders.base()) {
                nwi.set_tool_tip(STR_ORDERS_DELETE_ALL_TOOLTIP);
            } else {
                nwi.set_tool_tip(STR_ORDERS_DELETE_TOOLTIP);
            }
        }

        // First row.
        w.raise_widget(WID_O_FULL_LOAD);
        w.raise_widget(WID_O_UNLOAD);

        // Selection widgets.
        // Train or road vehicle.
        let train_row_sel = w.widget(WID_O_SEL_TOP_ROW_GROUNDVEHICLE);
        let left_sel = w.widget(WID_O_SEL_TOP_LEFT);
        let middle_sel = w.widget(WID_O_SEL_TOP_MIDDLE);
        let right_sel = w.widget(WID_O_SEL_TOP_RIGHT);
        // Ship or airplane.
        let row_sel = w.widget(WID_O_SEL_TOP_ROW);
        native_assert!(
            row_sel.is_some()
                || (train_row_sel.is_some()
                    && left_sel.is_some()
                    && middle_sel.is_some()
                    && right_sel.is_some())
        );

        if let Some(order) = order {
            self.update_order_row_buttons(w, order, row_sel.is_some());
        } else {
            if row_sel.is_some() {
                w.set_displayed_plane(WID_O_SEL_TOP_ROW, i32::from(DisplayPane::DP_ROW_LOAD.0));
            } else {
                w.set_displayed_plane(
                    WID_O_SEL_TOP_ROW_GROUNDVEHICLE,
                    i32::from(DisplayPane::DP_GROUNDVEHICLE_ROW_NORMAL.0),
                );
                w.set_displayed_plane(WID_O_SEL_TOP_LEFT, i32::from(DisplayPane::DP_LEFT_LOAD.0));
                w.set_displayed_plane(
                    WID_O_SEL_TOP_MIDDLE,
                    i32::from(DisplayPane::DP_MIDDLE_UNLOAD.0),
                );
                w.set_displayed_plane(
                    WID_O_SEL_TOP_RIGHT,
                    i32::from(DisplayPane::DP_RIGHT_EMPTY.0),
                );
                w.disable_widget(WID_O_NON_STOP);
                w.raise_widget(WID_O_NON_STOP);
            }
            w.disable_widget(WID_O_FULL_LOAD);
            w.disable_widget(WID_O_UNLOAD);
            w.disable_widget(WID_O_REFIT_DROPDOWN);
        }

        // Disable list of vehicles with the same shared orders if there is no list
        w.set_widget_disabled_state(WID_O_SHARED_ORDER_LIST, !shared_orders);

        w.set_dirty();
    }

    /// Handle a click on `WID_O_ORDER_LIST`.
    fn click_order_list(&self, w: WindowRef, v: VehicleRef, pt: Point, click_count: i32) {
        if self.goto_type.get() == OrderPlaceObjectState::OPOS_CONDITIONAL {
            let order_id = Self::get_order_from_pt(w, v, cursor().pos.get().y - w.top());
            if order_id != VehicleOrderID::INVALID_VEH_ORDER_ID {
                let mut order = Order::default();
                order.make_conditional(order_id);

                CmdInsertOrder {
                    veh: v.index(),
                    sel_ord: self.order_get_sel(v),
                    new_order: order,
                }
                .post_at(
                    v.tile(),
                    STR_ERROR_CAN_T_INSERT_NEW_ORDER,
                    CommandCallback::NONE,
                );
            }
            reset_object_to_place();
            return;
        }

        let sel = Self::get_order_from_pt(w, v, pt.y);

        if ctrl_pressed() && sel < get_num_orders(v) {
            let order = get_order(v, sel).expect("sel < num_orders").view();
            let xy = get_location(order, v, false, shared().vehicles().orders());
            if xy != TileIndex::INVALID_TILE {
                scroll_main_window_to_tile(xy, false);
            }
            return;
        }

        // This order won't be selected any more, close all child windows and dropdowns
        w.close_child_windows(WindowClass::WC_INVALID);

        let local = local_company(shared());
        if sel == VehicleOrderID::INVALID_VEH_ORDER_ID || v.owner() != local {
            // Deselect clicked order
            self.selected_order.set(-1);
        } else if i32::from(sel.base()) == self.selected_order.get() && click_count > 1 {
            if v.r#type() == VehicleType::VEH_TRAIN && sel < get_num_orders(v) {
                let order = get_order(v, sel).expect("sel < num_orders").view();
                let next_loc = (u16::from(order.stop_location().to_underlying()) + 1)
                    % u16::from(OrderStopLocation::End.to_underlying());
                CmdModifyOrder {
                    veh: v.index(),
                    sel_ord: sel,
                    mof: ModifyOrderFlags::MOF_STOP_LOCATION,
                    data: next_loc,
                }
                .post_at(
                    v.tile(),
                    STR_ERROR_CAN_T_MODIFY_THIS_ORDER,
                    CommandCallback::NONE,
                );
            }
        } else {
            // Select clicked order
            self.selected_order.set(i32::from(sel.base()));

            if v.owner() == local {
                // Activate drag and drop
                set_object_to_place_wnd(SPR_CURSOR_MOUSE, PAL_NONE, HighLightStyle::HT_DRAG, w);
            }
        }

        self.update_button_state(w);
    }

    /// Draw the destination highlight bar when dragging an order over `WID_O_ORDER_LIST`.
    fn draw_drag_highlight(
        &self,
        w: WindowRef,
        ir: Rect,
        line_height: i32,
        num_orders: u8,
        order_over: VehicleOrderID,
    ) {
        let vscroll = w.scrollbar(WID_O_SCROLLBAR);
        let selected_order = self.selected_order.get();
        let framerect_top = i32::from(widget_dimensions().framerect.top);
        let mut y = ir.top;
        let mut order_idx = u8::try_from(vscroll.pos()).expect("order scrollbar pos fits in u8");
        while order_idx < num_orders && vscroll.is_visible(i32::from(order_idx)) {
            if i32::from(order_idx) != selected_order && order_idx == order_over.base() {
                // Highlight dragged order destination.
                let mut top = (if i32::from(order_over.base()) < selected_order {
                    y
                } else {
                    y + line_height
                }) - framerect_top;
                let bottom = (top + 2).min(ir.bottom);
                top = (top - 3).max(ir.top);
                gfx_fill_rect(
                    Rect {
                        left: ir.left,
                        top,
                        right: ir.right,
                        bottom,
                    },
                    Fill::Opaque(get_colour_gradient(
                        Colours::COLOUR_GREY,
                        ColourShade::SHADE_LIGHTEST,
                    )),
                );
                break;
            }
            y += line_height;
            order_idx += 1;
        }
    }

    /// Handle a click on a split button-dropdown widget (`WID_O_NON_STOP`, `WID_O_GOTO`,
    /// `WID_O_FULL_LOAD`, `WID_O_UNLOAD`, `WID_O_REFIT_DROPDOWN`).
    fn click_split_button(&self, w: WindowRef, v: VehicleRef, pt: Point, widget: WidgetID) {
        let hit = w.core_widget(widget).button_hit(pt);
        match widget {
            WID_O_NON_STOP if hit => self.order_click_nonstop(w, v, None),
            WID_O_NON_STOP => {
                let o = get_order(v, self.order_get_sel(v));
                native_assert!(o.is_some());
                let o = o.expect("order exists").view();
                let hidden_mask = if o.is_type(OrderType::OT_GOTO_STATION) {
                    0
                } else if o.is_type(OrderType::OT_GOTO_WAYPOINT) {
                    3
                } else {
                    12
                };
                show_drop_down_menu(
                    w,
                    &ORDER_NON_STOP_DROPDOWN,
                    i32::from(o.get_non_stop_type().base()),
                    WID_O_NON_STOP,
                    0,
                    hidden_mask,
                    0,
                );
            }

            WID_O_GOTO if hit => {
                if self.goto_type.get() == OrderPlaceObjectState::OPOS_NONE {
                    self.order_click_goto(w, OrderPlaceObjectState::OPOS_GOTO);
                } else {
                    reset_object_to_place();
                }
            }
            WID_O_GOTO => {
                let sel = match self.goto_type.get() {
                    OrderPlaceObjectState::OPOS_NONE => -1,
                    OrderPlaceObjectState::OPOS_GOTO => 0,
                    OrderPlaceObjectState::OPOS_CONDITIONAL => 2,
                    OrderPlaceObjectState::OPOS_SHARE => 3,
                    _ => not_reached(),
                };
                let strings = if v.r#type() == VehicleType::VEH_AIRCRAFT {
                    &ORDER_GOTO_DROPDOWN_AIRCRAFT
                } else {
                    &ORDER_GOTO_DROPDOWN
                };
                show_drop_down_menu(w, strings, sel, WID_O_GOTO, 0, 0, 0);
            }

            WID_O_FULL_LOAD if hit => {
                self.order_click_full_load(v, OrderLoadType::FullLoadAny, true);
            }
            WID_O_FULL_LOAD => {
                let o = get_order(v, self.order_get_sel(v))
                    .expect("order exists")
                    .view();
                show_drop_down_menu(
                    w,
                    &ORDER_FULL_LOAD_DROPDOWN,
                    i32::from(o.load_type().to_underlying()),
                    WID_O_FULL_LOAD,
                    0,
                    2,
                    0,
                );
            }

            WID_O_UNLOAD if hit => self.order_click_unload(w, v, OrderUnloadType::Unload, true),
            WID_O_UNLOAD => {
                let o = get_order(v, self.order_get_sel(v))
                    .expect("order exists")
                    .view();
                show_drop_down_menu(
                    w,
                    &ORDER_UNLOAD_DROPDOWN,
                    i32::from(o.unload_type().to_underlying()),
                    WID_O_UNLOAD,
                    0,
                    8,
                    0,
                );
            }

            WID_O_REFIT_DROPDOWN if hit => self.order_click_refit(w, v, 0, true),
            WID_O_REFIT_DROPDOWN => {
                show_drop_down_menu(
                    w,
                    &ORDER_REFIT_ACTION_DROPDOWN,
                    0,
                    WID_O_REFIT_DROPDOWN,
                    0,
                    0,
                    0,
                );
            }

            _ => not_reached(),
        }
    }

    /// Handle a click on a conditional-order widget (`WID_O_COND_VARIABLE`,
    /// `WID_O_COND_COMPARATOR`, `WID_O_COND_VALUE`).
    fn click_conditional_widget(&self, w: WindowRef, v: VehicleRef, widget: WidgetID) {
        match widget {
            WID_O_COND_VARIABLE => {
                let mut list = DropDownList::new();
                for ocv in ORDER_CONDITIONAL_VARIABLE {
                    let label = get_string(
                        StringID::from_base(
                            STR_ORDER_CONDITIONAL_LOAD_PERCENTAGE.base()
                                + u32::from(ocv.to_underlying()),
                        ),
                        [],
                    );
                    list.push(make_drop_down_list_string_item(
                        label,
                        i32::from(ocv.to_underlying()),
                        false,
                        false,
                    ));
                }
                let o = get_order(v, self.order_get_sel(v))
                    .expect("order exists")
                    .view();
                show_drop_down_list(
                    w,
                    list,
                    i32::from(o.condition_variable().to_underlying()),
                    WID_O_COND_VARIABLE,
                    0,
                    DropDownOptions::EMPTY,
                );
            }

            WID_O_COND_COMPARATOR => {
                let o = get_order(v, self.order_get_sel(v));
                native_assert!(o.is_some());
                let o = o.expect("order exists").view();
                let hidden_mask =
                    if o.condition_variable() == OrderConditionVariable::RequiresService {
                        0x3F
                    } else {
                        0xC0
                    };
                show_drop_down_menu(
                    w,
                    &ORDER_CONDITIONAL_CONDITION,
                    i32::from(o.condition_comparator().to_underlying()),
                    WID_O_COND_COMPARATOR,
                    0,
                    hidden_mask,
                    0,
                );
            }

            WID_O_COND_VALUE => {
                let order = get_order(v, self.order_get_sel(v));
                native_assert!(order.is_some());
                let order = order.expect("order exists").view();
                let mut value = u32::from(order.condition_value());
                if order.condition_variable() == OrderConditionVariable::MaxSpeed {
                    value = convert_speed_to_display_speed(value, v.r#type());
                }
                show_query_string(
                    &get_string(STR_JUST_INT, [Integer(u64::from(value))]),
                    STR_ORDER_CONDITIONAL_VALUE_CAPT,
                    5,
                    w,
                    CharSetFilter::CS_NUMERAL,
                    QueryStringFlags::EMPTY,
                );
            }

            _ => not_reached(),
        }
    }
}

impl WindowHandler for OrdersWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_O_ORDER_LIST => {
                let height = get_height(FontSize::FS_NORMAL).cast_unsigned();
                size.resize.height = height;
                size.fill.height = height;
                size.size.height = 6 * size.resize.height + size.padding.height;
            }

            WID_O_COND_VARIABLE => {
                let mut d = Dimension {
                    width: 0,
                    height: 0,
                };
                for ocv in ORDER_CONDITIONAL_VARIABLE {
                    d = maxdim(
                        d,
                        get_string_id_bounding_box(
                            StringID::from_base(
                                STR_ORDER_CONDITIONAL_LOAD_PERCENTAGE.base()
                                    + u32::from(ocv.to_underlying()),
                            ),
                            FontSize::FS_NORMAL,
                        ),
                    );
                }
                d.width += size.padding.width;
                d.height += size.padding.height;
                size.size = maxdim(size.size, d);
            }

            WID_O_COND_COMPARATOR => {
                let mut d =
                    get_string_list_bounding_box(&ORDER_CONDITIONAL_CONDITION, FontSize::FS_NORMAL);
                d.width += size.padding.width;
                d.height += size.padding.height;
                size.size = maxdim(size.size, d);
            }

            _ => {}
        }
    }

    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        const AUTOREPLACE: i32 = VehicleInvalidateWindowData::VIWD_AUTOREPLACE.to_underlying();
        const CONSIST_CHANGED: i32 =
            VehicleInvalidateWindowData::VIWD_CONSIST_CHANGED.to_underlying();
        const REMOVE_ALL_ORDERS: i32 =
            VehicleInvalidateWindowData::VIWD_REMOVE_ALL_ORDERS.to_underlying();
        const MODIFY_ORDERS: i32 = VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying();

        let v = vehicle_of(w);
        let mut from = VehicleOrderID::INVALID_VEH_ORDER_ID;
        let mut to = VehicleOrderID::INVALID_VEH_ORDER_ID;

        match data {
            AUTOREPLACE | CONSIST_CHANGED => {
                // Autoreplace replaced the vehicle / vehicle composition was changed.
                self.update_auto_refit_state(v);
            }

            REMOVE_ALL_ORDERS => {
                // Removed / replaced all orders (after deleting / sharing)
                if self.selected_order.get() != -1 {
                    w.close_child_windows(WindowClass::WC_INVALID);
                    self.selected_order.set(-1);
                }
            }

            MODIFY_ORDERS => {
                // Some other order changes
            }

            _ => {
                if data >= 0 && !gui_scope {
                    // only do this once; from command scope
                    from = VehicleOrderID::from_base(
                        u8::try_from(gb(data.cast_unsigned(), 0, 8)).expect("8-bit field"),
                    );
                    to = VehicleOrderID::from_base(
                        u8::try_from(gb(data.cast_unsigned(), 8, 8)).expect("8-bit field"),
                    );
                    // Moving an order. If one of these is INVALID_VEH_ORDER_ID, then
                    // the order is being created / removed
                    let sel = self.selected_order.get();
                    if sel != -1 && from != to {
                        if i32::from(from.base()) != sel {
                            let mut next = sel;
                            // Moving from preceding order?
                            next -= i32::from(i32::from(from.base()) <= next);
                            // Moving to   preceding order?
                            next += i32::from(i32::from(to.base()) <= next);
                            self.selected_order.set(next);
                        } else if to == VehicleOrderID::INVALID_VEH_ORDER_ID {
                            // Deleting selected order
                            w.close_child_windows(WindowClass::WC_INVALID);
                            self.selected_order.set(-1);
                        } else {
                            // Moving selected order
                            self.selected_order.set(i32::from(to.base()));
                        }
                    }
                }
            }
        }

        let vscroll = w.scrollbar(WID_O_SCROLLBAR);
        vscroll.set_count(usize::from(get_num_orders(v).base()) + 1);
        if gui_scope {
            self.update_button_state(w);
        }

        // Scroll to the new order.
        if from == VehicleOrderID::INVALID_VEH_ORDER_ID
            && to != VehicleOrderID::INVALID_VEH_ORDER_ID
            && !vscroll.is_visible(i32::from(to.base()))
        {
            vscroll.scroll_towards(i32::from(to.base()));
        }
    }

    fn on_paint(&self, w: WindowRef) {
        let v = vehicle_of(w);
        if v.owner() == local_company(shared()) {
            w.set_widget_lowered_state(
                WID_O_GOTO,
                self.goto_type.get() != OrderPlaceObjectState::OPOS_NONE,
            );
        } else {
            // Disable selection any selected row at a competitor order window.
            self.selected_order.set(-1);
        }
        w.draw_widgets();
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_O_ORDER_LIST {
            return;
        }

        let v = vehicle_of(w);
        let list = order_list(v);
        let dims = widget_dimensions();
        let ir = r.shrink_across(dims.frametext, dims.framerect);
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let num_orders = list.map_or(VehicleOrderID::from_base(0), OrderListRef::get_num_orders);
        let max_value = get_param_max_value(u64::from(num_orders.base()), 2, FontSize::FS_NORMAL);
        let arrow_sprite = if rtl { SPR_ARROW_RIGHT } else { SPR_ARROW_LEFT };
        let index_w = get_string_bounding_box(
            &get_string(STR_ORDER_INDEX, [Integer(max_value)]),
            FontSize::FS_NORMAL,
        )
        .width
        .cast_signed();
        let arrow_w = get_sprite_size(arrow_sprite, gui_zoom())
            .0
            .width
            .cast_signed();
        let index_column_width = index_w + 2 * arrow_w + dims.hsep_normal;
        let middle = if rtl {
            ir.right - index_column_width
        } else {
            ir.left + index_column_width
        };

        let line_height = w
            .widget(WID_O_ORDER_LIST)
            .expect("WID_O_ORDER_LIST exists")
            .resize_y()
            .cast_signed();

        let vscroll = w.scrollbar(WID_O_SCROLLBAR);
        let num_orders_u8 = num_orders.base();
        let selected_order = self.selected_order.get();
        let order_over = self.order_over.get();

        // First draw the highlighting underground if it exists.
        if order_over != VehicleOrderID::INVALID_VEH_ORDER_ID {
            self.draw_drag_highlight(w, ir, line_height, num_orders_u8, order_over);
        }

        // Reset counters for drawing the orders.
        let mut y = ir.top;
        let mut order_idx = u8::try_from(vscroll.pos()).expect("order scrollbar pos fits in u8");

        // Draw the orders.
        if let Some(list) = list {
            while order_idx < num_orders_u8 {
                // Don't draw anything if it extends past the end of the window.
                if !vscroll.is_visible(i32::from(order_idx)) {
                    break;
                }
                let idx = VehicleOrderID::from_base(order_idx);
                let order = list
                    .get_order_at(idx)
                    .expect("order exists in vehicle order list");
                draw_order_string(
                    v,
                    list,
                    order.view(),
                    idx,
                    OrderStringDraw {
                        y,
                        selected: i32::from(order_idx) == selected_order,
                        timetable: false,
                        left: ir.left,
                        middle,
                        right: ir.right,
                    },
                );
                y += line_height;
                order_idx += 1;
            }
        }

        if vscroll.is_visible(i32::from(order_idx)) {
            let shared_orders = list.is_some_and(OrderListRef::is_shared);
            let str_id = if shared_orders {
                STR_ORDERS_END_OF_SHARED_ORDERS
            } else {
                STR_ORDERS_END_OF_ORDERS
            };
            draw_string(
                if rtl { ir.left } else { middle },
                if rtl { middle } else { ir.right },
                y,
                &get_string(str_id, []),
                TextStyle {
                    colour: if i32::from(order_idx) == selected_order {
                        TextColour::TC_WHITE
                    } else {
                        TextColour::TC_BLACK
                    },
                    ..TextStyle::DEFAULT
                },
            );
        }
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let v = vehicle_of(w);
        match widget {
            WID_O_COND_VALUE => {
                let sel = self.order_get_sel(v);
                if let Some(order) = get_order(v, sel)
                    .map(OrderRef::view)
                    .filter(|o| o.is_type(OrderType::OT_CONDITIONAL))
                {
                    let mut value = u32::from(order.condition_value());
                    if order.condition_variable() == OrderConditionVariable::MaxSpeed {
                        value = convert_speed_to_display_speed(value, v.r#type());
                    }
                    return get_string(STR_JUST_COMMA, [Integer(u64::from(value))]);
                }
                Vec::new()
            }

            WID_O_CAPTION => get_string(STR_ORDERS_CAPTION, [Integer(u64::from(v.index().base()))]),

            WID_O_DEPOT_ACTION => {
                let sel = self.order_get_sel(v);
                let Some(order) = get_order(v, sel)
                    .map(OrderRef::view)
                    .filter(|o| o.is_type(OrderType::OT_GOTO_DEPOT))
                else {
                    return Vec::new();
                };

                // Select the current action selected in the dropdown. The flags don't match the
                // dropdown so we can't just use an index.
                if order
                    .get_depot_order_type()
                    .test(OrderDepotTypeFlag::Service)
                {
                    return get_string(STR_ORDER_DROP_SERVICE_DEPOT, []);
                }
                if order
                    .get_depot_action_type()
                    .test(OrderDepotActionFlag::Halt)
                {
                    return get_string(STR_ORDER_DROP_HALT_DEPOT, []);
                }
                if order
                    .get_depot_action_type()
                    .test(OrderDepotActionFlag::Unbunch)
                {
                    return get_string(STR_ORDER_DROP_UNBUNCH, []);
                }

                get_string(STR_ORDER_DROP_GO_ALWAYS_DEPOT, [])
            }

            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, click_count: i32) {
        let v = vehicle_of(w);
        match widget {
            WID_O_ORDER_LIST => self.click_order_list(w, v, pt, click_count),
            WID_O_SKIP => self.order_click_skip(v),
            WID_O_DELETE => self.order_click_delete(w, v),
            WID_O_STOP_SHARING => self.order_click_stop_sharing(w, v),
            WID_O_NON_STOP | WID_O_GOTO | WID_O_FULL_LOAD | WID_O_UNLOAD | WID_O_REFIT_DROPDOWN => {
                self.click_split_button(w, v, pt, widget);
            }
            WID_O_REFIT => self.order_click_refit(w, v, 0, false),
            WID_O_DEPOT_ACTION => {
                let o = get_order(v, self.order_get_sel(v))
                    .expect("order exists")
                    .view();
                show_drop_down_menu(
                    w,
                    &ORDER_DEPOT_ACTION_DROPDOWN,
                    i32::from(depot_action_string_index(o).to_underlying()),
                    WID_O_DEPOT_ACTION,
                    0,
                    0,
                    0,
                );
            }
            WID_O_TIMETABLE_VIEW => show_timetable_window(v),
            WID_O_COND_VARIABLE | WID_O_COND_COMPARATOR | WID_O_COND_VALUE => {
                self.click_conditional_widget(w, v, widget);
            }
            WID_O_SHARED_ORDER_LIST => show_vehicle_list_window_of_shared_orders(v),
            _ => {}
        }
    }

    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str.filter(|s| !s.is_empty()) else {
            return;
        };

        let v = vehicle_of(w);
        let sel = self.order_get_sel(v);
        let Some(mut value) = parse_integer_clamped(str, 10) else {
            return;
        };

        match get_order(v, sel)
            .expect("order exists")
            .view()
            .condition_variable()
        {
            OrderConditionVariable::MaxSpeed => {
                value = convert_display_speed_to_speed(value, v.r#type());
            }

            OrderConditionVariable::Reliability
            | OrderConditionVariable::MaxReliability
            | OrderConditionVariable::LoadPercentage => {
                value = clamp(value, 0, 100);
            }

            _ => {}
        }
        let clamped = u16::try_from(clamp(value, 0, 2047)).expect("0..=2047 fits in u16");
        CmdModifyOrder {
            veh: v.index(),
            sel_ord: sel,
            mof: ModifyOrderFlags::MOF_COND_VALUE,
            data: clamped,
        }
        .post_at(
            v.tile(),
            STR_ERROR_CAN_T_MODIFY_THIS_ORDER,
            CommandCallback::NONE,
        );
    }

    fn on_dropdown_select(&self, w: WindowRef, widget: WidgetID, index: i32, _click_result: i32) {
        let v = vehicle_of(w);
        match widget {
            WID_O_NON_STOP => {
                let raw = u8::try_from(index).expect("non-stop dropdown index fits in u8");
                self.order_click_nonstop(w, v, Some(OrderNonStopFlags::from_base(raw)));
            }

            WID_O_FULL_LOAD => {
                let raw = u8::try_from(index).expect("load dropdown index fits in u8");
                self.order_click_full_load(v, OrderLoadType::from_underlying(raw), false);
            }

            WID_O_UNLOAD => {
                let raw = u8::try_from(index).expect("unload dropdown index fits in u8");
                self.order_click_unload(w, v, OrderUnloadType::from_underlying(raw), false);
            }

            WID_O_GOTO => match index {
                0 => self.order_click_goto(w, OrderPlaceObjectState::OPOS_GOTO),
                1 => self.order_click_nearest_depot(v),
                2 => self.order_click_goto(w, OrderPlaceObjectState::OPOS_CONDITIONAL),
                3 => self.order_click_goto(w, OrderPlaceObjectState::OPOS_SHARE),
                _ => not_reached(),
            },

            WID_O_DEPOT_ACTION => {
                let raw = u8::try_from(index).expect("depot action dropdown index fits in u8");
                self.order_click_service(v, Some(OrderDepotAction::from_underlying(raw)));
            }

            WID_O_REFIT_DROPDOWN => {
                self.order_click_refit(w, v, index, true);
            }

            WID_O_COND_VARIABLE => {
                let data = u16::try_from(index).expect("cond variable dropdown index fits in u16");
                CmdModifyOrder {
                    veh: v.index(),
                    sel_ord: self.order_get_sel(v),
                    mof: ModifyOrderFlags::MOF_COND_VARIABLE,
                    data,
                }
                .post_at(
                    v.tile(),
                    STR_ERROR_CAN_T_MODIFY_THIS_ORDER,
                    CommandCallback::NONE,
                );
            }

            WID_O_COND_COMPARATOR => {
                let data =
                    u16::try_from(index).expect("cond comparator dropdown index fits in u16");
                CmdModifyOrder {
                    veh: v.index(),
                    sel_ord: self.order_get_sel(v),
                    mof: ModifyOrderFlags::MOF_COND_COMPARATOR,
                    data,
                }
                .post_at(
                    v.tile(),
                    STR_ERROR_CAN_T_MODIFY_THIS_ORDER,
                    CommandCallback::NONE,
                );
            }

            _ => {}
        }
    }

    fn on_drag_drop(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        let v = vehicle_of(w);
        match widget {
            WID_O_ORDER_LIST => {
                let from_order = self.order_get_sel(v);
                let to_order = Self::get_order_from_pt(w, v, pt.y);
                let num_orders = get_num_orders(v);

                if !(from_order == to_order
                    || from_order == VehicleOrderID::INVALID_VEH_ORDER_ID
                    || from_order > num_orders
                    || to_order == VehicleOrderID::INVALID_VEH_ORDER_ID
                    || to_order > num_orders)
                    && (CmdMoveOrder {
                        veh: v.index(),
                        moving_order: from_order,
                        target_order: to_order,
                    })
                    .post_at(
                        v.tile(),
                        STR_ERROR_CAN_T_MOVE_THIS_ORDER,
                        CommandCallback::NONE,
                    )
                {
                    self.selected_order.set(-1);
                    self.update_button_state(w);
                }
            }

            WID_O_DELETE => self.order_click_delete(w, v),

            WID_O_STOP_SHARING => self.order_click_stop_sharing(w, v),

            _ => {}
        }

        reset_object_to_place();

        if self.order_over.get() != VehicleOrderID::INVALID_VEH_ORDER_ID {
            // End of drag-and-drop, hide dragged order destination highlight.
            self.order_over.set(VehicleOrderID::INVALID_VEH_ORDER_ID);
            w.set_widget_dirty(WID_O_ORDER_LIST);
        }
    }

    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        let v = vehicle_of(w);
        if v.owner() != local_company(shared()) {
            return EventState::ES_NOT_HANDLED;
        }

        match OrderHotKeys(hotkey) {
            OrderHotKeys::OHK_SKIP => self.order_click_skip(v),
            OrderHotKeys::OHK_DELETE => self.order_click_delete(w, v),
            OrderHotKeys::OHK_GOTO => self.order_click_goto(w, OrderPlaceObjectState::OPOS_GOTO),
            OrderHotKeys::OHK_NONSTOP => self.order_click_nonstop(w, v, None),
            OrderHotKeys::OHK_FULLLOAD => {
                self.order_click_full_load(v, OrderLoadType::FullLoadAny, true);
            }
            OrderHotKeys::OHK_UNLOAD => {
                self.order_click_unload(w, v, OrderUnloadType::Unload, true);
            }
            OrderHotKeys::OHK_NEAREST_DEPOT => self.order_click_nearest_depot(v),
            OrderHotKeys::OHK_ALWAYS_SERVICE => self.order_click_service(v, None),
            OrderHotKeys::OHK_TRANSFER => {
                self.order_click_unload(w, v, OrderUnloadType::Transfer, true);
            }
            OrderHotKeys::OHK_NO_UNLOAD => {
                self.order_click_unload(w, v, OrderUnloadType::NoUnload, true);
            }
            OrderHotKeys::OHK_NO_LOAD => self.order_click_full_load(v, OrderLoadType::NoLoad, true),
            _ => return EventState::ES_NOT_HANDLED,
        }
        EventState::ES_HANDLED
    }

    fn on_place_object(&self, w: WindowRef, _pt: Point, tile: TileIndex) {
        if self.goto_type.get() == OrderPlaceObjectState::OPOS_GOTO {
            let v = vehicle_of(w);
            let cmd = get_order_cmd_from_tile(v, tile);
            if cmd.view().is_type(OrderType::OT_NOTHING) {
                return;
            }

            if (CmdInsertOrder {
                veh: v.index(),
                sel_ord: self.order_get_sel(v),
                new_order: cmd,
            })
            .post_at(
                v.tile(),
                STR_ERROR_CAN_T_INSERT_NEW_ORDER,
                CommandCallback::NONE,
            ) {
                // With quick goto the Go To button stays active
                if !settings_client().gui.quick_goto.get() {
                    reset_object_to_place();
                }
            }
        }
    }

    fn on_vehicle_select(&self, w: WindowRef, v_id: VehicleID) -> bool {
        let this_v = vehicle_of(w);
        // Only copy/clone orders if vehicle doesn't have any orders yet.
        // We disallow copying orders of other vehicles if we already have at least one order entry
        // ourself as it easily copies orders of vehicles within a station when we mean the station.
        // Obviously if you press CTRL on a non-empty orders vehicle you know what you are doing
        let share_order =
            ctrl_pressed() || self.goto_type.get() == OrderPlaceObjectState::OPOS_SHARE;
        if get_num_orders(this_v).base() != 0 && !share_order {
            return false;
        }

        if (CmdCloneOrder {
            action: if share_order {
                CloneOptions::CO_SHARE
            } else {
                CloneOptions::CO_COPY
            },
            veh_dst: this_v.index(),
            veh_src: v_id,
        })
        .post_at(
            this_v.tile(),
            if share_order {
                STR_ERROR_CAN_T_SHARE_ORDER_LIST
            } else {
                STR_ERROR_CAN_T_COPY_ORDER_LIST
            },
            CommandCallback::NONE,
        ) {
            self.selected_order.set(-1);
            reset_object_to_place();
        }
        true
    }

    /// Clones an order list from a vehicle list. If this doesn't make sense (because not all
    /// vehicles in the list have the same orders), then it displays an error.
    ///
    /// Always returns `true` (when cloning/sharing is allowed), which indicates that the
    /// contextual action handled the mouse click. It is correct behaviour to always handle the
    /// click even though an error is displayed, because users aren't going to expect the default
    /// action to be performed just because they overlooked that cloning doesn't make sense.
    fn on_vehicles_select(&self, w: WindowRef, vehicles: &[VehicleID]) -> bool {
        let this_v = vehicle_of(w);
        let share_order =
            ctrl_pressed() || self.goto_type.get() == OrderPlaceObjectState::OPOS_SHARE;
        if get_num_orders(this_v).base() != 0 && !share_order {
            return false;
        }

        let resolved = || vehicles.iter().copied().map(VehicleRef::get);
        if share_order {
            // If CTRL is pressed: If all the vehicles in this list share orders, then copy orders
            if all_equal(resolved(), |&v1, &v2| first_shared(v1) == first_shared(v2)) {
                if let Some(&first_id) = vehicles.first() {
                    self.on_vehicle_select(w, first_id);
                }
            } else {
                show_error_message(
                    WarningLevel::WL_INFO,
                    ErrorMessageData {
                        is_critical: false,
                        summary_msg: get_encoded_string(STR_ERROR_CAN_T_SHARE_ORDER_LIST, &[]),
                        detailed_msg: get_encoded_string(
                            STR_ERROR_CAN_T_SHARE_ORDER_VEHICLE_LIST,
                            &[],
                        ),
                        extra_msg: EncodedString::default(),
                        position: Point { x: 0, y: 0 },
                        company: CompanyID::Invalid,
                    },
                );
            }
        } else {
            // If CTRL is not pressed: If all the vehicles in this list have the same orders, then copy orders
            if all_equal(resolved(), |&v1, &v2| vehicles_have_same_order_list(v1, v2)) {
                if let Some(&first_id) = vehicles.first() {
                    self.on_vehicle_select(w, first_id);
                }
            } else {
                show_error_message(
                    WarningLevel::WL_INFO,
                    ErrorMessageData {
                        is_critical: false,
                        summary_msg: get_encoded_string(STR_ERROR_CAN_T_COPY_ORDER_LIST, &[]),
                        detailed_msg: get_encoded_string(
                            STR_ERROR_CAN_T_COPY_ORDER_VEHICLE_LIST,
                            &[],
                        ),
                        extra_msg: EncodedString::default(),
                        position: Point { x: 0, y: 0 },
                        company: CompanyID::Invalid,
                    },
                );
            }
        }

        true
    }

    fn on_place_object_abort(&self, w: WindowRef) {
        self.goto_type.set(OrderPlaceObjectState::OPOS_NONE);
        w.set_widget_dirty(WID_O_GOTO);

        // Remove drag highlighting if it exists.
        if self.order_over.get() != VehicleOrderID::INVALID_VEH_ORDER_ID {
            self.order_over.set(VehicleOrderID::INVALID_VEH_ORDER_ID);
            w.set_widget_dirty(WID_O_ORDER_LIST);
        }
    }

    fn on_mouse_drag(&self, w: WindowRef, pt: Point, widget: WidgetID) {
        if self.selected_order.get() != -1 && widget == WID_O_ORDER_LIST {
            // An order is dragged..
            let v = vehicle_of(w);
            let from_order = self.order_get_sel(v);
            let to_order = Self::get_order_from_pt(w, v, pt.y);
            let num_orders = get_num_orders(v);

            if from_order != VehicleOrderID::INVALID_VEH_ORDER_ID && from_order <= num_orders {
                if to_order != VehicleOrderID::INVALID_VEH_ORDER_ID && to_order <= num_orders {
                    // ..over an existing order.
                    self.order_over.set(to_order);
                    w.set_widget_dirty(widget);
                } else if from_order != to_order
                    && self.order_over.get() != VehicleOrderID::INVALID_VEH_ORDER_ID
                {
                    // ..outside of the order list.
                    self.order_over.set(VehicleOrderID::INVALID_VEH_ORDER_ID);
                    w.set_widget_dirty(widget);
                }
            }
        }
    }

    fn on_resize(&self, w: WindowRef) {
        // Update the scroll bar
        w.scrollbar(WID_O_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_O_ORDER_LIST,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }
}

/// `OrdersWindow::hotkeys`.
static ORDER_HOTKEYS: HotkeyList = HotkeyList::new(
    "order",
    &[
        Hotkey::new(&[b'D' as u16], "skip", OrderHotKeys::OHK_SKIP.0),
        Hotkey::new(&[b'F' as u16], "delete", OrderHotKeys::OHK_DELETE.0),
        Hotkey::new(&[b'G' as u16], "goto", OrderHotKeys::OHK_GOTO.0),
        Hotkey::new(&[b'H' as u16], "nonstop", OrderHotKeys::OHK_NONSTOP.0),
        Hotkey::new(&[b'J' as u16], "fullload", OrderHotKeys::OHK_FULLLOAD.0),
        Hotkey::new(&[b'K' as u16], "unload", OrderHotKeys::OHK_UNLOAD.0),
        Hotkey::new(&[], "nearest_depot", OrderHotKeys::OHK_NEAREST_DEPOT.0),
        Hotkey::new(&[], "always_service", OrderHotKeys::OHK_ALWAYS_SERVICE.0),
        Hotkey::new(&[], "transfer", OrderHotKeys::OHK_TRANSFER.0),
        Hotkey::new(&[], "no_unload", OrderHotKeys::OHK_NO_UNLOAD.0),
        Hotkey::new(&[], "no_load", OrderHotKeys::OHK_NO_LOAD.0),
    ],
    None,
);

/// `_nested_orders_train_widgets`: nested widget definition for "your" train/road orders.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_ORDERS_TRAIN_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_O_CAPTION),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_TIMETABLE_VIEW), set_minimal_size(61, 14), set_string_tip(STR_ORDERS_TIMETABLE_VIEW, STR_ORDERS_TIMETABLE_VIEW_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_O_ORDER_LIST), set_minimal_size(372, 62), set_tool_tip(STR_ORDERS_LIST_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_O_SCROLLBAR), end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_O_SCROLLBAR),
    end_container(),

    // First button row.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_O_SEL_TOP_ROW_GROUNDVEHICLE),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_NON_STOP), set_minimal_size(93, 12), set_fill(1, 0),
                    set_string_tip(STR_ORDER_NON_STOP, STR_ORDER_TOOLTIP_NON_STOP), set_resize(1, 0),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_O_SEL_TOP_LEFT),
                    nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_FULL_LOAD), set_minimal_size(93, 12), set_fill(1, 0),
                        set_string_tip(STR_ORDER_TOGGLE_FULL_LOAD, STR_ORDER_TOOLTIP_FULL_LOAD), set_resize(1, 0),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_REFIT), set_minimal_size(93, 12), set_fill(1, 0),
                        set_string_tip(STR_ORDER_REFIT, STR_ORDER_REFIT_TOOLTIP), set_resize(1, 0),
                end_container(),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_O_SEL_TOP_MIDDLE),
                    nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_UNLOAD), set_minimal_size(93, 12), set_fill(1, 0),
                        set_string_tip(STR_ORDER_TOGGLE_UNLOAD, STR_ORDER_TOOLTIP_UNLOAD), set_resize(1, 0),
                    nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_DEPOT_ACTION), set_minimal_size(93, 12), set_fill(1, 0),
                        set_string_tip(STR_JUST_STRING, STR_NULL), set_resize(1, 0),
                end_container(),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_O_SEL_TOP_RIGHT),
                    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_minimal_size(93, 12), set_fill(1, 0), set_resize(1, 0), end_container(),
                    nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_REFIT_DROPDOWN), set_minimal_size(93, 12), set_fill(1, 0),
                        set_string_tip(STR_ORDER_REFIT_AUTO, STR_ORDER_REFIT_AUTO_TOOLTIP), set_resize(1, 0),
                end_container(),
            end_container(),
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_O_COND_VARIABLE), set_minimal_size(124, 12), set_fill(1, 0),
                    set_tool_tip(STR_ORDER_CONDITIONAL_VARIABLE_TOOLTIP), set_resize(1, 0),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_O_COND_COMPARATOR), set_minimal_size(124, 12), set_fill(1, 0),
                    set_tool_tip(STR_ORDER_CONDITIONAL_COMPARATOR_TOOLTIP), set_resize(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_COND_VALUE), set_minimal_size(124, 12), set_fill(1, 0),
                    set_tool_tip(STR_ORDER_CONDITIONAL_VALUE_TOOLTIP), set_resize(1, 0),
            end_container(),
        end_container(),
        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_O_SHARED_ORDER_LIST), set_aspect(1.0, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_SHARED_ORDERS_ICON, STR_ORDERS_VEH_WITH_SHARED_ORDERS_LIST_TOOLTIP),
    end_container(),

    // Second button row.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_SKIP), set_minimal_size(124, 12), set_fill(1, 0),
                set_string_tip(STR_ORDERS_SKIP_BUTTON, STR_ORDERS_SKIP_TOOLTIP), set_resize(1, 0),
            nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_O_SEL_BOTTOM_MIDDLE),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_DELETE), set_minimal_size(124, 12), set_fill(1, 0),
                    set_string_tip(STR_ORDERS_DELETE_BUTTON, STR_ORDERS_DELETE_TOOLTIP), set_resize(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_STOP_SHARING), set_minimal_size(124, 12), set_fill(1, 0),
                    set_string_tip(STR_ORDERS_STOP_SHARING_BUTTON, STR_ORDERS_STOP_SHARING_TOOLTIP), set_resize(1, 0),
            end_container(),
            nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_GOTO), set_minimal_size(124, 12), set_fill(1, 0),
                set_string_tip(STR_ORDERS_GO_TO_BUTTON, STR_ORDERS_GO_TO_TOOLTIP), set_resize(1, 0),
        end_container(),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_orders_train_desc`: window description for [`OrdersWindow`] (ground vehicles).
pub(crate) static ORDERS_TRAIN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle_orders_train",
    (384, 100),
    WindowClass::WC_VEHICLE_ORDERS,
    WindowClass::WC_VEHICLE_VIEW,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_ORDERS_TRAIN_WIDGETS,
)
.with_hotkeys(&ORDER_HOTKEYS);

/// `_nested_orders_widgets`: nested widget definition for "your" orders (non-train).
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_ORDERS_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_O_CAPTION), set_string_tip(STR_ORDERS_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_TIMETABLE_VIEW), set_minimal_size(61, 14), set_string_tip(STR_ORDERS_TIMETABLE_VIEW, STR_ORDERS_TIMETABLE_VIEW_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_O_ORDER_LIST), set_minimal_size(372, 62), set_tool_tip(STR_ORDERS_LIST_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_O_SCROLLBAR), end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_O_SCROLLBAR),
    end_container(),

    // First button row.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_O_SEL_TOP_ROW),
            // Load + unload + refit buttons.
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_FULL_LOAD), set_minimal_size(124, 12), set_fill(1, 0),
                    set_string_tip(STR_ORDER_TOGGLE_FULL_LOAD, STR_ORDER_TOOLTIP_FULL_LOAD), set_resize(1, 0),
                nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_UNLOAD), set_minimal_size(124, 12), set_fill(1, 0),
                    set_string_tip(STR_ORDER_TOGGLE_UNLOAD, STR_ORDER_TOOLTIP_UNLOAD), set_resize(1, 0),
                nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_REFIT_DROPDOWN), set_minimal_size(124, 12), set_fill(1, 0),
                    set_string_tip(STR_ORDER_REFIT_AUTO, STR_ORDER_REFIT_AUTO_TOOLTIP), set_resize(1, 0),
            end_container(),
            // Refit + service buttons.
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_REFIT), set_minimal_size(186, 12), set_fill(1, 0),
                    set_string_tip(STR_ORDER_REFIT, STR_ORDER_REFIT_TOOLTIP), set_resize(1, 0),
                nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_DEPOT_ACTION), set_minimal_size(124, 12), set_fill(1, 0),
                    set_resize(1, 0),
            end_container(),

            // Buttons for setting a condition.
            ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_O_COND_VARIABLE), set_minimal_size(124, 12), set_fill(1, 0),
                    set_tool_tip(STR_ORDER_CONDITIONAL_VARIABLE_TOOLTIP), set_resize(1, 0),
                nwidget_id(WidgetType::WWT_DROPDOWN, Colours::COLOUR_GREY, WID_O_COND_COMPARATOR), set_minimal_size(124, 12), set_fill(1, 0),
                    set_tool_tip(STR_ORDER_CONDITIONAL_COMPARATOR_TOOLTIP), set_resize(1, 0),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_COND_VALUE), set_minimal_size(124, 12), set_fill(1, 0),
                    set_string_tip(STR_JUST_COMMA, STR_ORDER_CONDITIONAL_VALUE_TOOLTIP), set_resize(1, 0),
            end_container(),
        end_container(),

        nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_O_SHARED_ORDER_LIST), set_aspect(1.0, AspectFlags::from_element(AspectFlag::ResizeX)), set_sprite_tip(SPR_SHARED_ORDERS_ICON, STR_ORDERS_VEH_WITH_SHARED_ORDERS_LIST_TOOLTIP),
    end_container(),

    // Second button row.
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_SKIP), set_minimal_size(124, 12), set_fill(1, 0),
            set_string_tip(STR_ORDERS_SKIP_BUTTON, STR_ORDERS_SKIP_TOOLTIP), set_resize(1, 0),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_O_SEL_BOTTOM_MIDDLE),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_DELETE), set_minimal_size(124, 12), set_fill(1, 0),
                set_string_tip(STR_ORDERS_DELETE_BUTTON, STR_ORDERS_DELETE_TOOLTIP), set_resize(1, 0),
            nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_STOP_SHARING), set_minimal_size(124, 12), set_fill(1, 0),
                set_string_tip(STR_ORDERS_STOP_SHARING_BUTTON, STR_ORDERS_STOP_SHARING_TOOLTIP), set_resize(1, 0),
        end_container(),
        nwidget_id(WidgetType::NWID_BUTTON_DROPDOWN, Colours::COLOUR_GREY, WID_O_GOTO), set_minimal_size(124, 12), set_fill(1, 0),
            set_string_tip(STR_ORDERS_GO_TO_BUTTON, STR_ORDERS_GO_TO_TOOLTIP), set_resize(1, 0),
        nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
    end_container(),
];

/// `_orders_desc`: window description for [`OrdersWindow`] (non-ground vehicles).
pub(crate) static ORDERS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle_orders",
    (384, 100),
    WindowClass::WC_VEHICLE_ORDERS,
    WindowClass::WC_VEHICLE_VIEW,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_ORDERS_WIDGETS,
)
.with_hotkeys(&ORDER_HOTKEYS);

/// `_nested_other_orders_widgets`: nested widget definition for competitor orders.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_OTHER_ORDERS_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_O_CAPTION), set_string_tip(STR_ORDERS_CAPTION, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_O_TIMETABLE_VIEW), set_minimal_size(61, 14), set_string_tip(STR_ORDERS_TIMETABLE_VIEW, STR_ORDERS_TIMETABLE_VIEW_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_O_ORDER_LIST), set_minimal_size(372, 72), set_tool_tip(STR_ORDERS_LIST_TOOLTIP), set_resize(1, 1), set_scrollbar(WID_O_SCROLLBAR), end_container(),
        ncontainer(WidgetType::NWID_VERTICAL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_O_SCROLLBAR),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY),
        end_container(),
    end_container(),
];

/// `_other_orders_desc`: window description for [`OrdersWindow`] (competitor vehicles).
pub(crate) static OTHER_ORDERS_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle_orders_competitor",
    (384, 86),
    WindowClass::WC_VEHICLE_ORDERS,
    WindowClass::WC_VEHICLE_VIEW,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_OTHER_ORDERS_WIDGETS,
)
.with_hotkeys(&ORDER_HOTKEYS);

/// `ShowOrdersWindow`: show the orders window for a given vehicle.
pub(crate) fn show_orders_window(v: VehicleRef) {
    let number = WindowNumber::from(v.index());
    close_window_by_id(WindowClass::WC_VEHICLE_DETAILS, number, false, 0);
    close_window_by_id(WindowClass::WC_VEHICLE_TIMETABLE, number, false, 0);
    if bring_window_to_front_by_id(WindowClass::WC_VEHICLE_ORDERS, number).is_some() {
        return;
    }

    // Using a different WindowDescs for _local_company causes problems.
    // Due to this we have to close order windows in ChangeWindowOwner/CloseCompanyWindows,
    // because we cannot switch the WindowDescs and keeping the old WindowDesc results
    // in crashes due to missing widget.
    // TODO Rewrite the order GUI to not use different WindowDescs.
    let desc = if v.owner() != local_company(shared()) {
        &OTHER_ORDERS_DESC
    } else if v.is_ground_vehicle() {
        &ORDERS_TRAIN_DESC
    } else {
        &ORDERS_DESC
    };
    OrdersWindow::open(desc, v);
}
