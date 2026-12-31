/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The container widgets: stacked and layered widgets, rows and columns, and matrices. The safety
//! contract is that of `widget_type.rs`.
//!
//! A horizontal and a vertical container compute the same with the axes exchanged, so both use one
//! body that is written along the [`Axis`] in which the children follow each other.

use super::compute_max_size;
use crate::geometry_type::Dimension;
use crate::language::current_text_dir;
use crate::math::{ceil_div, lcm};
use crate::services_assert::native_assert;
use crate::widget_type::stacked_zero_size_planes::{SZSP_BEGIN, SZSP_HORIZONTAL, SZSP_VERTICAL};
use crate::widget_type::{
    NWidContainerFlag, NWidgetClass, ScrollOffsets, SizingType, WidgetLookup, WidgetRef,
};
use crate::window_gui::{WidgetSize, WindowRef};
use crate::window_type::WidgetID;
use crate::zoom_func::scale_gui_trad;
use openttd_core::strings_type::TextDirection;

/// A direction in which sizes are measured.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Axis {
    Horizontal,
    Vertical,
}

impl Axis {
    /// The other direction.
    const fn across(self) -> Self {
        match self {
            Self::Horizontal => Self::Vertical,
            Self::Vertical => Self::Horizontal,
        }
    }
}

/// The sizes and steps of a widget along an axis.
impl WidgetRef {
    fn smallest(self, axis: Axis) -> u32 {
        match axis {
            Axis::Horizontal => self.smallest_x(),
            Axis::Vertical => self.smallest_y(),
        }
    }

    fn set_smallest(self, axis: Axis, value: u32) {
        match axis {
            Axis::Horizontal => self.set_smallest_x(value),
            Axis::Vertical => self.set_smallest_y(value),
        }
    }

    fn fill(self, axis: Axis) -> u32 {
        match axis {
            Axis::Horizontal => self.fill_x(),
            Axis::Vertical => self.fill_y(),
        }
    }

    fn set_fill_along(self, axis: Axis, value: u32) {
        match axis {
            Axis::Horizontal => self.set_fill_x(value),
            Axis::Vertical => self.set_fill_y(value),
        }
    }

    fn resize(self, axis: Axis) -> u32 {
        match axis {
            Axis::Horizontal => self.resize_x(),
            Axis::Vertical => self.resize_y(),
        }
    }

    fn set_resize(self, axis: Axis, value: u32) {
        match axis {
            Axis::Horizontal => self.set_resize_x(value),
            Axis::Vertical => self.set_resize_y(value),
        }
    }

    fn set_current(self, axis: Axis, value: u32) {
        match axis {
            Axis::Horizontal => self.set_current_x(value),
            Axis::Vertical => self.set_current_y(value),
        }
    }

    /// `GetHorizontalStepSize` or `GetVerticalStepSize`.
    fn step_size(self, axis: Axis, sizing: SizingType) -> u32 {
        match axis {
            Axis::Horizontal => self.get_horizontal_step_size(sizing),
            Axis::Vertical => self.get_vertical_step_size(sizing),
        }
    }

    /// `padding.Horizontal()` or `padding.Vertical()`.
    fn total_padding(self, axis: Axis) -> u32 {
        match axis {
            Axis::Horizontal => self.padding().horizontal(),
            Axis::Vertical => self.padding().vertical(),
        }
    }

    /// The largest size of a child in a given size, across the direction of a container's children.
    fn largest_size(self, axis: Axis, sizing: SizingType, given: u32) -> u32 {
        let step = if sizing == SizingType::ST_SMALLEST {
            1
        } else {
            self.step_size(axis, sizing)
        };
        let space = given.wrapping_sub(self.total_padding(axis));
        compute_max_size(self.smallest(axis), space, step)
    }
}

