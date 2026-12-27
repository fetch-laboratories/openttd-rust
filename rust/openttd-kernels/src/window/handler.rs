/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What a window that is Rust answers: [`WindowHandler`], one method for each callback of the
//! original's class `Window`, and the table through which the window system and C++ call them.
//!
//! `rust_window.rs` describes how such a window is written.

use super::rust_window::receiver;
use crate::geometry_type::{Point, Rect};
use crate::services::ByteSpan;
use crate::services_assert::not_reached;
use crate::strings_type::StringID;
use crate::tile_type::TileIndex;
use crate::tilehighlight_type::{ViewportDragDropSelectionProcess, ViewportPlaceMethod};
use crate::vehicle_type::VehicleID;
use crate::window_gui::{
    TooltipCloseCondition, WidgetSize, WindowHandlerTable, WindowRecord, WindowRef,
};
use crate::window_type::{EventState, WidgetID, WindowNumber};
use std::ffi::c_void;
use std::marker::PhantomData;

/// The callbacks of a window. `self` is the window's own data, and `w` the window.
///
/// The default of each is the body of the original's `Window`. A window that extends one calls it
/// by its name on `w`, as `w.base_close()` or `w.draw_widgets()`, where the original names the
/// base class. `GetFocusedTextbuf`, `GetTextBoundingRect` and `GetTextCharacterAtPosition` are
/// missing: only the driver of macOS, which is no supported system, called them.
pub trait WindowHandler: Sized + 'static {
    /// `Close`: hide the window and all its child windows, and mark them for a later deletion.
    /// `data` is what the caller of `CloseWindowById` passed.
    fn close(&self, w: WindowRef, _data: i32) {
        w.base_close();
    }

    /// `OnInit`: notification that the nested widget tree gets initialized. The event can be used
    /// to perform general computations.
    fn on_init(&self, _w: WindowRef) {}

    /// `OnInitialPosition`: compute the initial position of the window. `sm_width` and `sm_height`
    /// are its smallest size. Returns the position of the top-left corner.
    fn on_initial_position(
        &self,
        w: WindowRef,
        sm_width: i16,
        sm_height: i16,
        window_number: WindowNumber,
    ) -> Point {
        w.base_on_initial_position(sm_width, sm_height, window_number)
    }

    /// `FindWindowPlacementAndResize`: resize window towards the default size, and move it where
    /// it is visible.
    fn find_window_placement_and_resize(
        &self,
        w: WindowRef,
        def_width: i32,
        def_height: i32,
        allow_resize: bool,
    ) {
        w.base_find_window_placement_and_resize(def_width, def_height, allow_resize);
    }

    /// `OnPaint`: the window must be repainted. This should not change any state, it should only
    /// use drawing functions.
    fn on_paint(&self, w: WindowRef) {
        w.draw_widgets();
    }

    /// `DrawWidget`: draw the contents of a nested widget, which occupies the rectangle `r`. This
    /// may not change any state, it may only use drawing functions.
    fn draw_widget(&self, _w: WindowRef, _r: Rect, _widget: WidgetID) {}

    /// `UpdateWidgetSize`: update size and resize step of a widget in the window.
    ///
    /// After retrieval of the minimal size and the resize-steps of a widget, this function is
    /// called to allow further refinement, typically by computing the real maximal size of the
    /// content. Afterwards, `size.size` is taken to be the minimal size of the widget and
    /// `size.resize` is taken to contain the resize steps. `size.padding` contains the amount of
    /// padding between the content and the edge of the widget. This should be added to the returned
    /// size.
    fn update_widget_size(&self, _w: WindowRef, _widget: WidgetID, _size: &mut WidgetSize) {}

    /// `GetWidgetString`: get the raw string for a widget, to which `stringid` is assigned.
    ///
    /// Calls to this function are also made during initialization to measure the size (that is as
    /// part of `init_nested`), during drawing, and while re-initializing the window. Only for
    /// widgets that render text initializing is requested.
    fn get_widget_string(&self, _w: WindowRef, _widget: WidgetID, stringid: StringID) -> Vec<u8> {
        WindowRef::base_get_widget_string(stringid)
    }

    /// `OnFocus`: the window has gained focus.
    fn on_focus(&self, w: WindowRef) {
        w.base_on_focus();
    }

    /// `OnFocusLost`: the window has lost focus. `closing` is true iff it has lost focus in the
    /// process of closing.
    fn on_focus_lost(&self, w: WindowRef, _closing: bool) {
        w.base_on_focus_lost();
    }

    /// `GetCaretPosition`: get the current caret position if an edit box has the focus. Returns the
    /// top-left location of the caret, relative to the window.
    fn get_caret_position(&self, w: WindowRef) -> Point {
        w.base_get_caret_position()
    }

    /// `InsertTextString`: insert a text string at the cursor position into the edit box widget
    /// `wid`. `marked` is set if an input method composes the text, and `caret` is the place in it
    /// where the caret goes.
    fn insert_text_string(
        &self,
        w: WindowRef,
        wid: WidgetID,
        str: &[u8],
        marked: bool,
        caret: Option<usize>,
    ) {
        w.base_insert_text_string(wid, str, marked, caret);
    }

    /// `OnKeyPress`: a key has been pressed. `key` is the Unicode value of the key, and `keycode`
    /// the untranslated key code including shift state. Returns `ES_HANDLED` if the key press has
    /// been handled and no other window should receive the event.
    fn on_key_press(&self, _w: WindowRef, _key: u32, _keycode: u16) -> EventState {
        EventState::ES_NOT_HANDLED
    }

    /// `OnHotkey`: a hotkey has been pressed. `hotkey` is by default a widget index of a button or
    /// editbox. Returns `ES_HANDLED` if the key press has been handled, and the hotkey is not
    /// unavailable for some reason.
    fn on_hotkey(&self, w: WindowRef, hotkey: i32) -> EventState {
        w.base_on_hotkey(hotkey)
    }

    /// `OnCTRLStateChange`: the state of the control key has changed. Returns `ES_HANDLED` if the
    /// change has been handled and no other window should receive the event.
    fn on_ctrl_state_change(&self, _w: WindowRef) -> EventState {
        EventState::ES_NOT_HANDLED
    }

    /// `OnClick`: a click with the left mouse button has been made on the window. `pt` is the point
    /// inside the window that has been clicked, and `click_count` the number of fast consecutive
    /// clicks at same position.
    fn on_click(&self, _w: WindowRef, _pt: Point, _widget: WidgetID, _click_count: i32) {}

    /// `OnRightClick`: a click with the right mouse button has been made on the window. Returns
    /// whether the click was actually handled, i.e. do not show a tooltip or close the window.
    fn on_right_click(&self, _w: WindowRef, _pt: Point, _widget: WidgetID) -> bool {
        false
    }

    /// `OnTooltip`: event to display a custom tooltip. Returns whether it was shown; if not, the
    /// tooltip of the widget is.
    fn on_tooltip(
        &self,
        _w: WindowRef,
        _pt: Point,
        _widget: WidgetID,
        _close_cond: TooltipCloseCondition,
    ) -> bool {
        false
    }

    /// `OnMouseDrag`: an 'object' is being dragged at the provided position, highlight the target
    /// if possible.
    fn on_mouse_drag(&self, _w: WindowRef, _pt: Point, _widget: WidgetID) {}

    /// `OnDragDrop`: a dragged 'object' has been released.
    fn on_drag_drop(&self, _w: WindowRef, _pt: Point, _widget: WidgetID) {}

    /// `OnScroll`: handle the request for (viewport) scrolling. `delta` is how much must be
    /// scrolled.
    fn on_scroll(&self, _w: WindowRef, _delta: Point) {}

    /// `OnScrollbarScroll`: notify window that a scrollbar position has been updated.
    fn on_scrollbar_scroll(&self, _w: WindowRef, _widget: WidgetID) {}

    /// `OnMouseOver`: the mouse is currently moving over the window or has just moved outside of
    /// the window: then `pt` is (-1, -1), and `widget` 0.
    fn on_mouse_over(&self, _w: WindowRef, _pt: Point, _widget: WidgetID) {}

    /// `OnMouseWheel`: the mouse wheel has been turned, by `wheel` over `widget`.
    fn on_mouse_wheel(&self, _w: WindowRef, _wheel: i32, _widget: WidgetID) {}

    /// `OnMouseLoop`: called for every mouse loop run, which is at least once per (game) tick.
    fn on_mouse_loop(&self, _w: WindowRef) {}

    /// `OnGameTick`: called once per (game) tick.
    fn on_game_tick(&self, _w: WindowRef) {}

    /// `OnRealtimeTick`: called periodically. `delta_ms` is the time since the last call.
    fn on_realtime_tick(&self, _w: WindowRef, _delta_ms: u32) {}

    /// `OnTimeout`: called when this window's timeout has been reached.
    fn on_timeout(&self, _w: WindowRef) {}

    /// `OnResize`: called after the window got resized. For nested windows with a viewport, call
    /// `update_viewport_coordinates` of its widget.
    fn on_resize(&self, _w: WindowRef) {}

    /// `OnDropdownSelect`: a dropdown option associated to this window has been selected. `widget`
    /// is the button that the dropdown is associated with, and `index` the element that is
    /// selected.
    fn on_dropdown_select(
        &self,
        _w: WindowRef,
        _widget: WidgetID,
        _index: i32,
        _click_result: i32,
    ) {
    }

    /// `OnDropdownClose`: a dropdown window associated to this window has been closed. `pt` is the
    /// point inside the window the mouse resides on after closure, and `instant_close` whether the
    /// dropdown was configured to close on mouse up.
    fn on_dropdown_close(
        &self,
        w: WindowRef,
        pt: Point,
        widget: WidgetID,
        index: i32,
        click_result: i32,
        instant_close: bool,
    ) {
        w.base_on_dropdown_close(pt, widget, index, click_result, instant_close);
    }

    /// `OnEditboxChanged`: the text in an editbox has been edited.
    fn on_editbox_changed(&self, _w: WindowRef, _widget: WidgetID) {}

    /// `OnQueryTextFinished`: the query window opened from this window has closed. `str` is the
    /// new value of the string, none if the window was cancelled, or an empty string when the
    /// default button was pressed, i.e. `StringID` is `STR_NULL`.
    fn on_query_text_finished(&self, _w: WindowRef, _str: Option<&[u8]>) {}

    /// `OnInvalidateData`: some data on this window has become invalid. `data` tells what changed,
    /// and `gui_scope` whether the call is done from GUI scope: you may not do everything when not
    /// in GUI scope. See [`crate::window_func::invalidate_window_data`] for details.
    fn on_invalidate_data(&self, _w: WindowRef, _data: i32, _gui_scope: bool) {}

    /// `OnPlaceObject`: the user clicked some place on the map when a tile highlight mode has been
    /// set. `pt` is the exact point on the map that has been clicked.
    fn on_place_object(&self, _w: WindowRef, _pt: Point, _tile: TileIndex) {}

    /// `OnVehicleSelect(v)`: the user clicked on a vehicle while `HT_VEHICLE` has been set. Returns
    /// whether the click was handled.
    fn on_vehicle_select(&self, _w: WindowRef, _v: VehicleID) -> bool {
        false
    }

    /// `OnVehicleSelect(begin, end)`: the user clicked on a vehicle while `HT_VEHICLE` has been
    /// set, and these share the click. Returns whether it was handled.
    fn on_vehicles_select(&self, _w: WindowRef, _vehicles: &[VehicleID]) -> bool {
        false
    }

    /// `OnPlaceObjectAbort`: the user cancelled a tile highlight mode that has been set.
    fn on_place_object_abort(&self, _w: WindowRef) {}

    /// `OnPlaceDrag`: the user is dragging over the map when the tile highlight mode has been set.
    /// `pt` is the exact point on the map where the mouse is.
    fn on_place_drag(
        &self,
        _w: WindowRef,
        _select_method: ViewportPlaceMethod,
        _select_proc: ViewportDragDropSelectionProcess,
        _pt: Point,
    ) {
    }

    /// `OnPlaceMouseUp`: the user has dragged over the map when the tile highlight mode has been
    /// set. `pt` is the exact point on the map where the mouse was released.
    fn on_place_mouse_up(
        &self,
        _w: WindowRef,
        _select_method: ViewportPlaceMethod,
        _select_proc: ViewportDragDropSelectionProcess,
        _pt: Point,
        _start_tile: TileIndex,
        _end_tile: TileIndex,
    ) {
    }

    /// `OnPlacePresize`: the user moves over the map when a tile highlight mode has been set when
    /// the special mouse mode has been set to `PRESIZE` mode. An example of this is the tile
    /// highlight for dock building. `tile` is the tile over which the mouse is.
    fn on_place_presize(&self, _w: WindowRef, _pt: Point, _tile: TileIndex) {}

    /// `IsNewGRFInspectable`: is the data related to this window `NewGRF` inspectable?
    fn is_newgrf_inspectable(&self, _w: WindowRef) -> bool {
        false
    }

    /// `ShowNewGRFInspectWindow`: show the `NewGRF` inspection window. When this function is called
    /// it is up to the window to call and pass the right parameters to the inspect window's opener.
    fn show_newgrf_inspect_window(&self, _w: WindowRef) {
        not_reached();
    }
}

