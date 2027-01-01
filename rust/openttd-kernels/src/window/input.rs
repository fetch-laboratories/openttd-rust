/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The keyboard (`window.cpp`): which window a key goes to, and the scrolling of the map by the
//! arrow keys and by the mouse at the edge of a view, and the keys and the text for an edit box
//! (`misc_gui.cpp`).
//!
//! The safety contract is that of `window_gui.rs`.

#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use super::focused_window;
use super::list::windows_from_back;
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use super::list::windows_from_front;
use super::{edit_box_in_global_focus, find_window_from_pt};
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::command_post::shared;
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::company::is_local_company;
use crate::geometry_type::Point;
use crate::gfx_func::cursor::cursor;
use crate::gfx_func::screen::{dirkeys, fullscreen, shift_pressed};
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::gfx_type::WindowKeyCodes;
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::hotkeys::handle_global_hotkeys;
use crate::openttd::GameMode;
use crate::progress::has_modal_progress;
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::querystring_gui::QueryString;
use crate::querystring_gui::QueryStringRef;
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::services_assert::native_assert;
use crate::session::game_mode;
use crate::settings_type::settings_client;
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::textbuf_type::HandleKeyPressResult;
use crate::viewport::movement::{cancel_follow, is_pt_in_viewport};
use crate::viewport_type::ViewportRef;
use crate::widget_type::{NWidgetDisplayFlag, WidgetType};
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::widgets::{WID_OSK_CANCEL, WID_OSK_OK};
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::window_func::find_window_by_id;
use crate::window_func::get_main_window;
use crate::window_gui::{
    WindowFlag, WindowRef, scroller_click_timeout, set_scroller_click_timeout,
};
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
use crate::window_type::{EventState, WindowNumber};
use crate::window_type::{INVALID_WIDGET, WidgetID, WindowClass};
use crate::zoom_func::scale_by_zoom;

/// Values for `_settings_client.gui.auto_scrolling`.
#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
struct ViewportAutoscrolling(u8);
impl ViewportAutoscrolling {
    /// Do not autoscroll when mouse is at edge of viewport.
    const VA_DISABLED: Self = Self(0);
    /// Scroll main viewport at edge when using fullscreen.
    const VA_MAIN_VIEWPORT_FULLSCREEN: Self = Self(1);
    /// Scroll all viewports at their edges.
    const VA_EVERY_VIEWPORT: Self = Self(3);
}

/// `FocusedWindowIsConsole`: check if a console is focused.
#[cfg(all(feature = "sdl2", not(openttd_dedicated)))]
pub(crate) fn focused_window_is_console() -> bool {
    focused_window().is_some_and(|w| w.window_class() == WindowClass::WC_CONSOLE)
}

/// Offer a key to a window: first by its hotkeys, then as it is.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
fn offer_key(w: WindowRef, key: u32, keycode: u16) -> EventState {
    let hotkey = w.window_desc().check_match(keycode);
    if hotkey >= 0 && w.on_hotkey(hotkey) == EventState::ES_HANDLED {
        return EventState::ES_HANDLED;
    }
    w.on_key_press(key, keycode)
}