/// `NWidgetStacked` and `NWidgetLayer`: widgets all occupying the same space in the window.
///
/// `NWID_SELECTION` allows for selecting one of several panels (planes) to be displayed. All planes
/// must have the same size. Since all planes are also initialized, switching between different
/// planes can be done while the window is displayed.
///
/// There are also a number of special planes (`StackedZeroSizePlanes`) that have zero size in one
/// direction (and are stretchable in the other direction) or have zero size in both directions.
/// They are used to make all child planes of the widget disappear. Unlike switching between the
/// regular display planes (that all have the same size), switching from or to one of the zero-sized
/// planes means that a `ReInit` of the window is needed to re-initialize the window since its size
/// changes.
impl WidgetRef {
    pub(super) fn stacked_setup_smallest_size(self, w: WindowRef) {
        // Zero size plane selected
        if self.shown_plane() >= SZSP_BEGIN {
            let steps = Dimension {
                width: (self.shown_plane() == SZSP_HORIZONTAL).into(),
                height: (self.shown_plane() == SZSP_VERTICAL).into(),
            };
            let mut d = WidgetSize {
                size: Dimension::default(),
                padding: Dimension::default(),
                fill: steps,
                resize: steps,
            };
            // Here we're primarily interested in the value of resize
            if self.index() >= 0 {
                w.update_widget_size(self.index(), &mut d);
            }

            self.store_smallest_size(&d);
            return;
        }

        self.layer_setup_smallest_size(w);
    }

    pub(super) fn layer_setup_smallest_size(self, w: WindowRef) {
        // First sweep, recurse down and compute minimal size and filling.
        let step = u32::from(self.child().is_some());
        for axis in [Axis::Horizontal, Axis::Vertical] {
            self.set_smallest(axis, 0);
            self.set_fill_along(axis, step);
            self.set_resize(axis, step);
        }
        for child_wid in self.children() {
            child_wid.setup_smallest_size(w);

            for axis in [Axis::Horizontal, Axis::Vertical] {
                let padding = child_wid.total_padding(axis);
                let child_size = child_wid.smallest(axis).wrapping_add(padding);
                self.set_smallest(axis, self.smallest(axis).max(child_size));
                self.set_fill_along(axis, lcm(self.fill(axis), child_wid.fill(axis)));
                self.set_resize(axis, lcm(self.resize(axis), child_wid.resize(axis)));
            }
            self.apply_aspect_ratio();
        }
    }

    pub(super) fn layer_assign_size_position(
        self,
        sizing: SizingType,
        x: i32,
        y: i32,
        given_width: u32,
        given_height: u32,
        rtl: bool,
    ) {
        native_assert!(given_width >= self.smallest_x() && given_height >= self.smallest_y());
        self.store_size_position(sizing, x, y, given_width, given_height);

        if self.widget_class() == NWidgetClass::Stacked && self.shown_plane() >= SZSP_BEGIN {
            return;
        }

        for child_wid in self.children() {
            let child_width = child_wid.largest_size(Axis::Horizontal, sizing, given_width);
            let child_height = child_wid.largest_size(Axis::Vertical, sizing, given_height);
            let padding = child_wid.padding();
            let child_pos_x = if rtl { padding.right } else { padding.left };

            child_wid.assign_size_position(
                sizing,
                x.wrapping_add(child_pos_x.into()),
                y.wrapping_add(padding.top.into()),
                child_width,
                child_height,
                rtl,
            );
        }
    }

    /// In case widget IDs are repeated, make sure the lookup of the window works on displayed
    /// widgets.
    pub(super) fn fill_shown_plane(self, widget_lookup: *mut WidgetLookup) {
        if let Some(shown) = self.shown_child() {
            shown.fill_widget_lookup(widget_lookup);
        }
    }

    pub(super) fn stacked_get_widget_from_pos(self, x: i32, y: i32) -> Option<Self> {
        if self.shown_plane() >= SZSP_BEGIN || !self.contains(x, y) {
            return None;
        }
        self.shown_child()?.get_widget_from_pos(x, y)
    }

    /// `SetDisplayedPlane`: select which plane to show (for `NWID_SELECTION` only).
    /// Returns true iff the shown plane changed.
    pub(crate) fn set_displayed_plane(self, plane: i32) -> bool {
        if self.shown_plane() == plane {
            return false;
        }
        self.set_shown_plane(plane);
        self.fill_shown_plane(self.widget_lookup());
        true
    }
}

