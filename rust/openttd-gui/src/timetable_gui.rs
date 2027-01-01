/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for timetabling (`timetable_gui.cpp`): [`TimetableWindow`], arrival/departure display,
//! timetable start selection, and [`show_timetable_window`].

use crate::date_gui::show_set_date_window;
use crate::misc_gui::show_query_string;
use crate::order_gui::{OrderStringDraw, draw_order_string};
use crate::vehicle_gui::list_window::show_vehicle_list_window_of_shared_orders;
use crate::vehicle_gui::{signed, vehicle_of};
use StringParameterData::Integer;
use openttd_core::bitmath_func::{gb, has_bit};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    CmdAutofillTimetable, CmdBulkChangeTimetable, CmdChangeTimetable, CmdSetTimetableStart,
    CmdSetVehicleOnTime, CommandCallback, DAY_TICKS, EconomyTime, INVALID_TICKS,
    MAX_TIMETABLE_START_YEARS, NWidContainerFlag, NWidContainerFlags, NWidgetPart, OrderListRef,
    OrderView, Point, PostedCommand, QueryStringFlag, QueryStringFlags, Rect, RustWindowDesc,
    SPR_ARROW_LEFT, SPR_ARROW_RIGHT, SPR_SHARED_ORDERS_ICON, SZSP_NONE, TICKS_PER_SECOND,
    TextStyle, TickPeriod, TickPriority, Ticks, TimetableMode, VehicleFlag, VehicleID,
    VehicleInvalidateWindowData, VehicleRef, VehicleType, WidgetID, WidgetSize, WidgetType,
    WindowClass, WindowDefaultFlag, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, WindowTickTimer, allocate_window_desc_front, clamp_to_u16,
    clamp_to_u16_u64, close_window_by_id, convert_display_speed_to_kmhish_speed,
    convert_kmhish_speed_to_display_speed, ctrl_pressed, date_at_start_of_year, draw_string,
    draw_string_in, economy_date, economy_date_fract, economy_year, get_date_from_start_tick,
    get_height, get_param_max_digits, get_param_max_value, get_sprite_size,
    get_start_tick_from_date, get_string, get_string_bounding_box, gui_zoom, is_inside_bs,
    local_company, new_window, order_list, pack_velocity, parse_u64_clamped, settings_client,
    show_orders_window, tick_counter, using_wallclock_units, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::order_type::{
    ModifyTimetableFlags, OrderNonStopFlag, OrderType, VehicleOrderID,
};
use openttd_kernels::services_assert::{native_assert, not_reached, shared};
use openttd_kernels::string_type::CharSetFilter;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_ERROR_CAN_T_TIMETABLE_VEHICLE, STR_JUST_DATE_TINY, STR_JUST_INT, STR_ORDER_INDEX,
    STR_ORDERS_VEH_WITH_SHARED_ORDERS_LIST_TOOLTIP, STR_TIMETABLE_APPROX_TIME,
    STR_TIMETABLE_ARRIVAL_DATE, STR_TIMETABLE_ARRIVAL_SECONDS_IN_FUTURE, STR_TIMETABLE_AUTOFILL,
    STR_TIMETABLE_AUTOFILL_TOOLTIP, STR_TIMETABLE_CHANGE_SPEED, STR_TIMETABLE_CHANGE_SPEED_QUERY,
    STR_TIMETABLE_CHANGE_SPEED_TOOLTIP, STR_TIMETABLE_CHANGE_TIME, STR_TIMETABLE_CHANGE_TIME_QUERY,
    STR_TIMETABLE_CLEAR_SPEED, STR_TIMETABLE_CLEAR_SPEED_TOOLTIP, STR_TIMETABLE_CLEAR_TIME,
    STR_TIMETABLE_CLEAR_TIME_TOOLTIP, STR_TIMETABLE_DEPARTURE_DATE,
    STR_TIMETABLE_DEPARTURE_SECONDS_IN_FUTURE, STR_TIMETABLE_EXPECTED,
    STR_TIMETABLE_EXPECTED_TOOLTIP, STR_TIMETABLE_NO_TRAVEL, STR_TIMETABLE_NOT_TIMETABLEABLE,
    STR_TIMETABLE_ORDER_VIEW, STR_TIMETABLE_ORDER_VIEW_TOOLTIP, STR_TIMETABLE_RESET_LATENESS,
    STR_TIMETABLE_RESET_LATENESS_TOOLTIP, STR_TIMETABLE_SCHEDULED, STR_TIMETABLE_START,
    STR_TIMETABLE_START_SECONDS_QUERY, STR_TIMETABLE_START_TOOLTIP, STR_TIMETABLE_STATUS_EARLY,
    STR_TIMETABLE_STATUS_LATE, STR_TIMETABLE_STATUS_NOT_STARTED, STR_TIMETABLE_STATUS_ON_TIME,
    STR_TIMETABLE_STATUS_START_AT_DATE, STR_TIMETABLE_STATUS_START_IN_SECONDS, STR_TIMETABLE_TITLE,
    STR_TIMETABLE_TOOLTIP, STR_TIMETABLE_TOTAL_TIME, STR_TIMETABLE_TOTAL_TIME_INCOMPLETE,
    STR_TIMETABLE_TRAVEL_FOR, STR_TIMETABLE_TRAVEL_FOR_ESTIMATED, STR_TIMETABLE_TRAVEL_FOR_SPEED,
    STR_TIMETABLE_TRAVEL_FOR_SPEED_ESTIMATED, STR_TIMETABLE_TRAVEL_NOT_TIMETABLED,
    STR_TIMETABLE_TRAVEL_NOT_TIMETABLED_SPEED, STR_TIMETABLE_WAIT_TIME_TOOLTIP, STR_UNITS_DAYS,
    STR_UNITS_SECONDS, STR_UNITS_TICKS,
};
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, ncontainer_flags, nwidget, nwidget_id, set_fill, set_minimal_size,
    set_resize, set_scrollbar, set_sprite_tip, set_string_tip, set_tool_tip,
};
use openttd_kernels::widgets::{
    WID_VT_ARRIVAL_DEPARTURE_PANEL, WID_VT_ARRIVAL_DEPARTURE_SELECTION, WID_VT_AUTOFILL,
    WID_VT_CAPTION, WID_VT_CHANGE_SPEED, WID_VT_CHANGE_TIME, WID_VT_CLEAR_SPEED, WID_VT_CLEAR_TIME,
    WID_VT_EXPECTED, WID_VT_EXPECTED_SELECTION, WID_VT_ORDER_VIEW, WID_VT_RESET_LATENESS,
    WID_VT_SCROLLBAR, WID_VT_SHARED_ORDER_LIST, WID_VT_START_DATE, WID_VT_SUMMARY_PANEL,
    WID_VT_TIMETABLE_PANEL,
};
use std::cell::Cell;

