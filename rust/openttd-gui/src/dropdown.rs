/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Implementation of the dropdown widget (`dropdown.cpp`): the window that shows a list, and the
//! functions that open it, for windows of both languages.
//!
//! The items are in the core: `dropdown_type.rs`, `dropdown_common_type.rs` and `dropdown_func.rs`.
//! Measuring, drawing and clicking one enters no window, so the closures over the list do that.

use openttd_core::bitmath_func::has_bit;
use openttd_core::strings_type::TextDirection;
use openttd_kernels::gfx_type::{Colours, Fill};
use openttd_kernels::gui_api::{
    Dimension, DropDownList, DropDownOption, DropDownOptions, IntervalTimer, NWidgetDisplayFlag,
    NWidgetPart, NativeItems, NativeMenu, PC_BLACK, Point, Rect, RectPadding, RustWindowDesc,
    SZSP_NONE, ScrollbarStepping, WidgetID, WidgetSize, WidgetType, WindowCell, WindowClass,
    WindowDefaultFlag, WindowDefaultFlags, WindowFlag, WindowHandler, WindowNumber, WindowPosition,
    WindowRecord, WindowRef, close_window_by_class, cursor, fill_draw_pixel_info,
    get_main_view_bottom, get_main_view_top, get_string, get_vertical_dimension, gfx_fill_rect,
    left_button_clicked, make_drop_down_list_string_item, new_window, scale_gui_trad,
    snd_click_beep, widget_dimensions, with_cur_dpi,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::services_assert::native_assert;
use openttd_kernels::strings_type::StringID;
use openttd_kernels::widget::part_functions::{
    end_container, ncontainer, nwidget_id, set_scrollbar,
};
use openttd_kernels::widgets::{WID_DM_ITEMS, WID_DM_SCROLL, WID_DM_SHOW_SCROLL};
use std::cell::Cell;

#[rustfmt::skip] // The indentation shows which container a widget is in, as in the original.
const NESTED_DROPDOWN_MENU_WIDGETS: &[NWidgetPart] = &[
    ncontainer(WidgetType::NWID_HORIZONTAL),
        nwidget_id(WidgetType::WWT_PANEL, Colours::COLOUR_END, WID_DM_ITEMS), set_scrollbar(WID_DM_SCROLL), end_container(),
        nwidget_id(WidgetType::NWID_SELECTION, Colours::INVALID_COLOUR, WID_DM_SHOW_SCROLL),
            nwidget_id(WidgetType::NWID_VSCROLLBAR, Colours::COLOUR_END, WID_DM_SCROLL),
        end_container(),
    end_container(),
];

/// `_dropdown_desc`.
pub(crate) static DROPDOWN_DESC: RustWindowDesc = RustWindowDesc::new(
    WindowPosition::WDP_MANUAL,
    "",
    (0, 0),
    WindowClass::WC_DROPDOWN_MENU,
    WindowClass::WC_NONE,
    WindowDefaultFlags::from_element(WindowDefaultFlag::NoFocus),
    NESTED_DROPDOWN_MENU_WIDGETS,
);

/// Where a list drops from, for [`show_drop_down_list_at`].
#[derive(Clone, Copy)]
pub(crate) struct DropDownButton {
    /// Parent widget number where the window is dropped from.
    pub(crate) widget: WidgetID,
    /// Rect of the button that opened the dropdown.
    pub(crate) rect: Rect,
    /// Colour of the parent widget.
    pub(crate) colour: Colours,
}

/// `DropdownWindow`: drop-down menu window.
struct DropdownWindow {
    /// Parent widget number where the window is dropped from.
    parent_button: WidgetID,
    /// Rect of the button that opened the dropdown.
    wi_rect: Rect,
    /// List with dropdown menu items.
    list: WindowCell<DropDownList>,
    /// Result value of the selected item in the list.
    selected_result: Cell<i32>,
    /// Click result value, from the `on_click` handler of the selected item.
    selected_click_result: Cell<i32>,
    /// Timer to delay selection.
    click_delay: Cell<u8>,
    drag_mode: Cell<bool>,
    /// Options for this drop down menu.
    options: Cell<DropDownOptions>,
    /// If non-zero, auto-scroll the item list (one time).
    scrolling: Cell<i32>,
    /// Position of the topleft corner of the window.
    position: Cell<Point>,
    /// Calculated cropped and padded dimension for the items widget.
    items_dim: Cell<Dimension>,
    /// Rate limit how fast scrolling happens.
    _scroll_interval: IntervalTimer<Self>,
}

/// The window from whose button the list drops.
fn parent_of(w: WindowRef) -> WindowRef {
    w.parent().expect("a list drops from a window")
}

/// Fit dropdown list into available height, rounding to average item size. Width is adjusted if
/// scrollbar is present. `desired` are the desired dimensions of dropdown list, and `list` those of
/// the list itself, without padding or cropping. `size` is the number of items.
fn fit_available_height(desired: &mut Dimension, list: Dimension, size: usize, available: u32) {
    if desired.height < available {
        return;
    }

    let padding = widget_dimensions().dropdownlist.vertical();
    // If the dropdown doesn't fully fit, we a need a dropdown.
    let avg_height = list.height / as_uint(size);
    let rows = (available.wrapping_sub(padding) / avg_height).max(1);

    let scrollbar = get_vertical_dimension().width;
    desired.width = list.width.max(desired.width.wrapping_sub(scrollbar));
    desired.height = rows.wrapping_mul(avg_height).wrapping_add(padding);
}

/// `(uint)this->list.size()`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "FitAvailableHeight casts the size to uint (dropdown.cpp)"
)]
const fn as_uint(size: usize) -> u32 {
    size as u32
}