impl WindowRef {
    /// `GetWidget<NWidgetStacked>(widnum)->SetDisplayedPlane(plane)`. Returns true iff the shown
    /// plane changed.
    ///
    /// # Panics
    /// The window has no such widget.
    #[expect(
        clippy::must_use_candidate,
        reason = "most of the original's callers ignore the result"
    )]
    pub fn set_displayed_plane(self, widnum: WidgetID, plane: i32) -> bool {
        let widget = self.widget(widnum).expect("the window has the widget");
        native_assert!(widget.widget_class() == NWidgetClass::Stacked);
        widget.set_displayed_plane(plane)
    }
}

/// `NWidgetPIPContainer`: container with pre/inter/post child space.
impl WidgetRef {
    /// Scale the unscaled spaces of the container.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "NWidgetPIPContainer stores the int results as uint8_t (widget.cpp)"
    )]
    pub(super) fn scale_pip(self) {
        let scale = |value: u8| scale_gui_trad(value.into()) as u8;
        self.set_pip_pre(scale(self.uz_pip_pre()));
        self.set_pip_inter(scale(self.uz_pip_inter()));
        self.set_pip_post(scale(self.uz_pip_post()));
    }

    /// The container whose spaces a widget has: itself, or the child container of a background,
    /// which knows its parent from then on. For a background it implies that the widget has (or
    /// will have) child widgets.
    fn pip_owner(self) -> Self {
        if self.widget_class() != NWidgetClass::Background {
            return self;
        }
        let child = self.background_container();
        child.set_parent_widget(self);
        child
    }

    /// `SetPIP`: set additional pre/inter/post space for the container or the background widget.
    ///
    /// `pip_pre` is the additional space in front of the first child widget (above for the vertical
    /// container, at the left for the horizontal container), `pip_inter` the additional space
    /// between two child widgets, and `pip_post` the additional space after the last child widget
    /// (below for the vertical container, at the right for the horizontal container).
    pub(super) fn set_pip(self, pip_pre: u8, pip_inter: u8, pip_post: u8) {
        let container = self.pip_owner();
        container.set_uz_pip_pre(pip_pre);
        container.set_uz_pip_inter(pip_inter);
        container.set_uz_pip_post(pip_post);

        container.scale_pip();
    }

    /// `SetPIPRatio`: set the ratios of additional pre/inter/post space for the container or the
    /// background widget, in the order of [`Self::set_pip`].
    pub(super) fn set_pip_ratio(self, pip_ratio_pre: u8, pip_ratio_inter: u8, pip_ratio_post: u8) {
        let container = self.pip_owner();
        container.set_pip_ratio_pre(pip_ratio_pre);
        container.set_pip_ratio_inter(pip_ratio_inter);
        container.set_pip_ratio_post(pip_ratio_post);
    }

    /// The space that the container needs around and between its children.
    fn pip_space(self) -> u32 {
        u32::from(self.pip_pre())
            .wrapping_add(u32::from(self.gaps()) * u32::from(self.pip_inter()))
            .wrapping_add(self.pip_post().into())
    }
}

/// `NWidgetHorizontal`, `NWidgetHorizontalLTR` and `NWidgetVertical`.
impl WidgetRef {
    /// The axis in which the children of the container follow each other.
    fn axis(self) -> Axis {
        if self.widget_class() == NWidgetClass::Vertical {
            Axis::Vertical
        } else {
            Axis::Horizontal
        }
    }