/// Container for the arrival/departure dates of a vehicle (`TimetableArrivalDeparture`).
#[derive(Clone, Copy)]
struct TimetableArrivalDeparture {
    /// The arrival time.
    arrival: Ticks,
    /// The departure time.
    departure: Ticks,
}

/// `GetTimetableParameters`: get parameters to format timetable time.
pub(crate) fn get_timetable_parameters(
    ticks: Ticks,
) -> (StringParameterData<'static>, StringParameterData<'static>) {
    match settings_client().gui.timetable_mode.get() {
        TimetableMode::Days => (
            Integer(u64::from(STR_UNITS_DAYS.base())),
            signed(ticks / DAY_TICKS),
        ),
        TimetableMode::Seconds => (
            Integer(u64::from(STR_UNITS_SECONDS.base())),
            signed(ticks / TICKS_PER_SECOND),
        ),
        TimetableMode::Ticks => (Integer(u64::from(STR_UNITS_TICKS.base())), signed(ticks)),
        _ => not_reached(),
    }
}

/// `TicksPerTimetableUnit`: get the number of ticks in the current timetable display unit.
fn ticks_per_timetable_unit() -> Ticks {
    match settings_client().gui.timetable_mode.get() {
        TimetableMode::Days => DAY_TICKS,
        TimetableMode::Seconds => TICKS_PER_SECOND,
        TimetableMode::Ticks => 1,
        _ => not_reached(),
    }
}

/// `VehicleIsAboveLatenessThreshold`: determine if a vehicle should be shown as late or early,
/// using a threshold depending on the timetable display setting.
fn vehicle_is_above_lateness_threshold(ticks: Ticks, round_to_day: bool) -> bool {
    match settings_client().gui.timetable_mode.get() {
        TimetableMode::Days => ticks > DAY_TICKS,
        TimetableMode::Seconds => ticks > TICKS_PER_SECOND,
        TimetableMode::Ticks => ticks > if round_to_day { DAY_TICKS } else { 0 },
        _ => not_reached(),
    }
}

/// `CanDetermineTimeTaken`: check whether it is possible to determine how long the order takes.
fn can_determine_time_taken(order: OrderView<'_>, travelling: bool) -> bool {
    // Current order is conditional
    if order.is_type(OrderType::OT_CONDITIONAL) || order.is_type(OrderType::OT_IMPLICIT) {
        return false;
    }
    // No travel time and we have not already finished travelling
    if travelling && !order.is_travel_timetabled() {
        return false;
    }
    // No wait time but we are loading at this timetabled station
    if !travelling
        && !order.is_wait_timetabled()
        && order.is_type(OrderType::OT_GOTO_STATION)
        && !order
            .get_non_stop_type()
            .test(OrderNonStopFlag::NoDestination)
    {
        return false;
    }

    true
}

/// `FillTimetableArrivalDepartureTable`: fill the table with arrivals and departures.
/// `list` must have at least 2 orders.
fn fill_timetable_arrival_departure_table(
    list: OrderListRef,
    start: VehicleOrderID,
    travelling: bool,
    table: &mut [TimetableArrivalDeparture],
    offset: Ticks,
) {
    let num_orders = list.get_num_orders();
    native_assert!(!table.is_empty());
    native_assert!(num_orders.base() >= 2);
    native_assert!(start < num_orders);

    // Pre-initialize with unknown time
    for entry in table.iter_mut().take(usize::from(num_orders.base())) {
        entry.arrival = INVALID_TICKS;
        entry.departure = INVALID_TICKS;
    }

    let mut sum = offset;
    let mut i = start;

    // Cyclically loop over all orders until we reach the current one again.
    // As we may start at the current order, do a post-checking loop.
    loop {
        let idx = usize::from(i.base());
        let order = list.order(idx).view();
        // Automatic orders don't influence the overall timetable;
        // they just add some untimetabled entries, but the time till
        // the next non-implicit order can still be known.
        if !order.is_type(OrderType::OT_IMPLICIT) {
            if travelling || i != start {
                if !can_determine_time_taken(order, true) {
                    return;
                }
                sum = sum.wrapping_add(i32::from(order.timetabled_travel()));
                table[idx].arrival = sum;
            }

            if !can_determine_time_taken(order, false) {
                return;
            }
            sum = sum.wrapping_add(i32::from(order.timetabled_wait()));
            table[idx].departure = sum;
        }

        i = list.get_next(i);
        if i == start {
            break;
        }
    }

    // When loading at a scheduled station we still have to treat the
    // travelling part of the first order.
    if !travelling {
        let idx = usize::from(i.base());
        let order = list.order(idx).view();
        if !can_determine_time_taken(order, true) {
            return;
        }
        sum = sum.wrapping_add(i32::from(order.timetabled_travel()));
        table[idx].arrival = sum;
    }
}

/// Let the player choose the date at which the timetable of a vehicle starts, or those of all that
/// share its orders if `ctrl` is set. `parent` is the window of the timetable.
fn show_timetable_start_window(parent: WindowRef, v: VehicleID, ctrl: bool) {
    let year = economy_year();
    show_set_date_window(
        parent,
        WindowNumber::from(v),
        economy_date(),
        (year, year + MAX_TIMETABLE_START_YEARS),
        Box::new(move |w, date| {
            CmdSetTimetableStart {
                veh_id: VehicleID::from_base(w.window_number().base().cast_unsigned()),
                timetable_all: ctrl,
                start_tick: get_start_tick_from_date(date),
            }
            .post(STR_ERROR_CAN_T_TIMETABLE_VEHICLE, CommandCallback::NONE);
        }),
    );
}

/// `TimetableWindow` (`timetable_gui.cpp`).
struct TimetableWindow {
    /// Selected timetable row (`-1` when none).
    sel_index: Cell<i32>,
    /// Which button was clicked to open the query text input?
    query_widget: Cell<WidgetID>,
    /// Whether we show expected arrival or scheduled.
    show_expected: Cell<bool>,
    /// Set wait time, speed, or start date for all timetable entries (ctrl-click) action.
    change_timetable_all: Cell<bool>,
    /// In real-time mode, the timetable GUI shows relative times and needs to be redrawn every
    /// second.
    _redraw_interval: WindowTickTimer<Self>,
}

