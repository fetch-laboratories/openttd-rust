/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The functions that make the parts of a widget tree (`widget_type.h`), under their names. The
//! original's file describes how parts are nested, under "Hierarchical widget parts".
//!
//! Rust has no overloaded functions and no default arguments, so `NWidget` and `SetPadding` have
//! several names here, and the callers write each argument out.

use crate::geometry_type::{Dimension, Point, RectPadding};
use crate::gfx_type::{Colours, FontSize, SpriteID, StringAlignment, TextColour};
use crate::strings_type::StringID;
use crate::widget_type::{
    ArrowWidgetValues, AspectFlags, NWidContainerFlags, NWidgetPart, NWidgetPartAspect,
    NWidgetPartContainer, NWidgetPartDataTip, NWidgetPartPIP, NWidgetPartTextLines,
    NWidgetPartTextStyle, NWidgetPartUnion, NWidgetPartWidget, ResizeWidgetValues, WidgetData,
    WidgetRef, WidgetType,
};
use crate::window_type::{INVALID_WIDGET, WidgetID};

/// A part with a type and the member of the union that goes with it.
const fn part(r#type: WidgetType, u: NWidgetPartUnion) -> NWidgetPart {
    NWidgetPart { r#type, u }
}

/// A part with two numbers.
const fn xy(r#type: WidgetType, x: i32, y: i32) -> NWidgetPart {
    let xy = Point { x, y };
    part(r#type, NWidgetPartUnion { xy })
}

/// A part with the data of a widget and its tooltip.
const fn data_tip(data: WidgetData, tooltip: StringID) -> NWidgetPart {
    let data_tip = NWidgetPartDataTip { data, tooltip };
    part(WidgetType::WPT_DATATIP, NWidgetPartUnion { data_tip })
}

/// `SetResize`: widget part function for setting the resize step. 0 means no resizing in that
/// direction.
#[must_use]
pub const fn set_resize(dx: i16, dy: i16) -> NWidgetPart {
    xy(WidgetType::WPT_RESIZE, dx as i32, dy as i32)
}

/// `SetMinimalSize`: widget part function for setting the minimal size.
#[must_use]
pub const fn set_minimal_size(x: i16, y: i16) -> NWidgetPart {
    xy(WidgetType::WPT_MINSIZE, x as i32, y as i32)
}

/// `SetToolbarSpacerMinimalSize`: widget part function to setting the minimal size for a toolbar
/// spacer.
#[must_use]
pub const fn set_toolbar_spacer_minimal_size() -> NWidgetPart {
    set_minimal_size(4, 0)
}

/// `SetToolbarMinimalSize`: widget part function to setting the minimal size for a toolbar button.
/// `width` is measured in multiples of the standard toolbar button size.
#[must_use]
pub const fn set_toolbar_minimal_size(width: i32) -> NWidgetPart {
    xy(WidgetType::WPT_TOOLBARSIZE, width, 1)
}

/// `SetMinimalTextLines`: widget part function for setting the minimal text lines. `spacing` is the
/// extra spacing required, and `size` the font size of the text, `FS_NORMAL` by default.
#[must_use]
pub const fn set_minimal_text_lines(lines: u8, spacing: u8, size: FontSize) -> NWidgetPart {
    let text_lines = NWidgetPartTextLines {
        lines,
        spacing,
        size,
    };
    part(
        WidgetType::WPT_MINTEXTLINES,
        NWidgetPartUnion { text_lines },
    )
}

/// `SetTextStyle`: widget part function for setting the text style. `size` is `FS_NORMAL` by
/// default.
#[must_use]
pub const fn set_text_style(colour: TextColour, size: FontSize) -> NWidgetPart {
    let text_style = NWidgetPartTextStyle { colour, size };
    part(WidgetType::WPT_TEXTSTYLE, NWidgetPartUnion { text_style })
}

/// `SetAlignment`: widget part function for setting the alignment of text/images.
#[must_use]
pub const fn set_alignment(align: StringAlignment) -> NWidgetPart {
    part(WidgetType::WPT_ALIGNMENT, NWidgetPartUnion { align })
}

/// `SetFill`: widget part function for setting filling, the filling steps from minimal size.
#[must_use]
pub const fn set_fill(fill_x: u16, fill_y: u16) -> NWidgetPart {
    xy(WidgetType::WPT_FILL, fill_x as i32, fill_y as i32)
}

/// `EndContainer`: widget part function for denoting the end of a container (horizontal, vertical,
/// `WWT_FRAME`, `WWT_INSET`, or `WWT_PANEL`).
#[must_use]
pub const fn end_container() -> NWidgetPart {
    xy(WidgetType::WPT_ENDCONTAINER, 0, 0)
}

/// `SetStringTip`: widget part function for setting the string and tooltip.
#[must_use]
pub const fn set_string_tip(string: StringID, tip: StringID) -> NWidgetPart {
    let data = WidgetData {
        string,
        ..WidgetData::NONE
    };
    data_tip(data, tip)
}

/// `SetSpriteTip`: widget part function for setting the sprite and tooltip.
#[must_use]
pub const fn set_sprite_tip(sprite: SpriteID, tip: StringID) -> NWidgetPart {
    let data = WidgetData {
        sprite,
        ..WidgetData::NONE
    };
    data_tip(data, tip)
}

/// `SetSpriteStringTip`: widget part function for setting the sprite, string and tooltip.
#[must_use]
pub const fn set_sprite_string_tip(
    sprite: SpriteID,
    string: StringID,
    tip: StringID,
) -> NWidgetPart {
    let data = WidgetData {
        string,
        sprite,
        ..WidgetData::NONE
    };
    data_tip(data, tip)
}

/// `SetArrowWidgetTypeTip`: widget part function for setting the arrow widget type and tooltip.
#[must_use]
pub const fn set_arrow_widget_type_tip(
    widget_type: ArrowWidgetValues,
    tip: StringID,
) -> NWidgetPart {
    let data = WidgetData {
        arrow_widget_type: widget_type,
        ..WidgetData::NONE
    };
    data_tip(data, tip)
}

/// `SetResizeWidgetTypeTip`: widget part function for setting the resize widget type and tooltip.
#[must_use]
pub const fn set_resize_widget_type_tip(
    widget_type: ResizeWidgetValues,
    tip: StringID,
) -> NWidgetPart {
    let data = WidgetData {
        resize_widget_type: widget_type,
        ..WidgetData::NONE
    };
    data_tip(data, tip)
}

/// `SetAlternateColourTip`: widget part function for setting the alternate colour and tooltip.
#[must_use]
pub const fn set_alternate_colour_tip(colour: Colours, tip: StringID) -> NWidgetPart {
    let data = WidgetData {
        alternate_colour: colour,
        ..WidgetData::NONE
    };
    data_tip(data, tip)
}

/// `SetMatrixDataTip`: widget part function for setting the data and tooltip of `WWT_MATRIX`
/// widgets. 0 columns or rows means to draw as many as the resize step size gives.
#[must_use]
pub const fn set_matrix_data_tip(cols: u32, rows: u32, tip: StringID) -> NWidgetPart {
    let data = WidgetData {
        matrix: Dimension {
            width: cols,
            height: rows,
        },
        ..WidgetData::NONE
    };
    data_tip(data, tip)
}

/// `SetToolTip`: widget part function for setting tooltip and clearing the widget data.
#[must_use]
pub const fn set_tool_tip(tip: StringID) -> NWidgetPart {
    data_tip(WidgetData::NONE, tip)
}

/// `SetPadding(top, right, bottom, left)`: widget part function for setting additional space around
/// a widget. Parameters start above the widget, and are specified in clock-wise direction.
#[must_use]
pub const fn set_padding(top: u8, right: u8, bottom: u8, left: u8) -> NWidgetPart {
    set_padding_rect(RectPadding {
        left,
        top,
        right,
        bottom,
    })
}

/// `SetPadding(horizontal, vertical)`: the padding on either side of the widget, and that above and
/// below it.
#[must_use]
pub const fn set_padding_sides(horizontal: u8, vertical: u8) -> NWidgetPart {
    set_padding(vertical, horizontal, vertical, horizontal)
}

/// `SetPadding(const RectPadding &)`: the padding around the widget, such as one of
/// `WidgetDimensions::UNSCALED`.
#[must_use]
pub const fn set_padding_rect(padding: RectPadding) -> NWidgetPart {
    part(WidgetType::WPT_PADDING, NWidgetPartUnion { padding })
}

/// `SetPadding(padding)`: the padding to use for all directions.
#[must_use]
pub const fn set_padding_all(padding: u8) -> NWidgetPart {
    set_padding(padding, padding, padding, padding)
}

/// `SetPIP`: widget part function for setting a pre/inter/post spaces.
#[must_use]
pub const fn set_pip(pre: u8, inter: u8, post: u8) -> NWidgetPart {
    let pip = NWidgetPartPIP { pre, inter, post };
    part(WidgetType::WPT_PIPSPACE, NWidgetPartUnion { pip })
}

/// `SetPIPRatio`: widget part function for setting a pre/inter/post ratio.
#[must_use]
pub const fn set_pip_ratio(ratio_pre: u8, ratio_inter: u8, ratio_post: u8) -> NWidgetPart {
    let pip = NWidgetPartPIP {
        pre: ratio_pre,
        inter: ratio_inter,
        post: ratio_post,
    };
    part(WidgetType::WPT_PIPRATIO, NWidgetPartUnion { pip })
}

/// `SetScrollbar`: attach a scrollbar to a widget.
///
/// The scrollbar is controlled when using the mousewheel on the widget. Multiple widgets can refer
/// to the same scrollbar to make the mousewheel work in all of them.
#[must_use]
pub const fn set_scrollbar(index: WidgetID) -> NWidgetPart {
    nwidget_id(WidgetType::WPT_SCROLLBAR, Colours::INVALID_COLOUR, index)
}

/// `SetAspect`: widget part function for setting the aspect ratio, or 0 for none. `flags` are the
/// dimensions which should be resized, `AspectFlag::ResizeX` by default.
#[must_use]
pub const fn set_aspect(ratio: f32, flags: AspectFlags) -> NWidgetPart {
    let aspect = NWidgetPartAspect { ratio, flags };
    part(WidgetType::WPT_ASPECT, NWidgetPartUnion { aspect })
}

/// `NWidget(tp, col)`: widget part function for starting a new 'real' widget without an ID. With
/// `WWT_PANEL`, `WWT_FRAME`, `WWT_INSET`, a new container is started.
#[must_use]
pub const fn nwidget(tp: WidgetType, col: Colours) -> NWidgetPart {
    nwidget_id(tp, col, INVALID_WIDGET)
}

/// `NWidget(tp, col, idx)`: as [`nwidget`], with the index of the widget. Child widgets must have a
/// index bigger than the parent index.
#[must_use]
pub const fn nwidget_id(tp: WidgetType, col: Colours, idx: WidgetID) -> NWidgetPart {
    let widget = NWidgetPartWidget {
        colour: col,
        index: idx,
    };
    part(tp, NWidgetPartUnion { widget })
}

/// `NWidget(tp)`: widget part function for starting a new horizontal container, vertical container,
/// or spacer widget.
#[must_use]
pub const fn ncontainer(tp: WidgetType) -> NWidgetPart {
    ncontainer_flags(tp, NWidContainerFlags::EMPTY)
}

/// `NWidget(tp, cont_flags)`: as [`ncontainer`], with flags for the containers (`NWID_HORIZONTAL`
/// and `NWID_VERTICAL`).
#[must_use]
pub const fn ncontainer_flags(tp: WidgetType, cont_flags: NWidContainerFlags) -> NWidgetPart {
    ncontainer_id(tp, cont_flags, INVALID_WIDGET)
}

/// `NWidget(tp, cont_flags, idx)`: as [`ncontainer_flags`], with the index of the container.
#[must_use]
pub const fn ncontainer_id(
    tp: WidgetType,
    cont_flags: NWidContainerFlags,
    idx: WidgetID,
) -> NWidgetPart {
    let container = NWidgetPartContainer {
        flags: cont_flags,
        index: idx,
    };
    part(tp, NWidgetPartUnion { container })
}

/// `NWidgetFunction`: obtain a nested widget (sub)tree from an external source. The caller of the
/// function owns the widget that it returns.
#[cfg_attr(
    not(test),
    expect(
        dead_code,
        reason = "#1509: the toolbars, the first windows with such a part"
    )
)]
pub(crate) const fn nwidget_function(func_ptr: fn() -> Option<WidgetRef>) -> NWidgetPart {
    let rust_func_ptr = func_ptr;
    part(
        WidgetType::WPT_FUNCTION_RUST,
        NWidgetPartUnion { rust_func_ptr },
    )
}
