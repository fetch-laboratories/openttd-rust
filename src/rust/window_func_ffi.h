/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file window_func_ffi.h The window system of Rust (`window/exports.rs`), behind the faces of window_func.h and window_gui.h. */
#ifndef RUST_WINDOW_FUNC_FFI_H
#define RUST_WINDOW_FUNC_FFI_H
#include <cstdint>
#include "../window_type.h"
#include "call_ffi.h"
struct OpenTTDWindow;
enum TextColour : uint16_t;
extern "C" {
extern Window *_focused_window;     ///< Window that currently has focus.
extern Window *_last_scroll_window; ///< Window of the last scroll event.
extern Window *_mouseover_last_w;   ///< Window of the last OnMouseOver event.

void OPENTTD_RUST_CALL openttd_rust_bring_window_to_front(OpenTTDWindow *w, bool dirty);
void OPENTTD_RUST_CALL openttd_rust_close_company_windows(uint8_t id);
void OPENTTD_RUST_CALL openttd_rust_close_window_by_class(WindowClass cls, int32_t data);
void OPENTTD_RUST_CALL openttd_rust_close_window_by_id(WindowClass cls, int32_t number, bool force, int32_t data);
void OPENTTD_RUST_CALL openttd_rust_delete_closed_windows();
uint8_t OPENTTD_RUST_CALL openttd_rust_edit_box_in_global_focus();
Window *OPENTTD_RUST_CALL openttd_rust_find_window_by_class(WindowClass cls);
Window *OPENTTD_RUST_CALL openttd_rust_find_window_by_id(WindowClass cls, int32_t number);
Window *OPENTTD_RUST_CALL openttd_rust_find_window_from_pt(int32_t x, int32_t y);
Window *OPENTTD_RUST_CALL openttd_rust_get_main_window();
void OPENTTD_RUST_CALL openttd_rust_hide_vital_windows();
void OPENTTD_RUST_CALL openttd_rust_invalidate_window_classes_data(WindowClass cls, int32_t data, bool gui_scope);
void OPENTTD_RUST_CALL openttd_rust_invalidate_window_data(WindowClass cls, int32_t number, int32_t data, bool gui_scope);
void OPENTTD_RUST_CALL openttd_rust_process_scheduled_window_events();
void OPENTTD_RUST_CALL openttd_rust_set_focused_window(Window *w);
void OPENTTD_RUST_CALL openttd_rust_set_window_classes_dirty(WindowClass cls);
void OPENTTD_RUST_CALL openttd_rust_set_window_dirty(WindowClass cls, int32_t number);
void OPENTTD_RUST_CALL openttd_rust_set_window_widget_dirty(WindowClass cls, int32_t number, int32_t widget_index);

/* The methods of a window. "base" marks the body of Window itself, which its classes override. */
void OPENTTD_RUST_CALL openttd_rust_window_base_close(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_window_base_on_focus(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_window_base_on_focus_lost(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_window_close_child_window_by_id(const OpenTTDWindow *w, WindowClass wc, int32_t number);
void OPENTTD_RUST_CALL openttd_rust_window_close_child_windows(const OpenTTDWindow *w, WindowClass wc);
void OPENTTD_RUST_CALL openttd_rust_window_disable_all_widget_highlight(OpenTTDWindow *w);
Window *OPENTTD_RUST_CALL openttd_rust_window_find_child_window(const OpenTTDWindow *w, WindowClass wc);
void OPENTTD_RUST_CALL openttd_rust_window_invalidate_data(OpenTTDWindow *w, int32_t data, bool gui_scope);
void OPENTTD_RUST_CALL openttd_rust_window_raise_buttons(OpenTTDWindow *w, bool autoraise);
void OPENTTD_RUST_CALL openttd_rust_window_set_dirty(const OpenTTDWindow *w);
uint8_t OPENTTD_RUST_CALL openttd_rust_window_set_focused_widget(OpenTTDWindow *w, int32_t widget_index);
void OPENTTD_RUST_CALL openttd_rust_window_set_widget_dirty(const OpenTTDWindow *w, int32_t widget_index);
void OPENTTD_RUST_CALL openttd_rust_window_set_widget_highlight(OpenTTDWindow *w, int32_t widget_index, TextColour highlighted_colour);
void OPENTTD_RUST_CALL openttd_rust_window_unfocus_focused_widget(OpenTTDWindow *w);
}
#endif /* RUST_WINDOW_FUNC_FFI_H */
