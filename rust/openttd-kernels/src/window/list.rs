/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The list of windows, sorted from the back to the front of the screen, and what closing and
//! freeing do with it.
//!
//! The list is a chain through the records. A closed window keeps its place in it until it is
//! freed, but no walk finds it. A walk holds a window and reads its link only when it goes on, so
//! a handler that it calls may close any window, its own too, open one, or raise one: the walk
//! meets those that stand ahead of it at that moment. Each link is one load, and no reference to a
//! record or to the closed windows spans a handler. The safety contract is that of
//! `window_gui.rs`.

use crate::game_state::GameState;
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services_assert::native_assert;
use crate::window_gui::{WindowRecord, WindowRef};
use crate::window_type::WindowClass;

crate::abi::shared_records! {
    fn abi_record;
    /// The ends of the list of windows, whose links are in the windows.
    #[derive(Debug)]
    "OpenTTDWindowList" ["window_list"] => pub struct WindowList {
        /// The window behind all others, or null when there is none.
        pub back: *mut WindowRecord => "OpenTTDWindow *",
        /// The window in front of all others, or null when there is none.
        pub front: *mut WindowRecord => "OpenTTDWindow *",
    }
}

/// `_z_windows`: list of windows opened at the screen sorted from the back to the front. The C++
/// iterators read it.
#[expect(unsafe_code, reason = "exports the storage to the C++ iterators")]
#[unsafe(export_name = "_window_list")]
static WINDOW_LIST: GameState<WindowList> = GameState::new(WindowList {
    back: std::ptr::null_mut(),
    front: std::ptr::null_mut(),
});

/// `Window::closed_windows`: list of closed windows to delete.
static CLOSED_WINDOWS: GameState<Vec<WindowRef>> = GameState::new(Vec::new());

/// Whether there is no window, not even a closed one.
#[expect(unsafe_code, reason = "a field-sized load of the module's static")]
pub(super) fn is_empty() -> bool {
    read_field!(WINDOW_LIST.get(), back).is_null()
}

impl WindowRef {
    record_accessors! {
        self => self.as_ptr();
        /// Whether the window is closed.
        both closed, set_closed: bool;
        @private both z_next, set_z_next: *mut WindowRecord;
        @private both z_previous, set_z_previous: *mut WindowRecord;
    }
}

/// The address of a window, or null for none.
fn address(w: Option<WindowRef>) -> *mut WindowRecord {
    w.map_or(std::ptr::null_mut(), WindowRef::as_ptr)
}

/// The window in front of another in `Window::IterateFromBack()`, or the last one for none.
#[expect(unsafe_code, reason = "a field-sized load of this module's static")]
pub(crate) fn window_in_front_of(w: Option<WindowRef>) -> Option<WindowRef> {
    let mut next = w.map_or_else(|| read_field!(WINDOW_LIST.get(), back), WindowRef::z_next);
    loop {
        let w = WindowRef::from_ptr(next)?;
        if !w.closed() {
            return Some(w);
        }
        next = w.z_next();
    }
}

/// The window behind another in `Window::IterateFromFront()`, or the foremost one for none.
#[expect(unsafe_code, reason = "a field-sized load of this module's static")]
fn window_behind(w: Option<WindowRef>) -> Option<WindowRef> {
    let mut next = w.map_or_else(
        || read_field!(WINDOW_LIST.get(), front),
        WindowRef::z_previous,
    );
    loop {
        let w = WindowRef::from_ptr(next)?;
        if !w.closed() {
            return Some(w);
        }
        next = w.z_previous();
    }
}

/// `Window::Iterate()`: all windows from the back to the front. The next one is looked up after
/// the loop is done with one, as by the original's iterator.
pub(crate) fn windows_from_back() -> impl Iterator<Item = WindowRef> {
    let mut previous = None;
    std::iter::from_fn(move || {
        previous = window_in_front_of(previous);
        previous
    })
}

/// `Window::IterateFromFront()`: all windows from the front to the back.
pub(crate) fn windows_from_front() -> impl Iterator<Item = WindowRef> {
    let mut previous = None;
    std::iter::from_fn(move || {
        previous = window_behind(previous);
        previous
    })
}

/// Put a window that is not in the list behind another, or in front of all others for none.
#[expect(unsafe_code, reason = "field-sized accesses to this module's static")]
fn insert_behind(w: WindowRef, next: Option<WindowRef>) {
    let previous = next.map_or_else(
        || read_field!(WINDOW_LIST.get(), front),
        WindowRef::z_previous,
    );
    w.set_z_previous(previous);
    w.set_z_next(address(next));
    if let Some(previous) = WindowRef::from_ptr(previous) {
        previous.set_z_next(w.as_ptr());
    } else {
        write_field!(WINDOW_LIST.get(), back, w.as_ptr());
    }
    if let Some(next) = next {
        next.set_z_previous(w.as_ptr());
    } else {
        write_field!(WINDOW_LIST.get(), front, w.as_ptr());
    }
}

