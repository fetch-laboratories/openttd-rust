/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The mouse and its wheel (`window.cpp`): which window a click, a held button or the wheel goes
//! to, dragging and sizing windows, scrolling views, and `InputLoop`.
//!
//! A handler may close any window, its own too, change its widgets or move it. A closed window
//! keeps its record and its widgets until the next [`input_loop`], so the window and the widget
//! under the mouse are held as plain addresses over the handlers, as in the original. Each member
//! is loaded where the original reads it. The safety contract is that of `window_gui.rs`.

use super::list::{
    bring_window_to_front, delete_closed_windows, window_in_front_of, windows_from_back,
    windows_from_front,
};
use super::placing::{by_step, ensure_visible_caption, resize_window, rtl};
use super::rust_window::assert_none_borrowed;
use super::{
    LAST_SCROLL_WINDOW, MOUSEOVER_LAST_W, find_window_from_pt, focused_window, load,
    set_focused_window, store,
};
use crate::company::is_local_company;
use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::gfx_func::cursor::cursor;
use crate::gfx_func::screen::{
    ctrl_pressed, left_button_clicked, left_button_down, right_button_clicked, right_button_down,
    screen_size, set_left_button_clicked, set_right_button_clicked,
};
use crate::gfx_type::TextColour;
use crate::math::round_div_su;
use crate::newgrf_debug::start_sprite_picking;
use crate::openttd::GameMode;
use crate::progress::has_modal_progress;
use crate::script_event_types::ScriptEvent;
use crate::services_assert::{native_assert, shared};
use crate::session::game_mode;
use crate::settings_type::{
    RightClickClose, ScrollWheelScrollingSetting, ViewportScrollMode, settings_client,
};
use crate::sound::snd_click_beep;
use crate::strings_func::get_encoded_string;
use crate::table::strings::STR_NULL;
use crate::vehicle_base;
use crate::vehicle_type::VehicleID;
use crate::viewport::movement::{is_pt_in_viewport, scroll_main_window_to};
use crate::viewport::placing::{
    callback_window, handle_place_presize, handle_viewport_clicked, reset_object_to_place,
    update_tile_selection, vp_handle_place_sizing_drag,
};
use crate::viewport_type::ViewportRef;
use crate::widget::scrollbar_click_handler;
use crate::widget_type::{
    NWidgetClass, NWidgetDisplayFlag, ScrollbarRef, ScrollbarStepping, WidgetRef, WidgetType,
};
use crate::window::desc::WindowDefaultFlag;
use crate::window_func::get_main_window;
use crate::window_gui::{
    SpecialMouseMode, TIMEOUT_DURATION, TooltipCloseCondition, WindowFlag, WindowRef,
    gui_show_tooltips, scrollbar_drag, scroller_click_timeout, services,
    set_scroller_click_timeout, special_mouse_mode,
};
use crate::window_type::{EventState, INVALID_WIDGET, WidgetID, WindowClass};
use crate::zoom_func::scale_gui_trad;
use std::cell::Cell;
use std::time::{Duration, Instant};

/// `_scrolling_viewport`: a viewport is being scrolled with the mouse. C++ reads and stores it.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_scrolling_viewport")]
static SCROLLING_VIEWPORT: GameState<bool> = GameState::new(false);
/// `_mouse_hovering`: the mouse is hovering over the same point. C++ only reads it.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_mouse_hovering")]
static MOUSE_HOVERING: GameState<bool> = GameState::new(false);

/// `_scrolling_viewport`.
#[expect(unsafe_code, reason = "one load of the module's static")]
fn scrolling_viewport() -> bool {
    // SAFETY: The module's contract.
    unsafe { SCROLLING_VIEWPORT.get().read() }
}

/// `_scrolling_viewport = scrolling`.
#[expect(unsafe_code, reason = "one store of the module's static")]
fn set_scrolling_viewport(scrolling: bool) {
    // SAFETY: The module's contract.
    unsafe { SCROLLING_VIEWPORT.get().write(scrolling) };
}

/// `_mouse_hovering`.
#[expect(unsafe_code, reason = "one load of the module's static")]
fn mouse_hovering() -> bool {
    // SAFETY: The module's contract.
    unsafe { MOUSE_HOVERING.get().read() }
}

/// `_mouse_hovering = hovering`.
#[expect(unsafe_code, reason = "one store of the module's static")]
fn set_mouse_hovering(hovering: bool) {
    // SAFETY: The module's contract.
    unsafe { MOUSE_HOVERING.get().write(hovering) };
}

/// No viewport is being scrolled, and the mouse does not hover.
pub(super) fn clear_mouse_state() {
    set_scrolling_viewport(false);
    set_mouse_hovering(false);
}

/// The static variables of the original that only this module uses.
struct MouseState {
    /// `_drag_delta`: delta between mouse cursor and upper left corner of dragged window
    drag_delta: Cell<Point>,
    /// `_dragging_window`: a window is being dragged or resized.
    dragging_window: Cell<bool>,
    /// `double_click_time`: when the left button was last clicked; none before that.
    double_click_time: Cell<Option<Instant>>,
    /// `double_click_pos`: where that was.
    double_click_pos: Cell<Point>,
    /// `hover_time`: since when the mouse rests; none before it did.
    hover_time: Cell<Option<Instant>>,
    /// `hover_pos`: where it rests.
    hover_pos: Cell<Point>,
}

const ORIGIN: Point = Point { x: 0, y: 0 };

static MOUSE_STATE: GameState<MouseState> = GameState::new(MouseState {
    drag_delta: Cell::new(ORIGIN),
    dragging_window: Cell::new(false),
    double_click_time: Cell::new(None),
    double_click_pos: Cell::new(ORIGIN),
    hover_time: Cell::new(None),
    hover_pos: Cell::new(ORIGIN),
});

