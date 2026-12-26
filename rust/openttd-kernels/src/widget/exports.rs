/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What the C++ faces of the widget classes (`widget_type.h`) and their callers call. Every entry
//! keeps the contract of `widget_type.rs`; a pointer to a widget or a window is never null.

use super::{
    get_scaled_sprite_size, get_square_scaled_sprite_size, invalidate_leaf_dimension_cache,
    scrollbar,
};
use crate::geometry_type::{Dimension, Point, Rect};
use crate::gfx_type::{Colours, SpriteID, WindowKeyCodes};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::strings_type::StringID;
use crate::widget_type::{
    NWidContainerFlags, NWidgetClass, ScrollOffsets, ScrollbarRef, ScrollbarStepping, SizingType,
    WidgetData, WidgetLookup, WidgetRecord, WidgetRef, WidgetType,
};
use crate::window_gui::{NativeWindow, WindowRecord, WindowRef};
use crate::window_type::{EventState, WidgetID};
use std::mem::MaybeUninit;

/// The widget that C++ names.
fn live(nwid: *mut WidgetRecord) -> WidgetRef {
    WidgetRef::from_ptr(nwid).expect("C++ calls a method of a widget, not of null")
}

/// The scrollbar that C++ names by its widget.
fn scrollbar_of(sb: *mut WidgetRecord) -> ScrollbarRef {
    ScrollbarRef(live(sb))
}

/// The address of a widget, or null.
fn address(nwid: Option<WidgetRef>) -> *mut WidgetRecord {
    nwid.map_or(std::ptr::null_mut(), WidgetRef::as_ptr)
}

/// `NWidgetBase::operator new`: the memory of one widget, which holds no record yet.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_nwidget_allocate() -> *mut WidgetRecord {
    Box::into_raw(Box::<MaybeUninit<WidgetRecord>>::new_uninit()).cast()
}

/// Give back the memory of a widget whose constructor failed before it wrote the record.
///
/// # Safety
/// `nwid` is the result of [`openttd_rust_nwidget_allocate`], and holds no record.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_deallocate(nwid: *mut WidgetRecord) {
    // SAFETY: This function's contract.
    drop(unsafe { Box::from_raw(nwid.cast::<MaybeUninit<WidgetRecord>>()) });
}

/// `delete` of a widget: free it and all widgets below it.
///
/// # Safety
/// `nwid` is a live widget that its owner gives up.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_delete(nwid: *mut WidgetRecord) {
    live(nwid).delete();
}

/// `NWidgetContainer::Clear` without its focus, also for the destructor of `NWidgetCustom`: free all
/// widgets below this one.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_clear(nwid: *mut WidgetRecord) {
    live(nwid).clear();
}

/// `NWidgetContainer::UnfocusWidgets`.
///
/// # Safety
/// `nwid` is a live widget, and `parent_window` a live window.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_unfocus_widgets(
    nwid: *mut WidgetRecord,
    parent_window: NativeWindow,
) {
    native_assert!(parent_window != NativeWindow::NULL);
    if let Some(parent_window) = parent_window.window() {
        live(nwid).unfocus_widgets(parent_window);
    }
}

/// `NWidgetViewport::UpdateViewportCoordinates`.
///
/// # Safety
/// `nwid` is a live widget, and `w` a live window.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_update_viewport_coordinates(
    nwid: *mut WidgetRecord,
    w: NativeWindow,
) {
    let w = w.window().expect("a live window");
    live(nwid).update_viewport_coordinates(w);
}

/// The constructor of `NWidgetBase`: write the record.
///
/// # Safety
/// `nwid` is the memory of a widget under construction.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_init_base(
    nwid: *mut WidgetRecord,
    widget_class: NWidgetClass,
    tp: WidgetType,
    index: WidgetID,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { nwid.write(WidgetRecord::new(widget_class, tp, index)) };
}

/// The constructor of `NWidgetPIPContainer`: write the record.
///
/// # Safety
/// `nwid` is the memory of a widget under construction.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_init_pip_container(
    nwid: *mut WidgetRecord,
    widget_class: NWidgetClass,
    tp: WidgetType,
    flags: NWidContainerFlags,
    index: WidgetID,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { nwid.write(WidgetRecord::pip_container(widget_class, tp, flags, index)) };
}

/// The constructor of `NWidgetMatrix`: write the record.
///
/// # Safety
/// `nwid` is the memory of a widget under construction.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_init_matrix(
    nwid: *mut WidgetRecord,
    colour: Colours,
    index: WidgetID,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { nwid.write(WidgetRecord::matrix(colour, index)) };
}

