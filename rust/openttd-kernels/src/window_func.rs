/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Window functions not directly related to making/drawing windows (`window_func.h`).
//!
//! Each function calls the native entry point of the same name in `window.cpp`, which owns
//! the window list until the GUI is ported. The native table is bound once for the process,
//! as `news_func.rs` binds its table; it also carries `DeleteNewGRFInspectWindow` for
//! `newgrf_debug.rs`. Every service is a synchronous `noexcept` call that holds no Rust
//! borrow. Call sites write the original's default arguments out.

use crate::services_assert::native_assert;
use crate::viewport_type::{Viewport, ViewportRef};
use crate::window_gui::{WindowRecord, WindowRef};
use crate::window_type::{WidgetID, WindowClass, WindowNumber};
use std::sync::OnceLock;

crate::abi::service_table! {
    fn abi_service_table;
    /// Native window services.
    "OpenTTDWindowServices" ["window"] => pub struct Services {
        /// `CloseWindowByClass(cls, data)`.
        pub close_window_by_class: extern "C" fn(u16, i32),
        /// `CloseWindowById(cls, number, force, data)`.
        pub close_window_by_id: extern "C" fn(u16, i32, bool, i32),
        /// `DeleteNewGRFInspectWindow(feature, index)`.
        pub delete_newgrf_inspect_window: extern "C" fn(u8, u32),
        /// `FindWindowById(cls, number)`.
        pub find_window_by_id: extern "C" fn(u16, i32) -> *mut WindowRecord,
        /// `FindWindowFromPt(x, y)`.
        pub find_window_from_pt: extern "C" fn(i32, i32) -> *mut WindowRecord,
        /// `InvalidateNewGRFInspectWindow(feature, index)`.
        pub invalidate_newgrf_inspect_window: extern "C" fn(u8, u32),
        /// `InvalidateWindowClassesData(cls, data, gui_scope)`.
        pub invalidate_window_classes_data: extern "C" fn(u16, i32, bool),
        /// `InvalidateWindowData(cls, number, data, gui_scope)`.
        pub invalidate_window_data: extern "C" fn(u16, i32, i32, bool),
        /// `w->RaiseWidgetWhenLowered(widget_index)`.
        pub raise_widget_when_lowered: extern "C" fn(*mut WindowRecord, WidgetID),
        /// `w->SetWidgetDirty(widget_index)`.
        pub set_widget_dirty: extern "C" fn(*const WindowRecord, WidgetID),
        /// `w->SetWidgetDisabledState(widget_index, disab_stat)`.
        pub set_widget_disabled_state: extern "C" fn(*mut WindowRecord, WidgetID, bool),
        /// `SetWindowClassesDirty(cls)`.
        pub set_window_classes_dirty: extern "C" fn(u16),
        /// `SetWindowDirty(cls, number)`.
        pub set_window_dirty: extern "C" fn(u16, i32),
        /// `SetWindowWidgetDirty(cls, number, widget_index)`.
        pub set_window_widget_dirty: extern "C" fn(u16, i32, i32),
        /// The window after `previous` in `Window::IterateFromBack()`, the first one for null, or
        /// null at the end.
        pub window_from_back: extern "C" fn(*const WindowRecord) -> *mut WindowRecord,
        /// `window->viewport.get()`.
        pub window_viewport: extern "C" fn(*const WindowRecord) -> *mut Viewport,
    }
}