impl TimetableWindow {
    /// Construct and open a `TimetableWindow` for `window_number` (the vehicle ID).
    fn open(desc: &'static RustWindowDesc, window_number: WindowNumber) -> WindowRef {
        new_window(
            desc,
            |w| Self {
                sel_index: Cell::new(-1),
                query_widget: Cell::new(0),
                show_expected: Cell::new(true),
                change_timetable_all: Cell::new(false),
                _redraw_interval: WindowTickTimer::new(
                    w,
                    TickPeriod::new(TickPriority::NONE, TICKS_PER_SECOND as u32),
                    |_, w, _| {
                        if settings_client().gui.timetable_mode.get() == TimetableMode::Seconds {
                            w.set_dirty();
                        }
                    },
                ),
            },
            |_this, w| {
                w.create_nested_tree();

                // When using wallclock units, we must ensure the client displays timetables in seconds.
                if using_wallclock_units(false) {
                    settings_client()
                        .gui
                        .timetable_mode
                        .set(TimetableMode::Seconds);
                }

                Self::update_selection_states(w);
                w.finish_init_nested(window_number);

                w.set_owner(vehicle_of(w).owner());
            },
        )
    }

    /// `BuildArrivalDepartureList`: build the arrival-departure list for a given vehicle,
    /// returning whether the next arrival will be early.
    fn build_arrival_departure_list(
        v: VehicleRef,
        list: OrderListRef,
        table: &mut [TimetableArrivalDeparture],
    ) -> bool {
        native_assert!(v.vehicle_flags().test(VehicleFlag::TimetableStarted));

        let current = v.current_order();
        let travelling =
            !current.is_type(OrderType::OT_LOADING) || current.get_non_stop_type().none();
        let mut start_time = v.current_order_time().wrapping_neg();

        // If arrival and departure times are in days, compensate for the current date_fract.
        if settings_client().gui.timetable_mode.get() != TimetableMode::Seconds {
            start_time = start_time.wrapping_add(i32::from(economy_date_fract()));
        }

        let start = VehicleOrderID::from_base(
            v.cur_real_order_index().base() % list.get_num_orders().base(),
        );
        fill_timetable_arrival_departure_table(list, start, travelling, table, start_time);

        travelling && v.lateness_counter() < 0
    }

    /// `GetOrderFromTimetableWndPt`: resolve a Y coordinate in the timetable panel to a row index.
    fn get_order_from_timetable_wnd_pt(w: WindowRef, y: i32, list: Option<OrderListRef>) -> i32 {
        let sel = w.scrollbar(WID_VT_SCROLLBAR).get_scrolled_row_from_widget(
            y,
            w,
            WID_VT_TIMETABLE_PANEL,
            i32::from(widget_dimensions().framerect.top),
            -1,
        );
        if sel == i32::MAX {
            return sel;
        }
        let num_orders = list.map_or(0, |l| usize::from(l.get_num_orders().base()));
        native_assert!(is_inside_bs(
            sel.cast_unsigned() as usize,
            0,
            num_orders * 2
        ));
        sel
    }

