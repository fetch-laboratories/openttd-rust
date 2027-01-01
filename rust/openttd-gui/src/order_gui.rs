/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI related to orders (`order_gui.cpp`): currently `DrawOrderString` and its helpers, shared
//! with [`crate::timetable_gui`]. The rest of `order_gui.cpp` ports in #1512 PR 5.

use crate::timetable_gui::get_timetable_parameters;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    AircraftRef, OrderListRef, OrderView, PAL_NONE, SPR_ARROW_LEFT, SPR_ARROW_RIGHT, StationRef,
    TextStyle, VehicleRef, VehicleType, aircraft_range, append_get_string, cargo_spec_get,
    convert_speed_to_display_speed, draw_sprite, draw_string, get_height, get_order_distance,
    get_sprite_size, get_string, gui_zoom, order_list, settings_client, vehicle_can_use_station,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::order_type::{
    OrderConditionComparator, OrderConditionVariable, OrderDepotActionFlag, OrderDepotTypeFlag,
    OrderNonStopFlag, OrderNonStopFlags, OrderType, VehicleOrderID,
};
use openttd_kernels::services_assert::{not_reached, shared};
use openttd_kernels::strings_type::{StringID, StringParameterData::Integer};
use openttd_kernels::table::strings::{
    STR_INVALID_ORDER, STR_ORDER_AUTO_REFIT, STR_ORDER_AUTO_REFIT_ANY,
    STR_ORDER_CONDITIONAL_COMPARATOR_EQUALS, STR_ORDER_CONDITIONAL_LOAD_PERCENTAGE,
    STR_ORDER_CONDITIONAL_NUM, STR_ORDER_CONDITIONAL_TRUE_FALSE,
    STR_ORDER_CONDITIONAL_UNCONDITIONAL, STR_ORDER_FULL_LOAD, STR_ORDER_FULL_LOAD_ANY,
    STR_ORDER_FULL_LOAD_ANY_REFIT, STR_ORDER_FULL_LOAD_REFIT, STR_ORDER_GO_NON_STOP_TO,
    STR_ORDER_GO_NON_STOP_TO_WAYPOINT, STR_ORDER_GO_TO, STR_ORDER_GO_TO_DEPOT_FORMAT,
    STR_ORDER_GO_TO_NEAREST_DEPOT_FORMAT, STR_ORDER_GO_TO_NEAREST_HANGAR_FORMAT,
    STR_ORDER_GO_TO_STATION, STR_ORDER_GO_TO_STATION_CAN_T_USE_STATION, STR_ORDER_GO_TO_WAYPOINT,
    STR_ORDER_IMPLICIT, STR_ORDER_INDEX, STR_ORDER_NO_LOAD, STR_ORDER_NO_UNLOAD,
    STR_ORDER_NO_UNLOAD_FULL_LOAD, STR_ORDER_NO_UNLOAD_FULL_LOAD_ANY,
    STR_ORDER_NO_UNLOAD_FULL_LOAD_ANY_REFIT, STR_ORDER_NO_UNLOAD_FULL_LOAD_REFIT,
    STR_ORDER_NO_UNLOAD_NO_LOAD, STR_ORDER_NO_UNLOAD_REFIT, STR_ORDER_OUT_OF_RANGE,
    STR_ORDER_REFIT_ORDER, STR_ORDER_REFIT_STOP_ORDER, STR_ORDER_SERVICE_AT,
    STR_ORDER_SERVICE_NON_STOP_AT, STR_ORDER_STOP_LOCATION_NEAR_END, STR_ORDER_STOP_ORDER,
    STR_ORDER_TRAIN_DEPOT, STR_ORDER_TRANSFER, STR_ORDER_TRANSFER_FULL_LOAD,
    STR_ORDER_TRANSFER_FULL_LOAD_ANY, STR_ORDER_TRANSFER_FULL_LOAD_ANY_REFIT,
    STR_ORDER_TRANSFER_FULL_LOAD_REFIT, STR_ORDER_TRANSFER_NO_LOAD, STR_ORDER_TRANSFER_REFIT,
    STR_ORDER_UNLOAD, STR_ORDER_UNLOAD_FULL_LOAD, STR_ORDER_UNLOAD_FULL_LOAD_ANY,
    STR_ORDER_UNLOAD_FULL_LOAD_ANY_REFIT, STR_ORDER_UNLOAD_FULL_LOAD_REFIT,
    STR_ORDER_UNLOAD_NO_LOAD, STR_ORDER_UNLOAD_REFIT, STR_ORDER_WAIT_TO_UNBUNCH,
    STR_TIMETABLE_AND_TRAVEL_FOR, STR_TIMETABLE_AND_TRAVEL_FOR_ESTIMATED, STR_TIMETABLE_STAY_FOR,
    STR_TIMETABLE_STAY_FOR_ESTIMATED,
};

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
    if v.r#type() == VehicleType::VEH_AIRCRAFT && aircraft_range(v) > 0 && order.is_goto_order() {
        if get_order_distance(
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

/// `DrawOrderString`, for `src/order_gui.cpp` until #1512 PR 5 ports the orders window.
///
/// # Safety
/// `v` is a live vehicle and `order_index` names an existing order in its order list.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_order_string(
    v: VehicleRef,
    order_index: u8,
    y: i32,
    selected: bool,
    left: i32,
    middle: i32,
    right: i32,
) {
    let list = order_list(v).expect("vehicle has a live order list");
    let index = VehicleOrderID::from_base(order_index);
    let order = list
        .get_order_at(index)
        .expect("order exists in vehicle order list");
    draw_order_string(
        v,
        list,
        order.view(),
        index,
        OrderStringDraw {
            y,
            selected,
            timetable: false,
            left,
            middle,
            right,
        },
    );
}
