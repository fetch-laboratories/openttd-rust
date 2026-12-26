/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

/** @file window_func.h %Window functions not directly related to making/drawing windows. */

#ifndef WINDOW_FUNC_H
#define WINDOW_FUNC_H

#include "window_type.h"
#include "company_type.h"
#include "core/geometry_type.hpp"
#include "zoom_type.h"
#include "rust/window_func_ffi.h"

inline Window *FindWindowById(WindowClass cls, WindowNumber number) { return openttd_rust_find_window_by_id(cls, number); }
inline Window *FindWindowByClass(WindowClass cls) { return openttd_rust_find_window_by_class(cls); }
inline Window *GetMainWindow() { return openttd_rust_get_main_window(); }

inline int GetMainViewTop() { return openttd_rust_get_main_view_top(); }
inline int GetMainViewBottom() { return openttd_rust_get_main_view_bottom(); }

inline void InitWindowSystem() { openttd_rust_init_window_system(); }
inline void UnInitWindowSystem() { openttd_rust_uninit_window_system(); }
inline void ResetWindowSystem() { openttd_rust_reset_window_system(); }
void SetupColoursAndInitialWindow();
void InputLoop();

inline void InvalidateWindowData(WindowClass cls, WindowNumber number, int data = 0, bool gui_scope = false) { openttd_rust_invalidate_window_data(cls, number, data, gui_scope); }
void InvalidateWindowData(WindowClass cls, WindowNumber number, ConvertibleThroughBase auto data, bool gui_scope = false) { InvalidateWindowData(cls, number, data.base(), gui_scope); }
inline void InvalidateWindowClassesData(WindowClass cls, int data = 0, bool gui_scope = false) { openttd_rust_invalidate_window_classes_data(cls, data, gui_scope); }
void InvalidateWindowClassesData(WindowClass cls, ConvertibleThroughBase auto data, bool gui_scope = false) { InvalidateWindowClassesData(cls, data.base(), gui_scope); }

inline void CloseNonVitalWindows() { openttd_rust_close_non_vital_windows(); }
inline void CloseAllNonVitalWindows() { openttd_rust_close_all_non_vital_windows(); }
void DeleteAllMessages();
inline void HideVitalWindows() { openttd_rust_hide_vital_windows(); }
void ShowVitalWindows();

/**
 * Re-initialize all windows.
 * @param zoom_changed Set if windows are being re-initialized due to a zoom level changed.
 */
inline void ReInitAllWindows(bool zoom_changed) { openttd_rust_re_init_all_windows(zoom_changed); }

inline void SetWindowWidgetDirty(WindowClass cls, WindowNumber number, WidgetID widget_index) { openttd_rust_set_window_widget_dirty(cls, number, widget_index); }
inline void SetWindowDirty(WindowClass cls, WindowNumber number) { openttd_rust_set_window_dirty(cls, number); }
inline void SetWindowClassesDirty(WindowClass cls) { openttd_rust_set_window_classes_dirty(cls); }

inline void CloseWindowById(WindowClass cls, WindowNumber number, bool force = true, int data = 0) { openttd_rust_close_window_by_id(cls, number, force, data); }
inline void CloseWindowByClass(WindowClass cls, int data = 0) { openttd_rust_close_window_by_class(cls, data); }

inline bool EditBoxInGlobalFocus() { return openttd_rust_edit_box_in_global_focus() != 0; }
inline bool FocusedWindowIsConsole() { return openttd_rust_focused_window_is_console() != 0; }
inline bool CanContinueRealtimeTick() { return openttd_rust_can_continue_realtime_tick() != 0; }
Point GetCaretPosition();

#endif /* WINDOW_FUNC_H */