/// The static variables of this module.
#[expect(unsafe_code, reason = "borrows the module's static")]
fn mouse_state() -> &'static MouseState {
    // SAFETY: The module's contract: every member is in a cell, so a shared reference permits the
    // stores.
    unsafe { &*MOUSE_STATE.get() }
}

/// Whether the mouse moved since its last event.
fn mouse_moved() -> bool {
    cursor().delta.get() != ORIGIN
}

/// Where a place on the screen is in a window.
fn client_position(w: WindowRef, pos: Point) -> Point {
    Point {
        x: pos.x - w.left(),
        y: pos.y - w.top(),
    }
}

/// `_settings_client.gui.scroll_mode`.
fn scroll_mode() -> ViewportScrollMode {
    ViewportScrollMode::from_underlying(settings_client().gui.scroll_mode.get())
}

/// Whether the wheel turned and its setting is to scroll the map.
fn scrollwheel_scrolling() -> bool {
    let setting = settings_client().gui.scrollwheel_scrolling.get();
    ScrollWheelScrollingSetting::from_underlying(setting)
        == ScrollWheelScrollingSetting::SWS_SCROLL_MAP
        && cursor().wheel_moved.get()
}

impl WindowRef {
    /// `nested_root->GetWidgetFromPos(x, y)`: the widget at a place in the window, if one is there.
    pub(super) fn widget_from_pos(self, pt: Point) -> Option<WidgetRef> {
        self.root()?.get_widget_from_pos(pt.x, pt.y)
    }

    /// `GetWidgetFromPos`: returns the index for the widget located at the given position relative to
    /// the window. It includes all widget-corner pixels as well. A widget index, or -1 if no widget
    /// was found.
    #[must_use]
    pub fn get_widget_from_pos(self, pt: Point) -> WidgetID {
        self.widget_from_pos(pt).map_or(-1, WidgetRef::index)
    }

    /// `HandleButtonClick`: do all things to make a button look clicked and mark it to be unclicked
    /// in a few ticks.
    pub(crate) fn handle_button_click(self, widget: WidgetID) {
        let nw = self
            .widget(widget)
            .expect("the window has the button that was clicked");
        // `GetWidget<NWidgetCore>` checks its cast.
        native_assert!(nw.widget_class().is_core());
        // Button click for this widget may already have been handled.
        if nw.is_lowered() && self.timeout_timer() == TIMEOUT_DURATION {
            return;
        }

        nw.set_lowered(true);
        self.set_timeout();
        nw.set_dirty(self);
        snd_click_beep();
    }
}

/// Give the focus to a window that is clicked on a widget of this type. Returns whether the focused
/// widget changed with it.
fn focus_clicked_window(w: WindowRef, widget_type: WidgetType) -> bool {
    if focused_window() == Some(w) {
        return false;
    }
    // Don't switch focus to an unfocusable window, or if the 'X' (close button) was clicked.
    if !w.window_desc().flags().test(WindowDefaultFlag::NoFocus)
        && widget_type != WidgetType::WWT_CLOSEBOX
    {
        set_focused_window(Some(w));
        return true;
    }
    if focused_window().is_some_and(|w| w.window_class() == WindowClass::WC_DROPDOWN_MENU) {
        // The previously focused window was a dropdown menu, but the user clicked on another window
        // that isn't focusable. Close the dropdown menu anyway.
        set_focused_window(None);
    }
    false
}

/// `DispatchLeftClickEvent`: dispatch left mouse-button (possibly double) click in window. `pt` is
/// the place in the window, and `click_count` the number of fast consecutive clicks at same
/// position.
fn dispatch_left_click_event(w: WindowRef, pt: Point, click_count: i32) {
    let nw = w.widget_from_pos(pt);
    let widget_type = nw.map_or(WidgetType::WWT_EMPTY, WidgetRef::r#type);

    // Allow dropdown close flag detection to work.
    if let Some(nw) = nw {
        nw.reset_disp_flag(NWidgetDisplayFlag::DropdownClosed);
    }

    // If clicked on a window that previously did not have focus
    let mut focused_widget_changed = focus_clicked_window(w, widget_type);

    // exit if clicked outside of widgets
    let Some(nw) = nw else { return };

    // don't allow any interaction if the button has been disabled
    if nw.is_disabled() {
        return;
    }

    let widget_index = nw.index(); // Index of the widget

    // Clicked on a widget that is not disabled. So unless the clicked widget is the caption bar,
    // change focus to this widget. Exception: In the OSK we always want the editbox to stay
    // focused.
    if widget_index >= 0
        && widget_type != WidgetType::WWT_CAPTION
        && w.window_class() != WindowClass::WC_OSK
    {
        // focused_widget_changed is 'now' only true if the window this widget is in gained focus.
        // In that case it must remain true, also if the local widget focus did not change. As such
        // it's the logical-or of both changed states.
        //
        // If this is not preserved, then the OSK window would be opened when a user has the edit
        // box focused and then click on another window and then back again on the edit box (to type
        // some text).
        focused_widget_changed |= w.set_focused_widget(widget_index);
    }

    // Dropdown window of this widget was closed so don't process click this time.
    if nw.has_disp_flag(NWidgetDisplayFlag::DropdownClosed) {
        return;
    }

    if widget_type.masked() < WidgetType::WWT_LAST && widget_type.is_push_button() {
        w.handle_button_click(widget_index);
    }

    match widget_type {
        WidgetType::NWID_VSCROLLBAR | WidgetType::NWID_HSCROLLBAR => {
            scrollbar_click_handler(w, nw, pt.x, pt.y);
        }

        WidgetType::WWT_EDITBOX => {
            (services().click_edit_box)(
                w.as_ptr(),
                pt,
                widget_index,
                click_count,
                focused_widget_changed,
            );
        }

        // 'X'
        WidgetType::WWT_CLOSEBOX => {
            w.close(0);
            return;
        }

        // 'Title bar'
        WidgetType::WWT_CAPTION => {
            start_window_drag(w);
            return;
        }

        WidgetType::WWT_RESIZEBOX => {
            // When the resize widget is on the left size of the window we assume that that button
            // is used to resize to the left.
            start_window_sizing(w, nw.pos_x() < w.width() / 2);
            nw.set_dirty(w);
            return;
        }

        WidgetType::WWT_DEFSIZEBOX => {
            click_default_size_box(w, click_count);
            nw.set_lowered(true);
            nw.set_dirty(w);
            w.set_timeout();
        }

        WidgetType::WWT_DEBUGBOX => w.show_newgrf_inspect_window(),

        WidgetType::WWT_SHADEBOX => {
            nw.set_dirty(w);
            w.set_shaded(!w.is_shaded());
            return;
        }

        WidgetType::WWT_STICKYBOX => {
            w.set_flags(w.flags().flip(WindowFlag::Sticky));
            nw.set_dirty(w);
            if ctrl_pressed() {
                w.window_desc()
                    .set_pref_sticky(w.flags().test(WindowFlag::Sticky));
            }
            return;
        }

        _ => {}
    }

    // Widget has no index, so the window is not interested in it.
    if widget_index < 0 {
        return;
    }

    // Check if the widget is highlighted; if so, disable highlight and dispatch an event to the
    // GameScript
    if w.widget(widget_index)
        .is_some_and(WidgetRef::is_highlighted)
    {
        w.set_widget_highlight(widget_index, TextColour::TC_INVALID);
        crate::game::new_event(&ScriptEvent::window_widget_click(
            w.window_class(),
            w.window_number(),
            widget_index,
        ));
    }

    w.on_click(pt, widget_index, click_count);
}

/// The default size of a window that fits on the screen but is not below its smallest size.
#[expect(
    clippy::cast_possible_truncation,
    reason = "std::min<int16_t> and std::max<int16_t> cast before they compare"
)]
fn default_size(default: i16, screen: i32, smallest: u32) -> i16 {
    default.min(screen as i16).max(smallest as i16)
}

