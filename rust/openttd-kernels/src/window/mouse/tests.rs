/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What no scenario shows of the mouse, against the bodies of the original: a click that goes on
//! after a followed vehicle, the wheel's fraction, the modes that hold the cursor, and the numbers
//! that a window is dragged and sized by. Each test has a process of its own.

use super::*;
use crate::company_func::set_current_company;
use crate::company_type::CompanyID;
use crate::geometry_type::Rect;
use crate::gfx_func::screen::{press_right_button, set_ctrl_and_left_button};
use crate::gfx_func::testing::watch_screen_of;
use crate::news_func::testing::{Effect, take};
use crate::services::Services;
use crate::services_assert::isolate_test;
use crate::session::set_game_mode;
use crate::test_kit::{TestVehicles, leak};
use crate::test_tables::const_default0;
use crate::vehicle::VehicleRef;
use crate::vehicle::lifecycle::tests::tables;
use crate::vehicle_base::VehicleRecord;
use crate::vehicle_type::VehicleType;
use crate::viewport::testing::{bind_shared, bind_viewport_services, install_map, view};
use crate::widget_type::WidgetRecord;
use crate::window_func::testing::open_window;
use crate::window_gui::{ResizeInfo, WindowHandlerTable, WindowRecord};
use crate::window_type::WindowNumber;
use std::cell::RefCell;

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// What the windows were told, each entry with the number of its window.
    static CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}
fn call(w: *mut WindowRecord, entry: &str) -> WindowRef {
    let w = WindowRef::new(w);
    let number = w.window_number().base();
    CALLS.with_borrow_mut(|calls| calls.push(format!("{number}: {entry}")));
    w
}
fn take_calls() -> Vec<String> {
    CALLS.take()
}

extern "C" fn on_mouse_over(w: *mut WindowRecord, pt: Point, widget: WidgetID) {
    call(w, &format!("over {widget} at {} {}", pt.x, pt.y));
}
extern "C" fn on_scroll(w: *mut WindowRecord, delta: Point) {
    call(w, &format!("scroll {} {}", delta.x, delta.y));
}
extern "C" fn on_right_click(w: *mut WindowRecord, _: Point, widget: WidgetID) -> u8 {
    call(w, &format!("right click {widget}"));
    1
}
extern "C" fn on_click(w: *mut WindowRecord, _: Point, widget: WidgetID, count: i32) {
    call(w, &format!("click {widget} {count}"));
}
/// The window lays its widgets out anew: they change their places.
extern "C" fn focus_and_swap(w: *mut WindowRecord) {
    let w = call(w, "focus");
    let places: Vec<_> = w.widgets().map(WidgetRef::pos_x).collect();
    for (widget, x) in w.widgets().zip(places.into_iter().rev()) {
        widget.set_pos_x(x);
    }
}
extern "C" fn on_focus_lost(w: *mut WindowRecord, _: u8) {
    call(w, "focus lost");
}
/// The window finds that the drop-down of its first button has closed.
extern "C" fn focus_and_close_dropdown(w: *mut WindowRecord) {
    let w = call(w, "focus");
    let button = w.widget(0).expect("the first button");
    button.set_disp_flag(NWidgetDisplayFlag::DropdownClosed);
}
static LISTENS: WindowHandlerTable = WindowHandlerTable {
    on_mouse_over,
    on_right_click,
    on_scroll,
    ..WindowHandlerTable::TEST_TABLE
};
static SWAPS: WindowHandlerTable = WindowHandlerTable {
    on_click,
    on_focus: focus_and_swap,
    on_focus_lost,
    ..WindowHandlerTable::TEST_TABLE
};
static CLOSES_DROPDOWN: WindowHandlerTable = WindowHandlerTable {
    on_click,
    on_focus: focus_and_close_dropdown,
    ..WindowHandlerTable::TEST_TABLE
};

/// A panel at a place in its window.
fn panel(index: WidgetID, left: i32, width: u32, height: u32) -> WidgetRef {
    let record = WidgetRecord::new(NWidgetClass::Leaf, WidgetType::WWT_PANEL, index);
    let widget = WidgetRef::from_ptr(Box::leak(Box::new(record))).expect("a live record");
    widget.set_pos_x(left);
    widget.set_smallest_x(width);
    widget.set_smallest_y(height);
    widget.set_current_x(width);
    widget.set_current_y(height);
    widget
}

