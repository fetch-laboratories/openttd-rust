/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What handlers may do to the list while it is walked, against the order of the original's
//! `std::list` with its null entries, and the steps of closing and freeing. Each test has a process
//! of its own.

use super::list::{
    bring_window_to_front, delete_closed_windows, windows_from_back, windows_from_front,
};
use super::{find_window_from_pt, focused_window, process_scheduled_events, set_focused_window};
use crate::geometry_type::Rect;
use crate::progress::set_modal_progress;
use crate::sprites::{PAL_NONE, SPR_CURSOR_MOUSE};
use crate::tilehighlight_type::HighLightStyle;
use crate::viewport::placing::{is_callback_window, set_object_to_place};
use crate::viewport::testing::{bind_window_openers, install_map};
use crate::window_func::testing::open_window;
use crate::window_func::{close_window_by_id, invalidate_window_classes_data};
use crate::window_gui::{
    NativeWindow, WindowHandlerTable, WindowRecord, WindowRef, openttd_rust_window_destroy,
    openttd_rust_window_query_string,
};
use crate::window_type::{WindowClass, WindowNumber};
use std::cell::{Cell, RefCell};

/// A callback of a window, as a test sees it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Close,
    Destroy,
    Focus,
    FocusLost(bool),
    Data(i32, bool),
    Resize,
}

#[cfg(test)] // `tools/test-kernel-state.py` reads this file without its parent.
thread_local! {
    /// The callbacks so far, each with the number of its window.
    static CALLS: RefCell<Vec<(i32, Call)>> = const { RefCell::new(Vec::new()) };
    /// What the window does in a callback, after it is recorded.
    static ACTION: Cell<fn(WindowRef, Call)> = const { Cell::new(|_, _| {}) };
}

/// The number of a window, by which these tests name it.
fn number(w: WindowRef) -> i32 {
    w.window_number().base()
}
fn callback(w: *mut WindowRecord, call: Call) -> WindowRef {
    let w = WindowRef::new(w);
    CALLS.with_borrow_mut(|calls| calls.push((number(w), call)));
    ACTION.get()(w, call);
    w
}
extern "C" fn close(w: *mut WindowRecord, _: i32) {
    callback(w, Call::Close).base_close();
}
/// The class's own destructor, then that of `Window`. The test leaks the memory.
#[expect(unsafe_code, reason = "ends the record of a window of these tests")]
extern "C" fn destroy(w: *mut WindowRecord) {
    callback(w, Call::Destroy);
    // SAFETY: Only the list frees a window, which nothing uses afterwards.
    unsafe { openttd_rust_window_destroy(w) };
}
extern "C" fn on_focus(w: *mut WindowRecord) {
    callback(w, Call::Focus);
}
extern "C" fn on_focus_lost(w: *mut WindowRecord, closing: u8) {
    callback(w, Call::FocusLost(closing != 0));
}
extern "C" fn on_invalidate_data(w: *mut WindowRecord, data: i32, gui_scope: u8) {
    callback(w, Call::Data(data, gui_scope != 0));
}
extern "C" fn on_resize(w: *mut WindowRecord) {
    callback(w, Call::Resize);
}
/// Any other callback ends the test: above all `OnPlaceObjectAbort`.
static CALLBACKS: WindowHandlerTable = WindowHandlerTable {
    close,
    destroy,
    on_focus,
    on_focus_lost,
    on_invalidate_data,
    on_resize,
    ..WindowHandlerTable::TEST_TABLE
};

const TOWN: WindowClass = WindowClass::WC_TOWN_VIEW;

/// Open a window over the whole screen, as the original does: in front of all, then in its place.
fn open(cls: WindowClass, number: i32) -> WindowRef {
    let place = Rect {
        left: 0,
        top: 0,
        right: 100,
        bottom: 100,
    };
    let w = open_window(
        cls,
        WindowNumber::from_base(number),
        place,
        None,
        &CALLBACKS,
    );
    bring_window_to_front(w, false);
    w
}
/// Open towns with these numbers.
fn open_towns<const N: usize>(numbers: [i32; N]) -> [WindowRef; N] {
    numbers.map(|number| open(TOWN, number))
}
/// The numbers of the open windows from back to front, which is also the way back.
fn order() -> Vec<i32> {
    let from_back: Vec<_> = windows_from_back().map(number).collect();
    let mut from_front: Vec<_> = windows_from_front().map(number).collect();
    from_front.reverse();
    assert_eq!(from_back, from_front);
    from_back
}
fn town(number: i32) -> WindowRef {
    let w = windows_from_back().find(|w| w.window_number().base() == number);
    w.expect("an open window")
}
/// The windows that a walk over the towns reaches, while they do something.
fn walk(action: fn(WindowRef, Call)) -> Vec<i32> {
    CALLS.take();
    ACTION.set(action);
    invalidate_window_classes_data(TOWN, 0, true);
    ACTION.set(|_, _| {});
    CALLS
        .take()
        .into_iter()
        .filter_map(|(number, call)| matches!(call, Call::Data(..)).then_some(number))
        .collect()
}