impl DropdownWindow {
    /// The constructor: create a dropdown menu. `selected` is the initial selected result of the
    /// list.
    fn open(
        parent: WindowRef,
        list: DropDownList,
        selected: i32,
        button: DropDownButton,
        options: DropDownOptions,
    ) {
        new_window(
            &DROPDOWN_DESC,
            |w| Self {
                parent_button: button.widget,
                wi_rect: button.rect,
                list: WindowCell::new(list),
                selected_result: Cell::new(selected),
                selected_click_result: Cell::new(-1),
                click_delay: Cell::new(0),
                drag_mode: Cell::new(true),
                options: Cell::new(options),
                scrolling: Cell::new(0),
                position: Cell::new(Point::default()),
                items_dim: Cell::new(Dimension::default()),
                _scroll_interval: IntervalTimer::new(w, 30, |this: &Self, w, _| {
                    let scrolling = this.scrolling.get();
                    if scrolling == 0 {
                        return;
                    }

                    let vscroll = w.scrollbar(WID_DM_SCROLL);
                    if vscroll.update_position(scrolling, ScrollbarStepping::SS_SMALL) {
                        w.set_dirty();
                    }

                    this.scrolling.set(0);
                }),
            },
            |this, w| {
                native_assert!(!this.list.with(DropDownList::is_empty));

                w.set_parent(Some(parent));

                w.create_nested_tree();

                w.core_widget(WID_DM_ITEMS).set_colour(button.colour);
                w.core_widget(WID_DM_SCROLL).set_colour(button.colour);
                this.update_size_and_position(w);

                w.finish_init_nested(WindowNumber::from_base(0));
                w.set_flags(w.flags().reset(WindowFlag::WhiteBorder));
            },
        );
    }