/// An entry of the table for the window type `T` of the `impl` around it: a C function that
/// finds the window's own data and evaluates `$body` with it.
macro_rules! entry {
    (|$this:ident, $w:ident: $record:ty $(, $arg:ident: $type:ty)*| $(-> $result:ty)? $body:block) => {{
        extern "C" fn entry<T: WindowHandler>(w: $record $(, $arg: $type)*) $(-> $result)? {
            let ($this, $w) = receiver::<T>(w);
            $body
        }
        entry::<T>
    }};
}

type Window = *mut WindowRecord;
type ConstWindow = *const WindowRecord;

/// The table of the windows of type `T`.
struct Table<T>(PhantomData<T>);

impl<T: WindowHandler> Table<T> {
    /// A row that the trait has no method for does not compile.
    #[expect(
        unsafe_code,
        reason = "reads what the callers of the entries pass by pointer"
    )]
    // SAFETY, for every entry: The pointers beside the window are live for the call, which
    // `window_gui.rs` (the core) and `rust_window.cpp` (C++) make.
    const ROWS: WindowHandlerTable = WindowHandlerTable {
        close: entry!(|this, w: Window, data: i32| { this.close(w, data) }),
        destroy: super::rust_window::destroy::<T>,
        draw_widget: entry!(|this, w: ConstWindow, r: *const Rect, widget: WidgetID| {
            // SAFETY: As above.
            this.draw_widget(w, unsafe { r.read() }, widget);
        }),
        find_window_placement_and_resize: entry!(
            |this, w: Window, def_width: i32, def_height: i32, allow_resize: u8| {
                let allow_resize = allow_resize != 0;
                this.find_window_placement_and_resize(w, def_width, def_height, allow_resize);
            }
        ),
        get_caret_position: entry!(|this, w: ConstWindow, x: *mut i32, y: *mut i32| {
            let pt = this.get_caret_position(w);
            // SAFETY: As above.
            unsafe {
                x.write(pt.x);
                y.write(pt.y);
            }
        }),
        get_widget_string: entry!(|this,
                                   w: ConstWindow,
                                   widget: WidgetID,
                                   stringid: StringID,
                                   sink: crate::news_func::Sink,
                                   target: *mut c_void| {
            let text = this.get_widget_string(w, widget, stringid);
            sink(target, text.as_ptr(), text.len());
        }),
        insert_text_string: entry!(|this,
                                    w: Window,
                                    wid: WidgetID,
                                    str: ByteSpan,
                                    marked: u8,
                                    caret: *const usize| {
            // SAFETY: As above; null stands for no caret.
            let (str, caret) = unsafe { (str.bytes(), caret.as_ref().copied()) };
            this.insert_text_string(w, wid, str, marked != 0, caret);
        }),
        is_newgrf_inspectable: entry!(|this, w: ConstWindow| -> u8 {
            this.is_newgrf_inspectable(w).into()
        }),
        on_click: entry!(
            |this, w: Window, pt: Point, widget: WidgetID, click_count: i32| {
                this.on_click(w, pt, widget, click_count);
            }
        ),
        on_ctrl_state_change: entry!(|this, w: Window| -> EventState {
            this.on_ctrl_state_change(w)
        }),
        on_drag_drop: entry!(|this, w: Window, pt: Point, widget: WidgetID| {
            this.on_drag_drop(w, pt, widget);
        }),
        on_dropdown_close: entry!(|this,
                                   w: Window,
                                   pt: Point,
                                   widget: WidgetID,
                                   index: i32,
                                   click_result: i32,
                                   instant_close: u8| {
            this.on_dropdown_close(w, pt, widget, index, click_result, instant_close != 0);
        }),
        on_dropdown_select: entry!(|this,
                                    w: Window,
                                    widget: WidgetID,
                                    index: i32,
                                    click_result: i32| {
            this.on_dropdown_select(w, widget, index, click_result);
        }),
        on_editbox_changed: entry!(|this, w: Window, widget: WidgetID| {
            this.on_editbox_changed(w, widget);
        }),
        on_focus: entry!(|this, w: Window| { this.on_focus(w) }),
        on_focus_lost: entry!(|this, w: Window, closing: u8| {
            this.on_focus_lost(w, closing != 0);
        }),
        on_game_tick: entry!(|this, w: Window| { this.on_game_tick(w) }),
        on_hotkey: entry!(|this, w: Window, hotkey: i32| -> EventState {
            this.on_hotkey(w, hotkey)
        }),
        on_init: entry!(|this, w: Window| { this.on_init(w) }),
        on_initial_position: entry!(|this,
                                     w: Window,
                                     sm_width: i16,
                                     sm_height: i16,
                                     window_number: i32,
                                     x: *mut i32,
                                     y: *mut i32| {
            let number = WindowNumber::from_base(window_number);
            let pt = this.on_initial_position(w, sm_width, sm_height, number);
            // SAFETY: As above.
            unsafe {
                x.write(pt.x);
                y.write(pt.y);
            }
        }),
        on_invalidate_data: entry!(|this, w: Window, data: i32, gui_scope: u8| {
            this.on_invalidate_data(w, data, gui_scope != 0);
        }),
        on_key_press: entry!(|this, w: Window, key: u32, keycode: u16| -> EventState {
            this.on_key_press(w, key, keycode)
        }),
        on_mouse_drag: entry!(|this, w: Window, pt: Point, widget: WidgetID| {
            this.on_mouse_drag(w, pt, widget);
        }),
        on_mouse_loop: entry!(|this, w: Window| { this.on_mouse_loop(w) }),
        on_mouse_over: entry!(|this, w: Window, pt: Point, widget: WidgetID| {
            this.on_mouse_over(w, pt, widget);
        }),
        on_mouse_wheel: entry!(|this, w: Window, wheel: i32, widget: WidgetID| {
            this.on_mouse_wheel(w, wheel, widget);
        }),
        on_paint: entry!(|this, w: Window| { this.on_paint(w) }),
        on_place_drag: entry!(|this, w: Window, method: u8, process: u8, pt: Point| {
            let method = ViewportPlaceMethod::from_underlying(method);
            let process = ViewportDragDropSelectionProcess::from_underlying(process);
            this.on_place_drag(w, method, process, pt);
        }),
        on_place_mouse_up: entry!(|this,
                                   w: Window,
                                   method: u8,
                                   process: u8,
                                   pt: Point,
                                   start_tile: u32,
                                   end_tile: u32| {
            let method = ViewportPlaceMethod::from_underlying(method);
            let process = ViewportDragDropSelectionProcess::from_underlying(process);
            let [start, end] = [start_tile, end_tile].map(TileIndex::from_base);
            this.on_place_mouse_up(w, method, process, pt, start, end);
        }),
        on_place_object: entry!(|this, w: Window, pt: Point, tile: u32| {
            this.on_place_object(w, pt, TileIndex::from_base(tile));
        }),
        on_place_object_abort: entry!(|this, w: Window| { this.on_place_object_abort(w) }),
        on_place_presize: entry!(|this, w: Window, pt: Point, tile: u32| {
            this.on_place_presize(w, pt, TileIndex::from_base(tile));
        }),
        on_query_text_finished: entry!(|this, w: Window, str: *const ByteSpan| {
            // SAFETY: As above; null stands for a query that was cancelled.
            let str = unsafe { str.as_ref().map(|str| str.bytes()) };
            this.on_query_text_finished(w, str);
        }),
        on_realtime_tick: entry!(|this, w: Window, delta_ms: u32| {
            this.on_realtime_tick(w, delta_ms);
        }),
        on_resize: entry!(|this, w: Window| { this.on_resize(w) }),
        on_right_click: entry!(|this, w: Window, pt: Point, widget: WidgetID| -> u8 {
            this.on_right_click(w, pt, widget).into()
        }),
        on_scroll: entry!(|this, w: Window, delta: Point| { this.on_scroll(w, delta) }),
        on_scrollbar_scroll: entry!(|this, w: Window, widget: WidgetID| {
            this.on_scrollbar_scroll(w, widget);
        }),
        on_timeout: entry!(|this, w: Window| { this.on_timeout(w) }),
        on_tooltip: entry!(
            |this, w: Window, pt: Point, widget: WidgetID, close_cond: u8| -> u8 {
                let close_cond = TooltipCloseCondition::from_underlying(close_cond);
                this.on_tooltip(w, pt, widget, close_cond).into()
            }
        ),
        on_vehicle_select: entry!(|this, w: Window, vehicle: u32| -> u8 {
            this.on_vehicle_select(w, VehicleID::from_base(vehicle))
                .into()
        }),
        on_vehicles_select: entry!(|this,
                                    w: Window,
                                    vehicles: *const VehicleID,
                                    count: usize|
         -> u8 {
            // SAFETY: As above.
            let vehicles = unsafe { crate::services::ffi_slice(vehicles, count) };
            this.on_vehicles_select(w, vehicles).into()
        }),
        show_newgrf_inspect_window: entry!(|this, w: ConstWindow| {
            this.show_newgrf_inspect_window(w);
        }),
        update_widget_size: entry!(|this, w: Window, widget: WidgetID, size: *mut WidgetSize| {
            // SAFETY: As above, and nothing else reaches the caller's record meanwhile.
            this.update_widget_size(w, widget, unsafe { &mut *size });
        }),
    };
}

/// The table of the windows of type `T`, which lasts for the process.
pub(super) fn handler_table<T: WindowHandler>() -> &'static WindowHandlerTable {
    &Table::<T>::ROWS
}