    /// `GetTimetableTravelString`: format the travel row string and colour for `order`.
    fn get_timetable_travel_string(
        &self,
        v: VehicleRef,
        order: OrderView<'_>,
        i: i32,
    ) -> (Vec<u8>, TextColour) {
        let mut colour = if i == self.sel_index.get() {
            TextColour::TC_WHITE
        } else {
            TextColour::TC_BLACK
        };

        if order.is_type(OrderType::OT_CONDITIONAL) {
            return (get_string(STR_TIMETABLE_NO_TRAVEL, []), colour);
        }

        if order.is_type(OrderType::OT_IMPLICIT) {
            colour = (if i == self.sel_index.get() {
                TextColour::TC_SILVER
            } else {
                TextColour::TC_GREY
            })
            .with_flag(TextColour::TC_NO_SHADE);
            return (get_string(STR_TIMETABLE_NOT_TIMETABLEABLE, []), colour);
        }

        if order.is_travel_timetabled() {
            let (str_param, value) = get_timetable_parameters(i32::from(order.timetabled_travel()));
            let text = if order.max_speed() == u16::MAX {
                get_string(STR_TIMETABLE_TRAVEL_FOR, [str_param, value])
            } else {
                get_string(
                    STR_TIMETABLE_TRAVEL_FOR_SPEED,
                    [
                        str_param,
                        value,
                        Integer(pack_velocity(u32::from(order.max_speed()), v.r#type())),
                    ],
                )
            };
            return (text, colour);
        }

        if order.travel_time() > 0 {
            let (str_param, value) = get_timetable_parameters(i32::from(order.travel_time()));
            let text = if order.max_speed() == u16::MAX {
                get_string(STR_TIMETABLE_TRAVEL_FOR_ESTIMATED, [str_param, value])
            } else {
                get_string(
                    STR_TIMETABLE_TRAVEL_FOR_SPEED_ESTIMATED,
                    [
                        str_param,
                        value,
                        Integer(pack_velocity(u32::from(order.max_speed()), v.r#type())),
                    ],
                )
            };
            return (text, colour);
        }

        let text = if order.max_speed() == u16::MAX {
            get_string(STR_TIMETABLE_TRAVEL_NOT_TIMETABLED, [])
        } else {
            get_string(
                STR_TIMETABLE_TRAVEL_NOT_TIMETABLED_SPEED,
                [Integer(pack_velocity(
                    u32::from(order.max_speed()),
                    v.r#type(),
                ))],
            )
        };
        (text, colour)
    }

    /// `DrawTimetablePanel`: helper function to draw the timetable panel.
    #[expect(
        clippy::cast_possible_wrap,
        reason = "GUI pixel widths fit int as in the original"
    )]
    fn draw_timetable_panel(&self, w: WindowRef, r: Rect) {
        let v = vehicle_of(w);
        let Some(list) = order_list(v) else {
            return;
        };
        let num_orders = list.get_num_orders();
        if num_orders.base() == 0 {
            return;
        }
        let dims = widget_dimensions();
        let mut tr = r.shrink(dims.framerect);
        let vscroll = w.scrollbar(WID_VT_SCROLLBAR);
        let mut i = vscroll.pos();
        let mut order_id = VehicleOrderID::from_base(
            u8::try_from((i + 1) / 2).expect("scrolled order index fits VehicleOrderID"),
        );
        let mut final_order = false;
        let selected = self.sel_index.get();

        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let index_column_width = get_string_bounding_box(
            &get_string(
                STR_ORDER_INDEX,
                [Integer(get_param_max_value(
                    u64::from(num_orders.base()),
                    2,
                    FontSize::FS_NORMAL,
                ))],
            ),
            FontSize::FS_NORMAL,
        )
        .width as i32
            + 2 * get_sprite_size(
                if rtl { SPR_ARROW_RIGHT } else { SPR_ARROW_LEFT },
                gui_zoom(),
            )
            .0
            .width as i32
            + dims.hsep_normal;
        let middle = if rtl {
            tr.right - index_column_width
        } else {
            tr.left + index_column_width
        };

        loop {
            // Don't draw anything if it extends past the end of the window.
            if !vscroll.is_visible(i) {
                break;
            }

            let order = list.order(usize::from(order_id.base())).view();
            if i % 2 == 0 {
                draw_order_string(
                    v,
                    list,
                    order,
                    order_id,
                    OrderStringDraw {
                        y: tr.top,
                        selected: i == selected,
                        timetable: true,
                        left: tr.left,
                        middle,
                        right: tr.right,
                    },
                );
                let next = list.get_next(order_id);
                if next.base() == 0 {
                    final_order = true;
                }
                order_id = next;
            } else {
                let (string, colour) = self.get_timetable_travel_string(v, order, i);

                draw_string(
                    if rtl { tr.left } else { middle },
                    if rtl { middle } else { tr.right },
                    tr.top,
                    &string,
                    TextStyle {
                        colour,
                        ..TextStyle::DEFAULT
                    },
                );

                if final_order {
                    break;
                }
            }

            i += 1;
            tr.top += get_height(FontSize::FS_NORMAL);
        }
    }

    /// Draw one arrival or departure cell in [`Self::draw_arrival_departure_panel`].
    fn draw_arrival_departure_cell(
        tr: Rect,
        ticks: Ticks,
        date_offset: Ticks,
        seconds_offset: Ticks,
        tc: TextColour,
        row_colour: TextColour,
        is_arrival: bool,
    ) {
        let text = if settings_client().gui.timetable_mode.get() == TimetableMode::Seconds {
            let string_id = if is_arrival {
                STR_TIMETABLE_ARRIVAL_SECONDS_IN_FUTURE
            } else {
                STR_TIMETABLE_DEPARTURE_SECONDS_IN_FUTURE
            };
            get_string(
                string_id,
                [
                    Integer(u64::from(tc.to_underlying())),
                    signed(ticks.wrapping_add(seconds_offset) / TICKS_PER_SECOND),
                ],
            )
        } else {
            let string_id = if is_arrival {
                STR_TIMETABLE_ARRIVAL_DATE
            } else {
                STR_TIMETABLE_DEPARTURE_DATE
            };
            let date = economy_date() + ticks.wrapping_add(date_offset) / DAY_TICKS;
            get_string(
                string_id,
                [Integer(u64::from(tc.to_underlying())), signed(date.base())],
            )
        };
        draw_string_in(
            tr,
            &text,
            TextStyle {
                colour: row_colour,
                ..TextStyle::DEFAULT
            },
        );
    }

    /// `DrawArrivalDeparturePanel`: helper function to draw the arrival and departure panel.
    fn draw_arrival_departure_panel(&self, w: WindowRef, r: Rect) {
        let v = vehicle_of(w);

        // Arrival and departure times are handled in an all-or-nothing approach,
        // i.e. are only shown if we can calculate all times.
        // Excluding order lists with only one order makes some things easier.
        let Some(list) = order_list(v) else {
            return;
        };
        let total_time = list.timetable_duration();
        let num_orders = list.get_num_orders().base();
        if total_time <= 0
            || num_orders <= 1
            || !v.vehicle_flags().test(VehicleFlag::TimetableStarted)
        {
            return;
        }

        let mut arr_dep = vec![
            TimetableArrivalDeparture {
                arrival: 0,
                departure: 0,
            };
            usize::from(num_orders)
        ];
        let cur_order = VehicleOrderID::from_base(v.cur_real_order_index().base() % num_orders);

        let early_id = if Self::build_arrival_departure_list(v, list, &mut arr_dep) {
            cur_order
        } else {
            VehicleOrderID::INVALID_VEH_ORDER_ID
        };
        let selected = self.sel_index.get();

        let mut tr = r.shrink(widget_dimensions().framerect);
        let show_late = self.show_expected.get()
            && vehicle_is_above_lateness_threshold(v.lateness_counter(), true);
        let offset = if show_late {
            0
        } else {
            v.lateness_counter().wrapping_neg()
        };

        let vscroll = w.scrollbar(WID_VT_SCROLLBAR);
        let mut i = vscroll.pos();
        while i / 2 < i32::from(num_orders) {
            // Don't draw anything if it extends past the end of the window.
            if !vscroll.is_visible(i) {
                break;
            }

            let idx = usize::try_from(i / 2).expect("non-negative scroll row");
            // TC_INVALID will skip the colour change.
            let mut tc = if show_late {
                TextColour::TC_RED
            } else {
                TextColour::TC_INVALID
            };
            let row_colour = if i == selected {
                TextColour::TC_WHITE
            } else {
                TextColour::TC_BLACK
            };

            if i % 2 == 0 {
                // Draw an arrival time.
                if arr_dep[idx].arrival != INVALID_TICKS {
                    // First set the offset and text colour based on the expected/scheduled mode
                    // and some other things.
                    let this_offset =
                        if self.show_expected.get() && i / 2 == i32::from(early_id.base()) {
                            // Show expected arrival.
                            tc = TextColour::TC_GREEN;
                            0
                        } else {
                            // Show scheduled arrival.
                            offset
                        };

                    // Now actually draw the arrival time.
                    // Display seconds from now (deliberately adding `offset`, not `this_offset`,
                    // as in the original) or show a date.
                    Self::draw_arrival_departure_cell(
                        tr,
                        arr_dep[idx].arrival,
                        this_offset,
                        offset,
                        tc,
                        row_colour,
                        true,
                    );
                }
            } else if arr_dep[idx].departure != INVALID_TICKS {
                // Draw a departure time.
                // Display seconds from now.
                // Or show a date.
                Self::draw_arrival_departure_cell(
                    tr,
                    arr_dep[idx].departure,
                    offset,
                    offset,
                    tc,
                    row_colour,
                    false,
                );
            }
            tr.top += get_height(FontSize::FS_NORMAL);
            i += 1;
        }
    }

    /// `GetTimetableTotalTimeString`: format the total timetable duration summary line.
    fn get_timetable_total_time_string(list: Option<OrderListRef>, total_time: Ticks) -> Vec<u8> {
        let (str_param, value) = get_timetable_parameters(total_time);
        let complete = list.is_some_and(OrderListRef::is_complete_timetable);
        if !complete {
            return get_string(STR_TIMETABLE_TOTAL_TIME_INCOMPLETE, [str_param, value]);
        }
        if total_time % ticks_per_timetable_unit() == 0 {
            return get_string(STR_TIMETABLE_TOTAL_TIME, [str_param, value]);
        }
        get_string(STR_TIMETABLE_APPROX_TIME, [str_param, value])
    }

    /// `DrawSummaryPanel`: helper function to draw the summary panel.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's static_cast<TimerGameTick::Ticks>(timetable_start - counter)"
    )]
    fn draw_summary_panel(w: WindowRef, r: Rect) {
        let v = vehicle_of(w);
        let mut tr = r.shrink(widget_dimensions().framerect);

        let list = order_list(v);
        let total_time = list.map_or(0, OrderListRef::timetable_duration);
        if total_time != 0 {
            let text = Self::get_timetable_total_time_string(list, total_time);
            draw_string_in(tr, &text, TextStyle::DEFAULT);
        }
        tr.top += get_height(FontSize::FS_NORMAL);

        // Draw the lateness display, or indicate that the timetable has not started yet.
        let timetable_start = v.timetable_start();
        if timetable_start != 0 {
            // We are running towards the first station so we can start the
            // timetable at the given time.
            let text = if settings_client().gui.timetable_mode.get() == TimetableMode::Seconds {
                // Real time units use seconds relative to now.
                let diff = timetable_start.wrapping_sub(tick_counter()) as Ticks;
                get_string(
                    STR_TIMETABLE_STATUS_START_IN_SECONDS,
                    [signed(diff / TICKS_PER_SECOND)],
                )
            } else {
                // Other units use dates.
                get_string(
                    STR_TIMETABLE_STATUS_START_AT_DATE,
                    [
                        Integer(u64::from(STR_JUST_DATE_TINY.base())),
                        signed(get_date_from_start_tick(timetable_start).base()),
                    ],
                )
            };
            draw_string_in(tr, &text, TextStyle::DEFAULT);
        } else if !v.vehicle_flags().test(VehicleFlag::TimetableStarted) {
            // We aren't running on a timetable yet.
            let text = get_string(STR_TIMETABLE_STATUS_NOT_STARTED, []);
            draw_string_in(tr, &text, TextStyle::DEFAULT);
        } else if !vehicle_is_above_lateness_threshold(v.lateness_counter().wrapping_abs(), false) {
            // We are on time.
            let text = get_string(STR_TIMETABLE_STATUS_ON_TIME, []);
            draw_string_in(tr, &text, TextStyle::DEFAULT);
        } else {
            // We are late (or early).
            let lateness = v.lateness_counter();
            let (str_param, value) = get_timetable_parameters(lateness.wrapping_abs());
            let text = get_string(
                if lateness < 0 {
                    STR_TIMETABLE_STATUS_EARLY
                } else {
                    STR_TIMETABLE_STATUS_LATE
                },
                [str_param, value],
            );
            draw_string_in(tr, &text, TextStyle::DEFAULT);
        }
    }

