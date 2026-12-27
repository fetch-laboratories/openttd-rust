/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Widget classes of a window that is Rust, where the original's window file derives a class from
//! one of the widget system's. For a C++ window `NWidgetCustom` (`widget_type.h`) does the same.
//!
//! A class is a struct for its own data, and [`CustomWidgetClass`] for the methods that it
//! overrides. [`make_custom_widget`] makes a widget of it, in the function of a part
//! (`nwidget_function`):
//!
//! - A method gets the widget as `nwid`, a plain address, whose members it reads and stores as any
//!   other code does. What it leaves out runs the body of the class below, and a method calls that
//!   body by its name with `base_`.
//! - The data is borrowed as `&self`, so what changes is in a [`Cell`](std::cell::Cell).
//!
//! Safety contract: that of `widget_type.rs`. A widget with the table of a class `T` is a
//! [`CustomWidgetBox`] of `T`, which [`make_custom_widget`] made, and `destroy` alone frees it.

use crate::widget_type::{
    CustomWidget, NWidgetClass, SizingType, WidgetLookup, WidgetRecord, WidgetRef, WidgetType,
};
use crate::window_gui::{WindowRecord, WindowRef};
use crate::window_type::INVALID_WIDGET;
use std::marker::PhantomData;

/// The arguments of `AssignSizePosition` that every widget gets.
#[derive(Clone, Copy, Debug)]
pub struct GivenPlace {
    /// Type of resizing to perform.
    pub sizing: SizingType,
    /// Horizontal offset of the widget relative to the left edge of the window.
    pub x: i32,
    /// Vertical offset of the widget relative to the top edge of the window.
    pub y: i32,
    /// Width allocated to the widget.
    pub given_width: u32,
    /// Height allocated to the widget.
    pub given_height: u32,
    /// Adapt for right-to-left languages (position contents of horizontal containers backwards).
    pub rtl: bool,
}

/// A widget class of a window file. `self` is its own data, and `nwid` the widget.
pub trait CustomWidgetClass: Sized + 'static {
    /// `SetupSmallestSize`: compute smallest size needed by the widget.
    fn setup_smallest_size(&self, nwid: WidgetRef, w: WindowRef) {
        nwid.base_setup_smallest_size(w);
    }

    /// `AssignSizePosition`: assign size and position to the widget.
    fn assign_size_position(&self, nwid: WidgetRef, place: GivenPlace) {
        nwid.base_assign_size_position(
            place.sizing,
            place.x,
            place.y,
            place.given_width,
            place.given_height,
            place.rtl,
        );
    }

    /// `FillWidgetLookup`: fill the lookup of the window with this widget and the widgets below it.
    fn fill_widget_lookup(&self, nwid: WidgetRef, widget_lookup: *mut WidgetLookup) {
        nwid.base_fill_widget_lookup(widget_lookup);
    }

    /// `GetWidgetFromPos`: retrieve a widget by its position, relative to the left and the top edge
    /// of the window.
    fn get_widget_from_pos(&self, nwid: WidgetRef, x: i32, y: i32) -> Option<WidgetRef> {
        nwid.base_get_widget_from_pos(x, y)
    }

    /// `Draw`: draw the widget and those below it.
    fn draw(&self, nwid: WidgetRef, w: WindowRef) {
        nwid.base_draw(w);
    }
}

/// The memory of a widget of the class `T`. Its address is that of the record.
#[repr(C)]
struct CustomWidgetBox<T> {
    /// The widget, as any code sees it.
    record: WidgetRecord,
    /// What the class adds to it.
    class: T,
}

/// `std::make_unique<T>()`: a widget of the class `T`, over a class and a type of the widget
/// system. The caller owns it.
///
/// # Panics
/// Never: a box has an address.
pub fn make_custom_widget<T: CustomWidgetClass>(
    widget_class: NWidgetClass,
    tp: WidgetType,
    class: T,
) -> WidgetRef {
    let mut record = WidgetRecord::new(widget_class, tp, INVALID_WIDGET);
    let table: &'static CustomWidget = &Table::<T>::ROWS;
    record.custom = table;
    let memory = Box::into_raw(Box::new(CustomWidgetBox { record, class }));
    WidgetRef::from_ptr(memory.cast()).expect("a box is not null")
}

/// The class's own data and the widget, for an entry of the table of `T`.
#[expect(
    unsafe_code,
    reason = "borrows the data that `make_custom_widget` boxed"
)]
fn receiver<'a, T>(nwid: *mut WidgetRecord) -> (&'a T, WidgetRef) {
    let widget = WidgetRef::from_ptr(nwid).expect("an entry gets a live widget");
    // SAFETY: The module's contract. The borrow leaves out the record, which others change.
    (
        unsafe { &(*nwid.cast::<CustomWidgetBox<T>>()).class },
        widget,
    )
}

/// The entry `destroy`: free the widgets below it, then the box.
#[expect(unsafe_code, reason = "frees the box of `make_custom_widget`")]
extern "C" fn destroy<T>(nwid: *mut WidgetRecord) {
    let widget = WidgetRef::from_ptr(nwid).expect("a widget is freed once");
    widget.delete_children();
    // SAFETY: The module's contract: the box is of this type, and its owner gives it up.
    drop(unsafe { Box::from_raw(nwid.cast::<CustomWidgetBox<T>>()) });
}

extern "C" fn assign_size_position<T: CustomWidgetClass>(
    nwid: *mut WidgetRecord,
    sizing: SizingType,
    x: i32,
    y: i32,
    given_width: u32,
    given_height: u32,
    rtl: u8,
) {
    let (class, nwid) = receiver::<T>(nwid);
    let place = GivenPlace {
        sizing,
        x,
        y,
        given_width,
        given_height,
        rtl: rtl != 0,
    };
    class.assign_size_position(nwid, place);
}

extern "C" fn draw<T: CustomWidgetClass>(nwid: *mut WidgetRecord, w: *const WindowRecord) {
    let (class, nwid) = receiver::<T>(nwid);
    class.draw(nwid, WindowRef::new(w.cast_mut()));
}

extern "C" fn fill_widget_lookup<T: CustomWidgetClass>(
    nwid: *mut WidgetRecord,
    widget_lookup: *mut WidgetLookup,
) {
    let (class, nwid) = receiver::<T>(nwid);
    class.fill_widget_lookup(nwid, widget_lookup);
}

extern "C" fn get_widget_from_pos<T: CustomWidgetClass>(
    nwid: *mut WidgetRecord,
    x: i32,
    y: i32,
) -> *mut WidgetRecord {
    let (class, nwid) = receiver::<T>(nwid);
    let found = class.get_widget_from_pos(nwid, x, y);
    found.map_or(std::ptr::null_mut(), WidgetRef::as_ptr)
}

extern "C" fn setup_smallest_size<T: CustomWidgetClass>(
    nwid: *mut WidgetRecord,
    w: *mut WindowRecord,
) {
    let (class, nwid) = receiver::<T>(nwid);
    class.setup_smallest_size(nwid, WindowRef::new(w));
}

/// The table of the widgets of the class `T`.
struct Table<T>(PhantomData<T>);

impl<T: CustomWidgetClass> Table<T> {
    const ROWS: CustomWidget = CustomWidget {
        assign_size_position: assign_size_position::<T>,
        destroy: destroy::<T>,
        draw: draw::<T>,
        fill_widget_lookup: fill_widget_lookup::<T>,
        get_widget_from_pos: get_widget_from_pos::<T>,
        setup_smallest_size: setup_smallest_size::<T>,
    };
}