    /// `UpdateSizeAndPosition`: update size and position of window to fit dropdown list into
    /// available space.
    fn update_size_and_position(&self, w: WindowRef) {
        let parent = parent_of(w);
        let button_rect = self.wi_rect.translate(parent.left(), parent.top());

        // Get the dimensions required for the list.
        let (list_dim, size) = self.list.with(|list| (list.get_dimension(), list.len()));

        // Set up dimensions for the items widget.
        let padding = widget_dimensions().dropdownlist;
        let mut widget_dim = Dimension {
            width: list_dim.width.wrapping_add(padding.horizontal()),
            height: list_dim.height.wrapping_add(padding.vertical()),
        };

        // Width should match at least the width of the parent widget.
        widget_dim.width = widget_dim.width.max(button_rect.width().cast_unsigned());

        // Available height below (or above, if the dropdown is placed above the widget).
        let below = get_main_view_bottom().wrapping_sub(button_rect.bottom);
        let available_height_below = below.wrapping_sub(1).max(0).cast_unsigned();
        let above = button_rect.top.wrapping_sub(1);
        let above = above.wrapping_sub(get_main_view_top());
        let available_height_above = above.max(0).cast_unsigned();

        // Is it better to place the dropdown above the widget?
        let y = if widget_dim.height > available_height_below
            && available_height_above > available_height_below
        {
            fit_available_height(&mut widget_dim, list_dim, size, available_height_above);
            button_rect.top.wrapping_sub_unsigned(widget_dim.height)
        } else {
            fit_available_height(&mut widget_dim, list_dim, size, available_height_below);
            button_rect.bottom.wrapping_add(1)
        };

        let scrolls = list_dim.height > widget_dim.height;
        let x = if current_text_dir() == TextDirection::TD_RTL {
            // In case the list is wider than the parent button, the list should be right aligned to
            // the button and overflow to the left.
            let scrollbar = if scrolls {
                get_vertical_dimension().width
            } else {
                0
            };
            let width = widget_dim.width.wrapping_add(scrollbar);
            button_rect
                .right
                .wrapping_add(1)
                .wrapping_sub_unsigned(width)
        } else {
            button_rect.left
        };
        self.position.set(Point { x, y });

        self.items_dim.set(widget_dim);
        w.set_displayed_plane(WID_DM_SHOW_SCROLL, if scrolls { 0 } else { SZSP_NONE });

        // Capacity is the average number of items visible
        let vscroll = w.scrollbar(WID_DM_SCROLL);
        vscroll.set_capacity(widget_dim.height.wrapping_sub(padding.vertical()) as usize);
        vscroll.set_step_size(list_dim.height as usize / size);
        vscroll.set_count(list_dim.height as usize);

        // If the dropdown is positioned above the parent widget, start selection at the bottom.
        // The product with the step size wraps, so that the list starts at its top, as in the original.
        if y < button_rect.top && scrolls {
            let _ = vscroll.update_position(i32::MAX, ScrollbarStepping::SS_SMALL);
        }
    }

    /// `GetDropDownItem`: find the dropdown item under the cursor. Returns its result and the click
    /// result of its `on_click`, if the cursor points to a dropdown item.
    fn get_drop_down_item(&self, w: WindowRef) -> Option<(i32, i32)> {
        let pos = cursor().pos.get();
        let pt = Point {
            x: pos.x.wrapping_sub(w.left()),
            y: pos.y.wrapping_sub(w.top()),
        };
        if w.get_widget_from_pos(pt) < 0 {
            return None;
        }

        let dimensions = widget_dimensions();
        let items = w.widget(WID_DM_ITEMS).expect("the window has the panel");
        let r = items
            .get_current_rect()
            .shrink(dimensions.dropdownlist)
            .shrink_across(dimensions.dropdowntext, RectPadding::ZERO);
        let click_y = pt.y.wrapping_sub(r.top);
        let mut y = w.scrollbar(WID_DM_SCROLL).pos().wrapping_neg();
        let y_end = r.height();

        self.list.with(|list| {
            for item in list.iter() {
                let item_height = item.height().cast_signed();

                // Skip items that are scrolled up
                if y > y_end {
                    break;
                }
                if click_y >= y && click_y < y.wrapping_add(item_height) {
                    if item.masked() || !item.selectable() {
                        return None;
                    }
                    let row = r.with_y(0, item_height.wrapping_sub(1));
                    let pt = Point {
                        x: pt.x,
                        y: click_y.wrapping_sub(y),
                    };
                    return Some((item.result(), item.on_click(row, pt)));
                }
                y = y.wrapping_add(item_height);
            }

            None
        })
    }