    pub(super) fn row_setup_smallest_size(self, w: WindowRef) {
        let along = self.axis();
        let across = along.across();
        self.set_smallest(along, 0); // Sum of minimal size of all children.
        self.set_smallest(across, 0); // Biggest child.
        self.set_fill_along(along, 0); // smallest non-zero child widget fill step.
        self.set_fill_along(across, 1); // smallest common child fill step.
        self.set_resize(along, 0); // smallest non-zero child widget resize step.
        self.set_resize(across, 1); // smallest common child resize step.
        self.set_gaps(0);

        // 1a. Forward call, collect longest/widest child length.
        let mut longest = 0; // Longest child found.
        let mut max_fill_across = 0; // Biggest fill step across.
        for child_wid in self.children() {
            child_wid.setup_smallest_size(w);
            longest = longest.max(child_wid.smallest(along));
            max_fill_across = max_fill_across.max(child_wid.fill(across));
            let padding = child_wid.total_padding(across);
            let child_size = child_wid.smallest(across).wrapping_add(padding);
            self.set_smallest(across, self.smallest(across).max(child_size));
            if child_wid.smallest(along) != 0 || child_wid.fill(along) != 0 {
                self.set_gaps(self.gaps().wrapping_add(1));
            }
        }
        if self.gaps() > 0 {
            self.set_gaps(self.gaps() - 1); // Number of gaps is number of widgets less one.
        }
        // 1b. Make the container higher or wider if needed to accommodate all children nicely.
        self.accommodate_children(across, max_fill_across);
        // 2. For containers that must maintain equal width, extend child minimal size.
        for child_wid in self.children() {
            let padding = child_wid.total_padding(across);
            child_wid.set_smallest(across, self.smallest(across).wrapping_sub(padding));
            child_wid.apply_aspect_ratio();
            longest = longest.max(child_wid.smallest(along));
        }
        if self.flags().test(NWidContainerFlag::EqualSize) {
            for child_wid in self.children() {
                if child_wid.fill(along) == 1 {
                    child_wid.set_smallest(along, longest);
                }
            }
        }
        // 3. Compute smallest, fill, and resize values of the container.
        let smaller_step = |step: u32, child_step: u32| {
            if child_step > 0 && (step == 0 || step > child_step) {
                child_step
            } else {
                step
            }
        };
        for child_wid in self.children() {
            let padding = child_wid.total_padding(along);
            let child_size = child_wid.smallest(along).wrapping_add(padding);
            self.set_smallest(along, self.smallest(along).wrapping_add(child_size));

            self.set_fill_along(along, smaller_step(self.fill(along), child_wid.fill(along)));
            self.set_fill_along(across, lcm(self.fill(across), child_wid.fill(across)));

            let resize = smaller_step(self.resize(along), child_wid.resize(along));
            self.set_resize(along, resize);
            let resize = lcm(self.resize(across), child_wid.resize(across));
            self.set_resize(across, resize);
        }
        let has_ratio =
            self.pip_ratio_pre() != 0 || self.pip_ratio_inter() != 0 || self.pip_ratio_post() != 0;
        if self.fill(along) == 0 && has_ratio {
            self.set_fill_along(along, 1);
        }
        // 4. Increase by required PIP space.
        self.set_smallest(along, self.smallest(along).wrapping_add(self.pip_space()));
    }

    /// Make the container larger across its children if needed to accommodate all of them nicely.
    /// `max_fill` is the biggest fill step of a child in this direction.
    fn accommodate_children(self, across: Axis, max_fill: u32) {
        // Upper limit to computing smallest size.
        let max_smallest = self.smallest(across).wrapping_add(max_fill.wrapping_mul(3));
        let mut cur_size = self.smallest(across);
        loop {
            for child_wid in self.children() {
                let step_size = child_wid.fill(across);
                let padding = child_wid.total_padding(across);
                let child_size = child_wid.smallest(across).wrapping_add(padding);
                // Small step sizes or already fitting children are not interesting.
                if step_size > 1 && child_size < cur_size {
                    let remainder = (cur_size - child_size) % step_size;
                    if remainder > 0 {
                        // Child did not fit entirely, widen the container.
                        cur_size = cur_size.wrapping_add(step_size - remainder);
                        native_assert!(cur_size < max_smallest); // Safeguard against infinite expansion.
                        // Remaining children will adapt to the new cur_size, thus speeding up the
                        // computation.
                    }
                }
            }
            if self.smallest(across) == cur_size {
                break;
            }
            self.set_smallest(across, cur_size); // Smallest size got changed, try again.
        }
    }

