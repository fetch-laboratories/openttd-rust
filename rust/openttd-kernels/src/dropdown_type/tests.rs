/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Items of C++ behind their table. Each test has a process of its own.

use super::*;
use std::sync::Mutex;

/// The calls so far, each with the result of its item.
static CALLS: Mutex<Vec<(&str, i32)>> = Mutex::new(Vec::new());

/// Note a call, and give the result of the item.
#[expect(unsafe_code, reason = "reads an item of the test")]
fn note(call: &'static str, item: *const DropDownListItemRecord) -> i32 {
    // SAFETY: The test leaks its items.
    let result = unsafe { (*item).result };
    CALLS.lock().unwrap().push((call, result));
    result
}

extern "C" fn delete_item(item: *mut DropDownListItemRecord) {
    note("delete", item);
}
extern "C" fn height(item: *const DropDownListItemRecord) -> u32 {
    note("height", item).unsigned_abs() * 10
}
extern "C" fn selectable(item: *const DropDownListItemRecord) -> u8 {
    (note("selectable", item) == 2).into()
}
extern "C" fn width(item: *const DropDownListItemRecord) -> u32 {
    100 - note("width", item).unsigned_abs()
}

static TABLE: Services = Services {
    delete_item,
    height,
    selectable,
    width,
    ..Services::TEST_TABLE
};

/// A list has the items of C++ in the order of their links, gets their answers through the table,
/// beside those of an item of Rust, and frees each of them once when it ends.
#[test]
#[expect(unsafe_code, reason = "hands over leaked items")]
fn a_list_asks_its_native_items_and_frees_each_once() {
    SERVICES.exchange(&raw const TABLE);
    let item = |next: *mut DropDownListItemRecord, result| {
        std::ptr::from_mut(Box::leak(Box::new(DropDownListItemRecord {
            next,
            result,
            masked: result == 1,
            shaded: false,
        })))
    };
    let native = NativeItems {
        first: item(item(std::ptr::null_mut(), 2), 1),
        count: 2,
    };
    // SAFETY: The items are leaked, and the table frees none.
    let mut list = unsafe { DropDownList::from_native(&native) };
    list.push(DropDownListItemBase::new(3, false, false));

    let answers: Vec<_> = list
        .iter()
        .map(|item| (item.result(), item.masked(), item.selectable()))
        .collect();
    let expected = [(1, true, false), (2, false, true), (3, false, true)];
    assert_eq!(answers, expected);
    // The padding of the text is not set up, so it is 0.
    let dimension = Dimension {
        width: 99,
        height: 30,
    };
    assert_eq!(list.get_dimension(), dimension);

    CALLS.lock().unwrap().clear();
    drop(list);
    assert_eq!(*CALLS.lock().unwrap(), [("delete", 1), ("delete", 2)]);
}