/// Open a window at a place, which one panel fills.
fn open(
    cls: WindowClass,
    number: i32,
    [left, top, width, height]: [i32; 4],
    callbacks: &'static WindowHandlerTable,
) -> WindowRef {
    let place = Rect {
        left,
        top,
        right: left + width,
        bottom: top + height,
    };
    let viewport = (cls == WindowClass::WC_MAIN_WINDOW).then(|| view(place));
    let number = WindowNumber::from_base(number);
    let w = open_window(cls, number, place, viewport, callbacks);
    let root = panel(0, 0, width.cast_unsigned(), height.cast_unsigned());
    w.set_nested_root(root);
    root.insert_into(w.widget_lookup());
    w
}

const TOWN: WindowClass = WindowClass::WC_TOWN_VIEW;

/// A map with these vehicles, a screen without a size, on which nothing is drawn, and the company
/// of the player at work in a game.
fn install(vehicles: impl IntoIterator<Item = VehicleRef>) {
    bind_viewport_services();
    let shared = leak(Services {
        local_company: const_default0,
        vehicle_pool: TestVehicles::leaked(vehicles),
        ..*install_map(|_| 0)
    });
    bind_shared(shared);
    set_current_company(CompanyID::from_base(0));
    set_game_mode(GameMode::GM_NORMAL);
}

/// The mouse goes to a place at once.
fn move_mouse(x: i32, y: i32) {
    let cursor = cursor();
    let old = cursor.pos.replace(Point { x, y });
    cursor.delta.set(Point {
        x: x - old.x,
        y: y - old.y,
    });
}

/// A window that follows a vehicle lets go of it where the vehicle is, and what the mouse did in
/// that moment is still to be handled: here the window under it is told of it. The next pass
/// scrolls.
#[test]
fn an_event_goes_on_after_a_followed_vehicle_is_let_go() {
    isolate_test!(isolate_test_record);
    let v = VehicleRef::of(VehicleRecord::new(
        std::ptr::null_mut(),
        VehicleType::VEH_ROAD,
    ));
    tables::set_index(v, VehicleID::from_base(0));
    v.set_xy(160, 320);
    install([v]);
    let w = open(WindowClass::WC_MAIN_WINDOW, 0, [0, 0, 400, 300], &LISTENS);
    let vp = w.viewport().expect("the main window has a viewport");
    vp.set_follow_vehicle(v.index());
    let gui = &settings_client().gui;
    gui.scroll_mode
        .set(ViewportScrollMode::VSM_MAP_LMB.to_underlying());
    move_mouse(100, 50);
    set_ctrl_and_left_button(false, true);
    set_left_button_clicked(true);
    set_scrolling_viewport(true);

    handle_mouse_events();
    assert_eq!(take_calls(), ["0: over 0 at 100 50"]);
    assert_eq!(vp.follow_vehicle(), VehicleID::Invalid);
    assert_ne!((vp.scrollpos_x(), vp.scrollpos_y()), (0, 0));
    assert!(scrolling_viewport());

    move_mouse(90, 57);
    handle_mouse_events();
    assert_eq!(take_calls(), ["0: scroll 10 -7"]);
}

/// The two modes that hold the cursor begin with a right click, which goes to the window as well.
/// Only the first of them moves the view, and not the map, with the mouse.
#[test]
fn two_scroll_modes_hold_the_cursor() {
    isolate_test!(isolate_test_record);
    install([]);
    open(WindowClass::WC_MAIN_WINDOW, 0, [0, 0, 400, 300], &LISTENS);
    let modes = [
        (ViewportScrollMode::VSM_VIEWPORT_RMB_FIXED, true, "3 -4"),
        (ViewportScrollMode::VSM_MAP_RMB_FIXED, true, "-3 4"),
        (ViewportScrollMode::from_underlying(2), false, "-3 4"),
    ];
    for (mode, fixed, scrolled) in modes {
        settings_client().gui.scroll_mode.set(mode.to_underlying());
        clear_mouse_state();
        cursor().fix_at.set(false);
        move_mouse(100, 50);
        press_right_button(true);
        handle_mouse_events();
        let clicked = ["0: over 0 at 100 50", "0: right click 0"];
        assert_eq!(take_calls(), clicked, "{mode:?}");
        assert_eq!(cursor().fix_at.get(), fixed, "{mode:?}");

        move_mouse(103, 46);
        handle_mouse_events();
        assert_eq!(take_calls(), [format!("0: scroll {scrolled}")], "{mode:?}");

        press_right_button(false);
        handle_mouse_events();
        assert!(!scrolling_viewport() && !cursor().fix_at.get());
        take_calls();
    }
}

