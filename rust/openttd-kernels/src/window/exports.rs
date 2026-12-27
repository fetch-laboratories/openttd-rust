/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The C++ faces of the window system, in `window_func.h`, `window_gui.h` and `company_gui.h`. A
//! `Window *` of a caller crosses as one; the methods of `Window` pass their record.
//!
//! The safety contract is that of `window_gui.rs`: each window is alive.

use super::input::{
    focused_window_is_console, handle_ctrl_changed, handle_keypress, handle_text_input,
};
use super::list::delete_closed_windows;
use super::mouse::{handle_mouse_events, input_loop};
use super::opening::{
    bring_window_to_front_by_id, close_all_non_vital_windows, close_non_vital_windows,
    init_window_system, re_init_all_windows, uninit_window_system,
};
use super::placing::{
    align_initial_construction_toolbar, get_main_view_bottom, get_main_view_top,
    get_toolbar_aligned_window_position, position_main_toolbar, position_network_chat_window,
    position_news_message, position_statusbar, relocate_all_windows, resize_window,
};
use super::update::{can_continue_realtime_tick, update_windows};
use super::{edit_box_in_global_focus, find_window_from_pt, set_focused_window};
use crate::company_type::CompanyID;
use crate::geometry_type::Point;
use crate::gfx_type::TextColour;
use crate::services::ByteSpan;
use crate::window_func::{
    close_company_windows, close_window_by_class, close_window_by_id, find_window_by_class,
    find_window_by_id, get_main_window, hide_vital_windows, invalidate_window_classes_data,
    invalidate_window_data, set_window_classes_dirty, set_window_dirty, set_window_widget_dirty,
};
use crate::window_gui::{NativeWindow, WindowRecord, WindowRef};
use crate::window_type::{EventState, WidgetID, WindowClass, WindowNumber};

/// `CloseCompanyWindows`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_close_company_windows(id: u8) {
    close_company_windows(CompanyID::from_base(id));
}

/// `CloseWindowByClass`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_close_window_by_class(cls: WindowClass, data: i32) {
    close_window_by_class(cls, data);
}

/// `CloseWindowById`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_close_window_by_id(
    cls: WindowClass,
    number: i32,
    force: bool,
    data: i32,
) {
    close_window_by_id(cls, WindowNumber::from_base(number), force, data);
}

/// `Window::DeleteClosedWindows`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_delete_closed_windows() {
    delete_closed_windows();
}

/// `EditBoxInGlobalFocus`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_edit_box_in_global_focus() -> u8 {
    edit_box_in_global_focus().into()
}

/// `FindWindowByClass`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_find_window_by_class(cls: WindowClass) -> NativeWindow {
    NativeWindow::from_window(find_window_by_class(cls))
}

/// `FindWindowById`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_find_window_by_id(cls: WindowClass, number: i32) -> NativeWindow {
    NativeWindow::from_window(find_window_by_id(cls, WindowNumber::from_base(number)))
}

/// `FindWindowFromPt`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_find_window_from_pt(x: i32, y: i32) -> NativeWindow {
    NativeWindow::from_window(find_window_from_pt(x, y))
}

/// `GetMainWindow`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_main_window() -> NativeWindow {
    NativeWindow::from_window(Some(get_main_window()))
}

/// `HandleTextInput`, with null for no `caret`.
///
/// # Safety
/// `str` views live bytes, and `caret` is null or live.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live text")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_handle_text_input(
    str: ByteSpan,
    marked: bool,
    caret: *const usize,
) {
    // SAFETY: This function's contract.
    let (str, caret) = unsafe { (str.bytes(), caret.as_ref().copied()) };
    handle_text_input(str, marked, caret);
}

/// `HideVitalWindows`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_hide_vital_windows() {
    hide_vital_windows();
}

/// `InvalidateWindowClassesData`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_invalidate_window_classes_data(
    cls: WindowClass,
    data: i32,
    gui_scope: bool,
) {
    invalidate_window_classes_data(cls, data, gui_scope);
}

/// `InvalidateWindowData`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_invalidate_window_data(
    cls: WindowClass,
    number: i32,
    data: i32,
    gui_scope: bool,
) {
    invalidate_window_data(cls, WindowNumber::from_base(number), data, gui_scope);
}

/// `SetFocusedWindow`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_focused_window(w: NativeWindow) {
    set_focused_window(w.window());
}

/// `SetWindowClassesDirty`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_window_classes_dirty(cls: WindowClass) {
    set_window_classes_dirty(cls);
}

/// `SetWindowDirty`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_window_dirty(cls: WindowClass, number: i32) {
    set_window_dirty(cls, WindowNumber::from_base(number));
}

/// `SetWindowWidgetDirty`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_set_window_widget_dirty(
    cls: WindowClass,
    number: i32,
    widget_index: WidgetID,
) {
    set_window_widget_dirty(cls, WindowNumber::from_base(number), widget_index);
}