    /// `PackTimetableArgs`: map selected row and speed flag to `(VehicleOrderID, ModifyTimetableFlags)`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "order_number is bounded below v->GetNumOrders() (u8)"
    )]
    fn pack_timetable_args(
        list: Option<OrderListRef>,
        selected: u32,
        speed: bool,
    ) -> (VehicleOrderID, ModifyTimetableFlags) {
        let mut order_number = selected.wrapping_add(1) / 2;
        let mtf = if selected.is_multiple_of(2) {
            ModifyTimetableFlags::MTF_WAIT_TIME
        } else if speed {
            ModifyTimetableFlags::MTF_TRAVEL_SPEED
        } else {
            ModifyTimetableFlags::MTF_TRAVEL_TIME
        };

        let num_orders = list.map_or(0, |l| u32::from(l.get_num_orders().base()));
        if order_number >= num_orders {
            order_number = 0;
        }

        (VehicleOrderID::from_base(order_number as u8), mtf)
    }

    /// `UpdateSelectionStates`: update the selection state of the arrival/departure data.
    fn update_selection_states(w: WindowRef) {
        let show = settings_client().gui.timetable_arrival_departure.get();
        w.set_displayed_plane(
            WID_VT_ARRIVAL_DEPARTURE_SELECTION,
            if show { 0 } else { SZSP_NONE },
        );
        w.set_displayed_plane(WID_VT_EXPECTED_SELECTION, i32::from(!show));
    }

    /// Post a single-order or bulk timetable change command.
    fn post_timetable_change(
        v: VehicleRef,
        order_id: VehicleOrderID,
        mtf: ModifyTimetableFlags,
        data: u16,
        bulk: bool,
    ) {
        if bulk {
            CmdBulkChangeTimetable {
                veh: v.index(),
                mtf,
                data,
            }
            .post(STR_ERROR_CAN_T_TIMETABLE_VEHICLE, CommandCallback::NONE);
        } else {
            CmdChangeTimetable {
                veh: v.index(),
                order_number: order_id,
                mtf,
                data,
            }
            .post(STR_ERROR_CAN_T_TIMETABLE_VEHICLE, CommandCallback::NONE);
        }
    }

    /// Open the query string for `WID_VT_CHANGE_TIME` or `WID_VT_CHANGE_SPEED`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original's integer conversions for selected row and timetable units"
    )]
    fn open_value_query(&self, w: WindowRef, v: VehicleRef, speed: bool) {
        self.query_widget.set(if speed {
            WID_VT_CHANGE_SPEED
        } else {
            WID_VT_CHANGE_TIME
        });
        let list = order_list(v);
        let num_orders = list.map_or(VehicleOrderID::from_base(0), OrderListRef::get_num_orders);
        let selected = self.sel_index.get();
        let mut real = VehicleOrderID::from_base(((selected + 1) / 2) as u8);
        if real >= num_orders {
            real = VehicleOrderID::from_base(0);
        }

        let order = list.and_then(|l| l.get_order_at(real));
        let mut current = Vec::new();
        if let Some(order) = order {
            let order = order.view();
            if speed {
                let max_speed = order.max_speed();
                if max_speed != u16::MAX {
                    current = get_string(
                        STR_JUST_INT,
                        [Integer(u64::from(convert_kmhish_speed_to_display_speed(
                            u32::from(max_speed),
                            v.r#type(),
                        )))],
                    );
                }
            } else {
                let mut time = u32::from(if selected % 2 != 0 {
                    order.travel_time()
                } else {
                    order.wait_time()
                });
                time /= ticks_per_timetable_unit() as u32;
                if time != 0 {
                    current = get_string(STR_JUST_INT, [Integer(u64::from(time))]);
                }
            }
        }

        self.change_timetable_all
            .set(ctrl_pressed() && order.is_some());
        show_query_string(
            &current,
            if speed {
                STR_TIMETABLE_CHANGE_SPEED_QUERY
            } else {
                STR_TIMETABLE_CHANGE_TIME_QUERY
            },
            31,
            w,
            CharSetFilter::CS_NUMERAL,
            if speed {
                QueryStringFlags::EMPTY
            } else {
                QueryStringFlags::EMPTY.set(QueryStringFlag::AcceptUnchanged)
            },
        );
    }
}