/// The wheel scrolls by whole pixels to both sides and keeps the rest for the next time.
#[test]
fn the_wheel_keeps_its_fraction() {
    isolate_test!(isolate_test_record);
    install([]);
    open(WindowClass::WC_MAIN_WINDOW, 0, [0, 0, 400, 300], &LISTENS);
    let gui = &settings_client().gui;
    gui.scrollwheel_scrolling
        .set(ScrollWheelScrollingSetting::SWS_SCROLL_MAP.to_underlying());
    move_mouse(100, 50);
    set_scrolling_viewport(true);
    let cursor = cursor();
    let turn = |x: f32, y: f32| {
        cursor.h_wheel.set(cursor.h_wheel.get() + x);
        cursor.v_wheel.set(cursor.v_wheel.get() + y);
        cursor.wheel_moved.set(true);
        set_scrolling_viewport(true);
        handle_mouse_events();
        take_calls()
    };
    assert_eq!(turn(2.75, -1.5), ["0: scroll 2 -1"]);
    assert_eq!(turn(0.5, -0.75), ["0: scroll 1 -1"]);
    assert_eq!(turn(0.25, 0.0), [""; 0]);
    assert_eq!((cursor.h_wheel.get(), cursor.v_wheel.get()), (0.5, -0.25));
}

/// The window that the mouse leaves is told so once, with a place outside of it, before the other
/// one is told that the mouse is there. A closed one is not.
#[test]
fn the_window_that_the_mouse_leaves_is_told() {
    isolate_test!(isolate_test_record);
    let [one, _] = [1, 2].map(|number| {
        let left = 100 * (number - 1);
        open(TOWN, number, [left, 0, 100, 50], &LISTENS)
    });
    let go_to = |x: i32, y: i32| {
        move_mouse(x, y);
        handle_mouse_over();
        take_calls()
    };
    assert_eq!(go_to(20, 10), ["1: over 0 at 20 10"]);
    assert_eq!(go_to(21, 10), ["1: over 0 at 21 10"]);
    assert_eq!(go_to(130, 40), ["1: over 0 at -1 -1", "2: over 0 at 30 40"]);
    assert_eq!(go_to(500, 40), ["2: over 0 at -1 -1"]);
    assert_eq!(go_to(501, 40), [""; 0]);

    go_to(20, 10);
    one.base_close();
    assert_eq!(go_to(130, 40), ["2: over 0 at 30 40"]);
}

/// Whether edges meet is asked of the place where the mouse has the window, and whether they align
/// of the place where the window still is.
#[test]
fn aligned_edges_look_at_the_old_place() {
    isolate_test!(isolate_test_record);
    settings_client().gui.window_snap_radius.set(10);
    open(TOWN, 1, [100, 100, 200, 100], &LISTENS);
    // A window of 60 by 40 from its old place to the one of the mouse.
    let snap = |[left, top]: [i32; 2], [x, y]: [i32; 2]| {
        let w = open(TOWN, 2, [left, top, 60, 40], &LISTENS);
        let pt = snap_to_windows(w, Point { x, y });
        w.set_closed(true);
        [pt.x, pt.y]
    };
    let far = [500, 400];

    // From far away only the edges meet: at the right, at the left, below and above.
    assert_eq!(snap(far, [305, 104]), [300, 104]);
    assert_eq!(snap(far, [35, 157]), [40, 157]);
    assert_eq!(snap(far, [104, 206]), [104, 200]);
    assert_eq!(snap(far, [236, 55]), [236, 60]);

    // From beside it, where the old place touches the rows or the columns of the other window,
    // they align too, though the new place may be far away.
    assert_eq!(snap([500, 60], [104, 206]), [100, 200]);
    assert_eq!(snap([500, 200], [236, 400]), [240, 400]);
    assert_eq!(snap([500, 201], [236, 400]), [236, 400]);
    assert_eq!(snap([40, 400], [305, 104]), [300, 100]);
    assert_eq!(snap([300, 400], [500, 157]), [500, 160]);
    assert_eq!(snap([301, 400], [500, 157]), [500, 157]);

    // The nearest edge wins, and of two at one distance the later one. Ten pixels are near.
    assert_eq!(snap([500, 60], [110, 400]), [100, 400]);
    assert_eq!(snap([500, 60], [111, 400]), [111, 400]);
    open(TOWN, 3, [90, 100, 14, 100], &LISTENS);
    assert_eq!(snap([500, 60], [97, 400]), [100, 400]);
    assert_eq!(snap([500, 60], [95, 400]), [90, 400]);
}