/// A click on the box of the default size: go to that size, or with Ctrl keep the current one. A
/// double click with Ctrl forgets the kept size.
#[expect(
    clippy::cast_possible_truncation,
    reason = "pref_width and pref_height are int16_t"
)]
fn click_default_size_box(w: WindowRef, click_count: i32) {
    let desc = w.window_desc();
    if ctrl_pressed() {
        let (width, height) = if click_count > 1 {
            (0, 0)
        } else {
            (w.width(), w.height())
        };
        desc.set_pref_width(width as i16);
        desc.set_pref_height(height as i16);
        return;
    }

    let root = w.root().expect("a window that is clicked has widgets");
    let (screen_width, screen_height) = screen_size();
    let def_width = default_size(desc.get_default_width(), screen_width, root.smallest_x());
    let def_height = default_size(
        desc.get_default_height(),
        screen_height - 50,
        root.smallest_y(),
    );

    let resize = w.resize();
    // dx and dy has to go by step.. calculate it.
    let by = |step: u32, default: i16, size: i32| {
        if step == 0 {
            0
        } else {
            by_step(i32::from(default) - size, step)
        }
    };
    let dx = by(resize.step_width, def_width, w.width());
    let dy = by(resize.step_height, def_height, w.height());
    resize_window(w, dx, dy, false, true);
}

/// Show the tip of a widget as the original does by itself.
fn show_tooltip(w: WindowRef, wid: WidgetRef, close_cond: TooltipCloseCondition) {
    let tip = get_encoded_string(wid.tool_tip(), &[]);
    gui_show_tooltips(Some(w), &tip, close_cond);
}

/// `DispatchRightClickEvent`: dispatch right mouse-button click in window.
fn dispatch_right_click_event(w: WindowRef, pt: Point) {
    let Some(wid) = w.widget_from_pos(pt) else {
        return;
    };

    // No widget to handle, or the window is not interested in it.
    if wid.index() >= 0 && w.on_right_click(pt, wid.index()) {
        return;
    }

    let gui = &settings_client().gui;
    let closes = match RightClickClose::from_underlying(gui.right_click_wnd_close.get()) {
        RightClickClose::RCC_YES => true,
        // Right-click close is enabled, but excluding sticky windows.
        RightClickClose::RCC_YES_EXCEPT_STICKY => !w.flags().test(WindowFlag::Sticky),
        _ => false,
    };
    if closes && !w.window_desc().flags().test(WindowDefaultFlag::NoClose) {
        // Right-click close is enabled and there is a closebox.
        w.close(0);
    } else if gui.hover_delay_ms.get() == 0
        && !w.on_tooltip(pt, wid.index(), TooltipCloseCondition::TCC_RIGHT_CLICK)
        && wid.tool_tip() != STR_NULL
    {
        show_tooltip(w, wid, TooltipCloseCondition::TCC_RIGHT_CLICK);
    }
}

/// `DispatchHoverEvent`: dispatch hover of the mouse over a window.
fn dispatch_hover_event(w: WindowRef, pt: Point) {
    // No widget to handle
    let Some(wid) = w.widget_from_pos(pt) else {
        return;
    };

    // Show the tooltip if there is any. No window has something else to do then: none overrides
    // the original's `OnHover`.
    if !w.on_tooltip(pt, wid.index(), TooltipCloseCondition::TCC_HOVER)
        && wid.tool_tip() != STR_NULL
    {
        show_tooltip(w, wid, TooltipCloseCondition::TCC_HOVER);
    }
}

