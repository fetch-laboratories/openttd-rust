/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The scrollbar widgets, and what windows ask of a scrollbar. The safety contract is that of
//! `widget_type.rs`.

use super::{larger_sprite_size, padded, padding_size};
use crate::game_state::GameState;
use crate::geometry_type::{Dimension, Rect};
use crate::gfx_type::WindowKeyCodes;
use crate::language::current_text_dir;
use crate::math::clamp;
use crate::services_assert::{native_assert, not_reached};
use crate::sprites::{SPR_ARROW_DOWN, SPR_ARROW_LEFT, SPR_ARROW_RIGHT, SPR_ARROW_UP};
use crate::widget_type::{
    NWidgetClass, NWidgetDisplayFlag, ScrollbarRef, ScrollbarStepping, WidgetRef, WidgetType,
};
use crate::window_gui::{
    WindowRef, scroller_click_timeout, set_scroller_click_timeout, start_scrollbar_drag,
    widget_dimensions,
};
use crate::window_type::{EventState, WidgetID};
use openttd_core::strings_type::TextDirection;
use std::ops::Range;

/// The cached sizes of the buttons of a vertical and of a horizontal scrollbar. A width of zero
/// marks one that is still to be measured.
static BUTTON_DIMENSIONS: GameState<[Dimension; 2]> = GameState::new(UNKNOWN);

const UNKNOWN: [Dimension; 2] = [Dimension {
    width: 0,
    height: 0,
}; 2];

/// `NWidgetScrollbar::InvalidateDimensionCache`: reset the cached dimensions.
#[expect(unsafe_code, reason = "a store to this module's variable")]
pub(super) fn invalidate_dimension_cache() {
    // SAFETY: The contract of `widget_type.rs`; the store takes no reference.
    unsafe { BUTTON_DIMENSIONS.get().write(UNKNOWN) };
}

/// The cached size of the button of a scrollbar, measured first if its width is still zero.
#[expect(unsafe_code, reason = "loads and stores of this module's variable")]
fn button_dimension(vertical: bool) -> Dimension {
    let index = usize::from(!vertical);
    // SAFETY: The contract of `widget_type.rs`; the load takes no reference.
    let cached = unsafe { BUTTON_DIMENSIONS.get().read() }[index];
    if cached.width != 0 {
        return cached;
    }
    let scaled = widget_dimensions();
    let (sprites, padding) = if vertical {
        (
            larger_sprite_size(SPR_ARROW_UP, SPR_ARROW_DOWN),
            scaled.vscrollbar,
        )
    } else {
        (
            larger_sprite_size(SPR_ARROW_LEFT, SPR_ARROW_RIGHT),
            scaled.hscrollbar,
        )
    };
    let dimension = padded(sprites, padding_size(padding));
    // SAFETY: The contract of `widget_type.rs`; `index` is 0 or 1, and the store takes no reference.
    unsafe {
        BUTTON_DIMENSIONS
            .get()
            .cast::<Dimension>()
            .add(index)
            .write(dimension);
    };
    dimension
}

/// `NWidgetScrollbar::GetVerticalDimension`: the size of a button of a vertical scrollbar.
#[must_use]
pub fn get_vertical_dimension() -> Dimension {
    button_dimension(true)
}

/// `NWidgetScrollbar::GetHorizontalDimension`: the size of a button of a horizontal scrollbar.
pub(crate) fn get_horizontal_dimension() -> Dimension {
    button_dimension(false)
}

/// `SETTING_BUTTON_WIDTH` and `SETTING_BUTTON_HEIGHT`: the size of setting buttons.
#[must_use]
pub fn setting_button_size() -> Dimension {
    let button = get_horizontal_dimension();
    Dimension {
        width: button.width.wrapping_mul(2),
        height: button.height,
    }
}

/// `HandleScrollbarHittest`: compute the position of the draggable part of a scrollbar, whose
/// widget extends from `mi` to `ma`.
///
/// Returns the minimum and the maximum coordinate of the draggable part.
pub(super) fn handle_scrollbar_hittest(
    sb: ScrollbarRef,
    mut mi: i32,
    mut ma: i32,
    horizontal: bool,
) -> (i32, i32) {
    // Base for reversion
    let rev_base = mi.wrapping_add(ma);
    let button_size = if horizontal {
        get_horizontal_dimension().width
    } else {
        get_vertical_dimension().height
    }
    .cast_signed();

    mi = mi.wrapping_add(button_size); // now points to just after the up/left-button
    ma = ma.wrapping_sub(button_size); // now points to just before the down/right-button

    let count = sb.count();
    let cap = sb.cap();

    if count > cap {
        let mut height = ma.wrapping_add(1).wrapping_sub(mi);
        let slider_height = button_size.max(cap.wrapping_mul(height) / count);
        height = height.wrapping_sub(slider_height);

        mi = mi.wrapping_add(height.wrapping_mul(sb.pos()) / count.wrapping_sub(cap));
        ma = mi.wrapping_add(slider_height).wrapping_sub(1);
    }

    // Reverse coordinates for RTL.
    if horizontal && current_text_dir() == TextDirection::TD_RTL {
        return (rev_base.wrapping_sub(ma), rev_base.wrapping_sub(mi));
    }

    (mi, ma)
}