/// The constructor of `NWidgetSpacer`: write the record.
///
/// # Safety
/// `nwid` is the memory of a widget under construction.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_init_spacer(
    nwid: *mut WidgetRecord,
    width: i32,
    height: i32,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { nwid.write(WidgetRecord::spacer(width, height)) };
}

/// The constructor of `NWidgetBackground`: write the record.
///
/// # Safety
/// `nwid` is the memory of a widget under construction.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_init_background(
    nwid: *mut WidgetRecord,
    tp: WidgetType,
    colour: Colours,
    index: WidgetID,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { nwid.write(WidgetRecord::background(tp, colour, index)) };
}

/// The constructor of `NWidgetViewport`: write the record.
///
/// # Safety
/// `nwid` is the memory of a widget under construction.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_init_viewport(
    nwid: *mut WidgetRecord,
    index: WidgetID,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { nwid.write(WidgetRecord::viewport(index)) };
}

/// The constructor of `NWidgetScrollbar`: write the record.
///
/// # Safety
/// `nwid` is the memory of a widget under construction.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_init_scrollbar(
    nwid: *mut WidgetRecord,
    tp: WidgetType,
    colour: Colours,
    index: WidgetID,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { nwid.write(WidgetRecord::scrollbar(tp, colour, index)) };
}

/// The constructor of `NWidgetLeaf`: write the record.
///
/// # Safety
/// `nwid` is the memory of a widget under construction, and `data` is readable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_init_leaf(
    nwid: *mut WidgetRecord,
    tp: WidgetType,
    colour: Colours,
    index: WidgetID,
    data: *const WidgetData,
    tip: u32,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe {
        let tip = StringID::from_base(tip);
        nwid.write(WidgetRecord::leaf(tp, colour, index, data.read(), tip));
    }
}

/// `Add` of a container or a background, which owns `wid` afterwards.
///
/// # Safety
/// Both are live widgets, and the caller gives `wid` up.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_add(nwid: *mut WidgetRecord, wid: *mut WidgetRecord) {
    live(nwid).add(live(wid));
}

/// `AdjustPaddingForZoom`.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_adjust_padding_for_zoom(nwid: *mut WidgetRecord) {
    live(nwid).adjust_padding_for_zoom();
}

/// `ApplyAspectRatio`.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_apply_aspect_ratio(nwid: *mut WidgetRecord) {
    live(nwid).apply_aspect_ratio();
}

/// `SetupSmallestSize`.
///
/// # Safety
/// `nwid` is a live widget, and `w` the live window that owns it.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_setup_smallest_size(
    nwid: *mut WidgetRecord,
    w: *mut WindowRecord,
) {
    live(nwid).setup_smallest_size(WindowRef::new(w));
}

/// `AssignSizePosition`.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_assign_size_position(
    nwid: *mut WidgetRecord,
    sizing: SizingType,
    x: i32,
    y: i32,
    given_width: u32,
    given_height: u32,
    rtl: bool,
) {
    live(nwid).assign_size_position(sizing, x, y, given_width, given_height, rtl);
}

/// `FillWidgetLookup`.
///
/// # Safety
/// `nwid` is a live widget, and `widget_lookup` the lookup of the live window that owns it.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_fill_widget_lookup(
    nwid: *mut WidgetRecord,
    widget_lookup: *mut WidgetLookup,
) {
    live(nwid).fill_widget_lookup(widget_lookup);
}

/// `GetWidgetFromPos`.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_get_widget_from_pos(
    nwid: *mut WidgetRecord,
    x: i32,
    y: i32,
) -> *mut WidgetRecord {
    address(live(nwid).get_widget_from_pos(x, y))
}

/// `SetupSmallestSize` of the widget's own class.
///
/// # Safety
/// `nwid` is a live widget, and `w` the live window that owns it.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_base_setup_smallest_size(
    nwid: *mut WidgetRecord,
    w: *mut WindowRecord,
) {
    live(nwid).base_setup_smallest_size(WindowRef::new(w));
}

/// `AssignSizePosition` of the widget's own class.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_base_assign_size_position(
    nwid: *mut WidgetRecord,
    sizing: SizingType,
    x: i32,
    y: i32,
    given_width: u32,
    given_height: u32,
    rtl: bool,
) {
    live(nwid).base_assign_size_position(sizing, x, y, given_width, given_height, rtl);
}

/// `FillWidgetLookup` of the widget's own class.
///
/// # Safety
/// `nwid` is a live widget, and `widget_lookup` the lookup of the live window that owns it.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_base_fill_widget_lookup(
    nwid: *mut WidgetRecord,
    widget_lookup: *mut WidgetLookup,
) {
    live(nwid).base_fill_widget_lookup(widget_lookup);
}

