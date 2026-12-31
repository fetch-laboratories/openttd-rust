/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI related to errors (`error_gui.cpp`): the window of an error message, and the queue of those
//! that wait for it. A command's error and most others come here from `error.rs` of the core.

use openttd_kernels::company_type::CompanyID;
use openttd_kernels::gfx_type::{Colours, FontSize, StringAlignment, TextColour};
use openttd_kernels::gui_api::{
    CC_ERROR, CC_WARNING, CompanyRef, ErrorMessageData, GameState, NWidgetPart, Point, Rect,
    RustWindowDesc, SPR_GRADIENT, TextStyle, TimeoutTimer, WarningLevel, WidgetDimensions,
    WidgetID, WidgetSize, WidgetType, WindowClass, WindowDefaultFlags, WindowHandler, WindowNumber,
    WindowPosition, WindowRef, cursor, draw_company_manager_face,
    draw_string_multi_line_with_clipping, find_window_by_id, game_mode, get_main_view_top,
    get_scaled_sprite_size, get_string, get_string_height, iconsole_print, is_valid_company,
    maxdim, new_window, right_button_down, screen_size, set_red_error_square, settings_client,
    widget_dimensions,
};
use openttd_kernels::openttd::GameMode;
use openttd_kernels::services::ByteSpan;
use openttd_kernels::services_assert::native_assert;
use openttd_kernels::strings_type::StringParameterData::Integer;
use openttd_kernels::strings_type::{EncodedString, StringID};
use openttd_kernels::table::strings::{
    STR_ERROR_MESSAGE_CAPTION, STR_ERROR_MESSAGE_CAPTION_OTHER_COMPANY, STR_NULL,
};
use openttd_kernels::tile_type::TileIndex;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget, nwidget_id, set_fill, set_minimal_size, set_padding,
    set_padding_rect, set_string_tip,
};
use openttd_kernels::widgets::{WID_EM_CAPTION, WID_EM_FACE, WID_EM_MESSAGE};
use std::cell::Cell;
use std::collections::VecDeque;

/// `_nested_errmsg_widgets`.
#[rustfmt::skip]
const NESTED_ERRMSG_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_RED),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_RED, WID_EM_CAPTION), set_string_tip(STR_ERROR_MESSAGE_CAPTION, STR_NULL),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_RED),
        nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_EM_MESSAGE), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup), set_fill(1, 0), set_minimal_size(236, 0),
    end_container(),
];

/// `_errmsg_desc`.
pub(crate) static ERRMSG_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_ERRMSG,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_ERRMSG_WIDGETS,
);

/// `_nested_errmsg_face_widgets`.
#[rustfmt::skip]
const NESTED_ERRMSG_FACE_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget(WidgetType::WWT_CLOSEBOX, Colours::COLOUR_RED),
        nwidget_id(WidgetType::WWT_CAPTION, Colours::COLOUR_RED, WID_EM_CAPTION),
    end_container(),
    nwidget(WidgetType::WWT_PANEL, Colours::COLOUR_RED),
        ncontainer(WidgetType::NWID_HORIZONTAL),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_EM_FACE), set_padding(2, 0, 2, 2), set_fill(0, 1), set_minimal_size(92, 119),
            nwidget_id(WidgetType::WWT_EMPTY, Colours::INVALID_COLOUR, WID_EM_MESSAGE), set_padding_rect(WidgetDimensions::UNSCALED.modalpopup), set_fill(1, 1), set_minimal_size(236, 0),
        end_container(),
    end_container(),
];

/// `_errmsg_face_desc`.
pub(crate) static ERRMSG_FACE_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_ERRMSG,
    WindowClass::WC_NONE,
    WindowDefaultFlags::EMPTY,
    NESTED_ERRMSG_FACE_WIDGETS,
);

/// `_error_list`: the actual queue with errors.
static ERROR_LIST: GameState<VecDeque<ErrorMessageData>> = GameState::new(VecDeque::new());
/// `_window_system_initialized`: whether the window system is initialized or not.
static WINDOW_SYSTEM_INITIALIZED: GameState<bool> = GameState::new(false);

