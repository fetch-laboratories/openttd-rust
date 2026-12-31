/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Windows that are written in Rust. This is the guide for whoever ports one, and
//! `docs/window-ports.md` lists the steps of a port. Two files are the examples to copy:
//! `viewport_gui.rs` for a simple window with a viewport, and `signs_gui.rs` for one with a list, a
//! scrollbar, an edit box, a timer and a hotkey.
//!
//! The windows stand in the crate `openttd-gui`, above this one, the core. They import what they need
//! from `gui_api.rs`. The core names no window: it has their descriptions, and the functions of
//! theirs that it calls, from the [`RustWindows`](super::installed::RustWindows) that they install.
//!
//! # Declaring a window
//!
//! A window is a struct for its own data, [`WindowHandler`] for its callbacks, and a description:
//!
//! - The struct holds what the original's class adds to `Window`. A window without data is a unit
//!   struct. What the original's class inherits from `Window` is in the window itself, and `w`
//!   reads it: `w.window_number()`, `w.viewport()`.
//! - The callbacks are methods with `&self` and `w`, a [`WindowRef`]. It is a plain address: copy
//!   it, pass it on, but do not store it. A callback that the original's class does not override is
//!   left out, and the body of `Window` runs. To call that body from an override, use `w.base_..`.
//! - The description is a [`RustWindowDesc`](super::desc::RustWindowDesc) in a `static`, with its
//!   parts in a `const` slice, and has a row in `RUST_WINDOW_DESCS` (`openttd-gui/src/lib.rs`).
//!
//! A part that the original makes by a function is `nwidget_function` of a function that returns the
//! widget. A widget class of the window's file is a [`CustomWidgetClass`](crate::widget::custom).
//!
//! # Opening it
//!
//! [`new_window`] does what the original's constructor does, in two closures:
//!
//! ```ignore
//! new_window(&TOWN_DIRECTORY_DESC, |w| Self { .. }, |this, w| {
//!     w.create_nested_tree();
//!     this.build_sort_town_list(w);
//!     w.finish_init_nested(WindowNumber::from_base(0));
//! })
//! ```
//!
//! The first makes the data, as the original's member initializers do. The window has neither a
//! class, nor a number, nor widgets yet, and it may not enter any window. The second is the body of
//! the constructor. `w.init_nested(number)` or `w.finish_init_nested(number)` calls back into the
//! window while it runs, which is why the data has to be in its place before.
//! [`allocate_window_desc_front`] raises the window instead if it is open already.
//!
//! # Holding data
//!
//! Callbacks nest: a click that calls `w.invalidate_data(..)` runs `on_invalidate_data` of the same
//! window before it returns. So `self` is never `&mut`, and what changes is in a cell:
//!
//! - a plain value (a number, a flag, an ID) in a [`Cell`](std::cell::Cell);
//! - everything else (a list, a string, a filter) in a [`WindowCell`], which lends its content to a
//!   closure and hands out nothing that lives longer.
//!
//! Do not store a widget or a scrollbar, as the original's `vscroll` members do: look it up at each
//! use by its ID.
//!
//! **Inside such a closure nothing may enter a window.** Drawing, measuring, formatting text, the
//! setters of widgets and scrollbars, `set_dirty`, `set_widget_dirty` and looking up a window are
//! fine. Every other call ends the closure first: `close`, `invalidate_data`, `re_init`,
//! `draw_widgets`, resizing, moving the focus, opening a window, posting a command. So take the
//! position or the ID out of the closure, then act on it:
//!
//! ```ignore
//! let town = self.towns.with(|towns| towns.get(row).copied());
//! if let Some(town) = town { show_town_view_window(town); }
//! ```
//!
//! # Lists and scrollbars
//!
//! A `GUIList` of the original is a [`GUIList`](crate::sortlist_type::GUIList) in a [`WindowCell`],
//! of IDs or plain values and not of pointers: a pointer to something deleted is no error until it
//! is read, and an ID can be looked up with `get_if_valid`. One function builds and sorts it, and
//! the constructor, the timer and `on_paint` call it:
//!
//! ```ignore
//! fn build_sort_town_list(&self, w: WindowRef) {
//!     self.towns.with_mut(|towns| {
//!         if towns.need_rebuild() {
//!             towns.reserve(TOWN_POOL.num_items());
//!             towns.rebuild(iterate_towns().map(TownRef::index));
//!             w.scrollbar(WID_TD_SCROLLBAR).set_count(towns.len());
//!         }
//!         let sorter = SORTERS[usize::from(towns.sort_type())];
//!         towns.sort(|&a, &b| sorter(a, b));
//!     });
//! }
//! ```
//!
//! - `rebuild` takes the new elements and does what `clear`, `push_back` and `RebuildDone` do.
//! - Call `reserve` first with the number of items in the pool, where the original does.
//! - `set_sort_type` takes the number of sorters too, and checks the choice against it.
//! - `sort` takes the function to sort by. It sorts only when that is due, and turns the order
//!   round itself. Never sort the elements in another way: the original's order of equal elements is
//!   that of `std::sort`.
//! - `filter` takes what to keep. The original's filter can be off; then do not call it. A window
//!   whose player turns it on and off keeps that in a `Cell<bool>` of its own.
//! - Do not sort in `on_init` while `need_rebuild()` is true, although the original may: the list
//!   can name what is deleted by now.
//!
//! The list and its scrollbar must have the same length whenever one of these is called. They give
//! places in the list, so nothing borrowed leaves the closure:
//!
//! ```ignore
//! for &town in &towns[w.scrollbar(WID_TD_SCROLLBAR).visible_range(towns.len())] { .. }
//!
//! let clicked = self.towns.with(|towns| {
//!     let scrollbar = w.scrollbar(WID_TD_SCROLLBAR);
//!     let place = scrollbar.scrolled_item(towns.len(), pt.y, w, WID_TD_LIST, top, -1);
//!     place.map(|place| towns[place])
//! });
//! ```
//!
//! # Edit boxes
//!
//! A [`QueryString`](crate::querystring_gui::QueryString) is a member of the struct, without a cell.
//! The constructor gives it to its widget, before `init_nested` where the original does:
//!
//! ```ignore
//! w.set_query_string(WID_TD_FILTER, |this: &Self| &this.townname_editbox);
//! this.townname_editbox.set_cancel_button(QueryString::ACTION_CLEAR);
//! ```
//!
//! Then `on_editbox_changed` runs after each change. `set_filter_term_of` makes the text the term
//! of a [`StringFilter`](crate::stringfilter_type::StringFilter), which is in a [`WindowCell`], and
//! `text()` copies the text for a command. Without `set_cancel_button` Escape leaves the edit box,
//! and without `set_ok_button` Return does nothing. Only the keyboard on the screen edits the text
//! of another window, that of its parent: `set_query_string_of_parent`.
//!
//! The text itself is a [`Textbuf`](crate::textbuf_type::Textbuf). No window needs it but the
//! console (`console_gui.rs`), which has a command line without an edit box and so its own
//! `insert_text_string` and `get_caret_position`.
//!
//! # Menus and questions
//!
//! `show_drop_down_menu` (`openttd-gui/src/dropdown.rs`) opens a menu of strings under a button, and
//! `on_dropdown_select` gets the choice. `show_drop_down_list` opens one of any items, which a
//! [`DropDownList`](crate::dropdown_type::DropDownList) holds:
//!
//! ```ignore
//! let mut list = DropDownList::new();
//! list.push(make_drop_down_list_string_item(get_string(STR_REPLACE_ENGINES, []), 1, false, false));
//! list.push(DropDownToggle::<_>::new(on, 2, colour, background, text));
//! show_drop_down_list(w, list, selected, WID_RV_TRAIN_ENGINEWAGON_DROPDOWN, 0, DropDownOptions::EMPTY);
//! ```
//!
//! `dropdown_func.rs` makes the common items, and `dropdown_common_type.rs` has the components for
//! others. An item of one window's own implements
//! [`DropDownListItem`](crate::dropdown_type::DropDownListItem), over a component that it holds as its
//! base; its methods may not enter a window. `list.sort_naturally(start)` sorts by the texts.
//! With `DropDownOption::Persist` the list stays open, and `replace_drop_down_list` changes it.
//!
//! `show_query_string` (`openttd-gui/src/misc_gui.rs`) asks for a text, and `on_query_text_finished`
//! gets it, or `None`. [`show_query`](crate::textbuf_gui::show_query) asks a question. Its answer goes
//! to a [`QueryCallback`](crate::textbuf_gui::QueryCallback), one `static` for each question, as an
//! open question with the same parent and callback is closed first:
//!
//! ```ignore
//! static SELL_ALL: QueryCallback = QueryCallback(|w, confirmed| {
//!     if confirmed { sell_all(w); }
//! });
//! show_query(caption, message, Some(w), Some(QueryCallbackProc::Rust(&SELL_ALL)), false);
//! ```
//!
//! Both open a window, so no closure may call them. The answer comes in a later callback: keep what
//! it is about in a `Cell`. A callback may be called twice, the second time with `false`, if it
//! closes the question itself.
//! [`handle_place_push_button`](crate::viewport::placing::handle_place_push_button) presses the
//! button of a tool; `on_place_object` gets the tile, and `on_place_object_abort` raises the button.
//!
//! # Hotkeys
//!
//! A `HotkeyList` is a [`HotkeyList`](crate::hotkeys::HotkeyList) in a `static`, under the original's
//! name, and the description takes it with `.with_hotkeys(&TOWN_DIRECTORY_HOTKEYS)`. Several
//! descriptions may take the same one. Nothing else registers it. If a window that is still C++
//! shares the list, leave the C++ one as well, with the same hotkeys: they count once.
//!
//! `on_hotkey` clicks the widget with the number of the hotkey, or enters it if it is an edit box. A
//! hotkey that works while the window is closed needs the third argument of the list, a function
//! that opens the window and passes the hotkey on.
//!
//! # Timers
//!
//! A timer of the original's class is a member of the struct, an
//! [`IntervalTimer<Self>`](crate::timer_window::IntervalTimer) or a
//! [`TimeoutTimer<Self>`](crate::timer_window::TimeoutTimer), and is made in the first closure of
//! [`new_window`], as the original's member initializers make it before the body of the
//! constructor. An interval runs from there; a timeout waits for `reset`, unless its `start` is
//! set. The town authority window's
//! `redraw_interval = {std::chrono::seconds(3), [this](auto) { this->SetDirty(); }}` becomes
//!
//! ```ignore
//! redraw_interval: IntervalTimer::new(w, 3000, |_, w, _| w.set_dirty()),
//! ```
//!
//! The period is in milliseconds. The callback gets the data, the window and, from an interval, how
//! many periods passed. It captures nothing, and may enter windows as any other callback may. As in
//! the original, the timer still runs after the window is closed, until the window is freed: it ends
//! with the data that holds it. So never keep one outside its window's data.
//!
//! An `IntervalTimer<TimerGameCalendar>` of the original's class is a
//! [`WindowCalendarTimer<Self>`](crate::timer_game_common::WindowCalendarTimer), made in the same
//! place. It fires at each transition of its period, as at the start of a year, and its callback may
//! run on the thread of the game loop:
//!
//! ```ignore
//! yearly_interval: WindowCalendarTimer::new(
//!     w,
//!     TPeriod { trigger: Trigger::YEAR, priority: Priority::NONE },
//!     |_, w| w.set_dirty(),
//! ),
//! ```
//!
//! # Closing
//!
//! `w.close(0)` marks the window closed, and frees nothing until the next `InputLoop`, which no
//! callback reaches. So a callback may close its own window and go on: `self` and `w` stay valid,
//! and `w` still reads the window. The data is dropped when the window is freed, before the window
//! itself, and not when it is closed. What the original does in `Close` goes in
//! [`close`](WindowHandler::close), and what it does in its destructor in `Drop`.
//!
//! There is one exception. [`switch_to_mode`](crate::session::switch_to_mode) resets the windows, which
//! frees all of them at once, the caller's too. A callback that calls it does so last, may only open
//! another window after it, and touches neither `self` nor `w` again, a drop of what it borrowed from
//! `self` included. Its data has to be cells alone, without padding: of any other byte `&self` says that
//! it stays readable until the callback returns. Only the Disconnect button of the join window
//! (`network_gui.rs`) does this.
//!
//! # Reaching another window
//!
//! `find_window_by_id` and the like give a [`WindowRef`], whichever language the window is written
//! in, and its methods call its callbacks. For the data of a window of a known type, where the
//! original casts to its class, there is [`WindowRef::with_state`].
//!
//! Two windows of Rust call each other directly. A function of a window that the core calls goes
//! through `RustWindows`, and a C++ window is opened by its function in `window_openers.rs`.
//!
//! C++ opens a Rust window by an export behind the inline function of the original's name, and
//! reaches it as a `Window *`: `src/rust/rust_window.cpp` has the C++ object around each Rust
//! window, whose virtual methods call
//! the table of [`WindowHandler`].
//!
//! # What is refused
//!
//! | Mistake | What stops it |
//! | --- | --- |
//! | A callback that changes a member without a cell | The compiler: `self` is `&self` |
//! | A borrow that outlives its use, as a guard in a `match` | The compiler: [`WindowCell`] has none |
//! | A callback of the original that nobody forwards | The compiler: the table names every row |
//! | A call that enters a window from inside a closure | An assertion, at once and on every path |
//! | A closure that borrows a cell which it already changes | The end of the game |
//! | A description that differs from the original's | The test in `openttd-gui/src/desc_text.rs` |
//! | A list of hotkeys under a name that the original has not | The compiler |
//! | Sorting a list in another way than the original | The compiler: a list lends `&[T]` alone |
//! | A list whose scrollbar has another length | An assertion, when it is drawn or clicked |
//!
//! The assertion does not wait until the window that is entered is open, or uses the same cell:
//! [`assert_none_borrowed`] stands in every function that can enter one.
//!
//! # Safety
//!
//! The contract of `window_gui.rs` holds here too. The member `state` of a window is null or the
//! box that [`new_window`] put there, whose first field is the type of the rest. Only
//! [`destroy`] frees it, which `delete_closed_windows` alone calls.