/// `ScrollbarClickHandler`: special handling for the scrollbar widget type. Handles the special
/// scrolling buttons and other scrolling.
///
/// `w` is the window on which a scroll was performed, `nw` the scrollbar widget, and `x` and `y`
/// the coordinates of the mouse click.
pub(crate) fn scrollbar_click_handler(w: WindowRef, nw: WidgetRef, x: i32, y: i32) {
    let (pos, mi, size) = if nw.r#type() == WidgetType::NWID_HSCROLLBAR {
        (x, nw.pos_x(), nw.current_x())
    } else {
        (y, nw.pos_y(), nw.current_y())
    };
    native_assert!(nw.widget_class() == NWidgetClass::Scrollbar);
    scrollbar_click_positioning(w, nw, pos, mi, mi.wrapping_add_unsigned(size));
}

/// `ScrollbarClickPositioning`: compute new position of the scrollbar after a click and updates the
/// window flags.
///
/// `pos` is the coordinate of the mouse click along the scrollbar `nw`, and `mi` and `ma` are the
/// minimum and the maximum coordinate of the scroll bar.
fn scrollbar_click_positioning(w: WindowRef, nw: WidgetRef, pos: i32, mi: i32, ma: i32) {
    let sb = ScrollbarRef(nw);
    let horizontal = nw.r#type() == WidgetType::NWID_HSCROLLBAR;
    let (button, up) = if horizontal {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        (get_horizontal_dimension().width, if rtl { 1 } else { -1 })
    } else {
        (get_vertical_dimension().height, -1)
    };
    let button_size = button.cast_signed();

    // An arrow stays pressed even when it is too early to scroll again.
    let press = |flag: NWidgetDisplayFlag, difference: i32| {
        nw.set_disp_flag(flag);
        let mut changed = false;
        if scroller_click_timeout() <= 1 {
            set_scroller_click_timeout(3);
            changed = sb.update_position(difference, ScrollbarStepping::SS_SMALL);
        }
        w.set_mouse_capture_widget(nw.index());
        changed
    };

    let changed = if pos < mi.wrapping_add(button_size) {
        // Pressing the upper button?
        press(NWidgetDisplayFlag::ScrollbarUp, up)
    } else if pos >= ma.wrapping_sub(button_size) {
        // Pressing the lower button?
        press(NWidgetDisplayFlag::ScrollbarDown, -up)
    } else {
        let (start, end) = handle_scrollbar_hittest(sb, mi, ma, horizontal);

        if pos < start {
            sb.update_position(up, ScrollbarStepping::SS_BIG)
        } else if pos > end {
            sb.update_position(-up, ScrollbarStepping::SS_BIG)
        } else {
            start_scrollbar_drag(
                start.wrapping_sub(mi).wrapping_sub(button_size),
                ma.wrapping_sub(mi)
                    .wrapping_sub(button_size.wrapping_mul(2))
                    .wrapping_sub(end.wrapping_sub(start)),
            );
            w.set_mouse_capture_widget(nw.index());
            false
        }
    };

    if changed {
        // Position changed so refresh the window
        w.on_scrollbar_scroll(nw.index());
        w.set_dirty();
    } else {
        // No change so only refresh this scrollbar
        nw.set_dirty(w);
    }
}

/// `NWidgetScrollbar`.
impl WidgetRef {
    pub(super) fn scrollbar_setup_smallest_size(self) {
        let (min_x, min_y) = match self.r#type() {
            WidgetType::NWID_HSCROLLBAR => {
                let button = get_horizontal_dimension();
                (button.width.wrapping_mul(3), button.height)
            }
            WidgetType::NWID_VSCROLLBAR => {
                let button = get_vertical_dimension();
                (button.width, button.height.wrapping_mul(3))
            }
            _ => not_reached(),
        };
        self.set_absolute(true);
        self.set_min_x(min_x);
        self.set_min_y(min_y);

        self.set_smallest_x(min_x);
        self.set_smallest_y(min_y);
    }
}

/// `Scrollbar::max_size_type`.
const MAX_SIZE_TYPE: i32 = i32::MAX;
/// `Scrollbar::npos`: no row.
const NPOS: i32 = MAX_SIZE_TYPE;