/// Use the queue. The closure enters no window.
#[expect(unsafe_code, reason = "borrows the module's static")]
fn with_error_list<R>(change: impl FnOnce(&mut VecDeque<ErrorMessageData>) -> R) -> R {
    // SAFETY: The contract of `GameState`; the borrow ends with the closure, which calls nothing
    // that shows or closes an error.
    change(unsafe { &mut *ERROR_LIST.get() })
}

/// `_window_system_initialized`.
#[expect(unsafe_code, reason = "loads the module's static")]
fn window_system_initialized() -> bool {
    // SAFETY: The contract of `GameState`; the load takes no reference.
    unsafe { WINDOW_SYSTEM_INITIALIZED.get().read() }
}

/// `_window_system_initialized = initialized`.
#[expect(unsafe_code, reason = "stores to the module's static")]
fn set_window_system_initialized(initialized: bool) {
    // SAFETY: The contract of `GameState`; the store takes no reference.
    unsafe { WINDOW_SYSTEM_INITIALIZED.get().write(initialized) };
}

/// The error window, if one is open.
fn error_window() -> Option<WindowRef> {
    find_window_by_id(WindowClass::WC_ERRMSG, WindowNumber::from_base(0))
}

/// `ErrmsgWindow`: window class for displaying an error message window.
struct ErrmsgWindow {
    data: ErrorMessageData,
    /// Height of the `summary_msg` string in pixels in the `WID_EM_MESSAGE` widget.
    height_summary: Cell<i32>,
    /// Height of the `detailed_msg` string in pixels in the `WID_EM_MESSAGE` widget.
    height_detailed: Cell<i32>,
    /// Height of the `extra_msg` string in pixels in the `WID_EM_MESSAGE` widget.
    height_extra: Cell<i32>,
    display_timeout: TimeoutTimer<Self>,
}

impl ErrmsgWindow {
    /// The constructor.
    fn open(data: ErrorMessageData) {
        let desc = if data.has_face() {
            &ERRMSG_FACE_DESC
        } else {
            &ERRMSG_DESC
        };
        new_window(
            desc,
            |w| Self {
                data,
                height_summary: Cell::new(0),
                height_detailed: Cell::new(0),
                height_extra: Cell::new(0),
                display_timeout: TimeoutTimer::new(
                    w,
                    i64::from(settings_client().gui.errmsg_duration.get()) * 1000,
                    |_, w| w.close(0),
                    false,
                ),
            },
            |_, w| w.init_nested(WindowNumber::from_base(0)),
        );
    }
}

/// `distance_to_cursor`: how far a message about a place is above or below the cursor.
const DISTANCE_TO_CURSOR: i32 = 200;

/// The height of a message in a width, or 0 for an empty one.
fn message_height(message: &EncodedString, width: u32) -> i32 {
    if message.is_empty() {
        return 0;
    }
    let message = message.get_decoded_string();
    get_string_height(&message, width.cast_signed(), FontSize::FS_NORMAL)
}

/// `DrawStringMultiLineWithClipping` of a message in the centre of `r`.
fn draw_message(r: Rect, message: &EncodedString, colour: TextColour) {
    let style = TextStyle {
        colour,
        align: StringAlignment::SA_CENTER,
        ..TextStyle::DEFAULT
    };
    let _ = draw_string_multi_line_with_clipping(r, &message.get_decoded_string(), style);
}