    /// The number of children whose step is `stepsize`.
    fn count_steps(self, along: Axis, sizing: SizingType, stepsize: u32) -> u32 {
        self.children()
            .filter(|child_wid| child_wid.step_size(along, sizing) == stepsize)
            .fold(0, |count, _| count + 1)
    }

    /// Divide the given size over the children: store the size that each will get in its
    /// `current_x` and `current_y`, and return the space before the first child and the space
    /// between two of them.
    ///
    /// In principle, the additional space is distributed evenly over the available resizable
    /// children. Due to step sizes, this may not always be feasible. To make resizing work as good
    /// as possible, first children with biggest step sizes are done. These may get less due to
    /// rounding down. This additional space is then given to children with smaller step sizes. This
    /// will give a good result when resize steps of each child is a multiple of the child with the
    /// smallest non-zero stepsize.
    ///
    /// Since child sizes are computed out of order, positions cannot be calculated until all sizes
    /// are known. That means it is not possible to compute the child size and position, and directly
    /// assign the computed values to the child. Instead, computed child widths and heights are
    /// stored in `current_x` and `current_y` of the child. That is allowed, since
    /// [`Self::assign_size_position`] overwrites those values when we call the child.
    fn distribute_size(
        self,
        sizing: SizingType,
        given_along: u32,
        given_across: u32,
    ) -> (u32, u32) {
        let along = self.axis();
        let across = along.across();

        // Compute additional size given to us.
        let mut additional_length = given_along.wrapping_sub(self.pip_space());
        for child_wid in self.children() {
            if child_wid.smallest(along) != 0 || child_wid.fill(along) != 0 {
                additional_length = additional_length
                    .wrapping_sub(child_wid.smallest(along))
                    .wrapping_sub(child_wid.total_padding(along));
            }
        }

        // First loop: Find biggest stepsize, find number of children that want a piece of the pie,
        // handle the size across for all children, handle the size along for non-resizing children.
        let big_first = self.flags().test(NWidContainerFlag::BigFirst);
        let mut num_changing_childs: u32 = 0; // Number of children that can change size.
        let mut biggest_stepsize = 0;
        for child_wid in self.children() {
            let step = child_wid.step_size(along, sizing);
            if step > 0 {
                if !big_first {
                    num_changing_childs += 1;
                }
                biggest_stepsize = biggest_stepsize.max(step);
            } else {
                child_wid.set_current(along, child_wid.smallest(along));
            }

            let size_across = child_wid.largest_size(across, sizing, given_across);
            child_wid.set_current(across, size_across);
        }

        // First.5 loop: count how many children are of the biggest step size.
        if big_first && biggest_stepsize > 0 {
            num_changing_childs = self.count_steps(along, sizing, biggest_stepsize);
        }

        // Second loop: Allocate the additional space over the resizing children, starting with the
        // biggest resize steps.
        while biggest_stepsize > 0 {
            let mut next_biggest_stepsize = 0;
            for child_wid in self.children() {
                let step = child_wid.step_size(along, sizing);
                if step > biggest_stepsize {
                    continue; // Already done
                }
                if step == biggest_stepsize {
                    let mut increment = additional_length / num_changing_childs;
                    num_changing_childs -= 1;
                    if step > 1 {
                        increment -= increment % step;
                    }
                    child_wid.set_current(along, child_wid.smallest(along).wrapping_add(increment));
                    additional_length -= increment;
                    continue;
                }
                next_biggest_stepsize = next_biggest_stepsize.max(step);
            }
            biggest_stepsize = next_biggest_stepsize;

            if num_changing_childs == 0 && big_first && biggest_stepsize > 0 {
                // Second.5 loop: count how many children are of the updated biggest step size.
                num_changing_childs = self.count_steps(along, sizing, biggest_stepsize);
            }
        }
        native_assert!(num_changing_childs == 0);

        let mut pre = u32::from(self.pip_pre());
        let mut inter = u32::from(self.pip_inter());

        if additional_length > 0 {
            // Allocate remaining space by pip ratios. If this doesn't round exactly, the unused
            // space will fall into pip_post which is never explicitly needed.
            let ratio_pre = u32::from(self.pip_ratio_pre());
            let ratio_inter = u32::from(self.pip_ratio_inter());
            let r =
                ratio_pre + u32::from(self.gaps()) * ratio_inter + u32::from(self.pip_ratio_post());
            let share = |ratio: u32| {
                let space = ratio.wrapping_mul(additional_length);
                space.checked_div(r).unwrap_or(0)
            };
            pre = pre.wrapping_add(share(ratio_pre));
            if self.gaps() > 0 {
                inter = inter.wrapping_add(share(ratio_inter));
            }
        }
        (pre, inter)
    }