/// `HandleKeypress`: handle keyboard input. `keycode` is the virtual keycode of the key, and `key`
/// the Unicode character of the key.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
#[expect(
    clippy::cast_possible_truncation,
    reason = "CheckMatch, OnKeyPress and HandleEditBoxKey take the uint as uint16_t"
)]
pub(crate) fn handle_keypress(keycode: u32, mut key: u32) {
    // World generation is multithreaded and messes with companies. But there is no company related
    // window open anyway, so _current_company is not used.
    native_assert!(has_modal_progress() || is_local_company(shared()));

    // The Unicode standard defines an area called the private use area. Code points in this area
    // are reserved for private use and thus not portable between systems. For instance, Apple
    // defines code points for the arrow keys in this area, but these are only printable on a
    // system running OS X. We don't want these keys to show up in text fields and such, and thus
    // we have to clear the unicode character when we encounter such a key.
    if (0xE000..=0xF8FF).contains(&key) {
        key = 0;
    }

    // If both key and keycode is zero, we don't bother to process the event.
    if key == 0 && keycode == 0 {
        return;
    }
    let keycode = keycode as u16;

    // Check if the focused window has a focused editbox
    if edit_box_in_global_focus()
        && let Some(focused) = focused_window()
    {
        // All input will in this case go to the focused editbox
        let state = if focused.window_class() == WindowClass::WC_CONSOLE {
            focused.on_key_press(key, keycode)
        } else {
            let edit_box = focused.nested_focus().expect("an edit box has the focus");
            focused.handle_edit_box_key(edit_box.index(), key, keycode)
        };
        if state == EventState::ES_HANDLED {
            return;
        }
    }

    // Call the event, start with the uppermost window, but ignore the toolbar.
    for w in windows_from_front() {
        if w.window_class() != WindowClass::WC_MAIN_TOOLBAR
            && offer_key(w, key, keycode) == EventState::ES_HANDLED
        {
            return;
        }
    }

    // When there is no toolbar w is none, check for that
    if let Some(w) = find_window_by_id(WindowClass::WC_MAIN_TOOLBAR, WindowNumber::from_base(0))
        && offer_key(w, key, keycode) == EventState::ES_HANDLED
    {
        return;
    }

    handle_global_hotkeys(keycode);
}

/// `HandleTextInput`: handle text input. `str` is the text string to input, `marked` tells if the
/// input is a marked composition string from an IME, and `caret` moves the caret to this point in
/// the insertion string.
#[cfg(all(not(openttd_dedicated), any(windows, feature = "sdl2")))]
pub(crate) fn handle_text_input(str: &[u8], marked: bool, caret: Option<usize>) {
    if !edit_box_in_global_focus() {
        return;
    }
    let Some(focused) = focused_window() else {
        return;
    };

    let wid = if focused.window_class() == WindowClass::WC_CONSOLE {
        0
    } else {
        let edit_box = focused.nested_focus().expect("an edit box has the focus");
        edit_box.index()
    };
    focused.insert_text_string(wid, str, marked, caret);
}

/// `HandleCtrlChanged`: state of CONTROL key has changed.
#[cfg(all(
    not(openttd_dedicated),
    any(windows, feature = "sdl2", feature = "allegro")
))]
pub(crate) fn handle_ctrl_changed() {
    // Call the event, start with the uppermost window.
    for w in windows_from_front() {
        if w.on_ctrl_state_change() == EventState::ES_HANDLED {
            return;
        }
    }
}

/// Move the destination of a view by a distance on the screen.
fn scroll_by(vp: ViewportRef, x: i32, y: i32) {
    if x != 0 {
        let distance = scale_by_zoom(x, vp.zoom());
        vp.set_dest_scrollpos_x(vp.dest_scrollpos_x().wrapping_add(distance));
    }
    if y != 0 {
        let distance = scale_by_zoom(y, vp.zoom());
        vp.set_dest_scrollpos_y(vp.dest_scrollpos_y().wrapping_add(distance));
    }
}

/// How far a mouse at `pos` in a view of this size is in the 15 pixels at an edge; negative at the
/// left and the upper one.
fn into_edge(pos: i32, size: i32) -> i32 {
    if pos.wrapping_sub(15) < 0 {
        pos.wrapping_sub(15)
    } else {
        15_i32.wrapping_sub(size.wrapping_sub(pos)).max(0)
    }
}

/// `HandleAutoscroll`: if needed and switched on, perform auto scrolling (automatically moving
/// window contents when mouse is near edge of the window).
pub(super) fn handle_autoscroll() {
    /// How many pixels the view moves for each pixel into the edge.
    const SCROLLSPEED: i32 = 3;

    if game_mode() == GameMode::GM_MENU || has_modal_progress() {
        return;
    }
    let auto_scrolling = ViewportAutoscrolling(settings_client().gui.auto_scrolling.get());
    if auto_scrolling == ViewportAutoscrolling::VA_DISABLED
        || (auto_scrolling == ViewportAutoscrolling::VA_MAIN_VIEWPORT_FULLSCREEN && !fullscreen())
    {
        return;
    }

    let pos = cursor().pos.get();
    let Some(w) = find_window_from_pt(pos.x, pos.y) else {
        return;
    };
    if w.flags().test(WindowFlag::DisableVpScroll)
        || (auto_scrolling != ViewportAutoscrolling::VA_EVERY_VIEWPORT
            && w.window_class() != WindowClass::WC_MAIN_WINDOW)
    {
        return;
    }
    let Some(vp) = w
        .viewport()
        .filter(|&vp| is_pt_in_viewport(vp, pos.x, pos.y))
    else {
        return;
    };

    // here allows scrolling in both x and y axis
    let x = into_edge(pos.x.wrapping_sub(vp.left()), vp.width());
    let y = into_edge(pos.y.wrapping_sub(vp.top()), vp.height());
    // If we succeed at scrolling in any direction, stop following a vehicle.
    if x != 0 || y != 0 {
        cancel_follow(vp, w.window_class());
        scroll_by(vp, x.wrapping_mul(SCROLLSPEED), y.wrapping_mul(SCROLLSPEED));
    }
}