/// Scroll a scrollbar by the wheel, if not all of its list is visible.
fn wheel_scrollbar(w: WindowRef, sb: ScrollbarRef, wheel: i32) {
    if sb.count() > sb.cap() && sb.update_position(wheel, ScrollbarStepping::SS_SMALL) {
        w.on_scrollbar_scroll(sb.0.index());
        w.set_dirty();
    }
}

/// The scrollbar with a number, if the window has it.
fn scrollbar(w: WindowRef, widnum: WidgetID) -> Option<ScrollbarRef> {
    let widget = w.widget(widnum);
    // `GetWidget<NWidgetScrollbar>` checks its cast.
    native_assert!(widget.is_none_or(|widget| widget.widget_class() == NWidgetClass::Scrollbar));
    widget.map(ScrollbarRef)
}

/// `DispatchMouseWheelEvent`: dispatch the mousewheel-action to the window. The window will scroll
/// any compatible scrollbars if the mouse is pointed over the bar or its contents. `nwid` is the
/// widget where the scrollwheel was used, and `wheel` is to scroll up or down.
fn dispatch_mouse_wheel_event(w: WindowRef, nwid: Option<WidgetRef>, wheel: i32) {
    let Some(nwid) = nwid else { return };

    match nwid.r#type() {
        // Using wheel on caption/shade-box shades or unshades the window.
        WidgetType::WWT_CAPTION | WidgetType::WWT_SHADEBOX => w.set_shaded(wheel < 0),

        // Wheeling a vertical scrollbar.
        WidgetType::NWID_VSCROLLBAR => wheel_scrollbar(w, ScrollbarRef(nwid), wheel),

        // Scroll the widget attached to the scrollbar.
        _ => {
            if nwid.scrollbar_index() >= 0
                && let Some(sb) = scrollbar(w, nwid.scrollbar_index())
            {
                wheel_scrollbar(w, sb, wheel);
            }
        }
    }
}

/// `HandleMouseDragDrop`: handle dragging and dropping in mouse dragging mode (`WSM_DRAGDROP`).
fn handle_mouse_drag_drop() -> EventState {
    if special_mouse_mode() != SpecialMouseMode::WSM_DRAGDROP {
        return EventState::ES_NOT_HANDLED;
    }

    if left_button_down() && !mouse_moved() {
        return EventState::ES_HANDLED; // Dragging, but the mouse did not move.
    }

    if let Some(w) = callback_window() {
        // Send an event in client coordinates.
        let pt = client_position(w, cursor().pos.get());
        let widget = w
            .widget_from_pos(pt)
            .map_or(INVALID_WIDGET, WidgetRef::index);
        if left_button_down() {
            w.on_mouse_drag(pt, widget);
        } else {
            w.on_drag_drop(pt, widget);
        }
    }

    if !left_button_down() {
        reset_object_to_place(); // Button released, finished dragging.
    }
    EventState::ES_HANDLED
}

/// `HandleMouseOver`: report position of the mouse to the underlying window.
fn handle_mouse_over() {
    let pos = cursor().pos.get();
    let w = find_window_from_pt(pos.x, pos.y);

    // We changed window, put an OnMouseOver event to the last window
    if let Some(last) = load(&MOUSEOVER_LAST_W)
        && Some(last) != w
    {
        // Reset mouse-over coordinates of previous window
        last.on_mouse_over(Point { x: -1, y: -1 }, 0);
    }

    // `_mouseover_last_w` will get reset when the window is closed, see `base_close`.
    store(&MOUSEOVER_LAST_W, w);

    if let Some(w) = w {
        // send an event in client coordinates.
        let pt = client_position(w, pos);
        if let Some(widget) = w.widget_from_pos(pt) {
            w.on_mouse_over(pt, widget.index());
        }
    }
}

/// A coordinate of a dragged window on its way to the nearest edge.
struct Snap {
    /// Where the mouse has the window.
    from: i32,
    /// Where it goes.
    to: i32,
    /// How far away an edge may be to be nearer than those before.
    radius: i32,
}

impl Snap {
    /// Go to an edge that is not farther away than those before.
    fn towards(&mut self, edge: i32) {
        let delta = (edge - self.from).abs();
        if delta <= self.radius {
            self.to = edge;
            self.radius = delta;
        }
    }
}

/// Where a window goes that the mouse drags to a place: to the edges of the other windows that are
/// near enough. Whether two windows are side by side depends for edges that meet on the new place,
/// but for edges that align on the one where the window still is.
fn snap_to_windows(w: WindowRef, new: Point) -> Point {
    let radius = scale_gui_trad(settings_client().gui.window_snap_radius.get().into());
    let snap = |from| Snap {
        from,
        to: from,
        radius,
    };
    let (mut x, mut y) = (snap(new.x), snap(new.y));
    let (width, height) = (w.width(), w.height());
    let (left, top) = (w.left(), w.top());

    // Don't snap at yourself
    for v in windows_from_back().filter(|&v| v != w) {
        let (v_left, v_top) = (v.left(), v.top());
        let (v_right, v_bottom) = (v_left + v.width(), v_top + v.height());

        if new.y + height > v_top && new.y < v_bottom {
            // Your left border <-> other right border
            x.towards(v_right);
            // Your right border <-> other left border
            x.towards(v_left - width);
        }

        if top + height >= v_top && top <= v_bottom {
            // Your left border <-> other left border
            x.towards(v_left);
            // Your right border <-> other right border
            x.towards(v_right - width);
        }

        if new.x + width > v_left && new.x < v_right {
            // Your top border <-> other bottom border
            y.towards(v_bottom);
            // Your bottom border <-> other top border
            y.towards(v_top - height);
        }

        if left + width >= v_left && left <= v_right {
            // Your top border <-> other top border
            y.towards(v_top);
            // Your bottom border <-> other bottom border
            y.towards(v_bottom - height);
        }
    }
    Point { x: x.to, y: y.to }
}

