/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file widget_ffi.h Widgets, scrollbars and what they need of a window, which Rust owns (`widget.rs`, `window_gui.rs`). Only widget_type.h includes this header, behind the types that it names. */
#ifndef RUST_WIDGET_FFI_H
#define RUST_WIDGET_FFI_H
#include <cstddef>
#include <cstdint>
#include "byte_span_ffi.h"
#include "call_ffi.h"
struct NWidgetPart;
struct OpenTTDWindow;
struct OpenTTDWindowHandler;
struct TextStyle;
extern "C" {
extern OpenTTDNWidgetLeafDimensions _nwidget_leaf_dimensions; ///< The cached sizes of the boxes of windows.

/* Making and freeing widgets. */
OpenTTDNWidget *OPENTTD_RUST_CALL openttd_rust_nwidget_allocate();
void OPENTTD_RUST_CALL openttd_rust_nwidget_clear(OpenTTDNWidget *nwid);
void OPENTTD_RUST_CALL openttd_rust_nwidget_deallocate(OpenTTDNWidget *nwid);
void OPENTTD_RUST_CALL openttd_rust_nwidget_delete(OpenTTDNWidget *nwid);
void OPENTTD_RUST_CALL openttd_rust_nwidget_init_background(OpenTTDNWidget *nwid, WidgetType tp, Colours colour, WidgetID index);
void OPENTTD_RUST_CALL openttd_rust_nwidget_init_base(OpenTTDNWidget *nwid, NWidgetClass widget_class, WidgetType tp, WidgetID index);
void OPENTTD_RUST_CALL openttd_rust_nwidget_init_leaf(OpenTTDNWidget *nwid, WidgetType tp, Colours colour, WidgetID index, const WidgetData *data, uint32_t tip);
void OPENTTD_RUST_CALL openttd_rust_nwidget_init_matrix(OpenTTDNWidget *nwid, Colours colour, WidgetID index);
void OPENTTD_RUST_CALL openttd_rust_nwidget_init_pip_container(OpenTTDNWidget *nwid, NWidgetClass widget_class, WidgetType tp, uint8_t flags, WidgetID index);
void OPENTTD_RUST_CALL openttd_rust_nwidget_init_scrollbar(OpenTTDNWidget *nwid, WidgetType tp, Colours colour, WidgetID index);
void OPENTTD_RUST_CALL openttd_rust_nwidget_init_spacer(OpenTTDNWidget *nwid, int32_t width, int32_t height);
void OPENTTD_RUST_CALL openttd_rust_nwidget_init_viewport(OpenTTDNWidget *nwid, WidgetID index);

/* The operations of widgets. Those of a class that a window file may override have a second entry, "base", for the body of the class below. */
void OPENTTD_RUST_CALL openttd_rust_nwidget_add(OpenTTDNWidget *nwid, OpenTTDNWidget *wid);
void OPENTTD_RUST_CALL openttd_rust_nwidget_adjust_padding_for_zoom(OpenTTDNWidget *nwid);
void OPENTTD_RUST_CALL openttd_rust_nwidget_apply_aspect_ratio(OpenTTDNWidget *nwid);
void OPENTTD_RUST_CALL openttd_rust_nwidget_assign_size_position(OpenTTDNWidget *nwid, SizingType sizing, int32_t x, int32_t y, uint32_t given_width, uint32_t given_height, bool rtl);
void OPENTTD_RUST_CALL openttd_rust_nwidget_base_assign_size_position(OpenTTDNWidget *nwid, SizingType sizing, int32_t x, int32_t y, uint32_t given_width, uint32_t given_height, bool rtl);
void OPENTTD_RUST_CALL openttd_rust_nwidget_base_draw(OpenTTDNWidget *nwid, const OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_nwidget_base_fill_widget_lookup(OpenTTDNWidget *nwid, WidgetLookup *widget_lookup);
OpenTTDNWidget *OPENTTD_RUST_CALL openttd_rust_nwidget_base_get_widget_from_pos(OpenTTDNWidget *nwid, int32_t x, int32_t y);
void OPENTTD_RUST_CALL openttd_rust_nwidget_base_setup_smallest_size(OpenTTDNWidget *nwid, OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_nwidget_draw(OpenTTDNWidget *nwid, const OpenTTDWindow *w);
void OPENTTD_RUST_CALL openttd_rust_nwidget_fill_widget_lookup(OpenTTDNWidget *nwid, WidgetLookup *widget_lookup);
OpenTTDNWidget *OPENTTD_RUST_CALL openttd_rust_nwidget_get_widget_from_pos(OpenTTDNWidget *nwid, int32_t x, int32_t y);
OpenTTDNWidget *OPENTTD_RUST_CALL openttd_rust_nwidget_get_widget_of_type(OpenTTDNWidget *nwid, WidgetType tp);
uint8_t OPENTTD_RUST_CALL openttd_rust_nwidget_leaf_button_hit(OpenTTDNWidget *nwid, const Point *pt);
void OPENTTD_RUST_CALL openttd_rust_nwidget_leaf_invalidate_dimension_cache();
void OPENTTD_RUST_CALL openttd_rust_nwidget_matrix_set_clicked(OpenTTDNWidget *nwid, int32_t clicked);
void OPENTTD_RUST_CALL openttd_rust_nwidget_matrix_set_count(OpenTTDNWidget *nwid, int32_t count);
void OPENTTD_RUST_CALL openttd_rust_nwidget_set_dirty(const OpenTTDNWidget *nwid, const OpenTTDWindow *w);
uint8_t OPENTTD_RUST_CALL openttd_rust_nwidget_set_displayed_plane(OpenTTDNWidget *nwid, int32_t plane);
void OPENTTD_RUST_CALL openttd_rust_nwidget_set_pip(OpenTTDNWidget *nwid, uint8_t pip_pre, uint8_t pip_inter, uint8_t pip_post);
void OPENTTD_RUST_CALL openttd_rust_nwidget_set_pip_ratio(OpenTTDNWidget *nwid, uint8_t pip_ratio_pre, uint8_t pip_ratio_inter, uint8_t pip_ratio_post);
void OPENTTD_RUST_CALL openttd_rust_nwidget_setup_smallest_size(OpenTTDNWidget *nwid, OpenTTDWindow *w);
uint8_t OPENTTD_RUST_CALL openttd_rust_nwidget_update_multiline_widget_size(OpenTTDNWidget *nwid, OpenTTDByteSpan str, int32_t max_lines);
uint8_t OPENTTD_RUST_CALL openttd_rust_nwidget_update_vertical_size(OpenTTDNWidget *nwid, uint32_t min_y);

/* The trees that parts describe, which the caller owns. */
uint8_t OPENTTD_RUST_CALL openttd_rust_is_container_widget_type(WidgetType tp);
OpenTTDNWidget *OPENTTD_RUST_CALL openttd_rust_make_company_button_rows(WidgetID widget_first, WidgetID widget_last, Colours button_colour, int32_t max_length, uint32_t button_tooltip, bool resizable);
OpenTTDNWidget *OPENTTD_RUST_CALL openttd_rust_make_nwidgets(const NWidgetPart *parts, size_t count, OpenTTDNWidget *container);
OpenTTDNWidget *OPENTTD_RUST_CALL openttd_rust_make_window_nwidget_tree(const NWidgetPart *parts, size_t count, OpenTTDNWidget **shade_select);

/* Scrollbars, each named by its whole widget. */
void OPENTTD_RUST_CALL openttd_rust_scroll_rect(Rect *r, const OpenTTDNWidget *sb, int32_t resize_step);
void OPENTTD_RUST_CALL openttd_rust_scrollbar_click_handler(OpenTTDWindow *w, OpenTTDNWidget *nw, int32_t x, int32_t y);
void OPENTTD_RUST_CALL openttd_rust_scrollbar_get_horizontal_dimension(Dimension *size);
int32_t OPENTTD_RUST_CALL openttd_rust_scrollbar_get_scrolled_row_from_widget(const OpenTTDNWidget *sb, int32_t clickpos, const OpenTTDWindow *w, WidgetID widget, int32_t padding, int32_t line_height);
void OPENTTD_RUST_CALL openttd_rust_scrollbar_get_vertical_dimension(Dimension *size);
void OPENTTD_RUST_CALL openttd_rust_scrollbar_invalidate_dimension_cache();
void OPENTTD_RUST_CALL openttd_rust_scrollbar_scroll_towards(OpenTTDNWidget *sb, int32_t position);
void OPENTTD_RUST_CALL openttd_rust_scrollbar_set_capacity(OpenTTDNWidget *sb, size_t capacity);
void OPENTTD_RUST_CALL openttd_rust_scrollbar_set_capacity_from_widget(OpenTTDNWidget *sb, OpenTTDWindow *w, WidgetID widget, int32_t padding);
void OPENTTD_RUST_CALL openttd_rust_scrollbar_set_count(OpenTTDNWidget *sb, size_t num);
uint8_t OPENTTD_RUST_CALL openttd_rust_scrollbar_set_position(OpenTTDNWidget *sb, int32_t position);
void OPENTTD_RUST_CALL openttd_rust_scrollbar_set_step_size(OpenTTDNWidget *sb, size_t stepsize);
EventState OPENTTD_RUST_CALL openttd_rust_scrollbar_update_list_position_on_key_press(const OpenTTDNWidget *sb, int32_t *list_position, uint16_t keycode);
uint8_t OPENTTD_RUST_CALL openttd_rust_scrollbar_update_position(OpenTTDNWidget *sb, int32_t difference, uint8_t unit);

/* Frames, the dimensions of widgets, and windows. */
void OPENTTD_RUST_CALL openttd_rust_draw_bool_button(int32_t x, int32_t y, Colours button_colour, Colours background, bool state, bool clickable);
void OPENTTD_RUST_CALL openttd_rust_draw_caption(const Rect *r, Colours colour, uint8_t owner, OpenTTDByteSpan str, const TextStyle *style);
void OPENTTD_RUST_CALL openttd_rust_draw_frame_rect(int32_t left, int32_t top, int32_t right, int32_t bottom, Colours colour, uint8_t flags);
void OPENTTD_RUST_CALL openttd_rust_setup_widget_dimensions();
void OPENTTD_RUST_CALL openttd_rust_window_destroy(OpenTTDWindow *window);
void OPENTTD_RUST_CALL openttd_rust_window_draw_sort_button_state(const OpenTTDWindow *w, WidgetID widget, uint8_t state);
void OPENTTD_RUST_CALL openttd_rust_window_draw_widgets(const OpenTTDWindow *w);
int32_t OPENTTD_RUST_CALL openttd_rust_window_get_row_from_widget(const OpenTTDWindow *window, int32_t clickpos, WidgetID widget, int32_t padding, int32_t line_height);
void OPENTTD_RUST_CALL openttd_rust_window_init(OpenTTDWindow *window, const OpenTTDWindowHandler *handler);
}
#endif /* RUST_WIDGET_FFI_H */
