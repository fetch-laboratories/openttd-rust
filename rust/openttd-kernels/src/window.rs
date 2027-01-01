/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the window system does with windows (`window.cpp`): closing, focus, highlights, news for
//! windows and repainting. Their list is in [`list`], the keyboard in `input`, what happens in each
//! frame in [`update`], the mouse in `mouse`, and what other modules call in `window_func.rs`.
//! Descriptions, opening and placing are in [`desc`], [`opening`] and [`placing`]. A window that is
//! Rust itself is described in [`rust_window`].
//!
//! Every call of a handler can close, open, raise or resize any window, also its own. So no
//! reference to a record or a member spans one: each member is loaded where the original reads it.
//! The safety contract is that of `window_gui.rs`.

pub(crate) mod desc;
mod exports;
pub(crate) mod handler;
pub(crate) mod input;
pub(crate) mod installed;
pub(crate) mod list;
pub(crate) mod mouse;
pub(crate) mod opening;
pub(crate) mod placing;
pub(crate) mod rust_window;
pub(crate) mod update;

use crate::backup_type::CurDpiBackup;
use crate::blitter::current_blitter;
use crate::game_state::GameState;
use crate::geometry_type::{Point, Rect};
use crate::gfx_func::screen::{screen, set_cur_dpi};
use crate::gfx_type::{DrawPixelInfo, TextColour};
use crate::math::is_inside_bs;
use crate::progress::has_modal_progress;
use crate::services_assert::native_assert;
use crate::viewport::placing::{is_callback_window, reset_object_to_place};
use crate::widget_type::{NWidgetDisplayFlag, WidgetRef, WidgetType};
use crate::window_func::find_window_by_id;
use crate::window_gui::{NativeWindow, WindowFlag, WindowRef};
use crate::window_type::{EventState, WidgetID, WindowClass, WindowNumber};
use crate::zoom_type::ZoomLevel;
use list::{window_in_front_of, windows_from_back, windows_from_front};
use rust_window::assert_none_borrowed;

/// `_focused_window`: window that currently has focus. The main purpose is to generate
/// `FocusLost` events, not to give next window in z-order focus when a window is closed.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_focused_window")]
static FOCUSED_WINDOW: GameState<NativeWindow> = GameState::new(NativeWindow::NULL);
/// `_mouseover_last_w`: window of the last `OnMouseOver` event.
static MOUSEOVER_LAST_W: GameState<NativeWindow> = GameState::new(NativeWindow::NULL);
/// `_last_scroll_window`: window of the last scroll event.
static LAST_SCROLL_WINDOW: GameState<NativeWindow> = GameState::new(NativeWindow::NULL);

/// The window that one of these variables names, if it names one.
#[expect(unsafe_code, reason = "one load of the module's static")]
fn load(variable: &GameState<NativeWindow>) -> Option<WindowRef> {
    // SAFETY: The module's contract.
    unsafe { variable.get().read() }.window()
}

/// Store a window, or none, in one of these variables.
#[expect(unsafe_code, reason = "one store of the module's static")]
fn store(variable: &GameState<NativeWindow>, w: Option<WindowRef>) {
    // SAFETY: The module's contract.
    unsafe { variable.get().write(NativeWindow::from_window(w)) };
}

/// `_focused_window`.
#[must_use]
pub fn focused_window() -> Option<WindowRef> {
    load(&FOCUSED_WINDOW)
}