    /// `ReplaceList`.
    fn replace_list(&self, w: WindowRef, list: DropDownList, selected_result: Option<i32>) {
        self.list.with_mut(|old| *old = list);
        if let Some(selected_result) = selected_result {
            self.selected_result.set(selected_result);
        }
        self.update_size_and_position(w);
        w.re_init(0, 0, false);
        w.initialize_position_size_to_smallest(self.position.get());
        let desc = w.window_desc();
        w.find_window_placement_and_resize(
            desc.get_default_width().into(),
            desc.get_default_height().into(),
            true,
        );
        w.set_dirty();
    }
}

impl WindowHandler for DropdownWindow {
    fn close(&self, w: WindowRef, _data: i32) {
        // Finish closing the dropdown, so it doesn't affect new window placement.
        // Also mark it dirty in case the callback deals with the screen. (e.g. screenshots).
        w.base_close();

        let parent = parent_of(w);
        let pos = cursor().pos.get();
        let pt = Point {
            x: pos.x.wrapping_sub(parent.left()),
            y: pos.y.wrapping_sub(parent.top()),
        };
        parent.on_dropdown_close(
            pt,
            self.parent_button,
            self.selected_result.get(),
            self.selected_click_result.get(),
            self.options.get().test(DropDownOption::InstantClose),
        );

        // Set flag on parent widget to indicate that we have just closed.
        if parent.widget(self.parent_button).is_some() {
            let nwc = parent.core_widget(self.parent_button);
            nwc.set_disp_flag(NWidgetDisplayFlag::DropdownClosed);
        }
    }

    fn on_focus_lost(&self, w: WindowRef, closing: bool) {
        if !closing {
            let options = self.options.get();
            self.options
                .set(options.reset(DropDownOption::InstantClose));
            w.close(0);
        }
    }

    fn update_widget_size(&self, _w: WindowRef, widget: WidgetID, size: &mut WidgetSize) {
        if widget == WID_DM_ITEMS {
            size.size = self.items_dim.get();
        }
    }

    fn on_initial_position(
        &self,
        _w: WindowRef,
        _sm_width: i16,
        _sm_height: i16,
        _window_number: WindowNumber,
    ) -> Point {
        self.position.get()
    }

    fn draw_widget(&self, w: WindowRef, r: Rect, widget: WidgetID) {
        if widget != WID_DM_ITEMS {
            return;
        }

        let colour = w.core_widget(widget).colour();

        let ir = r.shrink(widget_dimensions().dropdownlist);

        // Setup a clipping rectangle...
        let Some(mut tmp_dpi) = fill_draw_pixel_info(ir) else {
            return;
        };
        // ...but keep coordinates relative to the window.
        tmp_dpi.left = tmp_dpi.left.wrapping_add(ir.left);
        tmp_dpi.top = tmp_dpi.top.wrapping_add(ir.top);
        let position = w.scrollbar(WID_DM_SCROLL).pos();
        let y_end = ir.height();

        let draw_items = |list: &DropDownList| {
            let mut y = position.wrapping_neg();

            for item in list.iter() {
                let item_height = item.height().cast_signed();

                // Skip items that are scrolled up
                if y > y_end {
                    break;
                }
                if y > item_height.wrapping_neg() {
                    let full = ir.translate(0, y).with_height(item_height, false);

                    let selected_click_result = self.selected_click_result.get();
                    let selected = self.selected_result.get() == item.result()
                        && item.selectable()
                        && selected_click_result < 0;
                    if selected {
                        gfx_fill_rect(full, Fill::Opaque(PC_BLACK));
                    }

                    let text = widget_dimensions().dropdowntext;
                    item.draw(
                        full,
                        full.shrink_across(text, RectPadding::ZERO),
                        selected,
                        if selected { selected_click_result } else { -1 },
                        colour,
                    );
                }
                y = y.wrapping_add(item_height);
            }
        };
        with_cur_dpi(tmp_dpi, || self.list.with(draw_items));
    }

    fn on_click(&self, w: WindowRef, _pt: Point, widget: WidgetID, _click_count: i32) {
        if widget != WID_DM_ITEMS {
            return;
        }
        if let Some((result, click_result)) = self.get_drop_down_item(w) {
            self.click_delay.set(4);
            self.selected_result.set(result);
            self.selected_click_result.set(click_result);
            w.set_dirty();
        }
    }