/// Move a window with the mouse.
fn drag_window(w: WindowRef) {
    w.set_dirty();

    let (pos, delta) = (cursor().pos.get(), mouse_state().drag_delta.get());
    let mut new = Point {
        x: pos.x + delta.x,
        y: pos.y + delta.y,
    };
    if settings_client().gui.window_snap_radius.get() != 0 {
        new = snap_to_windows(w, new);
    }

    ensure_visible_caption(w, new.x, new.y);

    w.set_dirty();
}

/// Size a window with the mouse.
fn size_window(w: WindowRef) {
    // Compute difference in pixels between cursor position and reference point in the window. If
    // resizing the left edge of the window, moving to the left makes the window bigger not smaller.
    let (pos, mut delta) = (cursor().pos.get(), mouse_state().drag_delta.get());
    let to_left = w.flags().test(WindowFlag::SizingLeft);
    let mut x = if to_left {
        delta.x - pos.x
    } else {
        pos.x - delta.x
    };
    let mut y = pos.y - delta.y;

    // resize.step_width and/or resize.step_height may be 0, which means no resize is possible.
    let resize = w.resize();
    if resize.step_width == 0 {
        x = 0;
    }
    if resize.step_height == 0 {
        y = 0;
    }

    // Check the resize button won't go past the bottom of the screen
    let (_, screen_height) = screen_size();
    if w.top() + w.height() + y > screen_height {
        y = screen_height - w.height() - w.top();
    }

    // X and Y has to go by step.. calculate it.
    x = by_step(x, resize.step_width);
    y = by_step(y, resize.step_height);

    // Check that we don't go below the minimum set size
    let root = w.root().expect("a window that is sized has widgets");
    x = x.max(root.smallest_x().cast_signed() - w.width());
    y = y.max(root.smallest_y().cast_signed() - w.height());

    // Window already on size
    if x == 0 && y == 0 {
        return;
    }

    // Now find the new cursor pos.. this is NOT _cursor, because we move in steps.
    delta.y += y;
    if to_left && x != 0 {
        // x > 0 -> window gets longer -> left-edge moves to left -> subtract x to get new position.
        delta.x -= x;
        mouse_state().drag_delta.set(delta);
        w.set_dirty();
        // If dragging left edge, move left window edge in opposite direction by the same amount.
        w.set_left(w.left() - x);
        // `resize_window` below ensures marking new position as dirty.
    } else {
        delta.x += x;
        mouse_state().drag_delta.set(delta);
    }

    // `resize_window` sets both pre- and after-size to dirty for redrawing
    resize_window(w, x, y, true, true);
}

/// `HandleWindowDragging`: handle dragging/resizing of a window.
fn handle_window_dragging() -> EventState {
    // Get out immediately if no window is being dragged at all.
    if !mouse_state().dragging_window.get() {
        return EventState::ES_NOT_HANDLED;
    }

    // If button still down, but cursor hasn't moved, there is nothing to do.
    if left_button_down() && !mouse_moved() {
        return EventState::ES_HANDLED;
    }

    // Otherwise find the window...
    for w in windows_from_back() {
        let flags = w.flags();
        if flags.test(WindowFlag::Dragging) {
            // Stop the dragging if the left mouse button was released
            if !left_button_down() {
                w.set_flags(flags.reset(WindowFlag::Dragging));
                break;
            }

            drag_window(w);
            return EventState::ES_HANDLED;
        }
        if flags.test(WindowFlag::SizingLeft) || flags.test(WindowFlag::SizingRight) {
            // Stop the sizing if the left mouse button was released
            if !left_button_down() {
                w.set_flags(
                    flags
                        .reset(WindowFlag::SizingLeft)
                        .reset(WindowFlag::SizingRight),
                );
                w.set_dirty();
                break;
            }

            size_window(w);
            return EventState::ES_HANDLED;
        }
    }

    mouse_state().dragging_window.set(false);
    EventState::ES_HANDLED
}

/// The mouse takes hold of a window, to move or to size it.
fn take_window(w: WindowRef, flag: WindowFlag, drag_delta: Point) {
    w.set_flags(w.flags().set(flag).reset(WindowFlag::Centred));
    mouse_state().dragging_window.set(true);

    mouse_state().drag_delta.set(drag_delta);

    bring_window_to_front(w, true);
}

/// `StartWindowDrag`: start window dragging.
fn start_window_drag(w: WindowRef) {
    let pos = cursor().pos.get();
    let drag_delta = Point {
        x: w.left() - pos.x,
        y: w.top() - pos.y,
    };
    take_window(w, WindowFlag::Dragging, drag_delta);
}

/// `StartWindowSizing`: start resizing a window. `to_left` is whether to drag towards the left or
/// not.
fn start_window_sizing(w: WindowRef, to_left: bool) {
    let flag = if to_left {
        WindowFlag::SizingLeft
    } else {
        WindowFlag::SizingRight
    };
    take_window(w, flag, cursor().pos.get());
}