/// Whether a widget is an edit box.
fn is_edit_box(widget: Option<WidgetRef>) -> bool {
    widget.is_some_and(|widget| widget.r#type() == WidgetType::WWT_EDITBOX)
}

/// `SetFocusedWindow`: set the window that has the focus.
pub fn set_focused_window(w: Option<WindowRef>) {
    assert_none_borrowed();
    let old_focused = focused_window();
    if old_focused == w {
        return;
    }

    // Don't focus a tooltip
    if w.is_some_and(|w| w.window_class() == WindowClass::WC_TOOLTIPS) {
        return;
    }

    // Invalidate focused widget
    if let Some(old_focused) = old_focused
        && let Some(widget) = old_focused.nested_focus()
    {
        widget.set_dirty(old_focused);
    }

    // Remember which window was previously focused
    store(&FOCUSED_WINDOW, w);

    // So we can inform it that it lost focus
    if let Some(old_focused) = old_focused {
        old_focused.on_focus_lost(false);
    }
    // That may have moved the focus again.
    if let Some(focused) = focused_window() {
        focused.on_focus();
    }
}

/// `VideoDriver::GetInstance()->EditBoxGainedFocus()`: text input begins.
pub fn edit_box_gained_focus() {
    crate::video_driver::instance().edit_box_gained_focus();
}

/// `VideoDriver::GetInstance()->EditBoxLostFocus()`: text input ends.
pub fn edit_box_lost_focus() {
    crate::video_driver::instance().edit_box_lost_focus();
}

/// `EditBoxInGlobalFocus`: check if an edit box is in global focus. That is if focused window has
/// a edit box as focused widget, or if a console is focused.
pub(crate) fn edit_box_in_global_focus() -> bool {
    // The console does not have an edit box so a special case is needed.
    focused_window().is_some_and(|w| {
        w.window_class() == WindowClass::WC_CONSOLE || is_edit_box(w.nested_focus())
    })
}

impl WindowRef {
    /// `IsWidgetGloballyFocused`: check if given widget has user input focus. This means that both
    /// the window has focus and that the given widget has focus within the window.
    pub(crate) fn is_widget_globally_focused(self, widget_index: WidgetID) -> bool {
        focused_window() == Some(self)
            && self
                .nested_focus()
                .is_some_and(|focused| focused.index() == widget_index)
    }

    /// `UnfocusFocusedWidget`: makes no widget on this window have focus. The function however
    /// doesn't change which window has focus.
    pub(crate) fn unfocus_focused_widget(self) {
        let Some(focused) = self.nested_focus() else {
            return;
        };
        if is_edit_box(Some(focused)) {
            edit_box_lost_focus();
        }

        // Repaint the widget that lost focus. A focused edit box may else leave the caret on the
        // screen.
        focused.set_dirty(self);
        self.set_nested_focus(None);
    }

    /// `SetFocusedWidget`: set focus within this window to the given widget. The function however
    /// doesn't change which window has focus. Returns whether focus has changed.
    #[expect(
        clippy::must_use_candidate,
        reason = "the original's callers ignore the result"
    )]
    pub fn set_focused_widget(self, widget_index: WidgetID) -> bool {
        let widget = self.widget(widget_index);
        // `GetWidget<NWidgetCore>` checks its cast.
        native_assert!(widget.is_none_or(|widget| widget.widget_class().is_core()));
        native_assert!(widget.is_some()); // Setting focus to a non-existing widget is a bad idea.

        if let Some(focused) = self.nested_focus() {
            // Do nothing if widget_index is already focused.
            if widget == Some(focused) {
                return false;
            }

            // Repaint the widget that lost focus. A focused edit box may else leave the caret on
            // the screen.
            focused.set_dirty(self);
            if is_edit_box(Some(focused)) {
                edit_box_lost_focus();
            }
        }

        self.set_nested_focus(widget);
        if is_edit_box(widget) {
            edit_box_gained_focus();
        }
        true
    }

    /// `Window::OnFocus`: called when window gains focus.
    pub(crate) fn base_on_focus(self) {
        if is_edit_box(self.nested_focus()) {
            edit_box_gained_focus();
        }
    }

    /// `Window::OnFocusLost`: called when window loses focus.
    pub(crate) fn base_on_focus_lost(self) {
        if is_edit_box(self.nested_focus()) {
            edit_box_lost_focus();
        }
    }

    /// `Window::OnHotkey`: a hotkey has been pressed. `hotkey` is by default a widget index of a
    /// button or editbox. Returns `ES_HANDLED` if the key press has been handled, and the hotkey is
    /// not unavailable for some reason.
    #[must_use]
    pub fn base_on_hotkey(self, hotkey: i32) -> EventState {
        if hotkey < 0 {
            return EventState::ES_NOT_HANDLED;
        }

        let Some(nw) = self.widget(hotkey) else {
            return EventState::ES_NOT_HANDLED;
        };
        // `GetWidget<NWidgetCore>` checks its cast.
        native_assert!(nw.widget_class().is_core());
        if nw.is_disabled() {
            return EventState::ES_NOT_HANDLED;
        }

        if is_edit_box(Some(nw)) {
            if self.is_shaded() {
                return EventState::ES_NOT_HANDLED;
            }

            // Focus editbox
            self.set_focused_widget(hotkey);
            set_focused_window(Some(self));
        } else {
            // Click button
            self.on_click(Point { x: 0, y: 0 }, hotkey, 1);
        }
        EventState::ES_HANDLED
    }

    /// `Window::OnDropdownClose`: a dropdown window associated to this window has been closed. `pt`
    /// is the point inside the window the mouse resides on after closure, `widget` the button that
    /// the dropdown is associated with, `index` the element that is selected, and `instant_close`
    /// whether the dropdown was configured to close on mouse up.
    ///
    /// # Panics
    /// Panics if `widget` is non-negative and does not name a widget of this window.
    pub fn base_on_dropdown_close(
        self,
        pt: Point,
        widget: WidgetID,
        index: i32,
        click_result: i32,
        instant_close: bool,
    ) {
        if widget < 0 {
            return;
        }

        // Many dropdown selections depend on the position of the main toolbar, so if it doesn't
        // exist (e.g. the end screen has appeared), just skip the instant close behaviour.
        if instant_close
            && find_window_by_id(WindowClass::WC_MAIN_TOOLBAR, WindowNumber::from_base(0)).is_some()
        {
            // Send event for selected option if we're still on the parent button of the dropdown
            // (behaviour of the dropdowns in the main toolbar).
            let under_mouse = self.widget_from_pos(pt);
            if under_mouse.is_some_and(|under_mouse| under_mouse.index() == widget) {
                self.on_dropdown_select(widget, index, click_result);
            }
        }

        // Raise the dropdown button
        let nwi2 = self
            .widget(widget)
            .expect("the button of a dropdown is in its window");
        native_assert!(nwi2.widget_class().is_core());
        if nwi2.r#type().masked() == WidgetType::NWID_BUTTON_DROPDOWN {
            nwi2.reset_disp_flag(NWidgetDisplayFlag::DropdownActive);
        } else {
            nwi2.set_lowered(false);
        }
        nwi2.set_dirty(self);
    }

    /// `DisableAllWidgetHighlight`: disable the highlighted status of all widgets.
    pub(crate) fn disable_all_widget_highlight(self) {
        for widget in self.widgets() {
            if widget.is_highlighted() {
                widget.set_highlighted(TextColour::TC_INVALID);
                widget.set_dirty(self);
            }
        }

        self.set_flags(self.flags().reset(WindowFlag::Highlighted));
    }

    /// `SetWidgetHighlight`: sets the highlighted status of a widget. `highlighted_colour` is the
    /// colour of highlight, or `TC_INVALID` to disable.
    pub(crate) fn set_widget_highlight(
        self,
        widget_index: WidgetID,
        highlighted_colour: TextColour,
    ) {
        let Some(widget) = self.widget(widget_index) else {
            return;
        };

        widget.set_highlighted(highlighted_colour);
        widget.set_dirty(self);

        if highlighted_colour != TextColour::TC_INVALID {
            // If we set a highlight, the window has a highlight
            self.set_flags(self.flags().set(WindowFlag::Highlighted));
        } else if !self.widgets().any(WidgetRef::is_highlighted) {
            // If nobody has a highlight, disable the flag on the window
            self.set_flags(self.flags().reset(WindowFlag::Highlighted));
        }
    }

    /// `RaiseButtons`: raise the buttons of the window. With `autoraise`, raise only the push
    /// buttons of the window.
    pub fn raise_buttons(self, autoraise: bool) {
        for widget in self.widgets() {
            let tp = widget.r#type();
            if widget.widget_class().is_core()
                && (tp.masked() < WidgetType::WWT_LAST
                    || tp == WidgetType::NWID_PUSHBUTTON_DROPDOWN)
                && (!autoraise || tp.is_push_button() || tp == WidgetType::WWT_EDITBOX)
                && widget.is_lowered()
            {
                widget.set_lowered(false);
                widget.set_dirty(self);
            }
        }

        // Special widgets without widget index
        if let Some(widget) = self
            .root()
            .and_then(|root| root.get_widget_of_type(WidgetType::WWT_DEFSIZEBOX))
            && widget.widget_class().is_core()
        {
            widget.set_lowered(false);
            widget.set_dirty(self);
        }
    }

    /// `FindChildWindow`: find the window whose parent pointer points to this window. `wc` is the
    /// window class of the window to find; `WC_INVALID` if class does not matter.
    #[must_use]
    pub fn find_child_window(self, wc: WindowClass) -> Option<Self> {
        windows_from_back().find(|v| {
            (wc == WindowClass::WC_INVALID || wc == v.window_class()) && v.parent() == Some(self)
        })
    }

    /// `FindChildWindowById`: find the window whose parent pointer points to this window, by its
    /// class and window number.
    #[must_use]
    pub fn find_child_window_by_id(self, wc: WindowClass, number: WindowNumber) -> Option<Self> {
        windows_from_back().find(|v| {
            wc == v.window_class() && number == v.window_number() && v.parent() == Some(self)
        })
    }

    /// `CloseChildWindows`: close all children a window might have in a head-recursive manner. `wc`
    /// is the window class of the window to remove; `WC_INVALID` if class does not matter.
    pub fn close_child_windows(self, wc: WindowClass) {
        assert_none_borrowed();
        while let Some(child) = self.find_child_window(wc) {
            child.close(0);
        }
    }

    /// `CloseChildWindowById`: close all children a window might have in a head-recursive manner,
    /// by their class and window number.
    pub fn close_child_window_by_id(self, wc: WindowClass, number: WindowNumber) {
        assert_none_borrowed();
        while let Some(child) = self.find_child_window_by_id(wc, number) {
            child.close(0);
        }
    }

    /// `Window::Close`: hide the window and all its child windows, and mark them for a later
    /// deletion.
    pub fn base_close(self) {
        // Don't close twice.
        if self.closed() {
            return;
        }

        self.set_closed(true);
        // From here on no walk finds the window, nor do the dirty marks its viewport.
        crate::viewport::close_viewport(self.viewport());

        if is_callback_window(self.window_class(), self.window_number()) {
            reset_object_to_place();
        }

        // Prevent Mouseover() from resetting mouse-over coordinates on a non-existing window
        if load(&MOUSEOVER_LAST_W) == Some(self) {
            store(&MOUSEOVER_LAST_W, None);
        }

        // We can't scroll the window when it's closed.
        if load(&LAST_SCROLL_WINDOW) == Some(self) {
            store(&LAST_SCROLL_WINDOW, None);
        }

        // Make sure we don't try to access non-existing query strings.
        self.clear_querystrings();

        // Make sure we don't try to access this window as the focused window when it doesn't exist
        // anymore.
        if focused_window() == Some(self) {
            self.on_focus_lost(true);
            store(&FOCUSED_WINDOW, None);
        }

        self.close_child_windows(WindowClass::WC_INVALID);

        self.set_dirty();

        list::push_closed(self);
    }

    /// `InvalidateData`: mark this window's data as invalid (in need of re-computing). `gui_scope`
    /// is whether the function is called from GUI scope.
    pub fn invalidate_data(self, data: i32, gui_scope: bool) {
        self.set_dirty();
        if !gui_scope {
            // Schedule GUI-scope invalidation for next redraw.
            self.push_scheduled_invalidation(data);
        }
        self.on_invalidate_data(data, gui_scope);
    }

    /// `ProcessScheduledResize`: process scheduled `OnResize()` event.
    fn process_scheduled_resize(self) {
        // Sometimes OnResize() resizes the window again, in which case we can reprocess
        // immediately.
        while self.scheduled_resize() {
            self.set_scheduled_resize(false);
            self.on_resize();
        }
    }

    /// `ProcessScheduledInvalidations`: process all scheduled invalidations. Those that a handler
    /// schedules meanwhile are dropped: the original grows the vector that it iterates.
    fn process_scheduled_invalidations(self) {
        let scheduled = self.scheduled_invalidations();
        if scheduled == 0 {
            return;
        }
        for position in 0..scheduled {
            if self.window_class() == WindowClass::WC_INVALID {
                break;
            }
            let data = self
                .scheduled_invalidation(position)
                .expect("only this function removes entries");
            self.on_invalidate_data(data, true);
        }
        self.clear_scheduled_invalidations();
    }

    /// `ProcessHighlightedInvalidations`: process all invalidation of highlighted widgets.
    fn process_highlighted_invalidations(self) {
        if !self.flags().test(WindowFlag::Highlighted) {
            return;
        }

        for widget in self.widgets() {
            if widget.is_highlighted() {
                widget.set_dirty(self);
            }
        }
    }
}