impl WindowHandler for TimetableWindow {
    #[expect(
        clippy::cast_sign_loss,
        reason = "widget sizes and font heights are non-negative"
    )]
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, s: &mut WidgetSize) {
        match widget {
            WID_VT_ARRIVAL_DEPARTURE_PANEL => {
                // We handle this differently depending on the timetable mode.
                if settings_client().gui.timetable_mode.get() == TimetableMode::Seconds {
                    // A five-digit number would fit a timetable lasting 2.7 real-world hours,
                    // which should be plenty.
                    let max_digits = get_param_max_digits(4, FontSize::FS_SMALL);
                    let tc_black = Integer(u64::from(TextColour::TC_BLACK.to_underlying()));
                    s.size.width = get_string_bounding_box(
                        &get_string(
                            STR_TIMETABLE_ARRIVAL_SECONDS_IN_FUTURE,
                            [tc_black, Integer(max_digits)],
                        ),
                        FontSize::FS_NORMAL,
                    )
                    .width
                    .max(
                        get_string_bounding_box(
                            &get_string(
                                STR_TIMETABLE_DEPARTURE_SECONDS_IN_FUTURE,
                                [tc_black, Integer(max_digits)],
                            ),
                            FontSize::FS_NORMAL,
                        )
                        .width,
                    ) + widget_dimensions().hsep_wide as u32
                        + s.padding.width;
                } else {
                    let max_value = get_param_max_value(
                        i64::from(date_at_start_of_year(EconomyTime::MAX_YEAR).base())
                            .cast_unsigned(),
                        0,
                        FontSize::FS_SMALL,
                    );
                    let tc_black = Integer(u64::from(TextColour::TC_BLACK.to_underlying()));
                    s.size.width = get_string_bounding_box(
                        &get_string(STR_TIMETABLE_ARRIVAL_DATE, [tc_black, Integer(max_value)]),
                        FontSize::FS_NORMAL,
                    )
                    .width
                    .max(
                        get_string_bounding_box(
                            &get_string(
                                STR_TIMETABLE_DEPARTURE_DATE,
                                [tc_black, Integer(max_value)],
                            ),
                            FontSize::FS_NORMAL,
                        )
                        .width,
                    ) + widget_dimensions().hsep_wide as u32
                        + s.padding.width;
                }
                // Fallthrough into WID_VT_TIMETABLE_PANEL.
                s.resize.height = get_height(FontSize::FS_NORMAL) as u32;
                s.fill.height = s.resize.height;
                s.size.height = 8 * s.resize.height + s.padding.height;
            }

            WID_VT_TIMETABLE_PANEL => {
                s.resize.height = get_height(FontSize::FS_NORMAL) as u32;
                s.fill.height = s.resize.height;
                s.size.height = 8 * s.resize.height + s.padding.height;
            }

            WID_VT_SUMMARY_PANEL => {
                s.size.height = 2 * get_height(FontSize::FS_NORMAL) as u32 + s.padding.height;
            }

            _ => {}
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original's GB/uint8_t arithmetic on VehicleOrderID and sel_index"
    )]
    fn on_invalidate_data(&self, w: WindowRef, data: i32, gui_scope: bool) {
        if data == VehicleInvalidateWindowData::VIWD_AUTOREPLACE.to_underlying() {
            // Autoreplace replaced the vehicle; vehicle_of(w) looks up by window_number on demand.
            return;
        }
        if data == VehicleInvalidateWindowData::VIWD_REMOVE_ALL_ORDERS.to_underlying() {
            // Removed / replaced all orders (after deleting / sharing)
            if self.sel_index.get() == -1 {
                return;
            }

            w.close_child_windows(WindowClass::WC_INVALID);
            self.sel_index.set(-1);
            return;
        }
        if data == VehicleInvalidateWindowData::VIWD_MODIFY_ORDERS.to_underlying() {
            if !gui_scope {
                return;
            }
            Self::update_selection_states(w);
            w.re_init(0, 0, false);
            return;
        }

        // Default: only do this once, from command scope.
        if gui_scope {
            return;
        }

        // Moving an order. If one of these is INVALID_VEH_ORDER_ID, then
        // the order is being created / removed.
        let sel = self.sel_index.get();
        if sel == -1 {
            return;
        }

        let from = VehicleOrderID::from_base(gb(data.cast_unsigned(), 0, 8) as u8);
        let to = VehicleOrderID::from_base(gb(data.cast_unsigned(), 8, 8) as u8);

        if from == to {
            return; // no need to change anything
        }

        let v = vehicle_of(w);
        let num_orders = order_list(v).map_or(0, |l| u32::from(l.get_num_orders().base()));
        // if from == INVALID_VEH_ORDER_ID, one order was added; if to == INVALID_VEH_ORDER_ID,
        // one order was removed
        let old_num_orders = num_orders
            .wrapping_sub(u32::from(from == VehicleOrderID::INVALID_VEH_ORDER_ID))
            .wrapping_add(u32::from(to == VehicleOrderID::INVALID_VEH_ORDER_ID));

        let mut selected_order = ((sel + 1) / 2) as u8;
        if u32::from(selected_order) == old_num_orders {
            selected_order = 0; // when last travel time is selected, it belongs to order 0
        }

        let travel = has_bit(sel.cast_unsigned(), 0);

        if from.base() == selected_order {
            // Now we are modifying the selected order
            if to == VehicleOrderID::INVALID_VEH_ORDER_ID {
                // Deleting selected order
                w.close_child_windows(WindowClass::WC_INVALID);
                self.sel_index.set(-1);
                return;
            }
            // Moving selected order
            selected_order = to.base();
        } else {
            // Moving from preceding order?
            selected_order = selected_order.wrapping_sub(u8::from(from.base() <= selected_order));
            // Moving to preceding order?
            selected_order = selected_order.wrapping_add(u8::from(to.base() <= selected_order));
        }

        // recompute new sel_index
        let mut new_sel = 2 * i32::from(selected_order) - i32::from(travel);
        // travel time of first order needs special handling
        if new_sel == -1 {
            new_sel = num_orders.cast_signed() * 2 - 1;
        }
        self.sel_index.set(new_sel);
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "((selected + 1) / 2) % num_orders fits u8 for non-negative selected"
    )]
    fn on_paint(&self, w: WindowRef) {
        let v = vehicle_of(w);
        let list = order_list(v);
        let selected = self.sel_index.get();
        let num_orders = list.map_or(0, |l| l.get_num_orders().base());

        w.scrollbar(WID_VT_SCROLLBAR)
            .set_count(usize::from(num_orders) * 2);

        if v.owner() == local_company(shared()) {
            let mut disable = true;
            if selected != -1 {
                let order = list.and_then(|l| {
                    l.get_order_at(VehicleOrderID::from_base(
                        (((selected + 1) / 2) % i32::from(num_orders)) as u8,
                    ))
                });
                if selected % 2 != 0 {
                    disable = order.is_some_and(|o| {
                        let o = o.view();
                        o.is_type(OrderType::OT_CONDITIONAL) || o.is_type(OrderType::OT_IMPLICIT)
                    });
                } else {
                    disable = order.is_none_or(|o| {
                        let o = o.view();
                        (!o.is_type(OrderType::OT_GOTO_STATION)
                            || o.get_non_stop_type().test(OrderNonStopFlag::NoDestination))
                            && !o.is_type(OrderType::OT_CONDITIONAL)
                    });
                }
            }
            let disable_speed =
                disable || selected % 2 == 0 || v.r#type() == VehicleType::VEH_AIRCRAFT;

            w.set_widget_disabled_state(WID_VT_CHANGE_TIME, disable);
            w.set_widget_disabled_state(WID_VT_CLEAR_TIME, disable);
            w.set_widget_disabled_state(WID_VT_CHANGE_SPEED, disable_speed);
            w.set_widget_disabled_state(WID_VT_CLEAR_SPEED, disable_speed);
            w.set_widget_disabled_state(
                WID_VT_SHARED_ORDER_LIST,
                !list.is_some_and(OrderListRef::is_shared),
            );

            w.set_widget_disabled_state(WID_VT_START_DATE, list.is_none());
            w.set_widget_disabled_state(WID_VT_RESET_LATENESS, list.is_none());
            w.set_widget_disabled_state(WID_VT_AUTOFILL, list.is_none());
        } else {
            w.disable_widget(WID_VT_START_DATE);
            w.disable_widget(WID_VT_CHANGE_TIME);
            w.disable_widget(WID_VT_CLEAR_TIME);
            w.disable_widget(WID_VT_CHANGE_SPEED);
            w.disable_widget(WID_VT_CLEAR_SPEED);
            w.disable_widget(WID_VT_RESET_LATENESS);
            w.disable_widget(WID_VT_AUTOFILL);
            w.disable_widget(WID_VT_SHARED_ORDER_LIST);
        }

        w.set_widget_lowered_state(
            WID_VT_AUTOFILL,
            v.vehicle_flags().test(VehicleFlag::AutofillTimetable),
        );

        w.draw_widgets();
    }

    fn get_widget_string(&self, w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        match widget {
            WID_VT_CAPTION => get_string(
                STR_TIMETABLE_TITLE,
                [Integer(u64::from(vehicle_of(w).index().base()))],
            ),
            WID_VT_EXPECTED => get_string(
                if self.show_expected.get() {
                    STR_TIMETABLE_EXPECTED
                } else {
                    STR_TIMETABLE_SCHEDULED
                },
                [],
            ),
            _ => WindowRef::base_get_widget_string(stringid),
        }
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_VT_TIMETABLE_PANEL => self.draw_timetable_panel(w, r),
            WID_VT_ARRIVAL_DEPARTURE_PANEL => self.draw_arrival_departure_panel(w, r),
            WID_VT_SUMMARY_PANEL => Self::draw_summary_panel(w, r),
            _ => {}
        }
    }

    fn on_click(&self, w: WindowRef, pt: Point, widget: WidgetID, _click_count: i32) {
        let v = vehicle_of(w);

        match widget {
            // Order view button
            WID_VT_ORDER_VIEW => show_orders_window(v),

            // Main panel.
            WID_VT_TIMETABLE_PANEL => {
                let selected = Self::get_order_from_timetable_wnd_pt(w, pt.y, order_list(v));

                w.close_child_windows(WindowClass::WC_INVALID);
                self.sel_index.set(
                    if selected == i32::MAX || selected == self.sel_index.get() {
                        -1
                    } else {
                        selected
                    },
                );
            }

            // Change the date that the timetable starts.
            WID_VT_START_DATE => {
                if settings_client().gui.timetable_mode.get() == TimetableMode::Seconds {
                    self.query_widget.set(WID_VT_START_DATE);
                    self.change_timetable_all.set(ctrl_pressed());
                    show_query_string(
                        b"",
                        STR_TIMETABLE_START_SECONDS_QUERY,
                        6,
                        w,
                        CharSetFilter::CS_NUMERAL,
                        QueryStringFlags::EMPTY.set(QueryStringFlag::AcceptUnchanged),
                    );
                } else {
                    show_timetable_start_window(w, v.index(), ctrl_pressed());
                }
            }

            // "Wait For" button.
            WID_VT_CHANGE_TIME => self.open_value_query(w, v, false),

            // Change max speed button.
            WID_VT_CHANGE_SPEED => self.open_value_query(w, v, true),

            // Clear waiting time.
            WID_VT_CLEAR_TIME => {
                let (order_id, mtf) = Self::pack_timetable_args(
                    order_list(v),
                    self.sel_index.get().cast_unsigned(),
                    false,
                );
                Self::post_timetable_change(v, order_id, mtf, 0, ctrl_pressed());
            }

            // Clear max speed button.
            WID_VT_CLEAR_SPEED => {
                let (order_id, mtf) = Self::pack_timetable_args(
                    order_list(v),
                    self.sel_index.get().cast_unsigned(),
                    true,
                );
                Self::post_timetable_change(v, order_id, mtf, u16::MAX, ctrl_pressed());
            }

            // Reset the vehicle's late counter.
            WID_VT_RESET_LATENESS => {
                CmdSetVehicleOnTime {
                    veh: v.index(),
                    apply_to_group: ctrl_pressed(),
                }
                .post(STR_ERROR_CAN_T_TIMETABLE_VEHICLE, CommandCallback::NONE);
            }

            // Autofill the timetable.
            WID_VT_AUTOFILL => {
                CmdAutofillTimetable {
                    veh: v.index(),
                    autofill: !v.vehicle_flags().test(VehicleFlag::AutofillTimetable),
                    preserve_wait_time: ctrl_pressed(),
                }
                .post(STR_ERROR_CAN_T_TIMETABLE_VEHICLE, CommandCallback::NONE);
            }

            WID_VT_EXPECTED => {
                self.show_expected.set(!self.show_expected.get());
            }

            WID_VT_SHARED_ORDER_LIST => {
                show_vehicle_list_window_of_shared_orders(v);
            }

            _ => {}
        }

        w.set_dirty();
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original's uint truncation and timetable unit conversion"
    )]
    fn on_query_text_finished(&self, w: WindowRef, str: Option<&[u8]>) {
        let Some(str) = str else { return };

        let v = vehicle_of(w);
        let val = parse_u64_clamped(str, 10).unwrap_or(0);
        let query_widget = self.query_widget.get();
        let (order_id, mtf) = Self::pack_timetable_args(
            order_list(v),
            self.sel_index.get().cast_unsigned(),
            query_widget == WID_VT_CHANGE_SPEED,
        );

        match query_widget {
            WID_VT_CHANGE_SPEED => {
                let kmhish = convert_display_speed_to_kmhish_speed(val as u32, v.r#type());
                let clamped = clamp_to_u16(i64::from(kmhish));
                Self::post_timetable_change(
                    v,
                    order_id,
                    mtf,
                    clamped,
                    self.change_timetable_all.get(),
                );
            }

            WID_VT_CHANGE_TIME => {
                let ticks = val.wrapping_mul(ticks_per_timetable_unit() as u64);
                let clamped = clamp_to_u16_u64(ticks);
                Self::post_timetable_change(
                    v,
                    order_id,
                    mtf,
                    clamped,
                    self.change_timetable_all.get(),
                );
            }

            WID_VT_START_DATE => {
                let start_tick =
                    tick_counter().wrapping_add(val.wrapping_mul(TICKS_PER_SECOND as u64));
                CmdSetTimetableStart {
                    veh_id: v.index(),
                    timetable_all: self.change_timetable_all.get(),
                    start_tick,
                }
                .post(STR_ERROR_CAN_T_TIMETABLE_VEHICLE, CommandCallback::NONE);
            }

            _ => not_reached(),
        }
    }

    fn on_resize(&self, w: WindowRef) {
        // Update the scroll bar
        w.scrollbar(WID_VT_SCROLLBAR).set_capacity_from_widget(
            w,
            WID_VT_TIMETABLE_PANEL,
            widget_dimensions().framerect.vertical().cast_signed(),
        );
    }
}