    fn on_mouse_loop(&self, w: WindowRef) {
        let click_delay = self.click_delay.get();
        if click_delay != 0 {
            self.click_delay.set(click_delay - 1);
            if click_delay == 1 {
                // Close the dropdown, so it doesn't affect new window placement.
                // Also mark it dirty in case the callback deals with the screen. (e.g. screenshots).
                if !self.options.get().test(DropDownOption::Persist) {
                    w.close(0);
                }
                parent_of(w).on_dropdown_select(
                    self.parent_button,
                    self.selected_result.get(),
                    self.selected_click_result.get(),
                );
                return;
            }
        }

        if !self.drag_mode.get() {
            return;
        }

        let (result, click_result) = if left_button_clicked() {
            let y = cursor().pos.get().y;
            let padding = widget_dimensions().dropdownlist;
            let bottom = w.top().wrapping_add(w.height());
            if y <= w.top().wrapping_add(padding.top.into()) {
                // Cursor is above the list, set scroll up
                self.scrolling.set(-1);
                return;
            } else if y >= bottom.wrapping_sub(padding.bottom.into()) {
                // Cursor is below list, set scroll down
                self.scrolling.set(1);
                return;
            }

            let Some(item) = self.get_drop_down_item(w) else {
                return;
            };
            item
        } else {
            self.drag_mode.set(false);
            let Some(item) = self.get_drop_down_item(w) else {
                if self.options.get().test(DropDownOption::InstantClose) {
                    w.close(0);
                }
                return;
            };
            self.click_delay.set(2);
            item
        };

        if self.selected_result.get() != result || self.selected_click_result.get() != click_result
        {
            self.selected_result.set(result);
            self.selected_click_result.set(click_result);
            w.set_dirty();
        }
    }
}

/// `ReplaceDropDownList` (`dropdown_type.h`): give the open list of the window `parent` other items,
/// and another selected one unless `selected_result` is none. Without an open list, nothing happens.
pub(crate) fn replace_drop_down_list(
    parent: WindowRef,
    list: DropDownList,
    selected_result: Option<i32>,
) {
    let Some(ddw) = parent.find_child_window(WindowClass::WC_DROPDOWN_MENU) else {
        return;
    };
    ddw.with_state(|this: &DropdownWindow| this.replace_list(ddw, list, selected_result));
}

/// `ShowDropDownListAt` (`dropdown_type.h`): show a drop down list under a place that the caller
/// computed. The widget of `button` is the one that `on_dropdown_select` and `on_dropdown_close` get.
pub(crate) fn show_drop_down_list_at(
    w: WindowRef,
    list: DropDownList,
    selected: i32,
    button: DropDownButton,
    options: DropDownOptions,
) {
    close_window_by_class(WindowClass::WC_DROPDOWN_MENU, 0);
    DropdownWindow::open(w, list, selected, button, options);
}

/// `ShowDropDownList` (`dropdown_type.h`): show a drop down list under a button of the window `w`,
/// which gets the choice as `on_dropdown_select(button, result, click_result)`.
///
/// `selected` is the initially selected list item, and `button` the widget within the parent window
/// that is used to determine the list's location. Unless `width` is 0, as by default in the original, it
/// replaces the width of the button, scaled to the interface; the list is still as wide as its items.
pub(crate) fn show_drop_down_list(
    w: WindowRef,
    list: DropDownList,
    selected: i32,
    button: WidgetID,
    width: u32,
    options: DropDownOptions,
) {
    // Handle the beep of the player's click.
    snd_click_beep();

    // Our parent's button widget is used to determine where to place the drop down list window.
    let nwi = w.core_widget(button);
    let mut wi_rect = nwi.get_current_rect();
    let wi_colour = nwi.colour();

    if nwi.r#type().masked() == WidgetType::NWID_BUTTON_DROPDOWN {
        nwi.set_disp_flag(NWidgetDisplayFlag::DropdownActive);
    } else {
        nwi.set_lowered(true);
    }
    nwi.set_dirty(w);

    if width != 0 {
        let width = scale_gui_trad(width.cast_signed());
        wi_rect = wi_rect.with_width(width, current_text_dir() == TextDirection::TD_RTL);
    }

    let button = DropDownButton {
        widget: button,
        rect: wi_rect,
        colour: wi_colour,
    };
    show_drop_down_list_at(w, list, selected, button, options);
}