    pub(super) fn horizontal_assign_size_position(
        self,
        sizing: SizingType,
        x: i32,
        y: i32,
        given_width: u32,
        given_height: u32,
        rtl: bool,
    ) {
        native_assert!(given_width >= self.smallest_x() && given_height >= self.smallest_y());

        self.store_size_position(sizing, x, y, given_width, given_height);
        let (pre, inter) = self.distribute_size(sizing, given_width, given_height);

        // Third loop: Compute position and call the child.
        // Place to put next child relative to origin of the container.
        let mut position = if rtl {
            self.current_x().wrapping_sub(pre)
        } else {
            pre
        };
        for child_wid in self.children() {
            let child_width = child_wid.current_x();
            let padding = child_wid.padding();
            let left = u32::from(padding.left);
            let child_x = if rtl {
                position.wrapping_sub(child_width).wrapping_sub(left)
            } else {
                position.wrapping_add(left)
            };

            child_wid.assign_size_position(
                sizing,
                x.wrapping_add_unsigned(child_x),
                y.wrapping_add(padding.top.into()),
                child_width,
                child_wid.current_y(),
                rtl,
            );
            if child_wid.current_x() != 0 {
                let padded_child_width = child_width
                    .wrapping_add(child_wid.padding().horizontal())
                    .wrapping_add(inter);
                position = if rtl {
                    position.wrapping_sub(padded_child_width)
                } else {
                    position.wrapping_add(padded_child_width)
                };
            }
        }
    }

    pub(super) fn vertical_assign_size_position(
        self,
        sizing: SizingType,
        x: i32,
        y: i32,
        given_width: u32,
        given_height: u32,
        rtl: bool,
    ) {
        native_assert!(given_width >= self.smallest_x() && given_height >= self.smallest_y());

        self.store_size_position(sizing, x, y, given_width, given_height);
        let (pre, inter) = self.distribute_size(sizing, given_height, given_width);

        // Third loop: Compute position and call the child.
        let mut position = pre; // Place to put next child relative to origin of the container.
        for child_wid in self.children() {
            let padding = child_wid.padding();
            let child_x = if rtl { padding.right } else { padding.left };
            let child_height = child_wid.current_y();

            child_wid.assign_size_position(
                sizing,
                x.wrapping_add(child_x.into()),
                y.wrapping_add_unsigned(position)
                    .wrapping_add(padding.top.into()),
                child_wid.current_x(),
                child_height,
                rtl,
            );
            if child_wid.current_y() != 0 {
                position = position
                    .wrapping_add(child_height)
                    .wrapping_add(child_wid.padding().vertical())
                    .wrapping_add(inter);
            }
        }
    }
}

/// `NWidgetMatrix`: matrix container with implicitly equal sized (virtual) sub-widgets.
///
/// This widget must have exactly one sub-widget. After that this sub-widget is used to draw all of
/// the data within the matrix piece by piece. `DrawWidget` and `OnClick` calls will be done to that
/// sub-widget, where the 16 high bits are used to encode the index into the matrix.
impl WidgetRef {
    /// The one sub-widget of a matrix.
    fn sub_widget(self) -> Self {
        self.child().expect("a matrix has one child")
    }