/// `HandleScrollbarScrolling`: handle scrollbar scrolling with the mouse, in a window with an
/// active scrollbar.
fn handle_scrollbar_scrolling(w: WindowRef) {
    let sb = w.scrollbar(w.mouse_capture_widget());
    let (pos, drag) = (cursor().pos.get(), scrollbar_drag());
    let (i, rtl) = if sb.0.r#type() == WidgetType::NWID_HSCROLLBAR {
        (pos.x - drag.cursor_start.x, rtl())
    } else {
        (pos.y - drag.cursor_start.y, false)
    };

    let up = sb.0.has_disp_flag(NWidgetDisplayFlag::ScrollbarUp);
    let moved = if up || sb.0.has_disp_flag(NWidgetDisplayFlag::ScrollbarDown) {
        if scroller_click_timeout() != 1 {
            return;
        }
        set_scroller_click_timeout(3);
        let difference = if rtl == up { 1 } else { -1 };
        sb.update_position(difference, ScrollbarStepping::SS_SMALL)
    } else {
        // Find the item we want to move to. `set_position` will make sure it's inside bounds.
        let range = sb.count() - sb.cap();
        if range <= 0 {
            return;
        }

        let size = drag.size.max(1).cast_unsigned();
        let mut pos = round_div_su((i + drag.start_pos) * range, size);
        if rtl {
            pos = range - pos;
        }
        sb.set_position(pos)
    };

    if moved {
        w.on_scrollbar_scroll(w.mouse_capture_widget());
        w.set_dirty();
    }
}

/// `HandleActiveWidget`: handle active widget (mouse dragging on widget) with the mouse.
fn handle_active_widget() -> EventState {
    let Some(w) = windows_from_back().find(|w| w.mouse_capture_widget() >= 0) else {
        return EventState::ES_NOT_HANDLED;
    };

    // Abort if no button is clicked any more.
    if !left_button_down() {
        w.set_widget_dirty(w.mouse_capture_widget());
        w.set_mouse_capture_widget(INVALID_WIDGET);
        return EventState::ES_HANDLED;
    }

    // Handle scrollbar internally, or dispatch click event
    let active = w
        .widget(w.mouse_capture_widget())
        .expect("the window has its active widget");
    if matches!(
        active.r#type(),
        WidgetType::NWID_VSCROLLBAR | WidgetType::NWID_HSCROLLBAR
    ) {
        handle_scrollbar_scrolling(w);
    } else if mouse_moved() {
        // If cursor hasn't moved, there is nothing to do.
        w.on_click(
            client_position(w, cursor().pos.get()),
            w.mouse_capture_widget(),
            0,
        );
    }
    EventState::ES_HANDLED
}

/// Whether what began the scrolling of a view goes on: the held button, or the wheel.
fn keeps_scrolling(scrollwheel_scrolling: bool) -> bool {
    scrollwheel_scrolling
        || if scroll_mode() == ViewportScrollMode::VSM_MAP_LMB {
            left_button_down()
        } else {
            right_button_down()
        }
}

/// If the main window is following a vehicle, let go of it where it is. Returns whether it was.
fn let_go_of_vehicle(w: WindowRef) -> bool {
    if w != get_main_window() {
        return false;
    }
    let vp = w.viewport_data();
    if vp.follow_vehicle() == VehicleID::Invalid {
        return false;
    }
    let pool = vehicle_base::pool(shared());
    let veh = vehicle_base::get_asserted(&pool, vp.follow_vehicle())
        .expect("a view follows a live vehicle");
    // This also resets follow_vehicle
    scroll_main_window_to(veh.x_pos(), veh.y_pos(), veh.z_pos(), true);
    true
}

/// How far the wheel turned in whole pixels. The fractional part stays, so that subtle movement is
/// accumulated.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original casts the float to int"
)]
fn take_wheel_pixels(wheel: &Cell<f32>) -> i32 {
    let turned = wheel.get();
    wheel.set(turned.fract());
    turned as i32
}

/// `HandleViewportScroll`: handle viewport scrolling with the mouse.
fn handle_viewport_scroll() -> EventState {
    let scrollwheel_scrolling = scrollwheel_scrolling();

    if !scrolling_viewport() {
        return EventState::ES_NOT_HANDLED;
    }

    let cursor = cursor();
    // When we don't have a last scroll window we are starting to scroll. When the last scroll
    // window and this are not the same we went outside of the window and should not left-mouse
    // scroll anymore.
    if load(&LAST_SCROLL_WINDOW).is_none() {
        let pos = cursor.pos.get();
        store(&LAST_SCROLL_WINDOW, find_window_from_pt(pos.x, pos.y));
    }

    let Some(w) = load(&LAST_SCROLL_WINDOW).filter(|_| keeps_scrolling(scrollwheel_scrolling))
    else {
        cursor.fix_at.set(false);
        set_scrolling_viewport(false);
        store(&LAST_SCROLL_WINDOW, None);
        return EventState::ES_NOT_HANDLED;
    };

    // If the main window is following a vehicle, then first let go of it! The event is still to be
    // handled.
    if let_go_of_vehicle(w) {
        return EventState::ES_NOT_HANDLED;
    }

    let delta = if scrollwheel_scrolling {
        // We are using scrollwheels for scrolling
        Point {
            x: take_wheel_pixels(&cursor.h_wheel),
            y: take_wheel_pixels(&cursor.v_wheel),
        }
    } else {
        let delta = cursor.delta.get();
        if scroll_mode() == ViewportScrollMode::VSM_VIEWPORT_RMB_FIXED {
            delta
        } else {
            Point {
                x: -delta.x,
                y: -delta.y,
            }
        }
    };

    // Create a scroll-event and send it to the window
    if delta != ORIGIN {
        w.on_scroll(delta);
    }

    cursor.delta.set(ORIGIN);
    cursor.wheel_moved.set(false);
    EventState::ES_HANDLED
}

/// `IsVitalWindow`: whether a window is one of those that stay on the screen.
fn is_vital_window(w: WindowRef) -> bool {
    matches!(
        w.window_class(),
        WindowClass::WC_MAIN_TOOLBAR
            | WindowClass::WC_STATUS_BAR
            | WindowClass::WC_NEWS_WINDOW
            | WindowClass::WC_SEND_NETWORK_MSG
    )
}

