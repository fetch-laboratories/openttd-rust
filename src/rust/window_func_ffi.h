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
#include "../core/geometry_type.hpp"
#include "../window_type.h"
#include "byte_span_ffi.h"
#include "call_ffi.h"
struct OpenTTDWindow;
enum TextColour : uint16_t;
extern "C" {
extern Window *_focused_window; ///< Window that currently has focus.

void OPENTTD_RUST_CALL openttd_rust_align_initial_construction_toolbar(int32_t window_width, Point &pt);
Window *OPENTTD_RUST_CALL openttd_rust_bring_window_to_front_by_id(WindowClass cls, int32_t number);
uint8_t OPENTTD_RUST_CALL openttd_rust_can_continue_realtime_tick();
void OPENTTD_RUST_CALL openttd_rust_close_all_non_vital_windows();
void OPENTTD_RUST_CALL openttd_rust_close_company_windows(uint8_t id);
void OPENTTD_RUST_CALL openttd_rust_close_non_vital_windows();
void OPENTTD_RUST_CALL openttd_rust_close_window_by_class(WindowClass cls, int32_t data);
void OPENTTD_RUST_CALL openttd_rust_close_window_by_id(WindowClass cls, int32_t number, bool force, int32_t data);
void OPENTTD_RUST_CALL openttd_rust_delete_closed_windows();
uint8_t OPENTTD_RUST_CALL openttd_rust_edit_box_in_global_focus();
Window *OPENTTD_RUST_CALL openttd_rust_find_window_by_class(WindowClass cls);
Window *OPENTTD_RUST_CALL openttd_rust_find_window_by_id(WindowClass cls, int32_t number);
Window *OPENTTD_RUST_CALL openttd_rust_find_window_from_pt(int32_t x, int32_t y);
uint8_t OPENTTD_RUST_CALL openttd_rust_focused_window_is_console();
int32_t OPENTTD_RUST_CALL openttd_rust_get_main_view_bottom();
int32_t OPENTTD_RUST_CALL openttd_rust_get_main_view_top();
Window *OPENTTD_RUST_CALL openttd_rust_get_main_window();
void OPENTTD_RUST_CALL openttd_rust_get_toolbar_aligned_window_position(int32_t window_width, Point &pt);
void OPENTTD_RUST_CALL openttd_rust_hide_vital_windows();
void OPENTTD_RUST_CALL openttd_rust_init_window_system();
void OPENTTD_RUST_CALL openttd_rust_input_loop();
void OPENTTD_RUST_CALL openttd_rust_invalidate_window_classes_data(WindowClass cls, int32_t data, bool gui_scope);
void OPENTTD_RUST_CALL openttd_rust_invalidate_window_data(WindowClass cls, int32_t number, int32_t data, bool gui_scope);
void OPENTTD_RUST_CALL openttd_rust_position_main_toolbar(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_position_network_chat_window(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_position_news_message(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_position_statusbar(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_re_init_all_windows(bool zoom_changed);
void OPENTTD_RUST_CALL openttd_rust_relocate_all_windows(int32_t neww, int32_t newh);
void OPENTTD_RUST_CALL openttd_rust_resize_window(OpenTTDWindow *w, int32_t delta_x, int32_t delta_y, bool clamp_to_screen, bool schedule_resize);
void OPENTTD_RUST_CALL openttd_rust_set_focused_window(Window *w);
void OPENTTD_RUST_CALL openttd_rust_set_window_classes_dirty(WindowClass cls);
void OPENTTD_RUST_CALL openttd_rust_set_window_dirty(WindowClass cls, int32_t number);
void OPENTTD_RUST_CALL openttd_rust_set_window_widget_dirty(WindowClass cls, int32_t number, int32_t widget_index);
void OPENTTD_RUST_CALL openttd_rust_uninit_window_system();

/* The methods of a window. "base" marks the body of Window itself, which its classes override. */
void OPENTTD_RUST_CALL openttd_rust_window_base_close(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_window_base_find_window_placement_and_resize(OpenTTDWindow *w, int32_t def_width, int32_t def_height, bool allow_resize);
void OPENTTD_RUST_CALL openttd_rust_window_base_get_caret_position(const OpenTTDWindow *w, int32_t *x, int32_t *y) noexcept;
void OPENTTD_RUST_CALL openttd_rust_window_base_insert_text_string(OpenTTDWindow *w, int32_t wid, OpenTTDByteSpan str, uint8_t marked, const size_t *caret) noexcept;
void OPENTTD_RUST_CALL openttd_rust_window_base_on_dropdown_close(OpenTTDWindow *w, Point pt, int32_t widget, int32_t index, int32_t click_result, bool instant_close);
void OPENTTD_RUST_CALL openttd_rust_window_base_on_focus(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_window_base_on_focus_lost(OpenTTDWindow *w);
EventState OPENTTD_RUST_CALL openttd_rust_window_base_on_hotkey(OpenTTDWindow *w, int32_t hotkey);
void OPENTTD_RUST_CALL openttd_rust_window_base_on_initial_position(OpenTTDWindow *w, int16_t sm_width, int16_t sm_height, int32_t window_number, Point &pt);
void OPENTTD_RUST_CALL openttd_rust_window_close_child_window_by_id(const OpenTTDWindow *w, WindowClass wc, int32_t number);
void OPENTTD_RUST_CALL openttd_rust_window_close_child_windows(const OpenTTDWindow *w, WindowClass wc);
void OPENTTD_RUST_CALL openttd_rust_window_create_nested_tree(OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_window_disable_all_widget_highlight(OpenTTDWindow *w);
Window *OPENTTD_RUST_CALL openttd_rust_window_find_child_window(const OpenTTDWindow *w, WindowClass wc);
void OPENTTD_RUST_CALL openttd_rust_window_finish_init_nested(OpenTTDWindow *w, int32_t window_number);
void OPENTTD_RUST_CALL openttd_rust_window_get_caret_position(const OpenTTDWindow *w, Point *pt);
void OPENTTD_RUST_CALL openttd_rust_window_handle_button_click(OpenTTDWindow *w, int32_t widget);
void OPENTTD_RUST_CALL openttd_rust_window_init_nested(OpenTTDWindow *w, int32_t window_number);
void OPENTTD_RUST_CALL openttd_rust_window_invalidate_data(OpenTTDWindow *w, int32_t data, bool gui_scope);
void OPENTTD_RUST_CALL openttd_rust_window_raise_buttons(OpenTTDWindow *w, bool autoraise);
void OPENTTD_RUST_CALL openttd_rust_window_re_init(OpenTTDWindow *w, int32_t rx, int32_t ry, bool reposition);
void OPENTTD_RUST_CALL openttd_rust_window_set_dirty(const OpenTTDWindow *w);
uint8_t OPENTTD_RUST_CALL openttd_rust_window_set_focused_widget(OpenTTDWindow *w, int32_t widget_index);
void OPENTTD_RUST_CALL openttd_rust_window_set_shaded(OpenTTDWindow *w, bool make_shaded);
void OPENTTD_RUST_CALL openttd_rust_window_set_widget_dirty(const OpenTTDWindow *w, int32_t widget_index);
void OPENTTD_RUST_CALL openttd_rust_window_set_widget_highlight(OpenTTDWindow *w, int32_t widget_index, TextColour highlighted_colour);
}
#endif /* RUST_WINDOW_FUNC_FFI_H */
