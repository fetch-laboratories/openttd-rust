/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Window functions not directly related to making/drawing windows (`window_func.h`).
//!
//! These are the functions that other modules call. Each walks the list of windows (`window/list.rs`)
//! and may enter handlers of windows, which can reenter game state and change the list, so no Rust
//! borrow spans a call. Call sites write the original's default arguments out.
//!
//! The native table carries the two entries of `newgrf_debug.rs`, whose windows are C++. It is
//! bound once for the process.

use crate::company_type::{CompanyID, Owner};
use crate::game_state::ServiceSlot;
use crate::services_assert::native_assert;
use crate::statusbar_gui::StatusBarInvalidate;
use crate::vehicle_gui::VehicleInvalidateWindowData;
use crate::vehicle_type::VehicleID;
use crate::viewport::highlight::THD;
use crate::viewport_type::{Viewport, ViewportRef};
use crate::window::list::windows_from_back;
use crate::window::rust_window::assert_none_borrowed;
use crate::window_gui::{WindowFlag, WindowRef};
use crate::window_openers::init_news_item_structs;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};
#[cfg(test)]
use testing::{Effect, note};

crate::abi::service_table! {
    fn abi_service_table;
    /// Native window services.
    "OpenTTDWindowServices" ["window"] => pub struct Services {
        /// `DeleteNewGRFInspectWindow(feature, index)`.
        pub delete_newgrf_inspect_window: extern "C" fn(u8, u32),
        /// `InvalidateNewGRFInspectWindow(feature, index)`.
        pub invalidate_newgrf_inspect_window: extern "C" fn(u8, u32),
    }
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: Bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// Bind the native table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_window_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// The open windows of a class and number, from the back to the front.
fn windows_by_id(cls: WindowClass, number: WindowNumber) -> impl Iterator<Item = WindowRef> {
    windows_from_back().filter(move |w| w.window_class() == cls && w.window_number() == number)
}

/// The open windows of a class, from the back to the front.
fn windows_by_class(cls: WindowClass) -> impl Iterator<Item = WindowRef> {
    windows_from_back().filter(move |w| w.window_class() == cls)
}

/// `SetWindowDirty`: mark window as dirty (in need of repainting), by its class and its number in
/// that class.
pub fn set_window_dirty(cls: WindowClass, number: WindowNumber) {
    #[cfg(test)]
    note(Effect::SetWindowDirty(cls, number));
    for w in windows_by_id(cls, number) {
        w.set_dirty();
    }
}

/// `SetWindowWidgetDirty`: mark a particular widget in a particular window as dirty (in need of
/// repainting).
pub(crate) fn set_window_widget_dirty(
    cls: WindowClass,
    number: WindowNumber,
    widget_index: WidgetID,
) {
    #[cfg(test)]
    note(Effect::SetWindowWidgetDirty(cls, number, widget_index));
    for w in windows_by_id(cls, number) {
        w.set_widget_dirty(widget_index);
    }
}

/// `SetWindowClassesDirty`: mark all windows of a particular class as dirty (in need of
/// repainting).
pub(crate) fn set_window_classes_dirty(cls: WindowClass) {
    #[cfg(test)]
    note(Effect::SetWindowClassesDirty(cls));
    for w in windows_by_class(cls) {
        w.set_dirty();
    }
}

/// `InvalidateWindowData`: mark window data of the window of a given class and specific window
/// number as invalid (in need of re-computing).
///
/// Unless `gui_scope` is set, the invalidation is not considered to be called from GUI scope. That
/// means only a part of invalidation is executed immediately. The rest is scheduled for the next
/// redraw. The asynchronous execution is important to prevent GUI code being executed from command
/// scope. When not in GUI-scope:
/// - `OnInvalidateData()` may not do test-runs on commands, as they might affect the execution of
///   the command which triggered the invalidation. (town rating and such)
/// - `OnInvalidateData()` may not rely on `_current_company == _local_company`. This implies that
///   no `NewGRF` callbacks may be run.
///
/// However, when invalidations are scheduled, then multiple calls may be scheduled before
/// execution starts. Earlier scheduled invalidations may be called with invalidation-data, which is
/// already invalid at the point of execution. That means some stuff requires to be executed
/// immediately in command scope, while not everything may be executed in command scope. While
/// GUI-scope calls have no restrictions on what they may do, they cannot assume the game to still
/// be in the state when the invalidation was scheduled; passed IDs may have got invalid in the mean
/// time.
///
/// Finally, note that invalidations triggered from commands or the game loop result in
/// `OnInvalidateData()` being called twice. Once in command-scope, once in GUI-scope. So make sure
/// to not process differential-changes twice.
pub fn invalidate_window_data(cls: WindowClass, number: WindowNumber, data: i32, gui_scope: bool) {
    #[cfg(test)]
    note(Effect::InvalidateWindowData(cls, number, data, gui_scope));
    assert_none_borrowed();
    for w in windows_by_id(cls, number) {
        w.invalidate_data(data, gui_scope);
    }
}

/// `InvalidateWindowClassesData`: mark window data of all windows of a given class as invalid (in
/// need of re-computing). See [`invalidate_window_data`] for details on GUI-scope vs.
/// command-scope.
pub fn invalidate_window_classes_data(cls: WindowClass, data: i32, gui_scope: bool) {
    #[cfg(test)]
    note(Effect::InvalidateWindowClassesData(cls, data, gui_scope));
    assert_none_borrowed();
    for w in windows_by_class(cls) {
        w.invalidate_data(data, gui_scope);
    }
}

/// `CallWindowGameTickEvent`: dispatch `OnGameTick` event over all windows.
pub(crate) fn call_window_game_tick_event() {
    #[cfg(test)]
    note(Effect::CallWindowGameTickEvent);
    for w in windows_from_back() {
        w.on_game_tick();
    }
}

/// The body of `CloseWindowById`.
fn close_by_id(cls: WindowClass, number: WindowNumber, force: bool, data: i32) {
    assert_none_borrowed();
    if let Some(w) = find_window_by_id(cls, number)
        && (force || !w.flags().test(WindowFlag::Sticky))
    {
        w.close(data);
    }
}

/// `CloseWindowById`: close a window by its class and window number (if it is open). `force` forces
/// closing; if false don't close when stickied.
pub fn close_window_by_id(cls: WindowClass, number: WindowNumber, force: bool, data: i32) {
    #[cfg(test)]
    note(Effect::CloseWindowById(cls, number, force, data));
    close_by_id(cls, number, force, data);
}

/// The body of `CloseWindowByClass`.
pub(crate) fn close_by_class(cls: WindowClass, data: i32) {
    assert_none_borrowed();
    // Note: the container remains stable, even when deleting windows.
    for w in windows_by_class(cls) {
        w.close(data);
    }
}

/// `CloseWindowByClass`: close all windows of a given class.
pub fn close_window_by_class(cls: WindowClass, data: i32) {
    #[cfg(test)]
    note(Effect::CloseWindowByClass(cls, data));
    close_by_class(cls, data);
}

/// `CloseCompanyWindows`: close all windows of a company. We identify windows of a company by
/// looking at the caption colour. If it is equal to the company ID then we say the window belongs
/// to the company and should be closed.
pub(crate) fn close_company_windows(id: CompanyID) {
    #[cfg(test)]
    note(Effect::CloseCompanyWindows(id));
    assert_none_borrowed();
    // Note: the container remains stable, even when deleting windows.
    for w in windows_from_back() {
        if w.owner() == id {
            w.close(0);
        }
    }

    // Also delete the company specific windows that don't have a company-colour.
    close_by_id(WindowClass::WC_BUY_COMPANY, id.into(), true, 0);
}

/// `HideVitalWindows`: close all always on-top windows to get an empty screen.
pub(crate) fn hide_vital_windows() {
    #[cfg(test)]
    note(Effect::HideVitalWindows);
    let number = WindowNumber::from_base(0);
    close_by_id(WindowClass::WC_MAIN_TOOLBAR, number, true, 0);
    close_by_id(WindowClass::WC_STATUS_BAR, number, true, 0);
}

/// `ChangeWindowOwner`: change the owner of all the windows one company can take over from another
/// company in the case of a company merger. Do not change ownership of windows that need to be
/// deleted once takeover is complete.
pub(crate) fn change_window_owner(old_owner: Owner, new_owner: Owner) {
    #[cfg(test)]
    note(Effect::ChangeWindowOwner(old_owner, new_owner));
    for w in windows_from_back() {
        if w.owner() != old_owner {
            continue;
        }

        match w.window_class() {
            WindowClass::WC_COMPANY_COLOUR
            | WindowClass::WC_FINANCES
            | WindowClass::WC_STATION_LIST
            | WindowClass::WC_TRAINS_LIST
            | WindowClass::WC_ROADVEH_LIST
            | WindowClass::WC_SHIPS_LIST
            | WindowClass::WC_AIRCRAFT_LIST
            | WindowClass::WC_BUY_COMPANY
            | WindowClass::WC_COMPANY
            | WindowClass::WC_COMPANY_INFRASTRUCTURE
            // Changing owner would also require changing WindowDesc, which is not possible; however
            // keeping the old one crashes because of missing widgets etc.. See ShowOrdersWindow().
            | WindowClass::WC_VEHICLE_ORDERS => {}

            _ => w.set_owner(new_owner),
        }
    }
}

/// `ChangeVehicleViewports`: switches viewports following vehicles, which get autoreplaced.
pub(crate) fn change_vehicle_viewports(from_index: VehicleID, to_index: VehicleID) {
    #[cfg(test)]
    note(Effect::ChangeVehicleViewports(from_index, to_index));
    for w in windows_from_back() {
        if let Some(vp) = w.viewport()
            && vp.follow_vehicle() == from_index
        {
            vp.set_follow_vehicle(to_index);
            w.set_dirty();
        }
    }
}

/// `ChangeVehicleWindow`: assign a vehicle window of the class `window_class` a new vehicle.
fn change_vehicle_window(window_class: WindowClass, from_index: VehicleID, to_index: VehicleID) {
    let from = WindowNumber::from(from_index);
    if let Some(w) = find_window_by_id(window_class, from) {
        // Update window_number
        let to = WindowNumber::from(to_index);
        w.set_window_number(to);
        if let Some(vp) = w.viewport() {
            vp.set_follow_vehicle(to_index);
        }

        // Update vehicle drag data
        if THD.window_class() == window_class && THD.window_number() == from {
            THD.set_window_number(to);
        }

        // Notify the window.
        w.invalidate_data(
            VehicleInvalidateWindowData::VIWD_AUTOREPLACE.to_underlying(),
            false,
        );
    }
}

/// `ChangeVehicleViewWindow` (`vehicle_gui.cpp`): report a change in vehicle IDs (due to autoreplace)
/// to affected vehicle windows.
pub(crate) fn change_vehicle_view_window(from_index: VehicleID, to_index: VehicleID) {
    for window_class in [
        WindowClass::WC_VEHICLE_VIEW,
        WindowClass::WC_VEHICLE_ORDERS,
        WindowClass::WC_VEHICLE_REFIT,
        WindowClass::WC_VEHICLE_DETAILS,
        WindowClass::WC_VEHICLE_TIMETABLE,
    ] {
        change_vehicle_window(window_class, from_index, to_index);
    }
}

/// `FindWindowById`: find a window by its class and window number.
#[must_use]
pub fn find_window_by_id(cls: WindowClass, number: WindowNumber) -> Option<WindowRef> {
    windows_by_id(cls, number).next()
}

/// `FindWindowByClass`: find any window by its class. Useful when searching for a window that uses
/// the window number as a `WindowClass`, like `WC_SEND_NETWORK_MSG`.
#[must_use]
pub fn find_window_by_class(cls: WindowClass) -> Option<WindowRef> {
    windows_by_class(cls).next()
}

/// `GetMainWindow`: get the main window, i.e. `FindWindowById(WC_MAIN_WINDOW, 0)`. If the main
/// window is not available, this function will trigger an assert.
///
/// # Panics
/// The main window is closed.
#[must_use]
pub fn get_main_window() -> WindowRef {
    let w = find_window_by_id(WindowClass::WC_MAIN_WINDOW, WindowNumber::from_base(0));
    native_assert!(w.is_some());
    w.expect("the main window is open")
}

/// The viewports of `Window::IterateFromBack()`, without the windows that have none, each
/// copied as it is reached.
pub(crate) fn viewports_from_back() -> impl Iterator<Item = Viewport> {
    #[cfg(test)]
    testing::walk_begins();
    windows_from_back()
        .filter_map(WindowRef::viewport)
        .map(ViewportRef::get)
}

/// `DeleteAllMessages` (`news_gui.cpp`): delete all messages and close their corresponding window (if
/// any).
pub fn delete_all_messages() {
    let first = WindowNumber::from_base(0);
    init_news_item_structs();
    // invalidate the statusbar
    let deleted = StatusBarInvalidate::SBI_NEWS_DELETED.to_underlying().into();
    invalidate_window_data(WindowClass::WC_STATUS_BAR, first, deleted, false);
    // invalidate the message history
    invalidate_window_data(WindowClass::WC_MESSAGE_HISTORY, first, 0, false);
    // close newspaper or general message window if shown
    close_window_by_id(WindowClass::WC_NEWS_WINDOW, first, true, 0);
}

/// `DeleteAllMessages`, for the main window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_delete_all_messages() {
    delete_all_messages();
}