/// Whether a click leaves a window at its place in the order, and does not count it as obscuring
/// others.
fn keeps_its_order(w: WindowRef) -> bool {
    is_vital_window(w)
        || matches!(
            w.window_class(),
            WindowClass::WC_MAIN_WINDOW | WindowClass::WC_TOOLTIPS | WindowClass::WC_DROPDOWN_MENU
        )
}

/// `MaybeBringWindowToFront`: check if a window can be made relative top-most window, and if so do
/// it. If a window does not obscure any other windows, it will not be brought to the foreground.
/// Also if the only obscuring windows are so-called system-windows, the window will not be moved.
///
/// The function will return false when a child window of this window is a modal-popup; function
/// returns a false and child window gets a white border.
fn maybe_bring_window_to_front(w: WindowRef) -> bool {
    let mut bring_to_front = false;

    if keeps_its_order(w) {
        return true;
    }

    // Use unshaded window size rather than current size for shaded windows.
    let (width, height) = if w.is_shaded() {
        let size = w.unshaded_size();
        (size.width.cast_signed(), size.height.cast_signed())
    } else {
        (w.width(), w.height())
    };

    let mut above = window_in_front_of(Some(w));
    while let Some(u) = above {
        // A modal child will prevent the activation of the parent window
        if u.parent() == Some(w) && u.window_desc().flags().test(WindowDefaultFlag::Modal) {
            u.set_white_border();
            u.set_dirty();
            return false;
        }

        // Window sizes don't interfere, leave z-order alone
        let apart = w.left() + width <= u.left()
            || u.left() + u.width() <= w.left()
            || w.top() + height <= u.top()
            || u.top() + u.height() <= w.top();
        if !keeps_its_order(u) && !apart {
            bring_to_front = true;
        }
        above = window_in_front_of(above);
    }

    if bring_to_front {
        bring_window_to_front(w, true);
    }
    true
}

/// `MouseClick`: what the mouse did.
#[derive(Clone, Copy, PartialEq, Eq)]
enum MouseClick {
    None,
    Left,
    Right,
    DoubleLeft,
    Hover,
}

/// How much the mouse is allowed to move to call it a double click
const MAX_OFFSET_DOUBLE_CLICK: i32 = 5;
/// Maximum mouse movement before stopping a hover event.
const MAX_OFFSET_HOVER: i32 = 5;
/// Time between 2 left clicks before it becoming a double click.
const TIME_BETWEEN_DOUBLE_CLICK: Duration = Duration::from_millis(500);

/// Let the mouse scroll the viewport under it from now on. `fix_at` is whether the cursor stays
/// where it is meanwhile.
fn start_viewport_scroll(fix_at: bool) {
    set_scrolling_viewport(true);
    cursor().fix_at.set(fix_at);
}

/// A click or the wheel in a viewport. Returns whether that is all.
fn click_viewport(
    w: WindowRef,
    vp: ViewportRef,
    pos: Point,
    click: MouseClick,
    scrollwheel_scrolling: bool,
) -> bool {
    let scrolls = !w.flags().test(WindowFlag::DisableVpScroll);
    if scrollwheel_scrolling && scrolls {
        start_viewport_scroll(true);
        return true;
    }

    match click {
        MouseClick::DoubleLeft | MouseClick::Left => {
            if handle_viewport_clicked(vp, pos.x, pos.y) {
                return true;
            }
            // The click may have changed the window.
            if !w.flags().test(WindowFlag::DisableVpScroll)
                && scroll_mode() == ViewportScrollMode::VSM_MAP_LMB
            {
                start_viewport_scroll(false);
                return true;
            }
        }

        MouseClick::Right => {
            let scroll_mode = scroll_mode();
            if scrolls && scroll_mode != ViewportScrollMode::VSM_MAP_LMB {
                start_viewport_scroll(
                    scroll_mode == ViewportScrollMode::VSM_VIEWPORT_RMB_FIXED
                        || scroll_mode == ViewportScrollMode::VSM_MAP_RMB_FIXED,
                );
                dispatch_right_click_event(w, client_position(w, pos));
                return true;
            }
        }

        MouseClick::None | MouseClick::Hover => {}
    }
    false
}

/// `MouseLoop`: give what the mouse did to the first that takes it.
fn mouse_loop(click: MouseClick, mousewheel: i32) {
    // World generation is multithreaded and messes with companies. But there is no company related
    // window open anyway, so _current_company is not used.
    native_assert!(has_modal_progress() || is_local_company(shared()));

    handle_place_presize();
    update_tile_selection();

    if vp_handle_place_sizing_drag()
        || handle_mouse_drag_drop() == EventState::ES_HANDLED
        || handle_window_dragging() == EventState::ES_HANDLED
        || handle_active_widget() == EventState::ES_HANDLED
        || handle_viewport_scroll() == EventState::ES_HANDLED
    {
        return;
    }

    handle_mouse_over();

    let scrollwheel_scrolling = scrollwheel_scrolling();
    if click == MouseClick::None && mousewheel == 0 && !scrollwheel_scrolling {
        return;
    }

    let cursor = cursor();
    let pos = cursor.pos.get();
    let Some(w) = find_window_from_pt(pos.x, pos.y) else {
        return;
    };

    if click != MouseClick::Hover && !maybe_bring_window_to_front(w) {
        return;
    }
    let vp = w
        .viewport()
        .filter(|&vp| is_pt_in_viewport(vp, pos.x, pos.y));

    // Don't allow any action in a viewport if either in menu or when having a modal progress window
    if vp.is_some() && (game_mode() == GameMode::GM_MENU || has_modal_progress()) {
        return;
    }

    // A handler may move the window, so its place is loaded at each use.
    let client = || client_position(w, pos);

    if mousewheel != 0 {
        // Send mousewheel event to window, unless we're scrolling a viewport or the map
        if (!scrollwheel_scrolling
            || (vp.is_none() && w.window_class() != WindowClass::WC_SMALLMAP))
            && let Some(nwid) = w.widget_from_pos(client())
        {
            w.on_mouse_wheel(mousewheel, nwid.index());
        }

        // Dispatch a MouseWheelEvent for widgets if it is not a viewport
        if vp.is_none() {
            dispatch_mouse_wheel_event(w, w.widget_from_pos(client()), mousewheel);
        }
    }

    if let Some(vp) = vp
        && click_viewport(w, vp, pos, click, scrollwheel_scrolling)
    {
        return;
    }

    match click {
        MouseClick::Left => return dispatch_left_click_event(w, client(), 1),
        MouseClick::DoubleLeft => return dispatch_left_click_event(w, client(), 2),
        MouseClick::Right => return dispatch_right_click_event(w, client()),
        MouseClick::Hover => dispatch_hover_event(w, client()),
        MouseClick::None => {
            // We try to use the scrollwheel to scroll since we didn't touch any of the buttons.
            // Simulate a right button click so we can get started.
            if scrollwheel_scrolling && w.window_class() == WindowClass::WC_SMALLMAP {
                return dispatch_right_click_event(w, client());
            }
        }
    }

    // We're not doing anything with 2D scrolling, so reset the value.
    cursor.h_wheel.set(0.0);
    cursor.v_wheel.set(0.0);
    cursor.wheel_moved.set(false);
}