impl WindowHandler for ErrmsgWindow {
    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        match widget {
            WID_EM_MESSAGE => {
                let width = size.size.width;
                self.height_summary
                    .set(message_height(&self.data.summary_msg, width));
                self.height_detailed
                    .set(message_height(&self.data.detailed_msg, width));
                self.height_extra
                    .set(message_height(&self.data.extra_msg, width));

                let vsep_wide = widget_dimensions().vsep_wide;
                let mut panel_height = self.height_summary.get();
                if !self.data.detailed_msg.is_empty() {
                    panel_height += self.height_detailed.get() + vsep_wide;
                }
                if !self.data.extra_msg.is_empty() {
                    panel_height += self.height_extra.get() + vsep_wide;
                }

                size.size.height = size.size.height.max(panel_height.cast_unsigned());
            }
            WID_EM_FACE => size.size = maxdim(size.size, get_scaled_sprite_size(SPR_GRADIENT)),
            _ => {}
        }
    }

    fn on_initial_position(
        &self,
        _w: WindowRef,
        sm_width: i16,
        sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        let (sm_width, sm_height) = (i32::from(sm_width), i32::from(sm_height));
        // Position (0, 0) given, center the window.
        if self.data.position.x == 0 && self.data.position.y == 0 {
            let (screen_width, screen_height) = screen_size();
            return Point {
                x: (screen_width - sm_width) >> 1,
                y: (screen_height - sm_height) >> 1,
            };
        }

        // Position the error window just above the cursor. This makes the
        // error window clearly visible, without being in the way of what
        // the user is doing.
        let cursor_pos = cursor().pos.get();
        let mut pt = Point {
            x: cursor_pos.x - sm_width / 2,
            y: cursor_pos.y - (DISTANCE_TO_CURSOR + sm_height),
        };

        if pt.y < get_main_view_top() {
            // Window didn't fit above cursor, so place it below.
            pt.y = cursor_pos.y + DISTANCE_TO_CURSOR;
        }

        pt
    }

    fn on_invalidate_data(&self, w: WindowRef, _data: i32, _gui_scope: bool) {
        // If company gets shut down, while displaying an error about it, remove the error message.
        if self.data.has_face() && !is_valid_company(self.data.company) {
            w.close(0);
        }
    }

    fn get_widget_string(&self, _w: WindowRef, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        if widget == WID_EM_CAPTION && self.data.has_face() {
            let company = Integer(self.data.company.base().into());
            return get_string(STR_ERROR_MESSAGE_CAPTION_OTHER_COMPANY, [company]);
        }

        WindowRef::base_get_widget_string(stringid)
    }

    fn draw_widget(&self, _w: WindowRef, r: Rect, widget: WidgetID) {
        match widget {
            WID_EM_FACE => {
                let c = CompanyRef::from_id(self.data.company);
                draw_company_manager_face(&c.face(), c.colour(), r);
            }

            WID_EM_MESSAGE => {
                let vsep_wide = widget_dimensions().vsep_wide;
                let height_summary = self.height_summary.get();
                let height_detailed = self.height_detailed.get();
                let height_extra = self.height_extra.get();
                // Note: NewGRF supplied error message often do not start with a colour code, so
                // default to white.
                let white = TextColour::TC_WHITE;
                if self.data.detailed_msg.is_empty() {
                    draw_message(r, &self.data.summary_msg, TextColour::TC_FROMSTRING);
                } else if self.data.extra_msg.is_empty() {
                    // Extra space when message is shorter than company face window
                    let extra = (r.height() - height_summary - height_detailed - vsep_wide) / 2;

                    let top_section = r.with_height(height_summary + extra, false);
                    let bottom_section = r.with_height(height_detailed + extra, true);
                    draw_message(top_section, &self.data.summary_msg, white);
                    draw_message(bottom_section, &self.data.detailed_msg, white);
                } else {
                    // Extra space when message is shorter than company face window
                    let extra = (r.height()
                        - height_summary
                        - height_detailed
                        - height_extra
                        - (vsep_wide * 2))
                        / 3;

                    let top_section = r.with_height(height_summary + extra, false);
                    let bottom_section = r.with_height(height_extra + extra, true);
                    let middle_section = top_section.with_y(top_section.bottom, bottom_section.top);
                    draw_message(top_section, &self.data.summary_msg, white);
                    draw_message(middle_section, &self.data.detailed_msg, white);
                    draw_message(bottom_section, &self.data.extra_msg, white);
                }
            }

            _ => {}
        }
    }

    fn on_paint(&self, w: WindowRef) {
        // Start the timeout if not already started and the message is not critical. This is handled
        // during OnPaint so that any delay between creating the window and displaying it does not
        // affect how long the message is visible.
        if !self.data.is_critical && self.display_timeout.has_fired() {
            self.display_timeout.reset();
        }

        w.draw_widgets();
    }

    fn on_mouse_loop(&self, w: WindowRef) {
        // Disallow closing the window too easily, if timeout is disabled
        if right_button_down() && !self.data.is_critical {
            w.close(0);
        }
    }

    fn close(&self, w: WindowRef, _data: i32) {
        set_red_error_square(TileIndex::INVALID_TILE);
        if window_system_initialized() {
            show_first_error();
        }
        w.base_close();
    }
}