/// The loop of `UpdateWindows` that processes invalidations before anything else, window by window.
fn process_scheduled_events() {
    for w in windows_from_back() {
        w.process_scheduled_resize();
        w.process_scheduled_invalidations();
        w.process_highlighted_invalidations();
    }
}

/// `MayBeShown`: returns whether a window may be shown or not.
fn may_be_shown(w: WindowRef) -> bool {
    // If we're not modal, everything is okay.
    if !has_modal_progress() {
        return true;
    }

    matches!(
        w.window_class(),
        // The background, i.e. the game; the actual progress window; the abort window.
        WindowClass::WC_MAIN_WINDOW
            | WindowClass::WC_MODAL_PROGRESS
            | WindowClass::WC_CONFIRM_POPUP_QUERY
    )
}

/// Whether a window and a rectangle intersect with each other.
fn intersects(w: WindowRef, area: Rect) -> bool {
    area.right > w.left()
        && area.bottom > w.top()
        && area.left < w.left().wrapping_add(w.width())
        && area.top < w.top().wrapping_add(w.height())
}

/// `DrawOverlappedWindow`: generate repaint events for the visible part of window `w` within the
/// rectangle.
///
/// The function goes recursively upwards in the window stack, and splits the rectangle into
/// multiple pieces at the window edges, so obscured parts are not redrawn.
fn draw_overlapped_window(w: WindowRef, area: Rect) {
    let mut above = Some(w);
    loop {
        above = window_in_front_of(above);
        let Some(v) = above else { break };
        if !may_be_shown(v) || !intersects(v, area) {
            continue;
        }

        let split_columns = |x: i32| {
            draw_overlapped_window(w, Rect { right: x, ..area });
            draw_overlapped_window(w, Rect { left: x, ..area });
        };
        let split_rows = |y: i32| {
            draw_overlapped_window(w, Rect { bottom: y, ..area });
            draw_overlapped_window(w, Rect { top: y, ..area });
        };

        // The original loads the edge once for both parts.
        let (left, right) = (v.left(), v.left().wrapping_add(v.width()));
        if area.left < left {
            split_columns(left);
            return;
        }
        if area.right > right {
            split_columns(right);
            return;
        }
        let (top, bottom) = (v.top(), v.top().wrapping_add(v.height()));
        if area.top < top {
            split_rows(top);
            return;
        }
        if area.bottom > bottom {
            split_rows(bottom);
            return;
        }

        return;
    }

    // Setup blitter, and dispatch a repaint event to the window
    let screen = screen();
    set_cur_dpi(DrawPixelInfo {
        dst_ptr: current_blitter().move_to(screen.dst_ptr, area.left, area.top),
        left: area.left.wrapping_sub(w.left()),
        top: area.top.wrapping_sub(w.top()),
        width: area.right.wrapping_sub(area.left),
        height: area.bottom.wrapping_sub(area.top),
        pitch: screen.pitch,
        zoom: ZoomLevel::Min,
    });
    w.on_paint();
}