/// Whether the mouse is near a place that is not at the edge of the screen, where a place that was
/// never set is too.
fn is_near(place: Point, max_offset: i32) -> bool {
    let pos = cursor().pos.get();
    place.x != 0
        && (pos.x - place.x).abs() < max_offset
        && place.y != 0
        && (pos.y - place.y).abs() < max_offset
}

/// Which button was clicked since the last event, if one was.
fn take_click() -> MouseClick {
    let state = mouse_state();
    if left_button_down() && !left_button_clicked() {
        let is_double = state
            .double_click_time
            .get()
            .is_some_and(|time| Instant::now() <= time + TIME_BETWEEN_DOUBLE_CLICK)
            && is_near(state.double_click_pos.get(), MAX_OFFSET_DOUBLE_CLICK);
        state.double_click_time.set(Some(Instant::now()));
        state.double_click_pos.set(cursor().pos.get());
        set_left_button_clicked(true);
        if is_double {
            MouseClick::DoubleLeft
        } else {
            MouseClick::Left
        }
    } else if right_button_clicked() {
        set_right_button_clicked(false);
        MouseClick::Right
    } else {
        MouseClick::None
    }
}

/// Whether the mouse has rested for the time of the setting, once for each place. `busy` is whether
/// it does something else.
fn begins_to_hover(busy: bool) -> bool {
    let hover_delay_ms = settings_client().gui.hover_delay_ms.get();
    if hover_delay_ms == 0 {
        return false;
    }

    let state = mouse_state();
    if !cursor().in_window.get()
        || busy
        || left_button_down()
        || right_button_down()
        || !is_near(state.hover_pos.get(), MAX_OFFSET_HOVER)
    {
        state.hover_pos.set(cursor().pos.get());
        state.hover_time.set(Some(Instant::now()));
        set_mouse_hovering(false);
        return false;
    }
    if mouse_hovering() {
        return false;
    }

    let hover_delay = Duration::from_millis(hover_delay_ms.into());
    let rested = state
        .hover_time
        .get()
        .is_none_or(|time| Instant::now() > time + hover_delay);
    if !rested {
        return false;
    }
    set_mouse_hovering(true);
    state.hover_time.set(Some(Instant::now()));
    true
}

/// `HandleMouseEvents`: handle a mouse event from the video driver.
pub(super) fn handle_mouse_events() {
    assert_none_borrowed();
    // World generation is multithreaded and messes with companies. But there is no company related
    // window open anyway, so _current_company is not used.
    native_assert!(has_modal_progress() || is_local_company(shared()));

    // Mouse event?
    let mut click = take_click();

    let cursor = cursor();
    let mousewheel = cursor.wheel.replace(0);

    if begins_to_hover(click != MouseClick::None || mousewheel != 0) {
        click = MouseClick::Hover;
    }

    if click != MouseClick::Left || !start_sprite_picking(cursor.pos.get()) {
        mouse_loop(click, mousewheel);
    }

    // We have moved the mouse the required distance, no need to move it at any later time.
    cursor.delta.set(ORIGIN);
}

/// `CheckSoftLimit`: check the soft limit of deletable (non vital, non sticky) windows.
fn check_soft_limit() {
    let window_soft_limit = || usize::from(settings_client().gui.window_soft_limit.get());
    if window_soft_limit() == 0 {
        return;
    }

    loop {
        let mut deletable_count = 0;
        let mut last_deletable = None;
        for w in windows_from_front() {
            if w.window_class() != WindowClass::WC_MAIN_WINDOW
                && !is_vital_window(w)
                && !w.flags().test(WindowFlag::Sticky)
            {
                last_deletable = Some(w);
                deletable_count += 1;
            }
        }

        // We've not reached the soft limit yet.
        if deletable_count <= window_soft_limit() {
            break;
        }

        native_assert!(last_deletable.is_some());
        last_deletable.expect("a window was counted").close(0);
    }
}

/// `InputLoop`: regular call from the global game loop.
#[inline(never)] // Callgrind names it.
pub(super) fn input_loop() {
    // World generation is multithreaded and messes with companies. But there is no company related
    // window open anyway, so _current_company is not used.
    native_assert!(has_modal_progress() || is_local_company(shared()));

    check_soft_limit();

    // Process scheduled window deletion.
    delete_closed_windows();

    // `handle_mouse_events` was already called for this tick
    handle_mouse_events();
}

#[cfg(test)]
mod tests;
