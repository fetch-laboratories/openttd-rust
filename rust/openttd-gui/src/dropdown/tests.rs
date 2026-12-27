/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! What no scenario shows of the window: when it frees the items of a C++ list, and what a click on
//! a part of an item does. Each test has a process of its own.

use super::{openttd_rust_replace_drop_down_list, openttd_rust_show_drop_down_list_at};
use openttd_kernels::gfx_type::{Colours, DrawPixelInfo};
use openttd_kernels::gui_api::{
    DropDownItemServices, DropDownListItemRecord, DropDownOptions, NWidgetPart, NativeItems, Point,
    Rect, RustWindowDesc, WidgetID, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler,
    WindowNumber, WindowPosition, WindowRef, cursor, delete_closed_windows, install_windows,
    new_window, openttd_rust_drop_down_item_bind, set_left_button_clicked, with_cur_dpi,
};
use openttd_kernels::widget::part_functions::{end_container, nwidget_id, set_minimal_size};
use openttd_kernels::zoom_type::ZoomLevel;
use std::ptr::null_mut;
use std::sync::Mutex;

/// What happened, in order.
static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn log(event: String) {
    LOG.lock().unwrap().push(event);
}

const NOTHING: [&str; 0] = [];

fn take_log() -> Vec<String> {
    std::mem::take(&mut LOG.lock().unwrap())
}

/// `result` of an item.
#[expect(unsafe_code, reason = "reads an item of the test")]
fn result(item: *const DropDownListItemRecord) -> i32 {
    // SAFETY: The test leaks its items.
    unsafe { (*item).result }
}

extern "C" fn delete_item(item: *mut DropDownListItemRecord) {
    log(format!("delete {}", result(item)));
}
extern "C" fn draw(
    item: *const DropDownListItemRecord,
    _: *const Rect,
    _: *const Rect,
    sel: bool,
    click_result: i32,
    _: Colours,
) {
    log(format!("draw {} {sel} {click_result}", result(item)));
}
extern "C" fn size(_: *const DropDownListItemRecord) -> u32 {
    10
}
extern "C" fn on_click(item: *const DropDownListItemRecord, _: *const Rect, pt: Point) -> i32 {
    // The left half of an item is a button.
    if pt.x < 50 { result(item) + 100 } else { -1 }
}
extern "C" fn selectable(_: *const DropDownListItemRecord) -> u8 {
    1
}
static ITEMS: DropDownItemServices = DropDownItemServices {
    delete_item,
    draw,
    height: size,
    on_click,
    selectable,
    width: size,
};

/// The items of a C++ list, with these results.
fn items(results: &[i32]) -> NativeItems {
    let link = |next, &result: &i32| {
        std::ptr::from_mut(Box::leak(Box::new(DropDownListItemRecord {
            next,
            result,
            masked: false,
            shaded: false,
        })))
    };
    NativeItems {
        first: results.iter().rfold(null_mut(), link),
        count: results.len(),
    }
}

const BUTTON: WidgetID = 0;
const PARTS: &[NWidgetPart] = &[
    nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_GREY, BUTTON),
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

/// A window with a button, at the top left of the screen.
struct Parent;
impl WindowHandler for Parent {
    fn on_initial_position(&self, _: WindowRef, _: i16, _: i16, _: WindowNumber) -> Point {
        Point { x: 0, y: 0 }
    }
    fn on_dropdown_select(&self, _: WindowRef, widget: WidgetID, index: i32, click_result: i32) {
        log(format!("select {widget} {index} {click_result}"));
    }
}

#[expect(unsafe_code, reason = "binds a table that lives for the process")]
fn open_parent() -> WindowRef {
    install_windows(320, 200);
    // SAFETY: It is a static.
    unsafe { openttd_rust_drop_down_item_bind(&raw const ITEMS) };
    new_window(
        &PARENT_DESC,
        |_| Parent,
        |_, w| w.init_nested(WindowNumber::from_base(0)),
    )
}

/// `ShowDropDownListAt` under the button of the parent, as C++ calls it.
#[expect(unsafe_code, reason = "hands over leaked items")]
fn show(parent: WindowRef, results: &[i32]) {
    let rect = Rect {
        left: 0,
        top: 0,
        right: 99,
        bottom: 11,
    };
    let native = items(results);
    // SAFETY: The parent is open, and the items are leaked.
    unsafe {
        openttd_rust_show_drop_down_list_at(
            parent.as_ptr(),
            &raw const native,
            results[0],
            BUTTON,
            &raw const rect,
            Colours::COLOUR_GREY,
            DropDownOptions::EMPTY,
        );
    }
}

/// `ReplaceDropDownList`, as C++ calls it.
#[expect(unsafe_code, reason = "hands over leaked items")]
fn replace(parent: WindowRef, results: &[i32]) {
    let native = items(results);
    // SAFETY: The parent is open, and the items are leaked.
    unsafe {
        openttd_rust_replace_drop_down_list(parent.as_ptr(), &raw const native, std::ptr::null());
    }
}

/// The items end when another list replaces theirs, when their window is freed, which is after it
/// closed, and at once when no list is open that they could replace.
#[test]
fn the_items_of_a_list_end_once_with_their_owner() {
    let parent = open_parent();
    show(parent, &[1, 2]);
    assert_eq!(take_log(), NOTHING);

    replace(parent, &[3, 4, 5]);
    assert_eq!(take_log(), ["delete 1", "delete 2"]);

    let list = parent.find_child_window(WindowClass::WC_DROPDOWN_MENU);
    list.expect("the list is open").close(0);
    assert_eq!(take_log(), NOTHING);
    // The closed list takes no other items.
    replace(parent, &[6]);
    assert_eq!(take_log(), ["delete 6"]);

    delete_closed_windows();
    assert_eq!(take_log(), ["delete 3", "delete 4", "delete 5"]);
    delete_closed_windows();
    assert_eq!(take_log(), NOTHING);
}

/// What a click on the list of 1 and 2 draws and selects, by where the mouse is.
fn click(parent: WindowRef, x: i32) -> Vec<String> {
    show(parent, &[1, 2]);
    let list = parent.find_child_window(WindowClass::WC_DROPDOWN_MENU);
    let list = list.expect("the list is open");
    // On the second item.
    let pt = Point { x, y: 12 + 15 };
    cursor().pos.set(pt);
    set_left_button_clicked(false);
    list.on_click(pt, super::WID_DM_ITEMS, 1);
    let dpi = DrawPixelInfo {
        dst_ptr: null_mut(),
        left: 0,
        top: 0,
        width: 100,
        height: 32,
        pitch: 100,
        zoom: ZoomLevel::Normal,
    };
    let area = Rect {
        left: 0,
        top: 0,
        right: 99,
        bottom: 19,
    };
    with_cur_dpi(dpi, || list.draw_widget(area, super::WID_DM_ITEMS));
    for _ in 0..4 {
        list.on_mouse_loop();
    }
    delete_closed_windows();
    take_log()
}

/// A click on a part of an item gives the parent the click result of that part, and the item is not
/// highlighted; one on the item as a whole gives -1 and highlights it.
#[test]
fn a_click_on_a_part_of_an_item_reaches_the_parent() {
    let parent = open_parent();
    let part = [
        "draw 1 false -1",
        "draw 2 false -1",
        "select 0 2 102",
        "delete 1",
        "delete 2",
    ];
    assert_eq!(click(parent, 20), part);
    let whole = [
        "draw 1 false -1",
        "draw 2 true -1",
        "select 0 2 -1",
        "delete 1",
        "delete 2",
    ];
    assert_eq!(click(parent, 70), whole);
}