extern "C" fn unbound_close_window_by_class(_: u16, _: i32) {
    std::process::abort()
}
extern "C" fn unbound_close_window_by_id(_: u16, _: i32, _: bool, _: i32) {
    std::process::abort()
}
extern "C" fn unbound_delete_newgrf_inspect_window(_: u8, _: u32) {
    std::process::abort()
}
extern "C" fn unbound_find_window_by_id(_: u16, _: i32) -> *mut WindowRecord {
    std::process::abort()
}
extern "C" fn unbound_find_window_from_pt(_: i32, _: i32) -> *mut WindowRecord {
    std::process::abort()
}
extern "C" fn unbound_invalidate_newgrf_inspect_window(_: u8, _: u32) {
    std::process::abort()
}
extern "C" fn unbound_invalidate_window_classes_data(_: u16, _: i32, _: bool) {
    std::process::abort()
}
extern "C" fn unbound_invalidate_window_data(_: u16, _: i32, _: i32, _: bool) {
    std::process::abort()
}
extern "C" fn unbound_raise_widget_when_lowered(_: *mut WindowRecord, _: WidgetID) {
    std::process::abort()
}
extern "C" fn unbound_set_widget_dirty(_: *const WindowRecord, _: WidgetID) {
    std::process::abort()
}
extern "C" fn unbound_set_widget_disabled_state(_: *mut WindowRecord, _: WidgetID, _: bool) {
    std::process::abort()
}
extern "C" fn unbound_set_window_classes_dirty(_: u16) {
    std::process::abort()
}
extern "C" fn unbound_set_window_dirty(_: u16, _: i32) {
    std::process::abort()
}
extern "C" fn unbound_set_window_widget_dirty(_: u16, _: i32, _: i32) {
    std::process::abort()
}
extern "C" fn unbound_window_from_back(_: *const WindowRecord) -> *mut WindowRecord {
    std::process::abort()
}
extern "C" fn unbound_window_viewport(_: *const WindowRecord) -> *mut Viewport {
    std::process::abort()
}
/// Services before the native table binds; each call aborts.
static UNBOUND: Services = Services {
    close_window_by_class: unbound_close_window_by_class,
    close_window_by_id: unbound_close_window_by_id,
    delete_newgrf_inspect_window: unbound_delete_newgrf_inspect_window,
    find_window_by_id: unbound_find_window_by_id,
    find_window_from_pt: unbound_find_window_from_pt,
    invalidate_newgrf_inspect_window: unbound_invalidate_newgrf_inspect_window,
    invalidate_window_classes_data: unbound_invalidate_window_classes_data,
    invalidate_window_data: unbound_invalidate_window_data,
    raise_widget_when_lowered: unbound_raise_widget_when_lowered,
    set_widget_dirty: unbound_set_widget_dirty,
    set_widget_disabled_state: unbound_set_widget_disabled_state,
    set_window_classes_dirty: unbound_set_window_classes_dirty,
    set_window_dirty: unbound_set_window_dirty,
    set_window_widget_dirty: unbound_set_window_widget_dirty,
    window_from_back: unbound_window_from_back,
    window_viewport: unbound_window_viewport,
};
static SERVICES: OnceLock<&'static Services> = OnceLock::new();

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[allow(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_window_bind(services: *const Services) {
    // SAFETY: This function's contract.
    bind(unsafe { &*services });
}

/// Bind `services` for the process; the first binding stays.
fn bind(services: &'static Services) {
    let _ = SERVICES.set(services);
}

/// The bound table, or the aborting services before the native table binds.
pub(crate) fn services() -> &'static Services {
    SERVICES.get().copied().unwrap_or(&UNBOUND)
}

/// `SetWindowDirty`: mark the window of the given class and number as dirty.
pub(crate) fn set_window_dirty(cls: WindowClass, number: WindowNumber) {
    (services().set_window_dirty)(cls.to_underlying(), number.base());
}

/// `SetWindowWidgetDirty`: mark a particular widget in a particular window as dirty.
pub(crate) fn set_window_widget_dirty(
    cls: WindowClass,
    number: WindowNumber,
    widget_index: WidgetID,
) {
    (services().set_window_widget_dirty)(cls.to_underlying(), number.base(), widget_index);
}

/// `SetWindowClassesDirty`: mark all windows of a particular class as dirty.
pub(crate) fn set_window_classes_dirty(cls: WindowClass) {
    (services().set_window_classes_dirty)(cls.to_underlying());
}

/// `InvalidateWindowData`: mark the window of the given class and number as invalid. The
/// window's `OnInvalidateData(data, gui_scope)` runs synchronously during the call; when
/// `gui_scope` is false, `OnInvalidateData(data, true)` is also scheduled for the next redraw.
/// The synchronous call can reenter game state, so no Rust borrow spans this call.
pub(crate) fn invalidate_window_data(
    cls: WindowClass,
    number: WindowNumber,
    data: i32,
    gui_scope: bool,
) {
    (services().invalidate_window_data)(cls.to_underlying(), number.base(), data, gui_scope);
}

/// `InvalidateWindowClassesData`: mark all windows of a class as invalid, with the
/// synchronous and scheduled `OnInvalidateData` calls of [`invalidate_window_data`].
pub(crate) fn invalidate_window_classes_data(cls: WindowClass, data: i32, gui_scope: bool) {
    (services().invalidate_window_classes_data)(cls.to_underlying(), data, gui_scope);
}

/// `CloseWindowById`: close a window by its class and window number (if it is open).
pub(crate) fn close_window_by_id(cls: WindowClass, number: WindowNumber, force: bool, data: i32) {
    (services().close_window_by_id)(cls.to_underlying(), number.base(), force, data);
}

/// `CloseWindowByClass`: close all windows of a given class.
/// @param cls Window class of windows to delete
pub(crate) fn close_window_by_class(cls: WindowClass, data: i32) {
    // Note: the native window container remains stable, even when deleting windows.
    (services().close_window_by_class)(cls.to_underlying(), data);
}

/// `FindWindowById`: find a window by its class and window number.
pub(crate) fn find_window_by_id(cls: WindowClass, number: WindowNumber) -> Option<WindowRef> {
    WindowRef::from_ptr((services().find_window_by_id)(
        cls.to_underlying(),
        number.base(),
    ))
}

/// `FindWindowFromPt`: do a search for a window at specific coordinates. For this we start at the
/// topmost window, obviously and work our way down to the bottom.
pub(crate) fn find_window_from_pt(x: i32, y: i32) -> Option<WindowRef> {
    WindowRef::from_ptr((services().find_window_from_pt)(x, y))
}

/// `GetMainWindow`: get the main window, i.e. `FindWindowById(WC_MAIN_WINDOW, 0)`. If the main
/// window is not available, this function will trigger an assert.
pub(crate) fn get_main_window() -> WindowRef {
    let w = find_window_by_id(WindowClass::WC_MAIN_WINDOW, WindowNumber::from_base(0));
    native_assert!(w.is_some());
    w.expect("the main window is open")
}

/// The window in front of another in `Window::IterateFromBack()`, or the last one for none.
pub(crate) fn window_in_front_of(w: Option<WindowRef>) -> Option<WindowRef> {
    let previous = w.map_or(std::ptr::null(), |w| w.as_ptr().cast_const());
    WindowRef::from_ptr((services().window_from_back)(previous))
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

/// The viewports of `Window::IterateFromBack()`, without the windows that have none, each
/// copied as it is reached.
pub(crate) fn viewports_from_back() -> impl Iterator<Item = Viewport> {
    windows_from_back()
        .filter_map(WindowRef::viewport)
        .map(ViewportRef::get)
}

/// A recording window table shared by the tests of every caller.
#[cfg(test)]
pub(crate) mod testing {
    use super::Services;
    use crate::geometry_type::Rect;
    use crate::newgrf::GrfSpecFeature;
    use crate::viewport_type::Viewport;
    use crate::window_gui::{WindowHandlerTable, WindowRecord, WindowRef};
    use crate::window_type::{WidgetID, WindowClass, WindowNumber};
    use std::cell::{Cell, RefCell};

    /// One native window call, in the order the code under test made it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Effect {
        CloseWindowByClass(WindowClass, i32),
        CloseWindowById(WindowClass, WindowNumber, bool, i32),
        DeleteNewGRFInspectWindow(GrfSpecFeature, u32),
        InvalidateNewGRFInspectWindow(GrfSpecFeature, u32),
        InvalidateWindowClassesData(WindowClass, i32, bool),
        InvalidateWindowData(WindowClass, WindowNumber, i32, bool),
        RaiseWidgetWhenLowered(WindowClass, WidgetID),
        SetWindowClassesDirty(WindowClass),
        SetWindowDirty(WindowClass, WindowNumber),
        SetWindowWidgetDirty(WindowClass, WindowNumber, WidgetID),
    }

    thread_local! {
        static EFFECTS: RefCell<Vec<Effect>> = const { RefCell::new(Vec::new()) };
        static OBSERVER: Cell<Option<fn(&Effect)>> = const { Cell::new(None) };
    }
    fn push(effect: Effect) {
        if let Some(observe) = OBSERVER.get() {
            observe(&effect);
        }
        EFFECTS.with(|e| e.borrow_mut().push(effect));
    }
    /// Call `observe` with each of this thread's window calls as it is made, so a test can
    /// read its own state at the call's observation point.
    pub(crate) fn observe(observe: Option<fn(&Effect)>) {
        OBSERVER.set(observe);
    }

    extern "C" fn close_window_by_class(cls: u16, data: i32) {
        push(Effect::CloseWindowByClass(
            WindowClass::from_underlying(cls),
            data,
        ));
    }
    extern "C" fn close_window_by_id(cls: u16, number: i32, force: bool, data: i32) {
        push(Effect::CloseWindowById(
            WindowClass::from_underlying(cls),
            WindowNumber::from_base(number),
            force,
            data,
        ));
    }
    extern "C" fn delete_newgrf_inspect_window(feature: u8, index: u32) {
        push(Effect::DeleteNewGRFInspectWindow(
            GrfSpecFeature::from_underlying(feature),
            index,
        ));
    }
    extern "C" fn invalidate_newgrf_inspect_window(feature: u8, index: u32) {
        push(Effect::InvalidateNewGRFInspectWindow(
            GrfSpecFeature::from_underlying(feature),
            index,
        ));
    }
    extern "C" fn invalidate_window_classes_data(cls: u16, data: i32, gui_scope: bool) {
        push(Effect::InvalidateWindowClassesData(
            WindowClass::from_underlying(cls),
            data,
            gui_scope,
        ));
    }
    extern "C" fn invalidate_window_data(cls: u16, number: i32, data: i32, gui_scope: bool) {
        push(Effect::InvalidateWindowData(
            WindowClass::from_underlying(cls),
            WindowNumber::from_base(number),
            data,
            gui_scope,
        ));
    }
    extern "C" fn set_window_classes_dirty(cls: u16) {
        push(Effect::SetWindowClassesDirty(WindowClass::from_underlying(
            cls,
        )));
    }
    extern "C" fn set_window_dirty(cls: u16, number: i32) {
        push(Effect::SetWindowDirty(
            WindowClass::from_underlying(cls),
            WindowNumber::from_base(number),
        ));
    }
    extern "C" fn set_window_widget_dirty(cls: u16, number: i32, widget_index: i32) {
        push(Effect::SetWindowWidgetDirty(
            WindowClass::from_underlying(cls),
            WindowNumber::from_base(number),
            widget_index,
        ));
    }
    /// The window at an address that the code under test passed.
    fn window(w: *const WindowRecord) -> WindowRef {
        WindowRef::from_ptr(w.cast_mut()).expect("a window")
    }
    extern "C" fn raise_widget_when_lowered(w: *mut WindowRecord, widget_index: WidgetID) {
        push(Effect::RaiseWidgetWhenLowered(
            window(w).window_class(),
            widget_index,
        ));
    }
    extern "C" fn set_widget_dirty(w: *const WindowRecord, widget_index: WidgetID) {
        let w = window(w);
        push(Effect::SetWindowWidgetDirty(
            w.window_class(),
            w.window_number(),
            widget_index,
        ));
    }
    /// A window of a test.
    #[repr(C)]
    struct TestWindow {
        /// What the code under test sees, whose address is also the window's.
        record: WindowRecord,
        viewport: Option<Viewport>,
    }
    thread_local! {
        /// The open windows from back to front, each at an address that stays.
        static WINDOWS_FROM_BACK: RefCell<Vec<*mut TestWindow>> = const { RefCell::new(Vec::new()) };
        /// What is called where a walk over them begins.
        static WALK_OBSERVER: Cell<Option<fn()>> = const { Cell::new(None) };
    }
    /// Open a window in front of the others, at a place on the screen, on this thread. Without a
    /// call of this there are no windows.
    pub(crate) fn open_window(
        cls: WindowClass,
        number: WindowNumber,
        place: Rect,
        viewport: Option<Viewport>,
        handler: &'static WindowHandlerTable,
    ) -> WindowRef {
        bind();
        let record = WindowRecord {
            handler,
            left: place.left,
            top: place.top,
            width: place.right - place.left,
            height: place.bottom - place.top,
            window_number: number,
            window_class: cls,
            unused: [0; 2],
        };
        let window = Box::into_raw(Box::new(TestWindow { record, viewport }));
        WINDOWS_FROM_BACK.with_borrow_mut(|windows| windows.push(window));
        WindowRef::from_ptr(window.cast()).expect("a box has an address")
    }
    /// Close a window. Its record stays alive, as until the next `InputLoop`.
    pub(crate) fn close_window(w: WindowRef) {
        WINDOWS_FROM_BACK.with_borrow_mut(|windows| {
            windows.retain(|&window| window.cast() != w.as_ptr());
        });
    }
    /// Give this thread's windows, from back to front, these viewports and nothing else. `observe`
    /// is called as each walk over them begins, which is where a sound with a place is played.
    /// Neither adds to the recorded calls.
    pub(crate) fn set_viewports(viewports: &[Option<Viewport>], observe: Option<fn()>) {
        WINDOWS_FROM_BACK.take();
        for &viewport in viewports {
            let nowhere = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            open_window(
                WindowClass::WC_MAIN_WINDOW,
                WindowNumber::from_base(0),
                nowhere,
                viewport,
                &NO_HANDLER,
            );
        }
        WALK_OBSERVER.set(observe);
    }
    /// The callbacks of a window that gets none.
    pub(crate) static NO_HANDLER: WindowHandlerTable = WindowHandlerTable::TEST_TABLE;

    /// The first window, from the back, that fits.
    fn find(fits: impl Fn(WindowRef) -> bool) -> *mut WindowRecord {
        WINDOWS_FROM_BACK.with_borrow(|windows| {
            let mut windows = windows.iter().map(|window| window.cast());
            windows
                .find(|&w| fits(window(w)))
                .unwrap_or(std::ptr::null_mut())
        })
    }
    extern "C" fn find_window_by_id(cls: u16, number: i32) -> *mut WindowRecord {
        find(|w| w.window_class().to_underlying() == cls && w.window_number().base() == number)
    }
    /// The windows of a test under one point do not overlap.
    extern "C" fn find_window_from_pt(x: i32, y: i32) -> *mut WindowRecord {
        find(|w| {
            (w.left()..w.left() + w.width()).contains(&x)
                && (w.top()..w.top() + w.height()).contains(&y)
        })
    }
    extern "C" fn window_from_back(previous: *const WindowRecord) -> *mut WindowRecord {
        if previous.is_null()
            && let Some(observe) = WALK_OBSERVER.get()
        {
            observe();
        }
        WINDOWS_FROM_BACK.with_borrow(|windows| {
            let next = if previous.is_null() {
                0
            } else {
                let at = windows
                    .iter()
                    .position(|window| window.cast_const().cast() == previous);
                at.expect("a window of the list") + 1
            };
            windows
                .get(next)
                .map_or(std::ptr::null_mut(), |window| window.cast())
        })
    }
    #[expect(unsafe_code, reason = "names a member of a leaked window")]
    extern "C" fn window_viewport(w: *const WindowRecord) -> *mut Viewport {
        // SAFETY: Every window of a test is a `TestWindow` that is never freed, and only the code
        // under test changes its viewport, through the address this returns.
        let viewport = unsafe { &mut (*w.cast::<TestWindow>().cast_mut()).viewport };
        viewport
            .as_mut()
            .map_or(std::ptr::null_mut(), std::ptr::from_mut)
    }
    static WINDOWS: Services = Services {
        close_window_by_class,
        close_window_by_id,
        delete_newgrf_inspect_window,
        find_window_by_id,
        find_window_from_pt,
        invalidate_newgrf_inspect_window,
        invalidate_window_classes_data,
        invalidate_window_data,
        raise_widget_when_lowered,
        set_widget_dirty,
        set_window_classes_dirty,
        set_window_dirty,
        set_window_widget_dirty,
        window_from_back,
        window_viewport,
        ..Services::TEST_TABLE
    };

    /// Bind the recording table once for the process. The first binding stays, so a test that
    /// binds another table would leave it to every later test (#1425).
    pub(crate) fn bind() {
        super::bind(&WINDOWS);
        assert!(
            std::ptr::eq(super::services(), &raw const WINDOWS),
            "a test bound its own window table; record through `testing` instead"
        );
    }

    /// [`bind`]; return and clear this thread's recorded calls.
    pub(crate) fn take() -> Vec<Effect> {
        bind();
        EFFECTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{Effect, take};
    use crate::window_type::{WindowClass, WindowNumber};

    #[test]
    fn each_function_passes_its_arguments_to_its_entry_point() {
        take();
        super::set_window_dirty(WindowClass::WC_STATION_VIEW, WindowNumber::from_base(7));
        super::set_window_widget_dirty(
            WindowClass::WC_VEHICLE_VIEW,
            WindowNumber::from_base(-2),
            11,
        );
        super::set_window_classes_dirty(WindowClass::WC_AIRCRAFT_LIST);
        super::invalidate_window_data(
            WindowClass::WC_TOWN_DIRECTORY,
            WindowNumber::from_base(0),
            1,
            true,
        );
        super::invalidate_window_classes_data(WindowClass::WC_TRAINS_LIST, -3, false);
        super::close_window_by_id(
            WindowClass::WC_VEHICLE_DEPOT,
            WindowNumber::from_base(-1),
            true,
            4,
        );
        assert_eq!(
            take(),
            [
                Effect::SetWindowDirty(WindowClass::WC_STATION_VIEW, WindowNumber::from_base(7)),
                Effect::SetWindowWidgetDirty(
                    WindowClass::WC_VEHICLE_VIEW,
                    WindowNumber::from_base(-2),
                    11
                ),
                Effect::SetWindowClassesDirty(WindowClass::WC_AIRCRAFT_LIST),
                Effect::InvalidateWindowData(
                    WindowClass::WC_TOWN_DIRECTORY,
                    WindowNumber::from_base(0),
                    1,
                    true
                ),
                Effect::InvalidateWindowClassesData(WindowClass::WC_TRAINS_LIST, -3, false),
                Effect::CloseWindowById(
                    WindowClass::WC_VEHICLE_DEPOT,
                    WindowNumber::from_base(-1),
                    true,
                    4
                ),
            ]
        );
    }
}