    /// `SetClicked`: sets the clicked element in the matrix.
    pub fn set_clicked(self, clicked: i32) {
        self.set_clicked_element(clicked);
        if clicked < 0 || self.widgets_x() == 0 {
            return;
        }
        if let Some(sb) = self.matrix_scrollbar() {
            // Vertical position of the top.
            let mut vpos = (clicked / self.widgets_x()).wrapping_mul(self.widget_h());
            // Need to scroll down -> Scroll to the bottom.
            // However, last entry has no 'pip_inter' underneath, and we must stay below the count
            // of the scrollbar.
            if sb.pos() < vpos {
                vpos = vpos
                    .wrapping_add(self.widget_h())
                    .wrapping_sub(self.pip_inter().into())
                    .wrapping_sub(1);
            }
            sb.scroll_towards(vpos);
        }
    }

    /// `SetCount`: set the number of elements in this matrix.
    ///
    /// Note: updates the number of elements/capacity of the real scrollbar.
    #[expect(
        clippy::cast_sign_loss,
        reason = "NWidgetMatrix::SetCount passes int values as size_t (widget.cpp)"
    )]
    pub fn set_count(self, count: i32) {
        self.set_element_count(count);

        let Some(sb) = self.matrix_scrollbar() else {
            return;
        };
        if self.widgets_x() == 0 {
            return;
        }

        // We need to get the number of pixels the matrix is high/wide.
        // So, determine the number of rows/columns based on the number of
        // columns/rows (one is constant/unscrollable).
        // Then multiply that by the height of a widget, and add the pre
        // and post spacing "offsets".
        let child = self.sub_widget();
        let (per_line, child_size, capacity, step) = if sb.is_vertical() {
            let step = self.widget_h();
            (self.widgets_x(), child.smallest_y(), self.current_y(), step)
        } else {
            let step = self.widget_w();
            (self.widgets_y(), child.smallest_x(), self.current_x(), step)
        };
        let inter = self.pip_inter();
        let lines = ceil_div(count.cast_unsigned(), per_line.cast_unsigned());
        let mut length = lines
            .wrapping_mul(child_size.wrapping_add(inter.into()))
            .cast_signed();
        if length > 0 {
            length -= i32::from(inter); // We counted an inter too much in the multiplication above
        }
        length = length.wrapping_add(i32::from(self.pip_pre()) + i32::from(self.pip_post()));
        sb.set_count(length as usize);
        sb.set_capacity(capacity as usize);
        sb.set_step_size(step as usize);
    }

    pub(super) fn matrix_setup_smallest_size(self, w: WindowRef) {
        native_assert!(self.children().count() == 1);

        let child = self.sub_widget();
        child.setup_smallest_size(w);

        let around = u32::from(self.pip_pre()) + u32::from(self.pip_post());
        let inter = u32::from(self.pip_inter());
        let mut d = WidgetSize {
            size: Dimension {
                width: child.smallest_x().wrapping_add(around),
                height: child.smallest_y().wrapping_add(around),
            },
            padding: Dimension {
                width: around,
                height: around,
            },
            fill: Dimension::default(),
            resize: Dimension {
                width: inter.wrapping_add(child.smallest_x()),
                height: inter.wrapping_add(child.smallest_y()),
            },
        };

        if self.index() >= 0 {
            w.update_widget_size(self.index(), &mut d);
        }

        self.store_smallest_size(&d);
    }

    pub(super) fn matrix_assign_size_position(
        self,
        x: i32,
        y: i32,
        given_width: u32,
        given_height: u32,
    ) {
        native_assert!(given_width >= self.smallest_x() && given_height >= self.smallest_y());

        self.set_pos_x(x);
        self.set_pos_y(y);
        self.set_current_x(given_width);
        self.set_current_y(given_height);

        // Determine the size of the widgets, and the number of visible widgets on each of the axis.
        let child = self.sub_widget();
        let inter = u32::from(self.pip_inter());
        let widget_w = child.smallest_x().wrapping_add(inter);
        let widget_h = child.smallest_y().wrapping_add(inter);
        self.set_widget_w(widget_w.cast_signed());
        self.set_widget_h(widget_h.cast_signed());

        // Account for the pip_inter is between widgets, so we need to account for that when
        // the division assumes pip_inter is used for all widgets.
        let visible = |given: u32, size: u32| {
            let space = given
                .wrapping_sub(self.pip_pre().into())
                .wrapping_sub(self.pip_post().into())
                .wrapping_add(inter);
            ceil_div(space, size).cast_signed()
        };
        self.set_widgets_x(visible(given_width, widget_w));
        self.set_widgets_y(visible(given_height, widget_h));

        // When resizing, update the scrollbar's count. E.g. with a vertical
        // scrollbar becoming wider or narrower means the amount of rows in
        // the scrollbar becomes respectively smaller or higher.
        self.set_count(self.count());
    }

    pub(super) fn matrix_get_widget_from_pos(self, x: i32, y: i32) -> Option<Self> {
        // Falls outside of the matrix widget.
        if !self.contains(x, y) {
            return None;
        }

        let offsets = self.get_scroll_offsets();
        let ScrollOffsets {
            base_offs_x,
            base_offs_y,
            ..
        } = offsets;
        let (widget_w, widget_h) = (self.widget_w(), self.widget_h());
        let pip_pre = i32::from(self.pip_pre());
        let pip_post = i32::from(self.pip_post());

        let rtl = current_text_dir() == TextDirection::TD_RTL;

        // Both divisions round towards zero, also left of the first column.
        let widget_col = if rtl {
            pip_post
                .wrapping_sub(x)
                .wrapping_add(self.pos_x())
                .wrapping_add(base_offs_x)
                .wrapping_add(widget_w)
                .wrapping_sub(1)
                .wrapping_sub(self.pip_inter().into())
        } else {
            x.wrapping_sub(pip_pre)
                .wrapping_sub(self.pos_x())
                .wrapping_sub(base_offs_x)
        } / widget_w;

        let widget_row = y
            .wrapping_sub(base_offs_y)
            .wrapping_sub(pip_pre)
            .wrapping_sub(self.pos_y())
            / widget_h;

        let current_element = widget_row
            .wrapping_add(offsets.start_y)
            .wrapping_mul(self.widgets_x())
            .wrapping_add(offsets.start_x)
            .wrapping_add(widget_col);
        self.set_current_element(current_element);
        if current_element >= self.count() {
            return None;
        }

        let child = self.sub_widget();
        native_assert!(child.widget_class().is_core());
        let column_offset = widget_col.wrapping_mul(widget_w);
        let child_x = if rtl {
            pip_post.wrapping_sub(column_offset)
        } else {
            pip_pre.wrapping_add(column_offset)
        };
        child.assign_size_position(
            SizingType::ST_RESIZE,
            self.pos_x().wrapping_add(child_x).wrapping_add(base_offs_x),
            self.pos_y()
                .wrapping_add(pip_pre)
                .wrapping_add(widget_row.wrapping_mul(widget_h))
                .wrapping_add(base_offs_y),
            child.smallest_x(),
            child.smallest_y(),
            rtl,
        );

        child.get_widget_from_pos(x, y)
    }

    /// `GetScrollOffsets`: get the different offsets that are influenced by scrolling.
    pub(super) fn get_scroll_offsets(self) -> ScrollOffsets {
        let rtl = current_text_dir() == TextDirection::TD_RTL;
        let (widget_w, widget_h) = (self.widget_w(), self.widget_h());
        let mut offsets = ScrollOffsets {
            start_x: 0,
            start_y: 0,
            base_offs_x: if rtl {
                widget_w.wrapping_mul(self.widgets_x().wrapping_sub(1))
            } else {
                0
            },
            base_offs_y: 0,
        };
        if let Some(sb) = self.matrix_scrollbar() {
            let position = sb.pos();
            if sb.is_vertical() {
                offsets.start_y = position / widget_h;
                offsets.base_offs_y = offsets
                    .start_y
                    .wrapping_mul(widget_h)
                    .wrapping_sub(position);
            } else {
                offsets.start_x = position / widget_w;
                let sub_x = position.wrapping_sub(offsets.start_x.wrapping_mul(widget_w));
                offsets.base_offs_x = if rtl {
                    offsets.base_offs_x.wrapping_add(sub_x)
                } else {
                    offsets.base_offs_x.wrapping_sub(sub_x)
                };
            }
        }
        offsets
    }
}