/// `ClearErrorMessages`: clear all errors from the queue.
pub(crate) fn clear_error_messages() {
    unshow_critical_error();
    with_error_list(VecDeque::clear);
}

/// `ShowFirstError`: show the first error of the queue.
pub(crate) fn show_first_error() {
    set_window_system_initialized(true);
    if let Some(data) = with_error_list(|list| list.front().cloned()) {
        ErrmsgWindow::open(data);
        with_error_list(VecDeque::pop_front);
    }
}

/// `UnshowCriticalError`: unshow the critical error. This has to happen when a critical
/// error is shown and we uninitialise the window system, i.e.
/// remove all the windows.
pub(crate) fn unshow_critical_error() {
    if let Some(w) = error_window()
        && window_system_initialized()
    {
        let shown = w.with_state(|this: &ErrmsgWindow| this.data.clone());
        if let Some(data) = shown.filter(|data| data.is_critical) {
            with_error_list(|list| list.push_front(data));
        }
        set_window_system_initialized(false);
        w.close(0);
    }
}

/// `ShowErrorMessage`: display an error message in a window. `wl` is the message severity.
pub(crate) fn show_error_message(wl: WarningLevel, data: ErrorMessageData) {
    if wl != WarningLevel::WL_INFO {
        // Print message to console

        let mut message = data.summary_msg.get_decoded_string();
        for more in [&data.detailed_msg, &data.extra_msg] {
            if !more.is_empty() {
                message.push(b' ');
                message.extend_from_slice(&more.get_decoded_string());
            }
        }

        let colour = if wl == WarningLevel::WL_WARNING {
            CC_WARNING
        } else {
            CC_ERROR
        };
        iconsole_print(colour, &message);
    }

    if game_mode() == GameMode::GM_BOOTSTRAP {
        return;
    }
    if settings_client().gui.errmsg_duration.get() == 0 && !data.is_critical {
        return;
    }

    native_assert!(!data.summary_msg.is_empty());

    if let Some(w) = error_window() {
        if w.with_state(|this: &ErrmsgWindow| this.data.is_critical) == Some(true) {
            // A critical error is currently shown.
            if data.is_critical {
                // Push another critical error in the queue of errors,
                // but do not put other errors in the queue.
                with_error_list(|list| list.push_back(data));
            }
            return;
        }
        // A non-critical error was shown.
        w.close(0);
    }
    ErrmsgWindow::open(data);
}

/// `HideActiveErrorMessage`: close active error message window. Returns whether a window was closed.
fn hide_active_error_message() -> bool {
    let Some(w) = error_window() else {
        return false;
    };
    w.close(0);
    true
}

/// `ScheduleErrorMessage`: schedule an error.
/// Note: This does not try to display the error now. This is useful if the window system is not yet
/// running.
pub(crate) fn schedule_error_message(data: ErrorMessageData) {
    native_assert!(!data.summary_msg.is_empty());
    with_error_list(|list| list.push_back(data));
}

/* Exports for the C++ faces of error.h. */

/// `ClearErrorMessages`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_clear_error_messages() {
    clear_error_messages();
}

/// `HideActiveErrorMessage`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_hide_active_error_message() -> u8 {
    hide_active_error_message().into()
}

/// `ShowErrorMessage`, with the bytes of the three encoded strings.
///
/// # Safety
/// The spans view live bytes of `EncodedString`s.
#[expect(unsafe_code, reason = "a C ABI export over the caller's strings")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_error_message(
    summary_msg: ByteSpan,
    detailed_msg: ByteSpan,
    wl: WarningLevel,
    x: i32,
    y: i32,
    extra_msg: ByteSpan,
    company: CompanyID,
) {
    // SAFETY: This function's contract; each borrow ends with the copy.
    let encoded = |span: ByteSpan| EncodedString::from_native(unsafe { span.bytes() });
    let data = ErrorMessageData {
        is_critical: wl == WarningLevel::WL_CRITICAL,
        summary_msg: encoded(summary_msg),
        detailed_msg: encoded(detailed_msg),
        extra_msg: encoded(extra_msg),
        position: Point { x, y },
        company,
    };
    show_error_message(wl, data);
}

#[cfg(test)]
mod tests;