/// `GetWidgetFromPos` of the widget's own class.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_base_get_widget_from_pos(
    nwid: *mut WidgetRecord,
    x: i32,
    y: i32,
) -> *mut WidgetRecord {
    address(live(nwid).base_get_widget_from_pos(x, y))
}

/// `GetWidgetOfType`.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_get_widget_of_type(
    nwid: *mut WidgetRecord,
    tp: WidgetType,
) -> *mut WidgetRecord {
    address(live(nwid).get_widget_of_type(tp))
}

/// `SetDirty`.
///
/// # Safety
/// `nwid` is a live widget, and `w` the live window that owns it.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_set_dirty(
    nwid: *const WidgetRecord,
    w: *const WindowRecord,
) {
    live(nwid.cast_mut()).set_dirty(WindowRef::new(w.cast_mut()));
}

/// `UpdateMultilineWidgetSize`.
///
/// # Safety
/// `nwid` is a live widget, and `str` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_update_multiline_widget_size(
    nwid: *mut WidgetRecord,
    str: ByteSpan,
    max_lines: i32,
) -> u8 {
    // SAFETY: This function's contract.
    let str = unsafe { str.bytes() };
    live(nwid)
        .update_multiline_widget_size(str, max_lines)
        .into()
}

/// `UpdateVerticalSize`.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_update_vertical_size(
    nwid: *mut WidgetRecord,
    min_y: u32,
) -> u8 {
    live(nwid).update_vertical_size(min_y).into()
}

/// `SetPIP` of a container or a background.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_set_pip(
    nwid: *mut WidgetRecord,
    pip_pre: u8,
    pip_inter: u8,
    pip_post: u8,
) {
    live(nwid).set_pip(pip_pre, pip_inter, pip_post);
}

/// `SetPIPRatio` of a container or a background.
///
/// # Safety
/// `nwid` is a live widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_set_pip_ratio(
    nwid: *mut WidgetRecord,
    pip_ratio_pre: u8,
    pip_ratio_inter: u8,
    pip_ratio_post: u8,
) {
    live(nwid).set_pip_ratio(pip_ratio_pre, pip_ratio_inter, pip_ratio_post);
}

/// `NWidgetStacked::SetDisplayedPlane`.
///
/// # Safety
/// `nwid` is a live stacked widget, whose lookup is that of a live window.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_set_displayed_plane(
    nwid: *mut WidgetRecord,
    plane: i32,
) -> u8 {
    live(nwid).set_displayed_plane(plane).into()
}

/// `NWidgetMatrix::SetClicked`.
///
/// # Safety
/// `nwid` is a live matrix.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_matrix_set_clicked(
    nwid: *mut WidgetRecord,
    clicked: i32,
) {
    live(nwid).set_clicked(clicked);
}

/// `NWidgetMatrix::SetCount`.
///
/// # Safety
/// `nwid` is a live matrix.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_matrix_set_count(
    nwid: *mut WidgetRecord,
    count: i32,
) {
    live(nwid).set_count(count);
}

/// `NWidgetMatrix::GetScrollOffsets`.
///
/// # Safety
/// `nwid` is a live matrix, and `offsets` is writable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_matrix_get_scroll_offsets(
    nwid: *mut WidgetRecord,
    offsets: *mut ScrollOffsets,
) {
    // SAFETY: This function's contract.
    unsafe { offsets.write(live(nwid).get_scroll_offsets()) };
}

/// `NWidgetLeaf::ButtonHit`.
///
/// # Safety
/// `nwid` is a live leaf widget, and `pt` is readable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_nwidget_leaf_button_hit(
    nwid: *mut WidgetRecord,
    pt: *const Point,
) -> u8 {
    // SAFETY: This function's contract.
    live(nwid).button_hit(unsafe { pt.read() }).into()
}

/// `NWidgetScrollbar::GetHorizontalDimension`.
///
/// # Safety
/// `size` is writable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_get_horizontal_dimension(size: *mut Dimension) {
    // SAFETY: This function's contract.
    unsafe { size.write(scrollbar::get_horizontal_dimension()) };
}

/// `NWidgetScrollbar::GetVerticalDimension`.
///
/// # Safety
/// `size` is writable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_get_vertical_dimension(size: *mut Dimension) {
    // SAFETY: This function's contract.
    unsafe { size.write(scrollbar::get_vertical_dimension()) };
}

