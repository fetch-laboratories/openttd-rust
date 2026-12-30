/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What a window that is Rust may do in its callbacks, what stops the game, and when its data ends.
//! Each test has a process of its own.

use super::{Services, WindowCell, new_window, openttd_rust_rust_window_bind};
use crate::company_type::CompanyID;
use crate::geometry_type::{Point, Rect};
use crate::openttd::GameMode;
use crate::services_assert::{failure_count, isolate_test};
use crate::session::set_game_mode;
use crate::settings_type::settings_game;
use crate::timer_game_calendar::{self, CalendarTime, CalendarYear, convert_ymd_to_date, set_date};
use crate::timer_game_common::testing::calendar_periods;
use crate::timer_game_common::{Priority, TPeriod, Trigger, WindowCalendarTimer};
use crate::timer_game_tick::DAY_TICKS;
use crate::timer_window::{IntervalTimer, elapsed};
use crate::viewport::placing::reset_object_to_place;
use crate::window::desc::{RustWindowDesc, WindowDefaultFlags, WindowDesc, WindowPosition};
use crate::window::handler::WindowHandler;
use crate::window::list::delete_closed_windows;
use crate::window::opening::{close_all_non_vital_windows, close_construction_windows};
use crate::window::set_focused_window;
use crate::window_func::testing::{NO_HANDLER, open_window};
use crate::window_func::{
    close_company_windows, close_window_by_class, close_window_by_id, find_window_by_id,
    hide_vital_windows, invalidate_window_classes_data, invalidate_window_data, set_window_dirty,
};
use crate::window_gui::{WindowHandlerTable, WindowRecord, WindowRef, openttd_rust_window_destroy};
use crate::window_openers::small_map_center_on_current_pos;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};
use std::cell::{Cell, RefCell};

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// What ended so far, in order.
    static ENDED: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

const NOWHERE: Rect = Rect {
    left: 0,
    top: 0,
    right: 0,
    bottom: 0,
};
const NUMBER: WindowNumber = WindowNumber::from_base(0);

/// The window that `RustWindow` makes, without its C++ part.
#[expect(unsafe_code, reason = "borrows the table that `new_window` passes")]
extern "C" fn new_rust_window(
    _: *mut WindowDesc,
    handler: *const WindowHandlerTable,
) -> *mut WindowRecord {
    // SAFETY: It is a static table.
    let handler = unsafe { &*handler };
    open_window(WindowClass::WC_NONE, NUMBER, NOWHERE, None, handler).as_ptr()
}
/// The destructor of `Window`. The test leaks the memory.
#[expect(unsafe_code, reason = "ends the record of a window of these tests")]
extern "C" fn delete_window(w: *mut WindowRecord) {
    ENDED.with_borrow_mut(|ended| ended.push("window"));
    // SAFETY: Only the list frees a window, which nothing uses afterwards.
    unsafe { openttd_rust_window_destroy(w) };
}
static SERVICES: Services = Services {
    delete_window,
    new_rust_window,
    ..Services::TEST_TABLE
};

static DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_AUTO,
    "",
    (0, 0),
    WindowClass::WC_NONE,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    &[],
);

const CLICK: Point = Point { x: 0, y: 0 };
/// A click on this widget changes the list and then enters the window, as it should. One on any
/// other enters the window while it changes the list.
const RIGHT: WidgetID = 0;

/// A window with a list, and with a number that counts how often the list was sorted.
struct ListWindow {
    list: WindowCell<Vec<i32>>,
    sorted: Cell<u32>,
}

impl ListWindow {
    #[expect(unsafe_code, reason = "binds a table that lives for the process")]
    fn open(list: Vec<i32>) -> WindowRef {
        // SAFETY: It is a static.
        unsafe { openttd_rust_rust_window_bind(&raw const SERVICES) };
        let state = |_| Self {
            list: WindowCell::new(list),
            sorted: Cell::new(0),
        };
        new_window(&DESC, state, |_, w| w.set_window_number(NUMBER))
    }
}

impl WindowHandler for ListWindow {
    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        self.list.with_mut(|list| {
            list.push(2);
            if widget != RIGHT {
                w.invalidate_data(0, true);
            }
        });
        w.invalidate_data(0, true);
    }

    fn on_invalidate_data(&self, _w: WindowRef, _data: i32, _gui_scope: bool) {
        self.sorted.set(self.sorted.get() + 1);
        self.list.with_mut(|list| list.sort_unstable());
    }
}