/// `Window::CloseChildWindowById`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_close_child_window_by_id(
    w: *const WindowRecord,
    wc: WindowClass,
    number: i32,
) {
    WindowRef::new(w.cast_mut()).close_child_window_by_id(wc, WindowNumber::from_base(number));
}

/// `Window::CloseChildWindows`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_close_child_windows(w: *const WindowRecord, wc: WindowClass) {
    WindowRef::new(w.cast_mut()).close_child_windows(wc);
}

/// `Window::Close`, for a window whose class does not override it.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_base_close(w: *mut WindowRecord) {
    WindowRef::new(w).base_close();
}

/// `Window::GetCaretPosition` of any window, whose result goes to `pt`.
///
/// # Safety
/// `pt` is writable.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's point")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_window_get_caret_position(
    w: *const WindowRecord,
    pt: *mut Point,
) {
    let position = WindowRef::new(w.cast_mut()).get_caret_position();
    // SAFETY: This function's contract.
    unsafe { pt.write(position) };
}

/// `Window::GetCaretPosition`, whose result goes to `x` and `y`: an entry of the table of C++
/// windows.
///
/// # Safety
/// `x` and `y` are writable.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's point")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_window_base_get_caret_position(
    w: *const WindowRecord,
    x: *mut i32,
    y: *mut i32,
) {
    let position = WindowRef::new(w.cast_mut()).base_get_caret_position();
    // SAFETY: This function's contract.
    unsafe {
        x.write(position.x);
        y.write(position.y);
    }
}

/// `Window::InsertTextString`, with null for no `caret`: an entry of the table of C++ windows.
///
/// # Safety
/// `str` views live bytes, and `caret` is null or live.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live text")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_window_base_insert_text_string(
    w: *mut WindowRecord,
    wid: WidgetID,
    str: ByteSpan,
    marked: u8,
    caret: *const usize,
) {
    // SAFETY: This function's contract.
    let (str, caret) = unsafe { (str.bytes(), caret.as_ref().copied()) };
    WindowRef::new(w).base_insert_text_string(wid, str, marked != 0, caret);
}

/// `Window::OnFocus`, as above.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_base_on_focus(w: *mut WindowRecord) {
    WindowRef::new(w).base_on_focus();
}

/// `Window::OnFocusLost`, as above.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_base_on_focus_lost(w: *mut WindowRecord) {
    WindowRef::new(w).base_on_focus_lost();
}

/// `Window::OnDropdownClose`, as above.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_base_on_dropdown_close(
    w: *mut WindowRecord,
    pt: Point,
    widget: WidgetID,
    index: i32,
    click_result: i32,
    instant_close: bool,
) {
    WindowRef::new(w).base_on_dropdown_close(pt, widget, index, click_result, instant_close);
}

/// `Window::OnHotkey`, as above.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_base_on_hotkey(
    w: *mut WindowRecord,
    hotkey: i32,
) -> EventState {
    WindowRef::new(w).base_on_hotkey(hotkey)
}

/// `Window::DisableAllWidgetHighlight`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_disable_all_widget_highlight(w: *mut WindowRecord) {
    WindowRef::new(w).disable_all_widget_highlight();
}

/// `Window::FindChildWindow`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_find_child_window(
    w: *const WindowRecord,
    wc: WindowClass,
) -> NativeWindow {
    NativeWindow::from_window(WindowRef::new(w.cast_mut()).find_child_window(wc))
}

/// `Window::HandleButtonClick`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_handle_button_click(w: *mut WindowRecord, widget: WidgetID) {
    WindowRef::new(w).handle_button_click(widget);
}

/// `Window::InvalidateData`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_invalidate_data(
    w: *mut WindowRecord,
    data: i32,
    gui_scope: bool,
) {
    WindowRef::new(w).invalidate_data(data, gui_scope);
}

/// `Window::RaiseButtons`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_raise_buttons(w: *mut WindowRecord, autoraise: bool) {
    WindowRef::new(w).raise_buttons(autoraise);
}

/// `Window::SetDirty`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_set_dirty(w: *const WindowRecord) {
    WindowRef::new(w.cast_mut()).set_dirty();
}

/// `Window::SetFocusedWidget`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_set_focused_widget(
    w: *mut WindowRecord,
    widget_index: WidgetID,
) -> u8 {
    WindowRef::new(w).set_focused_widget(widget_index).into()
}

/// `Window::SetWidgetDirty`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_set_widget_dirty(
    w: *const WindowRecord,
    widget_index: WidgetID,
) {
    WindowRef::new(w.cast_mut()).set_widget_dirty(widget_index);
}

/// `Window::SetWidgetHighlight`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_window_set_widget_highlight(
    w: *mut WindowRecord,
    widget_index: WidgetID,
    highlighted_colour: TextColour,
) {
    WindowRef::new(w).set_widget_highlight(widget_index, highlighted_colour);
}

