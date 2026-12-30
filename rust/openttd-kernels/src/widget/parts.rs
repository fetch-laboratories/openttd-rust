/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Conversion code from an array of [`NWidgetPart`]s to a tree of widgets. The safety contract is
//! that of `widget_type.rs`: whoever gets a widget from here owns it, until it is added to another.
//!
//! A part that does not fit its widget ends the game: the original throws an exception there, which
//! nothing catches.

use crate::error_func::terminate;
use crate::geometry_type::{Dimension, Point};
use crate::gfx_func::sprites::get_sprite_size;
use crate::gfx_type::{Colours, FontSize};
use crate::services_assert::{asserting, native_assert, not_reached};
use crate::sprites::SPR_COMPANY_ICON;
use crate::strings_type::StringID;
use crate::table::strings::STR_NULL;
use crate::widget_type::{
    NWidContainerFlags, NWidgetClass, NWidgetPart, WidgetData, WidgetRecord, WidgetRef, WidgetType,
};
use crate::window_gui::{WidgetDimensions, make_function_widget};
use crate::window_type::{INVALID_WIDGET, WidgetID};
use crate::zoom_type::ZoomLevel;

/// `IsAttributeWidgetPartType`: test if (an [`NWidgetPart`]) [`WidgetType`] is an attribute widget
/// part type.
fn is_attribute_widget_part_type(tp: WidgetType) -> bool {
    tp > WidgetType::WPT_ATTRIBUTE_BEGIN && tp < WidgetType::WPT_ATTRIBUTE_END
}

/// `IsContainerWidgetType`: test if [`WidgetType`] is a container widget.
#[must_use]
pub fn is_container_widget_type(tp: WidgetType) -> bool {
    matches!(
        tp,
        WidgetType::NWID_HORIZONTAL
            | WidgetType::NWID_HORIZONTAL_LTR
            | WidgetType::NWID_VERTICAL
            | WidgetType::NWID_MATRIX
            | WidgetType::WWT_PANEL
            | WidgetType::WWT_FRAME
            | WidgetType::WWT_INSET
            | WidgetType::NWID_SELECTION
            | WidgetType::NWID_LAYER
    )
}

/// End the game unless the widget that a part belongs to is of the class that the part needs.
fn require(fits: bool, what: &str) {
    if !fits {
        terminate(what);
    }
}