/// What tests see of the calls of this module, and windows for them. Shared by the tests of every
/// caller.
#[cfg(test)]
pub(crate) mod testing {
    use super::{Services, find_window_by_id, openttd_rust_window_bind};
    use crate::company_type::{CompanyID, Owner};
    use crate::geometry_type::Rect;
    use crate::newgrf::GrfSpecFeature;
    use crate::services::ByteSpan;
    use crate::settings_internal::WindowPreferences;
    use crate::test_tables::noop0;
    use crate::vehicle_type::VehicleID;
    use crate::viewport_type::Viewport;
    use crate::window::desc::{WindowDefaultFlags, WindowDesc, WindowPosition};
    use crate::window::list;
    use crate::window_gui::{
        Services as SystemServices, WindowHandlerTable, WindowRecord, WindowRef,
        openttd_rust_window_system_bind,
    };
    use crate::window_type::{WidgetID, WindowClass, WindowNumber};
    use std::cell::{Cell, RefCell};

    /// One call of a function of this module, in the order the code under test made it.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(crate) enum Effect {
        CallWindowGameTickEvent,
        ChangeVehicleViewports(VehicleID, VehicleID),
        ChangeWindowOwner(Owner, Owner),
        CloseCompanyWindows(CompanyID),
        CloseConstructionWindows,
        CloseWindowByClass(WindowClass, i32),
        CloseWindowById(WindowClass, WindowNumber, bool, i32),
        DeleteNewGRFInspectWindow(GrfSpecFeature, u32),
        HideVitalWindows,
        InvalidateNewGRFInspectWindow(GrfSpecFeature, u32),
        InvalidateWindowClassesData(WindowClass, i32, bool),
        InvalidateWindowData(WindowClass, WindowNumber, i32, bool),
        ReInitAllWindows(bool),
        SetWindowClassesDirty(WindowClass),
        SetWindowDirty(WindowClass, WindowNumber),
        SetWindowWidgetDirty(WindowClass, WindowNumber, WidgetID),
        StopGlobalFollowVehicle(VehicleID),
    }

    thread_local! {
        static EFFECTS: RefCell<Vec<Effect>> = const { RefCell::new(Vec::new()) };
        static OBSERVER: Cell<Option<fn(&Effect)>> = const { Cell::new(None) };
    }
    /// Record a call where the module begins with it.
    pub(crate) fn note(effect: Effect) {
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

    extern "C" fn delete_newgrf_inspect_window(feature: u8, index: u32) {
        note(Effect::DeleteNewGRFInspectWindow(
            GrfSpecFeature::from_underlying(feature),
            index,
        ));
    }
    extern "C" fn invalidate_newgrf_inspect_window(feature: u8, index: u32) {
        note(Effect::InvalidateNewGRFInspectWindow(
            GrfSpecFeature::from_underlying(feature),
            index,
        ));
    }
    /// A window of a test.
    #[repr(C)]
    struct TestWindow {
        /// Where a `Window` has its vtable pointer.
        vtable: usize,
        /// What the code under test sees.
        record: WindowRecord,
        viewport: Option<Viewport>,
    }
    thread_local! {
        /// What is called where a walk over the viewports begins.
        static WALK_OBSERVER: Cell<Option<fn()>> = const { Cell::new(None) };
    }
    /// A description of windows of a class, with nothing that a player can keep.
    pub(crate) const fn description(cls: WindowClass) -> WindowDesc {
        WindowDesc {
            preferences: WindowPreferences {
                pref_sticky: false,
                pref_width: 0,
                pref_height: 0,
            },
            default_pos: WindowPosition::WDP_AUTO,
            flags: WindowDefaultFlags::EMPTY,
            cls,
            parent_cls: WindowClass::WC_NONE,
            default_width_trad: 0,
            default_height_trad: 0,
            ini_key: ByteSpan::EMPTY,
            nwid_parts: std::ptr::null(),
            nwid_part_count: 0,
            hotkeys: std::ptr::null(),
        }
    }
    /// Open a window in front of the others, at a place on the screen. Without a call of this
    /// there are no windows. It is never freed, but by a `destroy` that frees it itself.
    #[expect(unsafe_code, reason = "names the members of a leaked window")]
    pub(crate) fn open_window(
        cls: WindowClass,
        number: WindowNumber,
        place: Rect,
        viewport: Option<Viewport>,
        handler: &'static WindowHandlerTable,
    ) -> WindowRef {
        bind();
        let record = WindowRecord {
            left: place.left,
            top: place.top,
            width: place.right - place.left,
            height: place.bottom - place.top,
            window_number: number,
            window_class: cls,
            ..WindowRecord::new(handler, Box::leak(Box::new(description(cls))))
        };
        let window = Box::into_raw(Box::new(TestWindow {
            vtable: 0,
            record,
            viewport,
        }));
        // SAFETY: The window is not freed, and only the code under test changes it, through the
        // addresses taken here.
        let w = unsafe {
            (*window).record.viewport = match &mut (*window).viewport {
                Some(viewport) => viewport,
                None => std::ptr::null_mut(),
            };
            WindowRef::new(&raw mut (*window).record)
        };
        list::push_front(w);
        w
    }
    /// Open the main window, whose view follows no vehicle, unless it is open: a vehicle that goes
    /// looks at it.
    pub(crate) fn open_main_window() {
        let (cls, number) = (WindowClass::WC_MAIN_WINDOW, WindowNumber::from_base(0));
        if find_window_by_id(cls, number).is_none() {
            let nowhere = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            let view = crate::viewport::testing::view(nowhere);
            open_window(cls, number, nowhere, Some(view), &NO_HANDLER);
        }
    }
    /// Take every window out of the list.
    fn forget_windows() {
        for w in list::windows_from_back() {
            list::remove(w);
        }
    }
    /// Make `window` the one window that is open, or none, with nothing in it.
    pub(crate) fn set_open(window: Option<(WindowClass, WindowNumber)>) {
        forget_windows();
        if let Some((cls, number)) = window {
            let nowhere = Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            open_window(cls, number, nowhere, None, &NO_HANDLER);
        }
    }
    /// Close a window. Its record stays alive, as until the next `InputLoop`, and none of its
    /// callbacks is called.
    pub(crate) fn close_window(w: WindowRef) {
        w.set_closed(true);
    }
    /// Called where a walk over the viewports begins.
    pub(super) fn walk_begins() {
        if let Some(observe) = WALK_OBSERVER.get() {
            observe();
        }
    }
    /// Give the open windows, from back to front, these viewports and nothing else. `observe`
    /// is called as each walk over them begins, which is where a sound with a place is played.
    /// Neither adds to the recorded calls.
    pub(crate) fn set_viewports(viewports: &[Option<Viewport>], observe: Option<fn()>) {
        forget_windows();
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

    static WINDOWS: Services = Services {
        delete_newgrf_inspect_window,
        invalidate_newgrf_inspect_window,
    };

    /// The window system's calls to C++ do nothing.
    static SYSTEM: SystemServices = SystemServices {
        edit_box_gained_focus: noop0,
        edit_box_lost_focus: noop0,
        ..SystemServices::TEST_TABLE
    };

    /// Bind the recording table, and one for what the bodies of this module call in C++.
    #[expect(unsafe_code, reason = "binds tables that live for the process")]
    pub(crate) fn bind() {
        // SAFETY: Both are statics.
        unsafe {
            openttd_rust_window_bind(&raw const WINDOWS);
            openttd_rust_window_system_bind(&raw const SYSTEM);
        }
        crate::viewport::testing::bind_window_openers();
    }

    /// [`bind`]; return and clear this thread's recorded calls.
    pub(crate) fn take() -> Vec<Effect> {
        bind();
        EFFECTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{NO_HANDLER, open_window};
    use super::{THD, change_vehicle_view_window};
    use crate::geometry_type::Rect;
    use crate::vehicle_gui::VehicleInvalidateWindowData;
    use crate::vehicle_type::VehicleID;
    use crate::viewport::testing::view;
    use crate::window_gui::{WindowHandlerTable, WindowRecord, WindowRef};
    use crate::window_type::{WindowClass, WindowNumber};
    use std::cell::RefCell;

    thread_local! {
        /// The number and the notice of each window that is notified, without GUI scope or with it.
        static NOTICES: RefCell<Vec<(WindowNumber, i32, bool)>> = const { RefCell::new(Vec::new()) };
    }

    extern "C" fn on_invalidate_data(w: *mut WindowRecord, data: i32, gui_scope: u8) {
        let number = WindowRef::new(w).window_number();
        NOTICES.with_borrow_mut(|notices| notices.push((number, data, gui_scope != 0)));
    }
    static HANDLER: WindowHandlerTable = WindowHandlerTable {
        on_invalidate_data,
        ..WindowHandlerTable::TEST_TABLE
    };

    /// `ChangeVehicleViewWindow`: a window of each of the five classes takes the new vehicle, with
    /// what its view follows, and hears of it. A drag moves on only if it began in such a window.
    #[test]
    fn the_windows_of_a_replaced_vehicle_take_the_new_one() {
        const OLD: VehicleID = VehicleID::from_base(3);
        const NEW: VehicleID = VehicleID::from_base(8);
        let nowhere = Rect::default();
        let classes = [
            WindowClass::WC_VEHICLE_VIEW,
            WindowClass::WC_VEHICLE_ORDERS,
            WindowClass::WC_VEHICLE_REFIT,
            WindowClass::WC_VEHICLE_DETAILS,
            WindowClass::WC_VEHICLE_TIMETABLE,
        ];
        let open = |number| {
            classes.map(|class| {
                // Only the vehicle's view has a viewport in the game. Here each has one, since the
                // original looks for it in each.
                open_window(class, number, nowhere, Some(view(nowhere)), &HANDLER)
            })
        };
        for (class, dragged, moved) in [
            (WindowClass::WC_VEHICLE_ORDERS, OLD, NEW),
            (
                WindowClass::WC_VEHICLE_ORDERS,
                VehicleID::from_base(4),
                VehicleID::from_base(4),
            ),
            (WindowClass::WC_STATION_VIEW, OLD, OLD),
        ] {
            super::testing::set_open(None);
            let windows = open(OLD.into());
            let others = open(VehicleID::from_base(5).into());
            let station = open_window(
                WindowClass::WC_STATION_VIEW,
                OLD.into(),
                nowhere,
                None,
                &NO_HANDLER,
            );
            THD.set_window_class(class);
            THD.set_window_number(dragged.into());

            change_vehicle_view_window(OLD, NEW);

            assert_eq!(windows.map(WindowRef::window_number), [NEW.into(); 5]);
            assert_eq!(
                windows.map(|w| w.viewport_data().follow_vehicle()),
                [NEW; 5]
            );
            let notice = VehicleInvalidateWindowData::VIWD_AUTOREPLACE.to_underlying();
            assert_eq!(NOTICES.take(), [(NEW.into(), notice, false); 5]);
            assert!(
                others
                    .iter()
                    .all(|w| w.window_number() == VehicleID::from_base(5).into())
            );
            assert_eq!(station.window_number(), OLD.into());
            assert_eq!(THD.window_number(), moved.into());
        }
    }
}