/// `ClampTo<Scrollbar::size_type>(size_t)`.
fn clamp_to_size_type(value: usize) -> i32 {
    i32::try_from(value).unwrap_or(i32::MAX)
}

/// `Scrollbar`.
impl ScrollbarRef {
    /// `SetStepSize`: set the distance to scroll when using the buttons or the wheel.
    pub fn set_step_size(self, stepsize: usize) {
        native_assert!(stepsize > 0);

        self.store_stepsize(clamp_to_size_type(stepsize));
    }

    /// `SetCount`: sets the number of elements in the list.
    ///
    /// Note: updates the position if needed.
    pub fn set_count(self, num: usize) {
        native_assert!(num < MAX_SIZE_TYPE as usize);

        self.store_count(clamp_to_size_type(num));
        // Ensure position is within bounds
        let _ = self.set_position(self.pos());
    }

    /// `SetCapacity`: set the capacity of visible elements.
    ///
    /// Note: updates the position if needed.
    pub fn set_capacity(self, capacity: usize) {
        native_assert!(capacity < MAX_SIZE_TYPE as usize);

        self.store_cap(clamp_to_size_type(capacity));
        // Ensure position is within bounds
        let _ = self.set_position(self.pos());
    }

    /// `SetCapacityFromWidget`: set capacity of visible elements from the size and resize
    /// properties of a widget of the window, less a padding.
    ///
    /// Note: updates the position if needed.
    ///
    /// # Panics
    /// The window does not have the widget.
    #[expect(
        clippy::cast_sign_loss,
        reason = "Scrollbar::SetCapacityFromWidget passes its int quotient as size_t (widget.cpp)"
    )]
    pub fn set_capacity_from_widget(self, w: WindowRef, widget: WidgetID, padding: i32) {
        let nwid = w
            .widget(widget)
            .expect("the window has the scrolled widget");
        let (current, resize) = if self.is_vertical() {
            (nwid.current_y(), nwid.resize_y())
        } else {
            (nwid.current_x(), nwid.resize_x())
        };
        let capacity = current.cast_signed().wrapping_sub(padding) / resize.cast_signed();
        self.set_capacity(capacity as usize);
    }

    /// `SetPosition`: sets the position of the first visible element.
    /// Returns true iff the position has changed.
    #[must_use]
    pub fn set_position(self, position: i32) -> bool {
        let old_pos = self.pos();
        let last = self.count().wrapping_sub(self.cap()).max(0);
        self.store_pos(clamp(position, 0, last));
        self.pos() != old_pos
    }

    /// `UpdatePosition`: updates the position of the first visible element by the given amount of
    /// a stepping unit. If the position would be too low or high it will be clamped appropriately.
    /// Returns true iff the position has changed.
    #[must_use]
    pub fn update_position(self, difference: i32, unit: ScrollbarStepping) -> bool {
        if difference == 0 {
            return false;
        }
        let difference = match unit {
            ScrollbarStepping::SS_SMALL => difference.wrapping_mul(self.stepsize()),
            ScrollbarStepping::SS_BIG => difference.wrapping_mul(self.cap()),
            _ => difference,
        };
        self.set_position(self.pos().wrapping_add(difference))
    }

    /// `IsVisible`: checks whether the given position is within the visible range of the scrollbar.
    #[expect(
        clippy::cast_sign_loss,
        reason = "IsInsideBS takes the int position and capacity as size_t (core/math_func.hpp)"
    )]
    #[must_use]
    pub fn is_visible(self, pos: i32) -> bool {
        crate::math::is_inside_bs(pos as usize, self.pos() as usize, self.cap() as usize)
    }

    /// `ScrollTowards`: scroll towards the given position; if the item is visible nothing happens,
    /// otherwise it will be shown either at the bottom or top of the window depending on where in
    /// the list it was.
    pub fn scroll_towards(self, position: i32) {
        if position < self.pos() {
            // scroll up to the item
            let _ = self.set_position(position);
        } else if position >= self.pos().wrapping_add(self.cap()) {
            // scroll down so that the item is at the bottom
            let _ = self.set_position(position.wrapping_sub(self.cap()).wrapping_add(1));
        }
    }

    /// `GetScrolledRowFromWidget`: compute the row of a scrolled widget that a user clicked in.
    ///
    /// The parameters are those of [`WindowRef::get_row_from_widget`]. Returns the row number
    /// clicked at. If clicked at a wrong position, [`NPOS`] is returned.
    #[must_use]
    pub fn get_scrolled_row_from_widget(
        self,
        clickpos: i32,
        w: WindowRef,
        widget: WidgetID,
        padding: i32,
        line_height: i32,
    ) -> i32 {
        let mut pos = w.get_row_from_widget(clickpos, widget, padding, line_height);
        if pos != i32::MAX {
            pos = pos.wrapping_add(self.pos());
        }
        if pos < 0 || pos >= self.count() {
            NPOS
        } else {
            pos
        }
    }

    /// `GetVisibleRangeIterators`: the places of the visible elements of the list with `len`
    /// elements that this scrollbar scrolls: `&towns[w.scrollbar(ID).visible_range(towns.len())]`.
    #[must_use]
    pub fn visible_range(self, len: usize) -> Range<usize> {
        native_assert!(self.count().cast_unsigned() as usize == len); // Scrollbar and container size must match.
        let first = self.pos().cast_unsigned() as usize;
        let after = self.count().wrapping_sub(self.pos());
        first..first + self.cap().min(after).cast_unsigned() as usize
    }

    /// `GetScrolledItemFromWidget`: the place of the element of a scrolled widget that a user
    /// clicked in, in the list with `len` elements that this scrollbar scrolls.
    ///
    /// The other parameters are those of [`WindowRef::get_row_from_widget`]; the original's defaults
    /// are 0 and -1 for the last two. Returns none if clicked at a wrong position.
    #[must_use]
    pub fn scrolled_item(
        self,
        len: usize,
        clickpos: i32,
        w: WindowRef,
        widget: WidgetID,
        padding: i32,
        line_height: i32,
    ) -> Option<usize> {
        native_assert!(self.count().cast_unsigned() as usize == len); // Scrollbar and container size must match.
        let row = self.get_scrolled_row_from_widget(clickpos, w, widget, padding, line_height);
        (row != NPOS).then_some(row.cast_unsigned() as usize)
    }

    /// `UpdateListPositionOnKeyPress`: update the given list position as if it were on this scroll
    /// bar when the given keycode was pressed. This does not update the actual position of this
    /// scroll bar, that is left to the caller. It does, however use the capacity and count of the
    /// scroll bar for the bounds and amount to scroll.
    ///
    /// When the count is 0 or the return is `ES_NOT_HANDLED`, then the position is not updated.
    /// With `WKC_UP` and `WKC_DOWN` the position goes one up or down respectively.
    /// With `WKC_PAGEUP` and `WKC_PAGEDOWN` the position goes one capacity up or down respectively.
    /// With `WKC_HOME` the first position is selected and with `WKC_END` the last position is
    /// selected. This function ensures that the position is in the range [0..count).
    ///
    /// Returns `ES_NOT_HANDLED` when another key than the 6 specific keys was pressed, otherwise
    /// `ES_HANDLED`.
    pub fn update_list_position_on_key_press(
        self,
        list_position: &mut i32,
        keycode: WindowKeyCodes,
    ) -> EventState {
        let new_pos = match keycode {
            // scroll up by one
            WindowKeyCodes::WKC_UP => list_position.wrapping_sub(1),
            // scroll down by one
            WindowKeyCodes::WKC_DOWN => list_position.wrapping_add(1),
            // scroll up a page
            WindowKeyCodes::WKC_PAGEUP => list_position.wrapping_sub(self.cap()),
            // scroll down a page
            WindowKeyCodes::WKC_PAGEDOWN => list_position.wrapping_add(self.cap()),
            // jump to beginning
            WindowKeyCodes::WKC_HOME => 0,
            // jump to end
            WindowKeyCodes::WKC_END => self.count().wrapping_sub(1),
            _ => return EventState::ES_NOT_HANDLED,
        };

        // If there are no elements, there is nothing to scroll/update.
        if self.count() != 0 {
            *list_position = clamp(new_pos, 0, self.count().wrapping_sub(1));
        }
        EventState::ES_HANDLED
    }

    /// `ScrollRect`: apply 'scroll' to a rect to be drawn in. `resize_step` is the resize step of
    /// the widget/scrollbar (1 if the scrollbar is pixel-based.) Returns the scrolled rect.
    #[must_use]
    pub fn scroll_rect(self, mut r: Rect, resize_step: i32) -> Rect {
        let count = self.count().wrapping_mul(resize_step);
        let position = self.pos().wrapping_mul(resize_step);

        if self.is_vertical() {
            r.top = r.top.wrapping_sub(position);
            r.bottom = r.top.wrapping_add(count);
        } else if current_text_dir() == TextDirection::TD_RTL {
            r.right = r.right.wrapping_add(position);
            r.left = r.right.wrapping_sub(count);
        } else {
            r.left = r.left.wrapping_sub(position);
            r.right = r.left.wrapping_add(count);
        }

        r
    }
}