/// `scrollamt`: describes all the different arrow key combinations the game allows when it is in
/// scrolling mode. The real arrow keys are bitwise numbered as 1 = left, 2 = up, 4 = right,
/// 8 = down.
const SCROLLAMT: [(i32, i32); 16] = [
    (0, 0),   //  no key specified
    (-2, 0),  //  1 : left
    (0, -2),  //  2 : up
    (-2, -1), //  3 : left  + up
    (2, 0),   //  4 : right
    (0, 0),   //  5 : left  + right = nothing
    (2, -1),  //  6 : right + up
    (0, -2),  //  7 : right + left  + up = up
    (0, 2),   //  8 : down
    (-2, 1),  //  9 : down  + left
    (0, 0),   // 10 : down  + up    = nothing
    (-2, 0),  // 11 : left  + up    +  down = left
    (2, 1),   // 12 : down  + right
    (0, 2),   // 13 : left  + right +  down = down
    (2, 0),   // 14 : right + up    +  down = right
    (0, 0),   // 15 : left  + up    +  right + down  = nothing
];

/// `HandleKeyScrolling`: scroll the main view by the arrow keys.
pub(super) fn handle_key_scrolling() {
    // Check that any of the dirkeys is pressed and that the focused window doesn't have an
    // edit-box as focused widget.
    let dirkeys = dirkeys();
    if dirkeys == 0 || edit_box_in_global_focus() {
        return;
    }
    let factor = if shift_pressed() { 50 } else { 10 };

    let game_mode = game_mode();
    if game_mode != GameMode::GM_MENU && game_mode != GameMode::GM_BOOTSTRAP {
        let main_window = get_main_window();
        let vp = main_window
            .viewport()
            .expect("the main window has a viewport");
        // Key scrolling stops following a vehicle.
        cancel_follow(vp, main_window.window_class());

        // `ScrollMainViewport`.
        let (x, y) = SCROLLAMT[usize::from(dirkeys)];
        scroll_by(vp, x * factor, y * factor);
    }
}

impl WindowRef {
    /// `Window::GetCaretPosition`: get the current caret position if an edit box has the focus.
    /// Returns the top-left location of the caret, relative to the window.
    pub(crate) fn base_get_caret_position(self) -> Point {
        if let Some(focused) = self.nested_focus()
            && focused.r#type() == WidgetType::WWT_EDITBOX
            && let Some(query) = self.query_string(focused.index())
        {
            return query.get_caret_position(self, focused.index());
        }

        Point { x: 0, y: 0 }
    }