/// `ShowDropDownMenu` (`dropdown_func.h`): show a dropdown menu window near a widget of the window
/// `w`, which gets the choice as `on_dropdown_select(button, index in strings, ..)`.
///
/// `strings` are the items, `selected` the index of the initial selected item, and `button` the
/// widget that wants the menu. An item whose bit is set in `disabled_mask` is displayed, but not
/// selectable; one with its bit in `hidden_mask` is left out. `width` is the minimum width of the
/// menu, 0 by default in the original.
pub(crate) fn show_drop_down_menu(
    w: WindowRef,
    strings: &[StringID],
    selected: i32,
    button: WidgetID,
    disabled_mask: u32,
    hidden_mask: u32,
    width: u32,
) {
    let mut list = DropDownList::new();

    for (i, &string) in (0..).zip(strings) {
        if !has_bit(hidden_mask, i) {
            let masked = has_bit(disabled_mask, i);
            let text = get_string(string, []);
            list.push(make_drop_down_list_string_item(
                text,
                i.into(),
                masked,
                false,
            ));
        }
    }

    if !list.is_empty() {
        show_drop_down_list(w, list, selected, button, width, DropDownOptions::EMPTY);
    }
}

/// `ReplaceDropDownList`. `selected_result` is null for none.
///
/// # Safety
/// `parent` is a live window, `items` the list that it gives up, and `selected_result` is null or
/// live for the call.
#[expect(unsafe_code, reason = "a C ABI export that takes over items")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_replace_drop_down_list(
    parent: *mut WindowRecord,
    items: *const NativeItems,
    selected_result: *const i32,
) {
    // SAFETY: This function's contract.
    let (list, selected) = unsafe {
        let list = DropDownList::from_native(&*items);
        (list, selected_result.as_ref().copied())
    };
    replace_drop_down_list(WindowRef::new(parent), list, selected);
}

/// `ShowDropDownList`.
///
/// # Safety
/// `w` is a live window, and `items` the list that it gives up.
#[expect(unsafe_code, reason = "a C ABI export that takes over items")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_drop_down_list(
    w: *mut WindowRecord,
    items: *const NativeItems,
    selected: i32,
    button: WidgetID,
    width: u32,
    options: DropDownOptions,
) {
    // SAFETY: This function's contract.
    let list = unsafe { DropDownList::from_native(&*items) };
    show_drop_down_list(WindowRef::new(w), list, selected, button, width, options);
}

/// `ShowDropDownListAt`.
///
/// # Safety
/// `w` is a live window, `items` the list that it gives up, and `wi_rect` live for the call.
#[expect(unsafe_code, reason = "a C ABI export that takes over items")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_drop_down_list_at(
    w: *mut WindowRecord,
    items: *const NativeItems,
    selected: i32,
    button: WidgetID,
    wi_rect: *const Rect,
    wi_colour: Colours,
    options: DropDownOptions,
) {
    // SAFETY: This function's contract.
    let (list, rect) = unsafe { (DropDownList::from_native(&*items), wi_rect.read()) };
    let button = DropDownButton {
        widget: button,
        rect,
        colour: wi_colour,
    };
    show_drop_down_list_at(WindowRef::new(w), list, selected, button, options);
}

/// `ShowDropDownMenu`.
///
/// # Safety
/// `w` is a live window, and `menu` with its strings is live for the call.
#[expect(unsafe_code, reason = "a C ABI export that borrows its arguments")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_show_drop_down_menu(
    w: *mut WindowRecord,
    menu: *const NativeMenu,
) {
    // SAFETY: This function's contract.
    let (menu, strings) = unsafe { (*menu, (*menu).strings()) };
    show_drop_down_menu(
        WindowRef::new(w),
        strings,
        menu.selected,
        menu.button,
        menu.disabled_mask,
        menu.hidden_mask,
        menu.width,
    );
}

#[cfg(test)]
mod tests;