/// `ApplyNWidgetPartAttribute`: apply an attribute [`NWidgetPart`] to the widget `dest`.
#[expect(
    unsafe_code,
    reason = "reads the member of the part's union that its type selects"
)]
fn apply_nwidget_part_attribute(nwid: &NWidgetPart, dest: WidgetRef) {
    let class = dest.widget_class();
    let steps = |xy: Point| (xy.x.cast_unsigned(), xy.y.cast_unsigned());
    match nwid.r#type {
        WidgetType::WPT_RESIZE => {
            require(
                class.is_resize_base(),
                "WPT_RESIZE requires NWidgetResizeBase",
            );
            // SAFETY: The part's functions (`widget_type.h`) store the member of its type; so
            // for every member below.
            let xy = unsafe { nwid.u.xy };
            native_assert!(xy.x >= 0 && xy.y >= 0);
            let (x, y) = steps(xy);
            dest.set_resize_x(x);
            dest.set_resize_y(y);
        }

        WidgetType::WPT_MINSIZE => {
            require(
                class.is_resize_base(),
                "WPT_MINSIZE requires NWidgetResizeBase",
            );
            // SAFETY: As above.
            let xy = unsafe { nwid.u.xy };
            native_assert!(xy.x >= 0 && xy.y >= 0);
            let (x, y) = steps(xy);
            dest.set_minimal_size(x, y);
        }

        WidgetType::WPT_MINTEXTLINES => {
            require(
                class.is_resize_base(),
                "WPT_MINTEXTLINES requires NWidgetResizeBase",
            );
            // SAFETY: As above.
            let text_lines = unsafe { nwid.u.text_lines };
            native_assert!(text_lines.size < FontSize::FS_END);
            dest.set_uz_text_lines(text_lines.lines);
            dest.set_uz_text_spacing(text_lines.spacing);
            dest.set_uz_text_size(text_lines.size);
        }

        WidgetType::WPT_TOOLBARSIZE => {
            require(
                class.is_resize_base(),
                "WPT_TOOLBARSIZE requires NWidgetResizeBase",
            );
            // SAFETY: As above.
            let xy = unsafe { nwid.u.xy };
            native_assert!(xy.x >= 0);
            dest.set_toolbar_minimal_size(xy.x);
        }

        WidgetType::WPT_TEXTSTYLE => {
            require(class.is_core(), "WPT_TEXTSTYLE requires NWidgetCore");
            // SAFETY: As above.
            let text_style = unsafe { nwid.u.text_style };
            dest.set_text_colour(text_style.colour);
            dest.set_text_size(text_style.size);
        }

        WidgetType::WPT_ALIGNMENT => {
            require(class.is_core(), "WPT_ALIGNMENT requires NWidgetCore");
            // SAFETY: As above.
            dest.set_align(unsafe { nwid.u.align });
        }

        WidgetType::WPT_FILL => {
            require(
                class.is_resize_base(),
                "WPT_FILL requires NWidgetResizeBase",
            );
            // SAFETY: As above.
            let (x, y) = steps(unsafe { nwid.u.xy });
            dest.set_fill_x(x);
            dest.set_fill_y(y);
        }

        WidgetType::WPT_DATATIP => {
            require(class.is_core(), "WPT_DATATIP requires NWidgetCore");
            // SAFETY: As above.
            let data_tip = unsafe { nwid.u.data_tip };
            dest.set_widget_data(data_tip.data);
            dest.set_tool_tip(data_tip.tooltip);
        }

        WidgetType::WPT_PADDING => {
            // SAFETY: As above.
            dest.set_uz_padding(unsafe { nwid.u.padding });
            dest.adjust_padding_for_zoom();
        }

        WidgetType::WPT_PIPSPACE => {
            require(
                class.is_pip_container() || class == NWidgetClass::Background,
                "WPT_PIPSPACE requires NWidgetPIPContainer or NWidgetBackground",
            );
            // SAFETY: As above.
            let pip = unsafe { nwid.u.pip };
            dest.set_pip(pip.pre, pip.inter, pip.post);
        }

        WidgetType::WPT_PIPRATIO => {
            require(
                class.is_pip_container() || class == NWidgetClass::Background,
                "WPT_PIPRATIO requires NWidgetPIPContainer or NWidgetBackground",
            );
            // SAFETY: As above.
            let pip = unsafe { nwid.u.pip };
            dest.set_pip_ratio(pip.pre, pip.inter, pip.post);
        }

        WidgetType::WPT_SCROLLBAR => {
            require(class.is_core(), "WPT_SCROLLBAR requires NWidgetCore");
            // SAFETY: As above.
            dest.set_scrollbar_index(unsafe { nwid.u.widget }.index);
        }

        WidgetType::WPT_ASPECT => {
            // SAFETY: As above.
            let aspect = unsafe { nwid.u.aspect };
            dest.set_aspect_ratio(aspect.ratio);
            dest.set_aspect_flags(aspect.flags);
        }

        _ => not_reached(),
    }
}