impl Drop for ListWindow {
    fn drop(&mut self) {
        ENDED.with_borrow_mut(|ended| ended.push("data"));
    }
}

/// A window whose data is of another type.
struct OtherWindow;
impl WindowHandler for OtherWindow {}

/// A click enters its own window again, once the closure over the list has ended. The data is found
/// by its type alone, and a window of C++ has none.
#[test]
fn a_callback_may_enter_its_own_window() {
    isolate_test!(isolate_test_record);
    let w = ListWindow::open(vec![3, 1]);
    w.on_click(CLICK, RIGHT, 1);
    let seen = |this: &ListWindow| (this.sorted.get(), this.list.with(Clone::clone));
    assert_eq!(w.with_state(seen), Some((1, vec![1, 2, 3])));
    assert_eq!(failure_count(), 0);

    assert!(w.with_state(|_: &OtherWindow| ()).is_none());
    let native = open_window(WindowClass::WC_NONE, NUMBER, NOWHERE, None, &NO_HANDLER);
    assert!(native.with_state(|_: &ListWindow| ()).is_none());
}

/// The same click from inside the closure ends the game, at the first call that enters the window
/// and before anything borrows the list twice.
#[test]
fn entering_a_window_from_inside_its_own_closure_ends_the_game() {
    isolate_test!(isolate_test_exit);
    ListWindow::open(vec![3, 1]).on_click(CLICK, RIGHT + 1, 1);
}

/// Every call that can enter a window fails inside a closure, although no window is open that it
/// would enter; what may stand there does not. So does opening a window while the data of another
/// one is made.
#[test]
fn a_closure_refuses_each_way_into_a_window() {
    isolate_test!(isolate_test_record);
    let w = ListWindow::open(Vec::new());
    let cell = WindowCell::new(());
    let failures = |call: &dyn Fn()| {
        let before = failure_count();
        cell.with(|()| call());
        failure_count() - before
    };
    let cls = WindowClass::WC_TOWN_VIEW;

    let entering: [(&str, &dyn Fn()); 15] = [
        ("a callback", &|| w.on_game_tick()),
        ("invalidate", &|| {
            invalidate_window_data(cls, NUMBER, 0, true);
        }),
        ("invalidate all", &|| {
            invalidate_window_classes_data(cls, 0, true);
        }),
        ("close", &|| close_window_by_id(cls, NUMBER, true, 0)),
        ("close all", &|| close_window_by_class(cls, 0)),
        ("company", &|| {
            close_company_windows(CompanyID::from_base(3));
        }),
        ("vital", &hide_vital_windows),
        ("not vital", &close_all_non_vital_windows),
        ("construction", &close_construction_windows),
        ("children", &|| w.close_child_windows(cls)),
        ("a child", &|| w.close_child_window_by_id(cls, NUMBER)),
        ("placing an object", &reset_object_to_place),
        ("focus", &|| set_focused_window(None)),
        ("a window of C++", &small_map_center_on_current_pos),
        ("a new window", &|| {
            ListWindow::open(Vec::new());
        }),
    ];
    for (name, call) in entering {
        assert_ne!(failures(call), 0, "{name}");
    }

    let harmless: [(&str, &dyn Fn()); 4] = [
        ("dirty", &|| w.set_dirty()),
        ("dirty by class", &|| set_window_dirty(cls, NUMBER)),
        ("find", &|| {
            assert!(find_window_by_id(cls, NUMBER).is_none());
        }),
        ("the window's own data", &|| {
            assert!(w.with_state(|_: &ListWindow| ()).is_some());
        }),
    ];
    for (name, call) in harmless {
        assert_eq!(failures(call), 0, "{name}");
    }

    let before = failure_count();
    let state = |_| {
        ListWindow::open(Vec::new());
        OtherWindow
    };
    new_window(&DESC, state, |_, _| {});
    assert_ne!(failure_count(), before);
}