/// Put a new window in front of all others.
pub(crate) fn push_front(w: WindowRef) {
    insert_behind(w, None);
}

/// Take a window out of the list.
#[expect(unsafe_code, reason = "field-sized stores to this module's static")]
pub(crate) fn remove(w: WindowRef) {
    let (previous, next) = (w.z_previous(), w.z_next());
    if let Some(previous) = WindowRef::from_ptr(previous) {
        previous.set_z_next(next);
    } else {
        write_field!(WINDOW_LIST.get(), back, next);
    }
    if let Some(next) = WindowRef::from_ptr(next) {
        next.set_z_previous(previous);
    } else {
        write_field!(WINDOW_LIST.get(), front, previous);
    }
}

/// `GetWindowZPriority`: get the z-priority for a given window. This is used in comparison with
/// other z-priority values; a window with a given z-priority will appear above other windows with a
/// lower value, and below those with a higher one (the ordering within z-priorities is arbitrary).
fn get_window_z_priority(wc: WindowClass) -> u32 {
    native_assert!(wc != WindowClass::WC_INVALID);

    match wc {
        WindowClass::WC_TOOLTIPS => 13,
        WindowClass::WC_ERRMSG | WindowClass::WC_CONFIRM_POPUP_QUERY => 12,
        WindowClass::WC_ENDSCREEN => 11,
        WindowClass::WC_HIGHSCORE => 10,
        WindowClass::WC_DROPDOWN_MENU => 9,
        WindowClass::WC_MAIN_TOOLBAR | WindowClass::WC_STATUS_BAR => 8,
        WindowClass::WC_OSK => 7,
        WindowClass::WC_QUERY_STRING | WindowClass::WC_SEND_NETWORK_MSG => 6,
        WindowClass::WC_NETWORK_ASK_RELAY
        | WindowClass::WC_MODAL_PROGRESS
        | WindowClass::WC_NETWORK_STATUS_WINDOW
        | WindowClass::WC_SAVE_PRESET => 5,
        WindowClass::WC_GENERATE_LANDSCAPE
        | WindowClass::WC_SAVELOAD
        | WindowClass::WC_GAME_OPTIONS
        | WindowClass::WC_CUSTOM_CURRENCY
        | WindowClass::WC_NETWORK_WINDOW
        | WindowClass::WC_GRF_PARAMETERS
        | WindowClass::WC_SCRIPT_LIST
        | WindowClass::WC_SCRIPT_SETTINGS
        | WindowClass::WC_TEXTFILE => 4,
        WindowClass::WC_CONSOLE => 3,
        WindowClass::WC_NEWS_WINDOW => 2,
        WindowClass::WC_MAIN_WINDOW => 0,
        _ => 1,
    }
}

/// `BringWindowToFront`: on clicking on a window, make it the frontmost window of all windows with
/// an equal or lower z-priority. The window is marked dirty for a repaint if `dirty` is set.
pub(crate) fn bring_window_to_front(w: WindowRef, dirty: bool) {
    let priority = get_window_z_priority(w.window_class());
    // A closed window is passed whatever its priority.
    let dest = windows_from_back().find(|v| get_window_z_priority(v.window_class()) > priority);

    // The window never stops the search itself, so it stands elsewhere.
    remove(w);
    insert_behind(w, dest);

    if dirty {
        w.set_dirty();
    }
}

/// Remember a closed window for [`delete_closed_windows`].
#[expect(unsafe_code, reason = "changes this module's static")]
pub(super) fn push_closed(w: WindowRef) {
    // SAFETY: The module's contract; the borrow ends with the statement.
    unsafe { &mut *CLOSED_WINDOWS.get() }.push(w);
}

/// `Window::DeleteClosedWindows`: delete all closed windows, in the order in which they closed.
///
/// A destructor may close another window, as that of an industry closes its graph, which is then
/// deleted too. The original forgets that one: it leaves its list but is never freed.
#[expect(unsafe_code, reason = "reads and empties this module's static")]
pub(crate) fn delete_closed_windows() {
    // SAFETY: The module's contract; each borrow ends before a window is deleted.
    let closed = |position: usize| unsafe { &*CLOSED_WINDOWS.get() }.get(position).copied();
    let mut position = 0;
    while let Some(w) = closed(position) {
        w.destroy();
        position += 1;
    }
    // SAFETY: As above.
    unsafe { &mut *CLOSED_WINDOWS.get() }.clear();
}