use super::desc::{RustWindowDesc, WindowDesc};
use super::handler::{WindowHandler, handler_table};
use super::opening::bring_window_to_front_by_id;
use crate::game_state::ServiceSlot;
use crate::services_assert::native_assert;
use crate::timer_window::WindowState;
use crate::viewport_type::Viewport;
use crate::window_gui::{WindowHandlerTable, WindowRecord, WindowRef};
use crate::window_type::WindowNumber;
use std::any::TypeId;
use std::cell::RefCell;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

crate::abi::service_table! {
    fn abi_service_table;
    /// The C++ objects of a window that is Rust (`src/rust/rust_window.cpp`).
    "OpenTTDRustWindowServices" ["rust_window"] => pub struct Services {
        /// `delete w`: the C++ object around the window, with its record.
        pub delete_window: extern "C" fn(*mut WindowRecord),
        /// `new RustWindow(desc, handler)`: a window without data, in front of all others.
        pub new_rust_window: extern "C" fn(*mut WindowDesc, *const WindowHandlerTable) -> *mut WindowRecord,
        /// `new ViewportData()`. The window that gets it frees it.
        pub new_viewport_data: extern "C" fn() -> *mut Viewport,
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: Bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// Bind the native table.
///
/// # Safety
/// `services` lives for the process.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "a C ABI export")]
pub unsafe extern "C" fn openttd_rust_rust_window_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// How many closures of [`WindowCell`]s are running. The game-state mutex orders all of them.
static OPEN_BORROWS: AtomicU32 = AtomicU32::new(0);

/// No closure of a [`WindowCell`] is running: what follows can enter a window, which may use the
/// same cell. The original has no such check, as it borrows nothing (`docs/porting.md`).
#[inline]
pub(crate) fn assert_none_borrowed() {
    native_assert!(OPEN_BORROWS.load(Relaxed) == 0);
}

/// Run a closure in which nothing may enter a window.
fn without_entering<R>(run: impl FnOnce() -> R) -> R {
    OPEN_BORROWS.fetch_add(1, Relaxed);
    let result = run();
    OPEN_BORROWS.fetch_sub(1, Relaxed);
    result
}

/// Data of a window that changes and is no plain value. See the [module](self) for what its
/// closures may do.
#[derive(Debug, Default)]
pub struct WindowCell<T>(RefCell<T>);

impl<T> WindowCell<T> {
    /// A cell with its first content.
    pub const fn new(value: T) -> Self {
        Self(RefCell::new(value))
    }

    /// Lend the content to a closure.
    pub fn with<R>(&self, read: impl FnOnce(&T) -> R) -> R {
        without_entering(|| read(&self.0.borrow()))
    }

    /// Lend the content to a closure that changes it.
    pub fn with_mut<R>(&self, change: impl FnOnce(&mut T) -> R) -> R {
        without_entering(|| change(&mut self.0.borrow_mut()))
    }
}

/// The box that the member `state` of a window points at.
#[repr(C)]
struct StateBox<T> {
    /// The type of `state`. It is first, so that it is read before the type is known.
    type_id: TypeId,
    /// The window's own data.
    state: T,
}

impl WindowRef {
    /// The window's own data, if it is of type `T`. The original's `dynamic_cast` to the class of a
    /// window becomes this; another window, a C++ one too, gives none.
    ///
    /// The closure may enter windows: only what is in a cell can change meanwhile.
    pub fn with_state<T: WindowHandler, R>(self, read: impl FnOnce(&T) -> R) -> Option<R> {
        self.state_of_type().map(read)
    }

    /// The window's own data, if it is of type `T`. It lasts until the window is freed.
    #[expect(unsafe_code, reason = "borrows the data that `new_window` boxed")]
    fn state_of_type<'a, T: WindowHandler>(self) -> Option<&'a T> {
        let state = self.state();
        // SAFETY: The module's contract: the first field is the type of the whole box, which no one
        // borrows mutably.
        unsafe {
            let type_id = state.cast::<TypeId>().as_ref()?;
            (*type_id == TypeId::of::<T>()).then(|| &(*state.cast::<StateBox<T>>()).state)
        }
    }
}

/// The timers of a window that is Rust find its data here.
impl<T: WindowHandler> WindowState for T {
    fn with_state(w: WindowRef, action: impl FnOnce(&Self)) {
        assert_none_borrowed();
        let found = w.with_state(action);
        found.expect("a timer lies in the data of its own window");
    }
}

/// The window's own data and the window, for an entry of the table of its type.
#[expect(unsafe_code, reason = "borrows the data that `new_window` boxed")]
pub(super) fn receiver<'a, T: WindowHandler>(w: *const WindowRecord) -> (&'a T, WindowRef) {
    let w = WindowRef::new(w.cast_mut());
    // SAFETY: The module's contract: only windows whose data is a `T` have the table of `T`.
    let state = unsafe { w.state().cast::<StateBox<T>>().as_ref() };
    let state = state.expect("a window gets its data before anything can enter it");
    (&state.state, w)
}

/// The entry `destroy` of a window of type `T`: free its own data, as the original's destructor
/// runs before that of `Window`, then the window.
#[expect(unsafe_code, reason = "frees the data that `new_window` boxed")]
pub(super) extern "C" fn destroy<T: WindowHandler>(w: *mut WindowRecord) {
    let w = WindowRef::new(w);
    let state = w.state().cast::<StateBox<T>>();
    // From here on `with_state` finds none, also when a `Drop` of the data looks for it.
    w.set_state(std::ptr::null_mut());
    // SAFETY: The module's contract: the box is of this type, and nothing uses it afterwards.
    drop(unsafe { Box::from_raw(state) });
    (services().delete_window)(w.as_ptr());
}

/// `new Twindow(desc, ..)`: open a window. `state` gives its own data, and `construct` does what is
/// left of the original's constructor. See the [module](self).
pub fn new_window<T: WindowHandler>(
    desc: &'static RustWindowDesc,
    state: impl FnOnce(WindowRef) -> T,
    construct: impl FnOnce(&T, WindowRef),
) -> WindowRef {
    assert_none_borrowed();
    let window = (services().new_rust_window)(desc.get(), handler_table::<T>());
    let w = WindowRef::new(window);
    let state = Box::new(StateBox {
        type_id: TypeId::of::<T>(),
        state: without_entering(|| state(w)),
    });
    w.set_state(Box::into_raw(state).cast());
    let (this, w) = receiver::<T>(window);
    construct(this, w);
    w
}

/// `AllocateWindowDescFront`: open a new window with a number, by `open`. If the window is open
/// already, it is raised, and none is returned.
pub fn allocate_window_desc_front(
    desc: &'static RustWindowDesc,
    window_number: WindowNumber,
    open: impl FnOnce(WindowNumber) -> WindowRef,
) -> Option<WindowRef> {
    assert_none_borrowed();
    let is_open = bring_window_to_front_by_id(desc.desc().cls(), window_number).is_some();
    (!is_open).then(|| open(window_number))
}

#[cfg(feature = "test-kit")]
pub(crate) mod testing;
#[cfg(test)]
mod tests;