/// `AlignInitialConstructionToolbar`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_align_initial_construction_toolbar(
    window_width: i32,
    pt: &mut Point,
) {
    *pt = align_initial_construction_toolbar(window_width);
}

/// `BringWindowToFrontById`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_bring_window_to_front_by_id(
    cls: WindowClass,
    number: i32,
) -> NativeWindow {
    NativeWindow::from_window(bring_window_to_front_by_id(
        cls,
        WindowNumber::from_base(number),
    ))
}

/// `CloseNonVitalWindows`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_close_non_vital_windows() {
    close_non_vital_windows();
}

/// `CloseAllNonVitalWindows`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_close_all_non_vital_windows() {
    close_all_non_vital_windows();
}

/// `GetMainViewBottom`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_main_view_bottom() -> i32 {
    get_main_view_bottom()
}

/// `GetMainViewTop`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_main_view_top() -> i32 {
    get_main_view_top()
}

/// `GetToolbarAlignedWindowPosition`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_get_toolbar_aligned_window_position(
    window_width: i32,
    pt: &mut Point,
) {
    *pt = get_toolbar_aligned_window_position(window_width);
}

/// `InitWindowSystem`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_init_window_system() {
    init_window_system();
}

/// `UnInitWindowSystem`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_uninit_window_system() {
    uninit_window_system();
}

/// `ReInitAllWindows`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_re_init_all_windows(zoom_changed: bool) {
    re_init_all_windows(zoom_changed);
}

/// `ResizeWindow`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_resize_window(
    w: *mut WindowRecord,
    delta_x: i32,
    delta_y: i32,
    clamp_to_screen: bool,
    schedule_resize: bool,
) {
    resize_window(
        WindowRef::new(w),
        delta_x,
        delta_y,
        clamp_to_screen,
        schedule_resize,
    );
}

/// The body of `Window::FindWindowPlacementAndResize`, which its classes override.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_base_find_window_placement_and_resize(
    w: *mut WindowRecord,
    def_width: i32,
    def_height: i32,
    allow_resize: bool,
) {
    WindowRef::new(w).base_find_window_placement_and_resize(def_width, def_height, allow_resize);
}

/// The body of `Window::OnInitialPosition`, which its classes override.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_base_on_initial_position(
    w: *mut WindowRecord,
    sm_width: i16,
    sm_height: i16,
    window_number: i32,
    pt: &mut Point,
) {
    *pt = WindowRef::new(w).base_on_initial_position(
        sm_width,
        sm_height,
        WindowNumber::from_base(window_number),
    );
}

/// `Window::CreateNestedTree`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_create_nested_tree(w: *mut WindowRecord) {
    WindowRef::new(w).create_nested_tree();
}

/// `Window::FinishInitNested`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_finish_init_nested(w: *mut WindowRecord, window_number: i32) {
    WindowRef::new(w).finish_init_nested(WindowNumber::from_base(window_number));
}

/// `Window::ReInit`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_re_init(
    w: *mut WindowRecord,
    rx: i32,
    ry: i32,
    reposition: bool,
) {
    WindowRef::new(w).re_init(rx, ry, reposition);
}

/// `Window::SetShaded`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_set_shaded(w: *mut WindowRecord, make_shaded: bool) {
    WindowRef::new(w).set_shaded(make_shaded);
}

/// `RelocateAllWindows`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_relocate_all_windows(new_width: i32, new_height: i32) {
    relocate_all_windows(new_width, new_height);
}

/// `Window::InitNested`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_window_init_nested(w: *mut WindowRecord, window_number: i32) {
    WindowRef::new(w).init_nested(WindowNumber::from_base(window_number));
}

/// `PositionMainToolbar`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_position_main_toolbar(w: *mut WindowRecord) {
    position_main_toolbar(WindowRef::from_ptr(w));
}

/// `PositionStatusbar`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_position_statusbar(w: *mut WindowRecord) {
    position_statusbar(WindowRef::from_ptr(w));
}

/// `PositionNetworkChatWindow`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_position_network_chat_window(w: *mut WindowRecord) {
    position_network_chat_window(WindowRef::from_ptr(w));
}

/// `PositionNewsMessage`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_position_news_message(w: *mut WindowRecord) {
    position_news_message(WindowRef::from_ptr(w));
}

/// `CanContinueRealtimeTick`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_can_continue_realtime_tick() -> u8 {
    can_continue_realtime_tick().into()
}

/// `FocusedWindowIsConsole`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_focused_window_is_console() -> u8 {
    focused_window_is_console().into()
}

/// `HandleCtrlChanged`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_handle_ctrl_changed() {
    handle_ctrl_changed();
}

/// `HandleMouseEvents`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_handle_mouse_events() {
    handle_mouse_events();
}

/// `InputLoop`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_input_loop() {
    input_loop();
}

/// `HandleKeypress`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_handle_keypress(keycode: u32, key: u32) {
    handle_keypress(keycode, key);
}

/// `UpdateWindows`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_update_windows() {
    update_windows();
}
