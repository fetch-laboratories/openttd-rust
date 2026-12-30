/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What no scenario shows of errors: critical ones, of which a game shows one at most, the order in
//! `Close`, and the colours in the console. Expected values are worked out from the original's
//! `error_gui.cpp`. Each test has a process of its own.

use super::{
    ErrmsgWindow, clear_error_messages, error_window, schedule_error_message, show_error_message,
    show_first_error, unshow_critical_error, with_error_list,
};
use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{Colours, TextColour};
use openttd_kernels::gui_api::{
    CC_ERROR, CC_WARNING, ErrorMessageData, Point, RustWindowDesc, RustWindows, SHARED,
    WarningLevel, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, bind_test_services, forget_red_error_square, install,
    install_console, install_empty_strings, install_missing_sprite, install_windows, new_window,
    settings_client, windows_from_back,
};
use openttd_kernels::strings_type::EncodedString;
use openttd_kernels::widget::part_functions::{end_container, nwidget, set_minimal_size};
use std::sync::Mutex;

fn message(text: &str, is_critical: bool) -> ErrorMessageData {
    ErrorMessageData {
        is_critical,
        summary_msg: EncodedString::from_native(text.as_bytes()),
        detailed_msg: EncodedString::default(),
        extra_msg: EncodedString::default(),
        position: Point { x: 0, y: 0 },
        company: CompanyID::Invalid,
    }
}

/// What was printed to the console.
static PRINTED: Mutex<Vec<(TextColour, Vec<u8>)>> = Mutex::new(Vec::new());

fn set_up() {
    install_windows(640, 480);
    install_console();
    install(Box::leak(Box::new(RustWindows {
        iconsole_gui_print: |colour, line| PRINTED.lock().unwrap().push((colour, line.to_vec())),
        ..crate::WINDOWS
    })));
    bind_test_services(&SHARED, true);
    // There is no map whose tile a square could be on.
    forget_red_error_square();
    install_empty_strings();
    install_missing_sprite();
    settings_client().gui.errmsg_duration.set(5);
}

/// The message that is shown.
fn shown() -> Option<EncodedString> {
    error_window()?.with_state(|this: &ErrmsgWindow| this.data.summary_msg.clone())
}
fn text(text: &str) -> EncodedString {
    EncodedString::from_native(text.as_bytes())
}
fn queued() -> Vec<EncodedString> {
    with_error_list(|list| list.iter().map(|data| data.summary_msg.clone()).collect())
}

/// Behind a critical error another critical one waits, and any other is dropped. Taking the critical
/// one away puts it back before the one that waits, and shows none.
#[test]
fn critical_errors_wait_for_each_other() {
    set_up();
    schedule_error_message(message("first", true));
    show_first_error();
    assert_eq!((shown(), queued()), (Some(text("first")), vec![]));
    show_error_message(WarningLevel::WL_CRITICAL, message("second", true));
    show_error_message(WarningLevel::WL_INFO, message("dropped", false));
    let second = text("second");
    assert_eq!(
        (shown(), queued()),
        (Some(text("first")), vec![second.clone()])
    );

    unshow_critical_error();
    let first = text("first");
    assert_eq!((shown(), queued()), (None, vec![first, second]));

    show_first_error();
    assert_eq!(shown(), Some(text("first")));
    error_window().expect("the first error").close(0);
    assert_eq!((shown(), queued()), (Some(text("second")), vec![]));
    clear_error_messages();
    assert_eq!((shown(), queued()), (None, vec![]));
}

/// The messages of the windows that are open.
fn open_messages() -> Vec<EncodedString> {
    windows_from_back()
        .filter_map(|w| w.with_state(|this: &ErrmsgWindow| this.data.summary_msg.clone()))
        .collect()
}

/// A child of an error window, which that one closes in the original's `Window::Close`.
struct Child;
/// The messages when the child was closed.
static AT_CLOSE: Mutex<Vec<EncodedString>> = Mutex::new(Vec::new());
impl WindowHandler for Child {
    fn close(&self, w: WindowRef, _: i32) {
        *AT_CLOSE.lock().unwrap() = open_messages();
        w.base_close();
    }
    fn on_initial_position(&self, _: WindowRef, _: i16, _: i16, _: WindowNumber) -> Point {
        Point { x: 0, y: 0 }
    }
}
static CHILD_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_TOWN_VIEW,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    &[
        nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_GREY),
        set_minimal_size(100, 12),
        end_container(),
    ],
);

/// `Close` shows the next message before the window itself closes, and its children with it.
#[test]
fn the_next_error_opens_before_the_window_closes() {
    set_up();
    schedule_error_message(message("first", false));
    schedule_error_message(message("second", false));
    show_first_error();
    let first = error_window().expect("the first error");
    new_window(
        &CHILD_DESC,
        |_| Child,
        |_, w| {
            w.set_parent(Some(first));
            w.init_nested(WindowNumber::from_base(0));
        },
    );
    first.close(0);
    let second = text("second");
    assert!(AT_CLOSE.lock().unwrap().contains(&second));
    assert_eq!(open_messages(), [second]);
}

/// A warning has the colour of one in the console, any worse message that of an error, and a mere
/// information is not printed.
#[test]
fn the_console_tells_warnings_from_errors() {
    set_up();
    for wl in [
        WarningLevel::WL_INFO,
        WarningLevel::WL_WARNING,
        WarningLevel::WL_ERROR,
        WarningLevel::WL_CRITICAL,
    ] {
        show_error_message(wl, message("message", wl == WarningLevel::WL_CRITICAL));
    }
    let colours: Vec<_> = PRINTED.lock().unwrap().iter().map(|line| line.0).collect();
    assert_eq!(colours, [CC_WARNING, CC_ERROR, CC_ERROR]);
}