/// The edit boxes of a window, in words.
#[expect(unsafe_code, reason = "reads a member of a window of these tests")]
fn edit_boxes(w: WindowRef) -> String {
    // SAFETY: The window is alive, and nothing changes it meanwhile.
    unsafe { format!("{:?}", (*w.as_ptr()).querystrings) }
}

/// A window goes in front of those with its priority or a lower one, whether it is new or raised,
/// and a closed one between them changes nothing. The topmost one is found under a point, but for
/// a modal progress.
#[test]
fn windows_stand_by_their_priority() {
    open(WindowClass::WC_MAIN_WINDOW, 0);
    let toolbar = open(WindowClass::WC_MAIN_TOOLBAR, 1);
    let [two, three] = open_towns([2, 3]);
    let tip = open(WindowClass::WC_TOOLTIPS, 4);
    let five = open(TOWN, 5);
    assert_eq!(order(), [0, 2, 3, 5, 1, 4]);

    bring_window_to_front(two, true);
    assert_eq!(order(), [0, 3, 5, 2, 1, 4]);
    five.close(0);
    assert_eq!(order(), [0, 3, 2, 1, 4]);
    bring_window_to_front(three, true);
    assert_eq!(order(), [0, 2, 3, 1, 4]);
    bring_window_to_front(town(0), true);
    assert_eq!(order(), [0, 2, 3, 1, 4]);

    toolbar.close(0);
    bring_window_to_front(two, true);
    assert_eq!(order(), [0, 3, 2, 4]);
    delete_closed_windows();
    assert_eq!(order(), [0, 3, 2, 4]);

    let found = || find_window_from_pt(99, 0).map(number);
    assert_eq!(found(), Some(4));
    tip.close(0);
    assert_eq!(found(), Some(2));
    set_modal_progress(true);
    assert_eq!(found(), Some(0));
    assert_eq!(find_window_from_pt(100, 0), None);
}

/// A handler closes its own window, the next one, or the one before: the walk goes on behind the
/// closed window and misses only what is closed ahead.
#[test]
fn a_walk_passes_windows_that_close() {
    open_towns([1, 2, 3, 4, 5]);
    let reached = walk(|w, call| {
        if let Call::Data(..) = call {
            match number(w) {
                2 => w.close(0),
                3 => {
                    town(4).close(0);
                    town(1).close(0);
                }
                _ => {}
            }
        }
    });
    assert_eq!(reached, [1, 2, 3, 5]);
    assert_eq!(order(), [3, 5]);
}

/// A walk meets a window that is opened or raised to a place ahead of it, and goes on from the
/// new place of its own window when that is raised.
#[test]
fn a_walk_follows_windows_that_move() {
    open_towns([1, 2, 3, 4]);
    let reached = walk(|w, call| {
        if (number(w), call) == (2, Call::Data(0, true)) {
            open(TOWN, 5);
        }
    });
    assert_eq!(reached, [1, 2, 3, 4, 5]);

    // The first window comes again at the front.
    let reached = walk(|w, _| {
        if number(w) == 2 {
            bring_window_to_front(town(1), true);
        }
    });
    assert_eq!(reached, [1, 2, 3, 4, 5, 1]);
    assert_eq!(order(), [2, 3, 4, 5, 1]);

    // The windows between are left out.
    let reached = walk(|w, _| {
        if number(w) == 3 {
            bring_window_to_front(w, true);
        }
    });
    assert_eq!(reached, [2, 3]);
    assert_eq!(order(), [2, 4, 5, 1, 3]);
}

/// The scheduled news of a frame: resizes until none is left, then the invalidations that waited
/// at the start, window by window. One that a handler adds is dropped, and one that closes the
/// window does not keep the others from it.
#[test]
fn scheduled_news_is_told_once() {
    let [first, second] = open_towns([1, 2]);
    for w in [first, second] {
        w.set_scheduled_resize(true);
        w.invalidate_data(5, false);
        w.invalidate_data(6, false);
    }
    CALLS.take();
    ACTION.set(|w, call| match (number(w), call) {
        // The second resize of the first window comes from the first one.
        (1, Call::Resize) => {
            let resizes = CALLS.with_borrow(|calls| calls.len());
            w.set_scheduled_resize(resizes == 1);
        }
        (1, Call::Data(5, true)) => w.invalidate_data(7, false),
        (2, Call::Data(5, true)) => w.close(0),
        _ => {}
    });
    process_scheduled_events();
    assert_eq!(
        CALLS.take(),
        [
            (1, Call::Resize),
            (1, Call::Resize),
            (1, Call::Data(5, true)),
            (1, Call::Data(7, false)),
            (1, Call::Data(6, true)),
            (2, Call::Resize),
            (2, Call::Data(5, true)),
            (2, Call::Close),
            (2, Call::Data(6, true)),
        ]
    );
    process_scheduled_events();
    assert_eq!(CALLS.take(), []);
}