/// `DrawOverlappedWindowForAll`: from a rectangle that needs redrawing, find the windows that
/// intersect with the rectangle. These windows should be re-painted.
pub(crate) fn draw_overlapped_window_for_all(area: Rect) {
    let mut bk = screen();
    let dpi_backup = CurDpiBackup::with(&raw mut bk);

    for w in windows_from_back() {
        if may_be_shown(w) && intersects(w, area) {
            // The window intersects with the rectangle => needs repaint
            let visible = Rect {
                left: area.left.max(w.left()),
                top: area.top.max(w.top()),
                right: area.right.min(w.left().wrapping_add(w.width())),
                bottom: area.bottom.min(w.top().wrapping_add(w.height())),
            };
            draw_overlapped_window(w, visible);
        }
    }

    drop(dpi_backup);
}

/// `FindWindowFromPt`: do a search for a window at specific coordinates. For this we start at the
/// topmost window, obviously and work our way down to the bottom.
#[expect(clippy::cast_sign_loss, reason = "IsInsideBS compares `size_t`s")]
#[must_use]
pub fn find_window_from_pt(x: i32, y: i32) -> Option<WindowRef> {
    windows_from_front().find(|&w| {
        may_be_shown(w)
            && is_inside_bs(x as usize, w.left() as usize, w.width() as usize)
            && is_inside_bs(y as usize, w.top() as usize, w.height() as usize)
    })
}

#[cfg(test)]
mod tests;