/// The left edge follows the mouse in whole steps, whose remainder has the sign of the movement: a
/// window grows and shrinks by less than the mouse moved, never by more. It is moved before it is
/// sized, and stops at its smallest size.
#[test]
fn sizing_at_the_left_takes_whole_steps_to_either_side() {
    isolate_test!(isolate_test_record);
    watch_screen_of(1000, 800);
    let w = open(TOWN, 1, [500, 100, 200, 100], &LISTENS);
    let root = w.root().expect("the panel");
    root.set_smallest_x(130);
    root.set_resize_x(7);
    root.set_resize_y(10);
    w.set_resize(ResizeInfo {
        step_width: 7,
        step_height: 10,
    });
    move_mouse(502, 198);
    start_window_sizing(w, true);
    set_ctrl_and_left_button(false, true);

    let size = |x: i32, y: i32| {
        move_mouse(x, y);
        assert_eq!(handle_window_dragging(), EventState::ES_HANDLED);
        [w.left(), w.top(), w.width(), w.height()]
    };
    assert_eq!(size(482, 229), [486, 100, 214, 130]);
    // 20 to the right of where those 14 left it, and 6 up.
    assert_eq!(size(508, 222), [500, 100, 200, 130]);
    assert_eq!(size(512, 217), [507, 100, 193, 120]);
    assert_eq!(size(900, 217), [570, 100, 130, 120]);

    set_ctrl_and_left_button(false, false);
    assert_eq!(handle_window_dragging(), EventState::ES_HANDLED);
    assert!(!w.flags().test(WindowFlag::SizingLeft));
    assert_eq!(handle_window_dragging(), EventState::ES_NOT_HANDLED);
}

/// The sizes are compared as `int16_t`: one that has no place there counts as negative.
#[test]
fn a_default_size_is_cast_before_it_is_compared() {
    assert_eq!(default_size(300, 640, 200), 300);
    assert_eq!(default_size(700, 640, 200), 640);
    assert_eq!(default_size(100, 640, 200), 200);
    assert_eq!(default_size(300, 640, 40_000), 300);
    assert_eq!(default_size(300, 40_000, 200), 200);
}

/// A click keeps the widget that was under the mouse, though the window lays itself out anew when
/// it gets the focus, and looks at what that widget has become. A drop-down that closed stops only
/// the click that closed it, not the next one.
#[test]
fn a_click_keeps_its_widget() {
    isolate_test!(isolate_test_record);
    for (number, callbacks, calls, next) in [
        (1, &SWAPS, &["1: focus", "1: click 0 1"][..], "1: click 1 1"),
        (
            2,
            &CLOSES_DROPDOWN,
            &["1: focus lost", "2: focus"][..],
            "2: click 0 1",
        ),
    ] {
        let w = open(TOWN, number, [0, 0, 100, 50], callbacks);
        w.root().expect("the panel").set_current_x(50);
        let row = WidgetRecord::new(
            NWidgetClass::Horizontal,
            WidgetType::NWID_HORIZONTAL,
            INVALID_WIDGET,
        );
        let row = WidgetRef::from_ptr(Box::leak(Box::new(row))).expect("a live record");
        row.set_current_x(100);
        row.set_current_y(50);
        let second = panel(1, 50, 50, 50);
        second.insert_into(w.widget_lookup());
        row.push_child(w.root().expect("the panel"));
        row.push_child(second);
        w.set_nested_root(row);

        dispatch_left_click_event(w, Point { x: 10, y: 10 }, 1);
        assert_eq!(take_calls(), calls);
        dispatch_left_click_event(w, Point { x: 10, y: 10 }, 1);
        assert_eq!(take_calls(), [next]);
    }
}

/// A click on a widget that a Game Script highlighted ends the highlight and sends the script an
/// event with the window and the widget, before the window hears of the click.
#[test]
fn a_click_on_a_highlighted_widget_tells_the_game_script() {
    isolate_test!(isolate_test_record);
    install([]);
    assert_eq!(take(), []);
    let w = open(TOWN, 7, [0, 0, 100, 50], &SWAPS);
    let button = w.widget(0).expect("the panel");
    for events in [
        vec![Effect::ScriptEventNew(ScriptEvent::window_widget_click(
            TOWN,
            WindowNumber::from_base(7),
            0,
        ))],
        vec![],
    ] {
        if !events.is_empty() {
            w.set_widget_highlight(0, TextColour::TC_WHITE);
            assert!(button.is_highlighted());
        }
        dispatch_left_click_event(w, Point { x: 10, y: 10 }, 1);
        assert!(!button.is_highlighted());
        assert_eq!(take(), events);
    }
}