/// `_nested_timetable_widgets`: widgets of the timetable window.
#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_TIMETABLE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_GREY),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_GREY, WID_VT_CAPTION),
        nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_ORDER_VIEW), set_minimal_size(61, 14), set_string_tip(STR_TIMETABLE_ORDER_VIEW, STR_TIMETABLE_ORDER_VIEW_TOOLTIP),
        nwidget(WidgetType::WWT_SHADEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_DEFSIZEBOX, Colours::COLOUR_GREY),
        nwidget(WidgetType::WWT_STICKYBOX, Colours::COLOUR_GREY),
    end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VT_TIMETABLE_PANEL), set_minimal_size(388, 82), set_resize(1, 10), set_tool_tip(STR_TIMETABLE_TOOLTIP), set_scrollbar(WID_VT_SCROLLBAR), end_container(),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VT_ARRIVAL_DEPARTURE_SELECTION),
            nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VT_ARRIVAL_DEPARTURE_PANEL), set_minimal_size(110, 0), set_fill(0, 1), set_tool_tip(STR_TIMETABLE_TOOLTIP), set_scrollbar(WID_VT_SCROLLBAR), end_container(),
        end_container(),
        nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_GREY, WID_VT_SCROLLBAR),
    end_container(),
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, WID_VT_SUMMARY_PANEL), set_minimal_size(400, 22), set_resize(1, 0), end_container(),
    ncontainer(WidgetType::NWID_HORIZONTAL),
        ncontainer_flags(WidgetType::NWID_HORIZONTAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
            ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_CHANGE_TIME), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_TIMETABLE_CHANGE_TIME, STR_TIMETABLE_WAIT_TIME_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_CLEAR_TIME), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_TIMETABLE_CLEAR_TIME, STR_TIMETABLE_CLEAR_TIME_TOOLTIP),
            end_container(),
            ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_CHANGE_SPEED), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_TIMETABLE_CHANGE_SPEED, STR_TIMETABLE_CHANGE_SPEED_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_CLEAR_SPEED), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_TIMETABLE_CLEAR_SPEED, STR_TIMETABLE_CLEAR_SPEED_TOOLTIP),
            end_container(),
            ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_START_DATE), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_TIMETABLE_START, STR_TIMETABLE_START_TOOLTIP),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_RESET_LATENESS), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_TIMETABLE_RESET_LATENESS, STR_TIMETABLE_RESET_LATENESS_TOOLTIP),
            end_container(),
            ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
                nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_AUTOFILL), set_resize(1, 0), set_fill(1, 1), set_string_tip(STR_TIMETABLE_AUTOFILL, STR_TIMETABLE_AUTOFILL_TOOLTIP),
                nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_VT_EXPECTED_SELECTION),
                    nwidget_id(WidgetType::WWT_PUSHTXTBTN, Colours::COLOUR_GREY, WID_VT_EXPECTED), set_resize(1, 0), set_fill(1, 1), set_tool_tip(STR_TIMETABLE_EXPECTED_TOOLTIP),
                    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY), set_resize(1, 0), set_fill(1, 1), end_container(),
                end_container(),
            end_container(),
        end_container(),
        ncontainer_flags(WidgetType::NWID_VERTICAL, NWidContainerFlags::from_element(NWidContainerFlag::EqualSize)),
            nwidget_id(WidgetType::WWT_PUSHIMGBTN, Colours::COLOUR_GREY, WID_VT_SHARED_ORDER_LIST), set_fill(0, 1), set_sprite_tip(SPR_SHARED_ORDERS_ICON, STR_ORDERS_VEH_WITH_SHARED_ORDERS_LIST_TOOLTIP),
            nwidget(WidgetType::WWT_RESIZEBOX, Colours::COLOUR_GREY), set_fill(0, 1),
        end_container(),
    end_container(),
];

/// `_timetable_desc`: window description for [`TimetableWindow`].
pub(crate) static TIMETABLE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "view_vehicle_timetable",
    (400, 130),
    WindowClass::WC_VEHICLE_TIMETABLE,
    WindowClass::WC_VEHICLE_VIEW,
    WindowDefaultFlags::from_element(WindowDefaultFlag::Construction),
    NESTED_TIMETABLE_WIDGETS,
);

/// `ShowTimetableWindow`: show the timetable for a given vehicle.
pub(crate) fn show_timetable_window(v: VehicleRef) {
    let number = WindowNumber::from(v.index());
    close_window_by_id(WindowClass::WC_VEHICLE_DETAILS, number, false, 0);
    close_window_by_id(WindowClass::WC_VEHICLE_ORDERS, number, false, 0);
    allocate_window_desc_front(&TIMETABLE_DESC, number, |number| {
        TimetableWindow::open(&TIMETABLE_DESC, number)
    });
}

/// `ShowTimetableWindow`, for `src/order_gui.cpp` until #1512 PR 5 ports the orders window.
///
/// # Safety
/// `v` is a live vehicle.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_timetable_window(v: VehicleRef) {
    show_timetable_window(v);
}