/// Windows are freed in the order of closing, not of the list. One that a destructor closes, as an
/// industry closes its graph, is freed in the same pass, and each is freed once.
#[test]
fn closed_windows_are_freed_in_order() {
    let [one, _, three] = open_towns([1, 2, 3]);
    three.close(0);
    one.close(0);
    // Closing twice does nothing.
    three.close(0);
    CALLS.take();
    ACTION.set(|w, call| {
        if (number(w), call) == (3, Call::Destroy) {
            close_window_by_id(TOWN, WindowNumber::from_base(2), false, 0);
        }
    });
    delete_closed_windows();
    assert_eq!(
        CALLS.take(),
        [
            (3, Call::Destroy),
            (2, Call::Close),
            (1, Call::Destroy),
            (2, Call::Destroy),
        ]
    );
    assert_eq!(order(), []);
    delete_closed_windows();
    assert_eq!(CALLS.take(), []);
}

/// The steps of closing: no walk finds the window any more, so the reset of its tool does not call
/// it; its edit boxes are gone when it loses the focus; its children close after that, and are
/// freed before it.
#[test]
#[expect(unsafe_code, reason = "gives a window its parent and an edit box")]
fn a_window_closes_step_by_step() {
    install_map(|_| 0);
    bind_window_openers();
    let [parent, child, _, grandchild] = open_towns([1, 2, 3, 4]);
    let other_child = open(WindowClass::WC_BUILD_TOOLBAR, 5);
    for (w, of) in [
        (child, parent),
        (other_child, parent),
        (grandchild, other_child),
    ] {
        // SAFETY: The window is open.
        unsafe { (*w.as_ptr()).parent = NativeWindow::from_window(Some(of)) };
    }
    // SAFETY: As above.
    unsafe { openttd_rust_window_query_string(&raw mut (*parent.as_ptr()).querystrings, 7) };
    set_object_to_place(
        SPR_CURSOR_MOUSE,
        PAL_NONE,
        HighLightStyle::HT_POINT,
        TOWN,
        parent.window_number(),
    );
    assert!(edit_boxes(parent).contains("first"));
    set_focused_window(Some(parent));
    CALLS.take();

    ACTION.set(|w, call| {
        if (number(w), call) == (1, Call::FocusLost(true)) {
            assert!(w.closed());
            assert_eq!(order(), [2, 3, 4, 5]);
            assert!(!is_callback_window(TOWN, w.window_number()));
            assert!(!edit_boxes(w).contains("first"));
            assert_eq!(focused_window(), Some(w));
        }
        if (number(w), call) == (2, Call::Close) {
            assert_eq!(focused_window(), None);
        }
    });
    parent.close(0);
    let close = |number| (number, Call::Close);
    assert_eq!(
        CALLS.take(),
        [
            close(1),
            (1, Call::FocusLost(true)),
            close(2),
            close(5),
            close(4)
        ]
    );
    assert_eq!(order(), [3]);
    delete_closed_windows();
    let freed: Vec<_> = CALLS.take().into_iter().map(|(number, _)| number).collect();
    assert_eq!(freed, [2, 4, 5, 1]);
}

/// The window that loses the focus may give it to a third, which alone is told that it has it.
#[test]
fn the_focus_goes_where_the_loser_sends_it() {
    let [one, two, three] = open_towns([1, 2, 3]);
    set_focused_window(Some(one));
    CALLS.take();
    ACTION.set(|w, call| {
        if (number(w), call) == (1, Call::FocusLost(false)) {
            assert_eq!(focused_window().map(number), Some(2));
            set_focused_window(Some(town(3)));
        }
    });
    set_focused_window(Some(two));
    assert_eq!(
        CALLS.take(),
        [
            (1, Call::FocusLost(false)),
            (2, Call::FocusLost(false)),
            (3, Call::Focus),
            (3, Call::Focus),
        ]
    );
    assert_eq!(focused_window(), Some(three));

    // A tooltip does not get it.
    let tip = open(WindowClass::WC_TOOLTIPS, 4);
    set_focused_window(Some(tip));
    assert_eq!(focused_window(), Some(three));
}
