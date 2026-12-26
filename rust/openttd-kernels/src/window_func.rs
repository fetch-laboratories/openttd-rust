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

use crate::viewport_type::Viewport;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};
use std::sync::OnceLock;

/// Opaque native `Window`.
pub struct Window {
    _private: [u8; 0],
}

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
        /// `GetMainWindow()`.
        pub get_main_window: extern "C" fn() -> *mut Window,
        /// `InvalidateNewGRFInspectWindow(feature, index)`.
        pub invalidate_newgrf_inspect_window: extern "C" fn(u8, u32),
        /// `InvalidateWindowClassesData(cls, data, gui_scope)`.
        pub invalidate_window_classes_data: extern "C" fn(u16, i32, bool),
        /// `InvalidateWindowData(cls, number, data, gui_scope)`.
        pub invalidate_window_data: extern "C" fn(u16, i32, i32, bool),
        /// `FindWindowById(cls, number) != nullptr`.
        pub is_window_open: extern "C" fn(u16, i32) -> u8,
        /// `ResetObjectToPlace()`.
        pub reset_object_to_place: extern "C" fn(),
        /// `ScrollMainWindowToTile(tile, instant)`.
        pub scroll_main_window_to_tile: extern "C" fn(u32, bool),
        /// `SetWindowClassesDirty(cls)`.
        pub set_window_classes_dirty: extern "C" fn(u16),
        /// `SetWindowDirty(cls, number)`.
        pub set_window_dirty: extern "C" fn(u16, i32),
        /// `SetWindowWidgetDirty(cls, number, widget_index)`.
        pub set_window_widget_dirty: extern "C" fn(u16, i32, i32),
        /// The window after `previous` in `Window::IterateFromBack()`, the first one for null, or
        /// null at the end.
        pub window_from_back: extern "C" fn(*const Window) -> *const Window,
        /// `window->viewport.get()`.
        pub window_viewport: extern "C" fn(*const Window) -> *const Viewport,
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
extern "C" fn unbound_get_main_window() -> *mut Window {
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
extern "C" fn unbound_is_window_open(_: u16, _: i32) -> u8 {
    std::process::abort()
}
extern "C" fn unbound_reset_object_to_place() {
    std::process::abort()
}
extern "C" fn unbound_scroll_main_window_to_tile(_: u32, _: bool) {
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
extern "C" fn unbound_window_from_back(_: *const Window) -> *const Window {
    std::process::abort()
}
extern "C" fn unbound_window_viewport(_: *const Window) -> *const Viewport {
    std::process::abort()
}
/// Services before the native table binds; each call aborts.
static UNBOUND: Services = Services {
    close_window_by_class: unbound_close_window_by_class,
    close_window_by_id: unbound_close_window_by_id,
    delete_newgrf_inspect_window: unbound_delete_newgrf_inspect_window,
    get_main_window: unbound_get_main_window,
    invalidate_newgrf_inspect_window: unbound_invalidate_newgrf_inspect_window,
    invalidate_window_classes_data: unbound_invalidate_window_classes_data,
    invalidate_window_data: unbound_invalidate_window_data,
    is_window_open: unbound_is_window_open,
    reset_object_to_place: unbound_reset_object_to_place,
    scroll_main_window_to_tile: unbound_scroll_main_window_to_tile,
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

/// `FindWindowById(cls, number) != nullptr`: whether a window of the given class and number is
/// open.
pub(crate) fn is_window_open(cls: WindowClass, number: WindowNumber) -> bool {
    (services().is_window_open)(cls.to_underlying(), number.base()) != 0
}

/// `ResetObjectToPlace`: reset the cursor and mouse mode handling back to default (normal
/// cursor, only clicking in windows).
pub(crate) fn reset_object_to_place() {
    (services().reset_object_to_place)();
}

/// `ScrollMainWindowToTile`: scrolls the viewport of the main window to a given location.
/// `instant`: jump to the location instead of slowly moving to it.
pub(crate) fn scroll_main_window_to_tile(tile: crate::tile_type::TileIndex, instant: bool) {
    (services().scroll_main_window_to_tile)(tile.base(), instant);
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

/// `GetMainWindow`: get the main window, i.e. the one with number 0 of its class.
pub(crate) fn get_main_window() -> *mut Window {
    (services().get_main_window)()
}

/// `w->viewport`, of a live window.
pub(crate) fn window_viewport(w: *const Window) -> *const Viewport {
    (services().window_viewport)(w)
}

/// `viewport->zoom`, of a live window's viewport.
#[expect(unsafe_code, reason = "a field-sized load of the window's viewport")]
pub(crate) fn viewport_zoom(viewport: *const Viewport) -> crate::zoom_type::ZoomLevel {
    // SAFETY: The caller's live window owns the viewport.
    unsafe { (*viewport).zoom }
}

/// The viewports of `Window::IterateFromBack()`, without the windows that have none, each
/// copied as it is reached.
#[expect(
    unsafe_code,
    reason = "a copy of the viewport of a window in the native list"
)]
pub(crate) fn viewports_from_back() -> impl Iterator<Item = Viewport> {
    let next = |previous| {
        let window = (services().window_from_back)(previous);
        (!window.is_null()).then_some(window)
    };
    std::iter::successors(next(std::ptr::null()), move |&window| next(window))
        // SAFETY: The window owns its viewport, null or live, and nothing changes it here.
        .filter_map(|window| unsafe { (services().window_viewport)(window).as_ref() }.copied())
}

/// A recording window table shared by the tests of every caller.
#[cfg(test)]
pub(crate) mod testing {
    use super::{Services, Window};
    use crate::newgrf::GrfSpecFeature;
    use crate::viewport_type::Viewport;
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
        ResetObjectToPlace,
        ScrollMainWindowToTile(crate::tile_type::TileIndex, bool),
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
    thread_local! {
        static OPEN: Cell<Option<(WindowClass, WindowNumber)>> = const { Cell::new(None) };
    }
    /// Say that the one window that is open is `window`.
    pub(crate) fn set_open(window: Option<(WindowClass, WindowNumber)>) {
        OPEN.set(window);
    }
    extern "C" fn is_window_open(cls: u16, number: i32) -> u8 {
        let asked = (
            WindowClass::from_underlying(cls),
            WindowNumber::from_base(number),
        );
        u8::from(OPEN.get() == Some(asked))
    }
    extern "C" fn reset_object_to_place() {
        push(Effect::ResetObjectToPlace);
    }
    extern "C" fn scroll_main_window_to_tile(tile: u32, instant: bool) {
        push(Effect::ScrollMainWindowToTile(
            crate::tile_type::TileIndex::from_base(tile),
            instant,
        ));
    }
    type Walk = (&'static [Option<Viewport>], Option<fn()>);
    thread_local! {
        /// The viewports of the windows from back to front, none for a window without one, and
        /// what is called where the walk begins.
        static VIEWPORTS: Cell<Walk> =
            const { Cell::new((&[], None)) };
    }
    /// Give this thread's windows, from back to front, these viewports. `observe` is called as
    /// each walk over them begins, which is where a sound with a place is played. Neither adds
    /// to the recorded calls; without a call of this there are no windows.
    pub(crate) fn set_viewports(viewports: &'static [Option<Viewport>], observe: Option<fn()>) {
        VIEWPORTS.set((viewports, observe));
    }
    /// A window is named by the address of its entry in the list.
    extern "C" fn window_from_back(previous: *const Window) -> *const Window {
        let (viewports, observe) = VIEWPORTS.get();
        let windows = viewports.as_ptr_range();
        let next = if previous.is_null() {
            if let Some(observe) = observe {
                observe();
            }
            windows.start
        } else {
            previous.cast::<Option<Viewport>>().wrapping_add(1)
        };
        if next == windows.end {
            std::ptr::null()
        } else {
            next.cast()
        }
    }
    extern "C" fn window_viewport(window: *const Window) -> *const Viewport {
        let mut windows = VIEWPORTS.get().0.iter();
        let window = windows.find(|entry| std::ptr::eq(std::ptr::from_ref(*entry).cast(), window));
        let viewport = window.expect("a window of the list").as_ref();
        viewport.map_or(std::ptr::null(), std::ptr::from_ref)
    }
    extern "C" fn get_main_window() -> *mut Window {
        unreachable!("no test has a main window")
    }
    static WINDOWS: Services = Services {
        close_window_by_class,
        close_window_by_id,
        delete_newgrf_inspect_window,
        get_main_window,
        invalidate_newgrf_inspect_window,
        invalidate_window_classes_data,
        invalidate_window_data,
        is_window_open,
        reset_object_to_place,
        scroll_main_window_to_tile,
        set_window_classes_dirty,
        set_window_dirty,
        set_window_widget_dirty,
        window_from_back,
        window_viewport,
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