/// Closing a window leaves its data, which its callback may still use. The data ends once, when the
/// closed windows are deleted, and before the window does.
#[test]
fn the_data_of_a_closed_window_lasts_until_it_is_deleted() {
    isolate_test!(isolate_test_record);
    let w = ListWindow::open(vec![1]);
    w.close(0);
    w.close(0);
    assert!(w.closed());
    w.on_click(CLICK, RIGHT, 1);
    let listed = w.with_state(|this: &ListWindow| this.list.with(Vec::len));
    assert_eq!(listed, Some(2));
    assert!(ENDED.with_borrow(Vec::is_empty));

    delete_closed_windows();
    assert_eq!(ENDED.take(), ["data", "window"]);
    delete_closed_windows();
    assert!(ENDED.with_borrow(Vec::is_empty));
    assert_eq!(failure_count(), 0);
}

/// A window that counts the periods of its timer.
struct TimerWindow {
    periods: Cell<u32>,
    _count_interval: IntervalTimer<Self>,
}
impl WindowHandler for TimerWindow {}

/// A timer runs from before the constructor's body until the window is deleted, also while the
/// window is closed.
#[test]
#[expect(unsafe_code, reason = "binds a table that lives for the process")]
fn a_timer_ends_with_the_data_of_its_window() {
    isolate_test!(isolate_test_record);
    // SAFETY: It is a static.
    unsafe { openttd_rust_rust_window_bind(&raw const SERVICES) };
    let state = |w| TimerWindow {
        periods: Cell::new(0),
        _count_interval: IntervalTimer::new(w, 2, |this: &TimerWindow, _, count| {
            this.periods.set(this.periods.get() + count);
        }),
    };
    let periods = |w: WindowRef| w.with_state(|this: &TimerWindow| this.periods.get());
    let w = new_window(&DESC, state, |this, _| {
        elapsed(2);
        assert_eq!(this.periods.get(), 1);
    });
    elapsed(4);
    assert_eq!(periods(w), Some(3));
    w.close(0);
    elapsed(2);
    assert_eq!(periods(w), Some(4));

    delete_closed_windows();
    assert_eq!(periods(w), None);
    // A timer that was left over would look for the data, and find none.
    elapsed(2);
    assert_eq!(failure_count(), 0);
}

/// A window that counts the years of its calendar timer.
struct CalendarWindow {
    years: Cell<u32>,
    _yearly_interval: WindowCalendarTimer<Self>,
}
impl WindowHandler for CalendarWindow {}

/// A calendar timer of a window fires at the start of a year and at no other day, and is out of the
/// clock's set once the window is freed.
#[test]
#[expect(unsafe_code, reason = "binds a table that lives for the process")]
fn a_calendar_timer_ends_with_the_data_of_its_window() {
    isolate_test!(isolate_test_record);
    // SAFETY: It is a static.
    unsafe { openttd_rust_rust_window_bind(&raw const SERVICES) };
    set_game_mode(GameMode::GM_NORMAL);
    settings_game()
        .economy
        .minutes_per_calendar_year
        .set(CalendarTime::DEF_MINUTES_PER_YEAR.try_into().unwrap());
    // The last tick of a day of a year.
    let end_day = |year, month, day| {
        let date = convert_ymd_to_date(CalendarYear::from_base(year), month, day);
        set_date(date, u16::try_from(DAY_TICKS - 1).unwrap());
        assert!(timer_game_calendar::elapsed(1, std::ptr::null_mut()));
    };
    let state = |w| CalendarWindow {
        years: Cell::new(0),
        _yearly_interval: WindowCalendarTimer::new(
            w,
            TPeriod {
                trigger: Trigger::YEAR,
                priority: Priority::NONE,
            },
            |this: &CalendarWindow, _| this.years.set(this.years.get() + 1),
        ),
    };
    let years = |w: WindowRef| w.with_state(|this: &CalendarWindow| this.years.get());
    let w = new_window(&DESC, state, |_, _| ());
    end_day(1990, 11, 30);
    assert_eq!(years(w), Some(0));
    end_day(1990, 11, 31);
    assert_eq!(years(w), Some(1));

    w.close(0);
    delete_closed_windows();
    // A timer that was left over would look for the data, and find none.
    end_day(1991, 11, 31);
    assert_eq!(calendar_periods().len(), 0);
    assert_eq!(failure_count(), 0);
}