/// `GetScaledSpriteSize`.
///
/// # Safety
/// `size` is writable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_get_scaled_sprite_size(
    sprid: SpriteID,
    size: *mut Dimension,
) {
    // SAFETY: This function's contract.
    unsafe { size.write(get_scaled_sprite_size(sprid)) };
}

/// `GetSquareScaledSpriteSize`.
///
/// # Safety
/// `size` is writable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_get_square_scaled_sprite_size(
    sprid: SpriteID,
    size: *mut Dimension,
) {
    // SAFETY: This function's contract.
    unsafe { size.write(get_square_scaled_sprite_size(sprid)) };
}

/// `NWidgetLeaf::InvalidateDimensionCache`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_nwidget_leaf_invalidate_dimension_cache() {
    invalidate_leaf_dimension_cache();
}

/// `NWidgetScrollbar::InvalidateDimensionCache`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_scrollbar_invalidate_dimension_cache() {
    scrollbar::invalidate_dimension_cache();
}

/// `Scrollbar::SetStepSize`.
///
/// # Safety
/// `sb` is a live scrollbar widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_set_step_size(
    sb: *mut WidgetRecord,
    stepsize: usize,
) {
    scrollbar_of(sb).set_step_size(stepsize);
}

/// `Scrollbar::SetCount`.
///
/// # Safety
/// `sb` is a live scrollbar widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_set_count(sb: *mut WidgetRecord, num: usize) {
    scrollbar_of(sb).set_count(num);
}

/// `Scrollbar::SetCapacity`.
///
/// # Safety
/// `sb` is a live scrollbar widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_set_capacity(
    sb: *mut WidgetRecord,
    capacity: usize,
) {
    scrollbar_of(sb).set_capacity(capacity);
}

/// `Scrollbar::SetCapacityFromWidget`.
///
/// # Safety
/// `sb` is a live scrollbar widget, and `w` a live window with `widget`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_set_capacity_from_widget(
    sb: *mut WidgetRecord,
    w: *mut WindowRecord,
    widget: WidgetID,
    padding: i32,
) {
    scrollbar_of(sb).set_capacity_from_widget(WindowRef::new(w), widget, padding);
}

/// `Scrollbar::SetPosition`.
///
/// # Safety
/// `sb` is a live scrollbar widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_set_position(
    sb: *mut WidgetRecord,
    position: i32,
) -> u8 {
    scrollbar_of(sb).set_position(position).into()
}

/// `Scrollbar::UpdatePosition`.
///
/// # Safety
/// `sb` is a live scrollbar widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_update_position(
    sb: *mut WidgetRecord,
    difference: i32,
    unit: ScrollbarStepping,
) -> u8 {
    scrollbar_of(sb).update_position(difference, unit).into()
}

/// `Scrollbar::ScrollTowards`.
///
/// # Safety
/// `sb` is a live scrollbar widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_scroll_towards(
    sb: *mut WidgetRecord,
    position: i32,
) {
    scrollbar_of(sb).scroll_towards(position);
}

/// `Scrollbar::GetScrolledRowFromWidget`.
///
/// # Safety
/// `sb` is a live scrollbar widget, and `w` a live window with `widget`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_get_scrolled_row_from_widget(
    sb: *const WidgetRecord,
    clickpos: i32,
    w: *const WindowRecord,
    widget: WidgetID,
    padding: i32,
    line_height: i32,
) -> i32 {
    let w = WindowRef::new(w.cast_mut());
    scrollbar_of(sb.cast_mut()).get_scrolled_row_from_widget(
        clickpos,
        w,
        widget,
        padding,
        line_height,
    )
}

/// `Scrollbar::UpdateListPositionOnKeyPress`.
///
/// # Safety
/// `sb` is a live scrollbar widget, and `list_position` is writable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scrollbar_update_list_position_on_key_press(
    sb: *const WidgetRecord,
    list_position: *mut i32,
    keycode: WindowKeyCodes,
) -> EventState {
    // SAFETY: This function's contract; the borrow ends with the call, which enters no other code.
    let list_position = unsafe { &mut *list_position };
    scrollbar_of(sb.cast_mut()).update_list_position_on_key_press(list_position, keycode)
}

/// `ScrollRect`, in place.
///
/// # Safety
/// `r` is writable and holds a rect, and `sb` is a live scrollbar widget.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live objects")]
pub unsafe extern "C" fn openttd_rust_scroll_rect(
    r: *mut Rect,
    sb: *const WidgetRecord,
    resize_step: i32,
) {
    // SAFETY: This function's contract.
    unsafe { r.write(scrollbar_of(sb.cast_mut()).scroll_rect(r.read(), resize_step)) };
}