/// `MakeNWidget`: make a widget from an [`NWidgetPart`], which is neither an attribute nor the end
/// of a container. The function of a part may give none.
#[expect(
    unsafe_code,
    reason = "reads the member of the part's union that its type selects"
)]
fn make_nwidget(nwid: &NWidgetPart) -> Option<WidgetRef> {
    let tp = nwid.r#type;
    native_assert!(!is_attribute_widget_part_type(tp));
    native_assert!(tp != WidgetType::WPT_ENDCONTAINER);

    let pip_container = |widget_class: NWidgetClass| {
        // SAFETY: `NWidget` (`widget_type.h`) stores this member for a container with spacing.
        let container = unsafe { nwid.u.container };
        WidgetRecord::pip_container(widget_class, tp, container.flags, container.index)
    };
    // SAFETY: It stores this one for every other widget with an ID or a colour.
    let widget = || unsafe { nwid.u.widget };
    let record = match tp {
        WidgetType::NWID_SPACER => WidgetRecord::spacer(0, 0),

        WidgetType::WWT_PANEL | WidgetType::WWT_INSET | WidgetType::WWT_FRAME => {
            WidgetRecord::background(tp, widget().colour, widget().index)
        }

        WidgetType::NWID_HORIZONTAL => pip_container(NWidgetClass::Horizontal),
        WidgetType::NWID_HORIZONTAL_LTR => pip_container(NWidgetClass::HorizontalLTR),
        WidgetType::NWID_VERTICAL => pip_container(NWidgetClass::Vertical),
        WidgetType::NWID_SELECTION => WidgetRecord::stacked(widget().index),
        WidgetType::NWID_MATRIX => WidgetRecord::matrix(widget().colour, widget().index),
        WidgetType::NWID_VIEWPORT => WidgetRecord::viewport(widget().index),
        WidgetType::NWID_LAYER => WidgetRecord::new(NWidgetClass::Layer, tp, widget().index),

        WidgetType::NWID_HSCROLLBAR | WidgetType::NWID_VSCROLLBAR => {
            WidgetRecord::scrollbar(tp, widget().colour, widget().index)
        }

        WidgetType::WPT_FUNCTION => return make_function_widget(nwid),
        // SAFETY: `nwidget_function` stores this one.
        WidgetType::WPT_FUNCTION_RUST => return unsafe { nwid.u.rust_func_ptr }(),

        _ => {
            native_assert!(
                tp.masked() < WidgetType::WWT_LAST
                    || tp.masked() == WidgetType::NWID_BUTTON_DROPDOWN
            );
            let (colour, index) = (widget().colour, widget().index);
            WidgetRecord::leaf(tp, colour, index, WidgetData::NONE, STR_NULL)
        }
    };
    Some(WidgetRef::make(record))
}

/// `MakeNWidget`: construct a single nested widget from its parts.
///
/// Construct a widget from the first part, and apply all attributes that follow it, until
/// encountering the end of a container, another widget, or the end of the parts.
///
/// Returns the composed widget, if there is one, and the remaining parts.
fn make_nwidget_with_attributes(parts: &[NWidgetPart]) -> (Option<WidgetRef>, &[NWidgetPart]) {
    let (first, mut rest) = parts.split_first().expect("the caller has parts left");
    if is_attribute_widget_part_type(first.r#type) {
        terminate("Expected non-attribute NWidgetPart type");
    }
    if first.r#type == WidgetType::WPT_ENDCONTAINER {
        return (None, parts);
    }

    let Some(dest) = make_nwidget(first) else {
        return (None, parts);
    };

    // Once a widget is created, we're now looking for attributes.
    while let Some((part, after)) = rest.split_first()
        && is_attribute_widget_part_type(part.r#type)
    {
        apply_nwidget_part_attribute(part, dest);
        rest = after;
    }

    (Some(dest), rest)
}