    /// `HandleEditBoxKey`: process keypress for editbox widget. `wid` is the editbox widget, `key`
    /// the Unicode value of the key, and `keycode` the untranslated key code including shift state.
    /// Returns `ES_HANDLED` if the key press has been handled and no other window should receive
    /// the event.
    #[cfg(all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    ))]
    fn handle_edit_box_key(self, wid: WidgetID, key: u32, keycode: u16) -> EventState {
        let Some(query) = self.query_string(wid) else {
            return EventState::ES_NOT_HANDLED;
        };
        let is_osk = self.window_class() == WindowClass::WC_OSK;
        let nowhere = Point { x: 0, y: 0 };

        let mut action = QueryString::ACTION_NOTHING;

        match query.handle_key_press(key, WindowKeyCodes::from_underlying(keycode)) {
            HandleKeyPressResult::HKPR_EDITING => {
                self.set_widget_dirty(wid);
                self.on_editbox_changed(wid);
            }

            HandleKeyPressResult::HKPR_CURSOR => {
                self.set_widget_dirty(wid);
                // For the OSK also invalidate the parent window
                if is_osk {
                    self.invalidate_data(0, true);
                }
            }

            HandleKeyPressResult::HKPR_CONFIRM => {
                if is_osk {
                    self.on_click(nowhere, WID_OSK_OK, 1);
                } else if query.ok_button() >= 0 {
                    self.on_click(nowhere, query.ok_button(), 1);
                } else {
                    action = query.ok_button();
                }
            }

            HandleKeyPressResult::HKPR_CANCEL => {
                if is_osk {
                    self.on_click(nowhere, WID_OSK_CANCEL, 1);
                } else if query.cancel_button() >= 0 {
                    self.on_click(nowhere, query.cancel_button(), 1);
                } else {
                    action = query.cancel_button();
                }
            }

            HandleKeyPressResult::HKPR_NOT_HANDLED => return EventState::ES_NOT_HANDLED,

            _ => {}
        }

        match action {
            QueryString::ACTION_DESELECT => self.unfocus_focused_widget(),

            QueryString::ACTION_CLEAR => {
                if query.is_empty() {
                    // If already empty, unfocus instead
                    self.unfocus_focused_widget();
                } else {
                    query.delete_all();
                    self.set_widget_dirty(wid);
                    self.on_editbox_changed(wid);
                }
            }

            _ => {}
        }

        EventState::ES_HANDLED
    }

    /// `Window::InsertTextString`: insert a text string at the cursor position into the edit box
    /// widget. `wid` is the edit box widget, and `str` the text string to insert.
    pub(crate) fn base_insert_text_string(
        self,
        wid: WidgetID,
        str: &[u8],
        marked: bool,
        caret: Option<usize>,
    ) {
        let Some(query) = self.query_string(wid) else {
            return;
        };

        if query.with_text(|text| text.insert_string(str, marked, caret)) || marked {
            self.set_widget_dirty(wid);
            self.on_editbox_changed(wid);
        }
    }

    /// Unclick scrollbar buttons if they are pressed.
    fn raise_scrollbar_buttons(self) {
        for nwid in self.widgets() {
            if matches!(
                nwid.r#type(),
                WidgetType::NWID_HSCROLLBAR | WidgetType::NWID_VSCROLLBAR
            ) && (nwid.has_disp_flag(NWidgetDisplayFlag::ScrollbarUp)
                || nwid.has_disp_flag(NWidgetDisplayFlag::ScrollbarDown))
            {
                nwid.reset_disp_flag(NWidgetDisplayFlag::ScrollbarUp);
                nwid.reset_disp_flag(NWidgetDisplayFlag::ScrollbarDown);
                self.set_mouse_capture_widget(INVALID_WIDGET);
                nwid.set_dirty(self);
            }
        }
    }

    /// Handle editboxes: `HandleEditBox` of each.
    fn handle_edit_boxes(self) {
        let mut position = 0;
        while let Some(entry) = self.query_string_at(position) {
            if let Some(query) = QueryStringRef::from_ptr(entry.second) {
                query.handle_edit_box(self, entry.first);
            }
            position += 1;
        }
    }
}

/// `DecreaseWindowCounters`: what windows do every 30 milliseconds.
pub(super) fn decrease_window_counters() {
    if scroller_click_timeout() != 0 {
        set_scroller_click_timeout(scroller_click_timeout() - 1);
    }

    for w in windows_from_back() {
        if scroller_click_timeout() == 0 {
            w.raise_scrollbar_buttons();
        }
        w.handle_edit_boxes();
        w.on_mouse_loop();
    }

    for w in windows_from_back() {
        if !w.flags().test(WindowFlag::Timeout) {
            continue;
        }
        let timeout_timer = w.timeout_timer().wrapping_sub(1);
        w.set_timeout_timer(timeout_timer);
        if timeout_timer == 0 {
            w.set_flags(w.flags().reset(WindowFlag::Timeout));

            w.on_timeout();
            w.raise_buttons(true);
        }
    }
}
