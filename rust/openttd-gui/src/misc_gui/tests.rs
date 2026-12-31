/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What no scenario shows: when a question calls its callback, and the credits, whose window shows the
//! revision of the build. Expected values are worked out from the original's `misc_gui.cpp`. Each test
//! has a process of its own.

use super::{CREDITS, QueryWindow, scrolled_credits, show_query, visible_credits};
use openttd_kernels::gfx_type::{Colours, WindowKeyCodes};
use openttd_kernels::gui_api::{
    NWidgetPart, Point, QueryCallback, QueryCallbackProc, Rect, RustWindowDesc, WidgetType,
    WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber, WindowPosition, WindowRef,
    find_window_by_id, install_empty_strings, install_missing_sprite, install_windows, new_window,
};
use openttd_kernels::strings_type::EncodedString;
use openttd_kernels::widget::part_functions::{end_container, nwidget, set_minimal_size};
use openttd_kernels::widgets::WID_Q_YES;
use std::sync::Mutex;

/// The answers, each with whether the question was open.
static ANSWERS: Mutex<Vec<(bool, bool)>> = Mutex::new(Vec::new());

fn question() -> Option<WindowRef> {
    let class = WindowClass::WC_CONFIRM_POPUP_QUERY;
    find_window_by_id(class, WindowNumber::from_base(0))
}

fn note(confirmed: bool) {
    ANSWERS
        .lock()
        .unwrap()
        .push((confirmed, question().is_some()));
}

/// Notes its answers.
static NOTES: QueryCallback = QueryCallback(|_, confirmed| note(confirmed));
/// Notes its answers, and closes all windows when it is confirmed, as a new game does.
static CLOSES: QueryCallback = QueryCallback(|_, confirmed| {
    note(confirmed);
    if confirmed && let Some(question) = question() {
        question.close(0);
    }
});

const PARTS: &[NWidgetPart] = &[
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
    set_minimal_size(100, 12),
    end_container(),
];
static PARENT_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_TOWN_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    PARTS,
);
struct Parent;
impl WindowHandler for Parent {
    fn on_initial_position(&self, _: WindowRef, _: i16, _: i16, _: WindowNumber) -> Point {
        Point { x: 0, y: 0 }
    }
}

/// Ask with a callback, answer, and return the calls. The question is closed afterwards.
fn answers(
    callback: &'static QueryCallback,
    answer: fn(&QueryWindow, WindowRef),
) -> Vec<(bool, bool)> {
    install_windows(640, 480);
    install_empty_strings();
    install_missing_sprite();
    let parent = new_window(
        &PARENT_DESC,
        |_| Parent,
        |_, w| w.init_nested(WindowNumber::from_base(0)),
    );
    let text = EncodedString::from_native(b"text");
    let callback = Some(QueryCallbackProc::Rust(callback));
    show_query(text.clone(), text, Some(parent), callback, false);
    let w = question().expect("the question is open");
    w.with_state(|this: &QueryWindow| answer(this, w));
    assert_eq!(question(), None);
    std::mem::take(&mut ANSWERS.lock().unwrap())
}

fn press_return(this: &QueryWindow, w: WindowRef) {
    this.on_key_press(w, 0, WindowKeyCodes::WKC_RETURN.to_underlying());
}
fn click_yes(this: &QueryWindow, w: WindowRef) {
    this.on_click(w, Point { x: 0, y: 0 }, WID_Q_YES, 1);
}

/// Return answers while the question is open, and only then closes it.
#[test]
fn return_answers_before_the_question_closes() {
    assert_eq!(answers(&NOTES, press_return), [(true, true)]);
}

/// A callback that closes all windows gets a second answer from the key, as it is still set.
#[test]
fn return_answers_twice_if_the_callback_closes_the_question() {
    assert_eq!(
        answers(&CLOSES, press_return),
        [(true, true), (false, true)]
    );
}

/// A click closes the question first, without an answer.
#[test]
fn a_click_answers_after_the_question_has_closed() {
    assert_eq!(answers(&CLOSES, click_yes), [(true, false)]);
}

/// A line of the credits, with its place.
type Line = (i32, &'static str);

/// The first and the last line of the credits that are drawn, and how many.
fn seen(position: i32) -> Option<(Line, Line, usize)> {
    // 19 lines of 10 pixels.
    let r = Rect {
        left: 0,
        top: 50,
        right: 300,
        bottom: 239,
    };
    let lines: Vec<_> = visible_credits(position, 10, r).collect();
    Some((*lines.first()?, *lines.last()?, lines.len()))
}

/// The credits rise from below their widget, a line is drawn while it is well inside, and they start
/// again when the last has left.
#[test]
fn the_credits_rise_and_start_again() {
    let start = 50 + 190;
    let scroll = |position, count| scrolled_credits(position, count, 10, 50, start);
    assert_eq!(CREDITS.len(), 65);

    assert_eq!(seen(start), None);
    assert_eq!(seen(scroll(start, 11)), None);
    let first = (228, "Original design by Chris Sawyer");
    assert_eq!(seen(scroll(start, 12)), Some((first, first, 1)));
    // The first line is gone below 57, and the last drawn is above 229.
    let second = (66, "Original graphics by Simon Foster");
    let (from, to, count) = seen(scroll(start, 184)).expect("lines");
    assert_eq!((from, to.0, count), (second, 226, 17));

    // The last line, 64 lines below the first, is drawn until 57.
    let last = (57, "  Chris Sawyer - For an amazing game!");
    assert_eq!(seen(57 - 640), Some((last, last, 1)));
    assert_eq!(seen(56 - 640), None);
    assert_eq!(scroll(50 - 649, 1), 50 - 650);
    assert_eq!(scroll(50 - 650, 1), start);
}