/// The next widget of the parts, with all widgets below it, and the remaining parts.
fn make_filled_nwidget(parts: &[NWidgetPart]) -> (Option<WidgetRef>, &[NWidgetPart]) {
    let (sub_widget, rest) = make_nwidget_with_attributes(parts);
    // If sub-widget is a container, recursively fill that container.
    if let Some(sub_widget) = sub_widget
        && is_container_widget_type(parts[0].r#type)
        && is_container_widget_type(sub_widget.r#type())
    {
        return (Some(sub_widget), fill_widget_tree(rest, sub_widget));
    }
    (sub_widget, rest)
}

/// The parts behind the end of a container.
fn after_end_container(parts: &[NWidgetPart]) -> &[NWidgetPart] {
    match parts.split_first() {
        Some((end, rest)) => {
            native_assert!(end.r#type == WidgetType::WPT_ENDCONTAINER);
            rest // `end` is also 'used'
        }
        None => parts, // Reached the end of the array of parts?
    }
}

/// `MakeWidgetTree` with a parent: build a nested widget tree by recursively filling containers
/// with nested widgets read from their parts.
///
/// `parent` is the container or background widget to use for storing the child widgets, and parts
/// are added as much as possible. Returns the remaining parts.
fn fill_widget_tree(mut parts: &[NWidgetPart], parent: WidgetRef) -> &[NWidgetPart] {
    // If *parent == nullptr, only the first widget is read and returned. Otherwise, *parent must
    // point to either a `NWidgetContainer` or a `NWidgetBackground` object, and parts are added as
    // much as possible. Here a caller without a parent calls `make_filled_nwidget`.
    let class = parent.widget_class();
    native_assert!(class.is_container() || class == NWidgetClass::Background);

    while !parts.is_empty() {
        let (sub_widget, rest) = make_filled_nwidget(parts);
        parts = rest;

        // Break out of loop when end reached
        let Some(sub_widget) = sub_widget else {
            break;
        };

        // Add sub_widget to parent container if available, otherwise return the widget to the
        // caller, which `make_filled_nwidget` does.
        parent.add(sub_widget);
    }

    after_end_container(parts)
}

/// The widget that the first of the parts describes, with all below it, for a function that a part
/// of a description calls. The caller owns it.
#[must_use]
pub fn make_nwidget_tree(parts: &[NWidgetPart]) -> Option<WidgetRef> {
    let (widget, rest) = make_filled_nwidget(parts);
    native_assert!(rest.is_empty());
    widget
}

/// `MakeNWidgets`: construct a nested widget tree from an array of parts.
///
/// `container` is the container to add the nested widgets to. In case there is none a vertical
/// container is used. Returns the root of the nested widget tree, that container with the entire
/// GUI in it.
#[must_use]
pub fn make_nwidgets(parts: &[NWidgetPart], container: Option<WidgetRef>) -> WidgetRef {
    let container = container.unwrap_or_else(|| make_container(NWidgetClass::Vertical));
    let rest = fill_widget_tree(parts, container);
    if asserting() && !rest.is_empty() {
        terminate("Did not consume all NWidgetParts");
    }
    container
}

/// `NWidgetVertical()` or `NWidgetHorizontal()`.
fn make_container(widget_class: NWidgetClass) -> WidgetRef {
    let tp = if widget_class == NWidgetClass::Vertical {
        WidgetType::NWID_VERTICAL
    } else {
        WidgetType::NWID_HORIZONTAL
    };
    let flags = NWidContainerFlags::EMPTY;
    WidgetRef::make(WidgetRecord::pip_container(
        widget_class,
        tp,
        flags,
        INVALID_WIDGET,
    ))
}

/// `MakeWindowNWidgetTree`: make a nested widget tree for a window from a parts array. Besides
/// loading, it inserts a shading selection widget between the title bar and the window body if the
/// first widget in the parts array looks like a title bar (it is a horizontal container with a
/// caption widget) and has a shade box widget.
///
/// Returns the root of the nested widget tree, a vertical container containing the entire GUI, and
/// the inserted shade selection widget, if it was inserted.
pub(crate) fn make_window_nwidget_tree(parts: &[NWidgetPart]) -> (WidgetRef, Option<WidgetRef>) {
    // Read the first widget recursively from the array.
    let (nwid, rest) = if parts.is_empty() {
        (None, parts)
    } else {
        match make_filled_nwidget(parts) {
            (None, rest) => (None, after_end_container(rest)),
            made => made,
        }
    };
    native_assert!(nwid.is_some());
    let nwid = nwid.expect("the parts of a window begin with a widget");

    let root = make_container(NWidgetClass::Vertical);
    root.add(nwid);
    if rest.is_empty() {
        return (root, None); // There is no body at all.
    }

    let is_horizontal = matches!(
        nwid.widget_class(),
        NWidgetClass::Horizontal | NWidgetClass::HorizontalLTR
    );
    if is_horizontal
        && nwid.get_widget_of_type(WidgetType::WWT_CAPTION).is_some()
        && nwid.get_widget_of_type(WidgetType::WWT_SHADEBOX).is_some()
    {
        // If the first widget has a title bar and a shade box, silently add a shade selection
        // widget in the tree.
        let shade_stack = WidgetRef::make(WidgetRecord::stacked(INVALID_WIDGET));
        // Load the remaining parts into the shade stack.
        shade_stack.add(make_nwidgets(rest, None));
        root.add(shade_stack);
        return (root, Some(shade_stack));
    }

    // Load the remaining parts into 'root'.
    (make_nwidgets(rest, Some(root)), None)
}

/// The arguments of `MakeCompanyButtonRows`.
#[derive(Clone, Copy, Debug)]
pub(super) struct CompanyButtonRows {
    /// The first widget index to use.
    pub(super) widget_first: WidgetID,
    /// The last widget index to use.
    pub(super) widget_last: WidgetID,
    /// The colour in which to draw the button.
    pub(super) button_colour: Colours,
    /// Maximal number of company buttons in one row.
    pub(super) max_length: i32,
    /// The tooltip-string of every button.
    pub(super) button_tooltip: StringID,
    /// Whether the rows are resizable.
    pub(super) resizable: bool,
}

/// `MakeCompanyButtonRows`: make a number of rows with button-like graphics, for enabling/disabling
/// each company. Returns a panel with rows of company buttons, or none if there is no button.
pub(super) fn make_company_button_rows(rows: CompanyButtonRows) -> Option<WidgetRef> {
    native_assert!(rows.max_length >= 1);
    let mut vert: Option<WidgetRef> = None; // Storage for all rows.
    let mut hor: Option<WidgetRef> = None; // Storage for buttons in one row.
    let mut hor_length = 0;

    let (icon, _) = get_sprite_size(SPR_COMPANY_ICON, ZoomLevel::Normal);
    let matrix = WidgetDimensions::UNSCALED.matrix;
    let sprite_size = Dimension {
        width: icon.width.wrapping_add(matrix.horizontal()),
        height: icon.height.wrapping_add(matrix.vertical()),
    };
    // What a button and the space behind the last one have in common.
    let set_steps = |nwid: WidgetRef| {
        nwid.set_fill_x(1);
        nwid.set_fill_y(1);
        if rows.resizable {
            nwid.set_resize_x(1);
            nwid.set_resize_y(0);
        }
    };

    for widnum in rows.widget_first..=rows.widget_last {
        // Ensure there is room in 'hor' for another button.
        if hor_length == rows.max_length
            && let Some(full) = hor.take()
        {
            vert.get_or_insert_with(|| make_container(NWidgetClass::Vertical))
                .add(full);
            hor_length = 0;
        }
        let row = *hor.get_or_insert_with(|| make_container(NWidgetClass::Horizontal));

        let tp = WidgetType::WWT_PANEL;
        let panel = WidgetRef::make(WidgetRecord::background(tp, rows.button_colour, widnum));
        panel.set_minimal_size(sprite_size.width, sprite_size.height);
        set_steps(panel);
        panel.set_tool_tip(rows.button_tooltip);
        row.add(panel);
        hor_length += 1;
    }
    let Some(vert) = vert else {
        return hor; // All buttons fit in a single row.
    };

    if let Some(hor) = hor {
        if hor_length < rows.max_length {
            // Last row is partial, add a spacer at the end to force all buttons to the left.
            let (width, height) = (sprite_size.width, sprite_size.height);
            let spc = WidgetRecord::spacer(width.cast_signed(), height.cast_signed());
            let spc = WidgetRef::make(spc);
            set_steps(spc);
            hor.add(spc);
        }
        vert.add(hor);
    }
    Some(vert)
}

#[cfg(test)]
mod tests {
    use super::make_nwidgets;
    use crate::geometry_type::Point;
    use crate::services_assert::isolate_test;
    use crate::widget_type::{
        NWidContainerFlags, NWidgetPart, NWidgetPartContainer, NWidgetPartUnion, WidgetType,
    };
    use crate::window_type::INVALID_WIDGET;

    /// `ApplyNWidgetPartAttribute` (`widget.cpp`): a container has no resize step of its own. No
    /// table of the game has such a part.
    #[test]
    fn a_part_that_does_not_fit_its_widget_ends_the_process() {
        isolate_test!(
            isolate_test_terminates,
            "WPT_RESIZE requires NWidgetResizeBase"
        );
        let container = NWidgetPartUnion {
            container: NWidgetPartContainer {
                flags: NWidContainerFlags::EMPTY,
                index: INVALID_WIDGET,
            },
        };
        let xy = Point { x: 1, y: 1 };
        let part = |r#type, u| NWidgetPart { r#type, u };
        let parts = [
            part(WidgetType::NWID_HORIZONTAL, container),
            part(WidgetType::WPT_RESIZE, NWidgetPartUnion { xy }),
            part(WidgetType::WPT_ENDCONTAINER, NWidgetPartUnion { xy }),
        ];
        let _ = make_nwidgets(&parts, None);
    }
}
