/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of the default/simple widgets (`widget.cpp`).
//!
//! Making them, their sizes, positions and hit tests are here, drawing them in `draw.rs`, clicks on
//! scrollbars in `scrollbar.rs`, and the trees that parts describe in `parts.rs`.
//! `part_functions.rs` makes the parts.
//!
//! # Hierarchical widgets
//!
//! Hierarchical widgets, also known as nested widgets, are widgets stored in a tree. At the leafs
//! of the tree are (mostly) the 'real' widgets visible to the user. At higher levels, widgets get
//! organized in container widgets, until all widgets of the window are merged.
//!
//! A leaf widget is a leaf, for widgets visible for the user, or a spacer, for creating (flexible)
//! empty space between widgets. The purpose of a leaf widget is to provide interaction with the
//! user by displaying settings, and/or allowing changing the settings.
//!
//! A container widget is one of
//! - horizontal, for organizing child widgets in a (horizontal) row. The row switches order
//!   depending on the language setting (thus supporting right-to-left languages),
//! - horizontal LTR, for organizing child widgets in a (horizontal) row, always in the same order.
//!   All children below this container will also never swap order.
//! - vertical, for organizing child widgets underneath each other.
//! - matrix, for organizing child widgets in a matrix form.
//! - background, for adding a background behind its child widget.
//! - stacked, for stacking child widgets on top of each other.
//!
//! The purpose of a container widget is to structure its leafs and sub-containers to allow proper
//! resizing.
//!
//! ## Hierarchical widget computations
//!
//! The first 'computation' is the creation of the nested widgets tree. After it,
//! - The leafs have their own minimal size (`min_x`, `min_y`), filling (`fill_x`, `fill_y`), and
//!   resize steps (`resize_x`, `resize_y`).
//! - Containers only know what their children are, `fill_x`, `fill_y`, `resize_x`, and `resize_y`
//!   are not initialized.
//!
//! Computations in the nested widgets take place as follows:
//! 1. A bottom-up sweep by recursively calling [`WidgetRef::setup_smallest_size`] to initialize the
//!    smallest size (`smallest_x`, `smallest_y`) and to propagate filling and resize steps upwards
//!    to the root of the tree.
//! 2. A top-down sweep by recursively calling [`WidgetRef::assign_size_position`] with
//!    [`SizingType::ST_SMALLEST`] to make the smallest sizes consistent over the entire tree, and to
//!    assign the top-left (`pos_x`, `pos_y`) position of each widget in the tree. This step uses
//!    `fill_x` and `fill_y` at each node in the tree to decide how to fill each widget towards
//!    consistent sizes. Also the current size (`current_x` and `current_y`) is set.
//! 3. After initializing the smallest size in the widget tree with [`SizingType::ST_SMALLEST`], the
//!    tree can be resized (the current size modified) by calling
//!    [`WidgetRef::assign_size_position`] at the root with [`SizingType::ST_RESIZE`] and the new
//!    size of the window. For proper functioning, the new size should be the smallest size + a whole
//!    number of resize steps in both directions (ie you can only resize in steps of length
//!    `resize_{x,y}` from `smallest_{x,y}`).
//!
//! After the second step, the current size of the widgets are set to the smallest size.
//!
//! To resize, perform the last step with the new window size. This can be done as often as desired.
//! When the smallest size of at least one widget changes, the whole procedure has to be redone from
//! the start.
//!
//! Sizes are unsigned and positions signed; both wrap, as the original's arithmetic does.
//!
//! A window that is Rust makes a class of its own by `custom.rs`.
//! An operation that a class of a window file may override (`custom`) comes in two functions: the
//! one named after the original dispatches, and the one that starts with `base_` is the body of the
//! widget's own class, which such an override may call.

use crate::error_func::terminate;
use crate::fontcache::get_height;
use crate::game_state::GameState;
use crate::geometry_func::maxdim;
use crate::geometry_type::{Dimension, Point, Rect, RectPadding};
use crate::gfx_func::screen::add_dirty_block;
use crate::gfx_func::sprites::get_sprite_size;
use crate::gfx_func::text::{get_string_bounding_box, get_string_height};
use crate::gfx_type::{Colours, FontSize, SpriteID, StringAlignment, TextColour};
use crate::language::current_text_dir;
use crate::math::is_inside_bs;
use crate::services_assert::{native_assert, not_reached};
use crate::settings_type::settings_client;
use crate::sprites::{
    SPR_ARROW_DOWN, SPR_ARROW_LEFT, SPR_ARROW_RIGHT, SPR_CLOSEBOX, SPR_IMG_DELETE_LEFT,
    SPR_IMG_DELETE_RIGHT, SPR_PIN_DOWN, SPR_PIN_UP, SPR_WINDOW_DEBUG, SPR_WINDOW_DEFSIZE,
    SPR_WINDOW_RESIZE_LEFT, SPR_WINDOW_RESIZE_RIGHT, SPR_WINDOW_SHADE, SPR_WINDOW_UNSHADE,
};
use crate::strings_func::get_string;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_NULL, STR_TOOLTIP_CLOSE_WINDOW, STR_TOOLTIP_DEBUG, STR_TOOLTIP_DEFSIZE,
    STR_TOOLTIP_HSCROLL_BAR_SCROLLS_LIST, STR_TOOLTIP_RESIZE, STR_TOOLTIP_SHADE,
    STR_TOOLTIP_STICKY, STR_TOOLTIP_VSCROLL_BAR_SCROLLS_LIST, STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS,
};
use crate::viewport::{ViewportFocus, initialize_window_viewport};
use crate::widget_type::{
    AspectFlag, CustomWidget, LeafDimensions, NWidContainerFlag, NWidContainerFlags, NWidgetClass,
    ResizeWidgetValues, SizingType, WidgetData, WidgetLookup, WidgetRecord, WidgetRef, WidgetType,
};
use crate::window_gui::{
    WidgetDimensions, WidgetSize, WindowRef, scale_gui_trad_padding, toolbar_image_size,
    widget_dimensions,
};
use crate::window_type::{INVALID_WIDGET, WidgetID};
use crate::zoom_func::{scale_by_zoom, scale_gui_trad};
use crate::zoom_type::ZoomLevel;
use openttd_core::strings_type::TextDirection;

mod containers;
pub mod custom;
pub(crate) mod draw;
mod exports;
pub mod part_functions;
mod parts;
pub use parts::{
    CompanyButtonRows, is_container_widget_type, make_company_button_rows, make_nwidget_tree,
    make_nwidgets,
};
mod scrollbar;
#[cfg(test)]
mod tests;

pub(crate) use parts::make_window_nwidget_tree;
pub(crate) use scrollbar::get_horizontal_dimension;
pub(crate) use scrollbar::scrollbar_click_handler;
pub use scrollbar::{get_vertical_dimension, setting_button_size};

/// `GetScaledSpriteSize`: scale sprite size for GUI. Offset is ignored.
#[expect(
    clippy::cast_sign_loss,
    reason = "GetScaledSpriteSize scales the sides as int and casts them to uint (widget.cpp)"
)]
#[must_use]
pub fn get_scaled_sprite_size(sprid: SpriteID) -> Dimension {
    let (d, offset) = get_sprite_size(sprid, ZoomLevel::Normal);
    let scale = |size: u32, offset: i32| {
        scale_gui_trad(size.wrapping_sub(offset as u32).cast_signed()) as u32
    };
    Dimension {
        width: scale(d.width, offset.x),
        height: scale(d.height, offset.y),
    }
}

/// `GetSquareScaledSpriteSize`: scale sprite size for GUI, as a square. Offset is ignored.
#[must_use]
pub fn get_square_scaled_sprite_size(sprid: SpriteID) -> Dimension {
    let d = get_scaled_sprite_size(sprid);
    let x = d.width.max(d.height);
    Dimension {
        width: x,
        height: x,
    }
}

/// The larger size of two sprites.
fn larger_sprite_size(first: SpriteID, second: SpriteID) -> Dimension {
    maxdim(
        get_scaled_sprite_size(first),
        get_scaled_sprite_size(second),
    )
}

/// The horizontal and vertical sums of a padding.
fn padding_size(padding: RectPadding) -> Dimension {
    Dimension {
        width: padding.horizontal(),
        height: padding.vertical(),
    }
}

/// A size with the padding around it.
fn padded(size: Dimension, padding: Dimension) -> Dimension {
    Dimension {
        width: size.width.wrapping_add(padding.width),
        height: size.height.wrapping_add(padding.height),
    }
}

/// `GetStringForWidget`: the text of a widget, or its `secondary` one, which follows it.
fn get_string_for_widget(w: WindowRef, nwid: WidgetRef, secondary: bool) -> Vec<u8> {
    let stringid = nwid.widget_data().string;
    let shown = StringID::from_base(stringid.base().wrapping_add(secondary.into()));
    if nwid.index() < 0 {
        if stringid == STR_NULL {
            return Vec::new();
        }
        return get_string(shown, []);
    }

    w.get_widget_string(nwid.index(), shown)
}

/// The size of the text of a widget, in the widget's font size.
fn get_text_size(w: WindowRef, nwid: WidgetRef) -> Dimension {
    get_string_bounding_box(&get_string_for_widget(w, nwid, false), nwid.text_size())
}

/// `ComputeMaxSize`: return the biggest possible size of a nested widget, assuming that `base`, its
/// size, may only be incremented by `step` size steps within `max_space`.
#[must_use]
pub const fn compute_max_size(base: u32, max_space: u32, step: u32) -> u32 {
    if base >= max_space || step == 0 {
        return base;
    }
    if step == 1 {
        return max_space;
    }
    let increment = max_space - base;
    base + (increment - increment % step)
}

/// The sizes that [`WidgetRef::setup_smallest_size`] has cached for the boxes of windows. C++ reads
/// them in place.
#[unsafe(export_name = "_nwidget_leaf_dimensions")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static LEAF_DIMENSIONS: GameState<LeafDimensions> = GameState::new(LeafDimensions::UNKNOWN);

/// The cached sizes.
#[expect(unsafe_code, reason = "copies this module's variable")]
pub(crate) fn leaf_dimensions() -> LeafDimensions {
    // SAFETY: The contract of `widget_type.rs`; the copy takes no reference.
    unsafe { LEAF_DIMENSIONS.get().read() }
}

/// Replace the cached sizes.
#[expect(unsafe_code, reason = "a store to this module's variable")]
pub(crate) fn store_leaf_dimensions(dimensions: LeafDimensions) {
    // SAFETY: The contract of `widget_type.rs`; the store takes no reference.
    unsafe { LEAF_DIMENSIONS.get().write(dimensions) };
}

/// `NWidgetLeaf::InvalidateDimensionCache`: reset the cached dimensions.
fn invalidate_leaf_dimension_cache() {
    store_leaf_dimensions(LeafDimensions::UNKNOWN);
}

/// Reset the cached dimensions of the leaves and of the scrollbars.
pub(crate) fn invalidate_dimension_caches() {
    invalidate_leaf_dimension_cache();
    scrollbar::invalidate_dimension_cache();
}

/// The cached size of a box, which is measured and padded first if its width is still zero.
macro_rules! cached_dimension {
    ($box:ident, $measure:expr, $padding:expr $(,)?) => {{
        let mut dimensions = leaf_dimensions();
        if dimensions.$box.width == 0 {
            dimensions.$box = padded($measure, $padding);
            store_leaf_dimensions(dimensions);
        }
        dimensions.$box
    }};
}

/// The size of a box of a window, with the padding around its image, and that padding.
fn box_dimension(tp: WidgetType) -> (Dimension, Dimension) {
    let scaled = widget_dimensions();
    let padding = padding_size(match tp {
        WidgetType::WWT_SHADEBOX => scaled.shadebox,
        WidgetType::WWT_DEBUGBOX => scaled.debugbox,
        WidgetType::WWT_STICKYBOX => scaled.stickybox,
        WidgetType::WWT_DEFSIZEBOX => scaled.defsizebox,
        WidgetType::WWT_RESIZEBOX => scaled.resizebox,
        _ => scaled.closebox,
    });
    let size = match tp {
        WidgetType::WWT_SHADEBOX => cached_dimension!(
            shadebox,
            larger_sprite_size(SPR_WINDOW_SHADE, SPR_WINDOW_UNSHADE),
            padding
        ),
        WidgetType::WWT_DEBUGBOX => {
            cached_dimension!(debugbox, get_scaled_sprite_size(SPR_WINDOW_DEBUG), padding)
        }
        WidgetType::WWT_STICKYBOX => cached_dimension!(
            stickybox,
            larger_sprite_size(SPR_PIN_UP, SPR_PIN_DOWN),
            padding
        ),
        WidgetType::WWT_DEFSIZEBOX => cached_dimension!(
            defsizebox,
            get_scaled_sprite_size(SPR_WINDOW_DEFSIZE),
            padding
        ),
        WidgetType::WWT_RESIZEBOX => cached_dimension!(
            resizebox,
            larger_sprite_size(SPR_WINDOW_RESIZE_LEFT, SPR_WINDOW_RESIZE_RIGHT),
            padding
        ),
        _ => cached_dimension!(closebox, get_scaled_sprite_size(SPR_CLOSEBOX), padding),
    };
    (size, padding)
}

/// The size of the drop-down part of a button, with its padding.
fn dropdown_dimension() -> Dimension {
    cached_dimension!(
        dropdown,
        get_scaled_sprite_size(SPR_ARROW_DOWN),
        padding_size(widget_dimensions().vscrollbar)
    )
}

/// Making widgets.
impl WidgetRecord {
    /// `NWidgetPIPContainer` of a class and its type.
    const fn pip_container(
        widget_class: NWidgetClass,
        tp: WidgetType,
        flags: NWidContainerFlags,
        index: WidgetID,
    ) -> Self {
        let mut nwid = Self::new(widget_class, tp, index);
        nwid.pip.flags = flags;
        nwid
    }

    /// `NWidgetMatrix`.
    const fn matrix(colour: Colours, index: WidgetID) -> Self {
        let mut nwid = Self::pip_container(
            NWidgetClass::Matrix,
            WidgetType::NWID_MATRIX,
            NWidContainerFlags::from_element(NWidContainerFlag::EqualSize),
            index,
        );
        nwid.colour = colour;
        nwid
    }

    /// `NWidgetStacked`.
    const fn stacked(index: WidgetID) -> Self {
        Self::new(NWidgetClass::Stacked, WidgetType::NWID_SELECTION, index)
    }

    /// `NWidgetSpacer`: generic spacer widget of a horizontal and vertical size.
    #[expect(
        clippy::cast_sign_loss,
        reason = "NWidgetSpacer passes its int sizes to SetMinimalSize(uint, uint) (widget.cpp)"
    )]
    const fn spacer(width: i32, height: i32) -> Self {
        let mut nwid = Self::new(
            NWidgetClass::Spacer,
            WidgetType::NWID_SPACER,
            INVALID_WIDGET,
        );
        nwid.uz_min_x = width as u32;
        nwid.uz_min_y = height as u32;
        nwid
    }

    /// `NWidgetCore`: initialization of a 'real' widget, with a horizontal and a vertical filling
    /// of one step.
    fn core(
        widget_class: NWidgetClass,
        tp: WidgetType,
        colour: Colours,
        index: WidgetID,
        widget_data: WidgetData,
        tool_tip: StringID,
    ) -> Self {
        let mut nwid = Self::new(widget_class, tp, index);
        nwid.fill_x = 1;
        nwid.fill_y = 1;
        nwid.colour = colour;
        nwid.widget_data = widget_data;
        nwid.tool_tip = tool_tip;
        nwid.text_colour = if tp == WidgetType::WWT_CAPTION {
            TextColour::TC_WHITE
        } else {
            TextColour::TC_BLACK
        };
        nwid
    }

    /// `NWidgetBackground`: a parent nested widget without a child. A vertical container will be
    /// inserted while adding the first child widget.
    fn background(tp: WidgetType, colour: Colours, index: WidgetID) -> Self {
        native_assert!(
            tp == WidgetType::WWT_PANEL
                || tp == WidgetType::WWT_INSET
                || tp == WidgetType::WWT_FRAME
        );
        let class = NWidgetClass::Background;
        let mut nwid = Self::core(class, tp, colour, index, WidgetData::NONE, STR_NULL);
        nwid.align = StringAlignment::SA_TOP.with(StringAlignment::SA_LEFT);
        nwid
    }

    /// `NWidgetViewport`.
    fn viewport(index: WidgetID) -> Self {
        Self::core(
            NWidgetClass::Viewport,
            WidgetType::NWID_VIEWPORT,
            Colours::INVALID_COLOUR,
            index,
            WidgetData::NONE,
            STR_NULL,
        )
    }

    /// `NWidgetScrollbar`: scrollbar widget, horizontal or vertical by its type.
    fn scrollbar(tp: WidgetType, colour: Colours, index: WidgetID) -> Self {
        native_assert!(tp == WidgetType::NWID_HSCROLLBAR || tp == WidgetType::NWID_VSCROLLBAR);
        let class = NWidgetClass::Scrollbar;
        let mut nwid = Self::core(class, tp, colour, index, WidgetData::NONE, STR_NULL);
        nwid.scrollbar.is_vertical = tp != WidgetType::NWID_HSCROLLBAR;

        match tp {
            WidgetType::NWID_HSCROLLBAR => {
                nwid.set_steps((1, 0), (1, 0));
                nwid.tool_tip = STR_TOOLTIP_HSCROLL_BAR_SCROLLS_LIST;
            }
            WidgetType::NWID_VSCROLLBAR => {
                nwid.set_steps((0, 1), (0, 1));
                nwid.tool_tip = STR_TOOLTIP_VSCROLL_BAR_SCROLLS_LIST;
            }
            _ => not_reached(),
        }
        nwid
    }

    /// `SetFill` and `SetResize`, each with its horizontal and its vertical step.
    const fn set_steps(&mut self, fill: (u32, u32), resize: (u32, u32)) {
        (self.fill_x, self.fill_y) = fill;
        (self.resize_x, self.resize_y) = resize;
    }

    /// `SetMinimalSize`.
    fn set_minimal_size(&mut self, min_x: u32, min_y: u32) {
        self.uz_min_x = self.uz_min_x.max(min_x);
        self.uz_min_y = self.uz_min_y.max(min_y);
    }

    /// A box of the title bar: its unscaled width and its tooltip. Its aspect ratio is that of its
    /// minimal size, which is not scaled yet: zero by zero, and so not a number.
    fn title_bar_box(&mut self, width: u32, tool_tip: StringID) {
        self.set_steps((0, 0), (0, 0));
        self.set_minimal_size(width, WidgetDimensions::WD_CAPTION_HEIGHT);
        self.tool_tip = tool_tip;
        self.aspect_ratio = f32::NAN;
    }

    /// `NWidgetLeaf`: nested leaf widget. A colour where the type has none ends the game: nothing
    /// catches the exception that the original throws.
    pub(crate) fn leaf(
        tp: WidgetType,
        colour: Colours,
        index: WidgetID,
        data: WidgetData,
        tip: StringID,
    ) -> Self {
        if colour != Colours::INVALID_COLOUR {
            match tp {
                WidgetType::WWT_EMPTY => terminate("WWT_EMPTY should not have a colour"),
                WidgetType::WWT_TEXT => terminate("WWT_TEXT should not have a colour"),
                WidgetType::WWT_LABEL => terminate("WWT_LABEL should not have a colour"),
                _ => {}
            }
        }
        native_assert!(
            index >= 0
                || tp == WidgetType::WWT_LABEL
                || tp == WidgetType::WWT_TEXT
                || tp == WidgetType::WWT_CAPTION
                || tp == WidgetType::WWT_RESIZEBOX
                || tp == WidgetType::WWT_SHADEBOX
                || tp == WidgetType::WWT_DEFSIZEBOX
                || tp == WidgetType::WWT_DEBUGBOX
                || tp == WidgetType::WWT_STICKYBOX
                || tp == WidgetType::WWT_CLOSEBOX
        );
        let mut nwid = Self::core(NWidgetClass::Leaf, tp, colour, index, data, tip);

        match tp {
            WidgetType::WWT_EMPTY => {}

            WidgetType::WWT_TEXT => {
                nwid.set_steps((0, 0), (0, 0));
                nwid.align = StringAlignment::SA_LEFT.with(StringAlignment::SA_VERT_CENTER);
            }

            WidgetType::WWT_LABEL
            | WidgetType::WWT_PUSHBTN
            | WidgetType::WWT_IMGBTN
            | WidgetType::WWT_PUSHIMGBTN
            | WidgetType::WWT_IMGBTN_2
            | WidgetType::WWT_TEXTBTN
            | WidgetType::WWT_PUSHTXTBTN
            | WidgetType::WWT_TEXTBTN_2
            | WidgetType::WWT_IMGTEXTBTN
            | WidgetType::WWT_PUSHIMGTEXTBTN
            | WidgetType::WWT_BOOLBTN
            | WidgetType::WWT_MATRIX
            | WidgetType::NWID_BUTTON_DROPDOWN
            | WidgetType::NWID_PUSHBUTTON_DROPDOWN
            | WidgetType::WWT_EDITBOX => nwid.set_steps((0, 0), (0, 0)),

            WidgetType::WWT_ARROWBTN | WidgetType::WWT_PUSHARROWBTN => {
                nwid.set_steps((0, 0), (0, 0));
                nwid.aspect_ratio = WidgetDimensions::ASPECT_LEFT_RIGHT_BUTTON;
            }

            WidgetType::WWT_CAPTION => {
                nwid.set_steps((1, 0), (1, 0));
                nwid.set_minimal_size(0, WidgetDimensions::WD_CAPTION_HEIGHT);
                nwid.uz_text_lines = 1;
                let captiontext = WidgetDimensions::UNSCALED.captiontext;
                nwid.uz_text_spacing = captiontext.top + captiontext.bottom;
                nwid.uz_text_size = FontSize::FS_NORMAL;
                nwid.tool_tip = STR_TOOLTIP_WINDOW_TITLE_DRAG_THIS;
            }

            WidgetType::WWT_STICKYBOX => {
                nwid.title_bar_box(WidgetDimensions::WD_STICKYBOX_WIDTH, STR_TOOLTIP_STICKY);
            }

            WidgetType::WWT_SHADEBOX => {
                nwid.title_bar_box(WidgetDimensions::WD_SHADEBOX_WIDTH, STR_TOOLTIP_SHADE);
            }

            WidgetType::WWT_DEBUGBOX => {
                nwid.title_bar_box(WidgetDimensions::WD_DEBUGBOX_WIDTH, STR_TOOLTIP_DEBUG);
            }

            WidgetType::WWT_DEFSIZEBOX => {
                nwid.title_bar_box(WidgetDimensions::WD_DEFSIZEBOX_WIDTH, STR_TOOLTIP_DEFSIZE);
            }

            WidgetType::WWT_RESIZEBOX => {
                nwid.set_steps((0, 0), (0, 0));
                nwid.set_minimal_size(WidgetDimensions::WD_RESIZEBOX_WIDTH, 12);
                nwid.widget_data.resize_widget_type = ResizeWidgetValues::RWV_SHOW_BEVEL;
                nwid.tool_tip = STR_TOOLTIP_RESIZE;
            }

            WidgetType::WWT_CLOSEBOX => {
                nwid.title_bar_box(
                    WidgetDimensions::WD_CLOSEBOX_WIDTH,
                    STR_TOOLTIP_CLOSE_WINDOW,
                );
            }

            WidgetType::WWT_DROPDOWN => {
                nwid.set_steps((0, 0), (0, 0));
                nwid.set_minimal_size(0, WidgetDimensions::WD_DROPDOWN_HEIGHT);
                nwid.align = StringAlignment::SA_TOP.with(StringAlignment::SA_LEFT);
            }

            _ => not_reached(),
        }
        nwid
    }
}

/// `std::make_unique<NWidgetLeaf>(tp, colour, index, data, tip)`: a leaf, which the caller owns.
#[must_use]
pub fn make_leaf(
    tp: WidgetType,
    colour: Colours,
    index: WidgetID,
    data: WidgetData,
    tip: StringID,
) -> WidgetRef {
    WidgetRef::make(WidgetRecord::leaf(tp, colour, index, data, tip))
}

/// `std::make_unique<NWidgetBackground>(tp, colour, index)`: a background without a child, which the
/// caller owns.
#[must_use]
pub fn make_background(tp: WidgetType, colour: Colours, index: WidgetID) -> WidgetRef {
    WidgetRef::make(WidgetRecord::background(tp, colour, index))
}

/// `std::make_unique<NWidgetVertical>(flags)`: a vertical container without children, which the
/// caller owns.
#[must_use]
pub fn make_vertical(flags: NWidContainerFlags) -> WidgetRef {
    WidgetRef::make(WidgetRecord::pip_container(
        NWidgetClass::Vertical,
        WidgetType::NWID_VERTICAL,
        flags,
        INVALID_WIDGET,
    ))
}

/// `std::make_unique<NWidgetHorizontal>(flags)`: a horizontal container without children, which the
/// caller owns.
#[must_use]
pub fn make_horizontal(flags: NWidContainerFlags) -> WidgetRef {
    WidgetRef::make(WidgetRecord::pip_container(
        NWidgetClass::Horizontal,
        WidgetType::NWID_HORIZONTAL,
        flags,
        INVALID_WIDGET,
    ))
}

/// `std::make_unique<NWidgetSpacer>(width, height)`: a spacer, which the caller owns.
#[must_use]
pub fn make_spacer(width: i32, height: i32) -> WidgetRef {
    WidgetRef::make(WidgetRecord::spacer(width, height))
}

/// Owning widgets.
impl WidgetRef {
    /// A new widget, which the caller owns.
    pub(crate) fn make(record: WidgetRecord) -> Self {
        Self::from_ptr(Box::into_raw(Box::new(record))).expect("a box is not null")
    }

    /// Free the widget and all widgets below it. Nothing uses them afterwards.
    #[expect(unsafe_code, reason = "frees the widget its owner gives up")]
    pub fn delete(self) {
        if let Some(custom) = self.custom_table() {
            // The C++ destructor clears the record.
            (custom.destroy)(self.as_ptr());
            return;
        }
        self.delete_children();
        // SAFETY: Every widget without a table of its own lives in a box: that of `make`, or that
        // of `NWidgetBase::operator new`. Its owner gives it up.
        drop(unsafe { Box::from_raw(self.as_ptr()) });
    }

    /// `NWidgetContainer::Clear`: clears the container, deleting all widgets that were contained.
    /// `parent_window` is the window that contains the container.
    pub fn clear(self, parent_window: WindowRef) {
        self.unfocus_widgets(parent_window);
        self.delete_children();
    }

    /// `NWidgetContainer::Clear` without its focus.
    fn delete_children(self) {
        for &child in &self.take_children() {
            if let Some(child) = Self::from_ptr(child) {
                child.delete();
            }
        }
    }

    /// `NWidgetContainer::UnfocusWidgets`: unfocuses the focused widget of the window, if the
    /// focused widget is contained inside the container.
    fn unfocus_widgets(self, parent_window: WindowRef) {
        if parent_window.nested_focus().is_none() {
            return;
        }
        for widget in self.children() {
            if parent_window.nested_focus() == Some(widget) {
                parent_window.unfocus_focused_widget();
            }
        }
    }

    /// `NWidgetViewport::InitializeViewport`: initialize the viewport of the window `w`, which
    /// shows `focus` at the zoom level `zoom`.
    pub fn initialize_viewport(self, w: WindowRef, focus: ViewportFocus, zoom: ZoomLevel) {
        let place = Rect {
            left: self.pos_x(),
            top: self.pos_y(),
            right: self.pos_x().wrapping_add_unsigned(self.current_x()),
            bottom: self.pos_y().wrapping_add_unsigned(self.current_y()),
        };
        initialize_window_viewport(w, place, focus, zoom);
    }

    /// `NWidgetViewport::UpdateViewportCoordinates`: update the position and size of the viewport
    /// (after eg a resize) of the window owning it.
    pub fn update_viewport_coordinates(self, w: WindowRef) {
        let Some(vp) = w.viewport() else { return };

        vp.set_left(w.left().wrapping_add(self.pos_x()));
        vp.set_top(w.top().wrapping_add(self.pos_y()));
        vp.set_width(self.current_x().cast_signed());
        vp.set_height(self.current_y().cast_signed());

        vp.set_virtual_width(scale_by_zoom(vp.width(), vp.zoom()));
        vp.set_virtual_height(scale_by_zoom(vp.height(), vp.zoom()));
    }

    /// The methods of a class of a window file.
    #[expect(unsafe_code, reason = "borrows a table of the process")]
    fn custom_table(self) -> Option<&'static CustomWidget> {
        // SAFETY: `NWidgetCustom` or `make_custom_widget` stored the address of a static table; any other
        // widget has null.
        unsafe { self.custom().as_ref() }
    }
}

/// The operations of every widget.
impl WidgetRef {
    /// `SetPadding`: set additional space (padding) around the widget, unscaled.
    pub fn set_unscaled_padding(self, padding: RectPadding) {
        self.set_uz_padding(padding);
        self.adjust_padding_for_zoom();
    }

    /// `SetFill`: set the filling of the widget from initial size.
    pub fn set_fill(self, fill_x: u32, fill_y: u32) {
        self.set_fill_x(fill_x);
        self.set_fill_y(fill_y);
    }

    /// `SetMinimalTextLines`: set minimal text lines for the widget, each of a font size, with
    /// extra spacing (eg `WidgetDimensions::framerect`) of the widget.
    pub fn set_minimal_text_lines(self, min_lines: u8, spacing: u8, size: FontSize) {
        self.set_uz_text_lines(min_lines);
        self.set_uz_text_spacing(spacing);
        self.set_uz_text_size(size);
    }

    /// `SetMinimalSize`: set minimal size of the widget.
    pub fn set_minimal_size(self, min_x: u32, min_y: u32) {
        self.set_uz_min_x(self.uz_min_x().max(min_x));
        self.set_uz_min_y(self.uz_min_y().max(min_y));
    }

    /// `SetToolbarMinimalSize`: set minimal size of the widget in toolbar-icon-relative width.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "SetToolbarMinimalSize takes the int of the part as uint8_t (widget_type.h)"
    )]
    pub fn set_toolbar_minimal_size(self, toolbar_size: i32) {
        self.set_toolbar_size(toolbar_size as u8);
    }

    /// Whether a point lies in the widget.
    #[expect(
        clippy::cast_sign_loss,
        reason = "IsInsideBS takes the int coordinates as size_t (core/math_func.hpp)"
    )]
    #[must_use]
    pub fn contains(self, x: i32, y: i32) -> bool {
        is_inside_bs(x as usize, self.pos_x() as usize, self.current_x() as usize)
            && is_inside_bs(y as usize, self.pos_y() as usize, self.current_y() as usize)
    }

    /// `ApplyAspectRatio`: enlarge the smallest size to the desired aspect ratio.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_precision_loss,
        clippy::cast_sign_loss,
        reason = "NWidgetBase::ApplyAspectRatio computes in float and casts to uint (widget.cpp)"
    )]
    pub fn apply_aspect_ratio(self) {
        let ratio = self.aspect_ratio();
        if ratio == 0.0 {
            return;
        }
        let (smallest_x, smallest_y) = (self.smallest_x(), self.smallest_y());
        if smallest_x == 0 || smallest_y == 0 {
            return;
        }

        // A ratio that is not a number gives a side of zero, which changes nothing.
        let mut x = smallest_x;
        let mut y = smallest_y;
        if self.aspect_flags().test(AspectFlag::ResizeX) {
            x = smallest_x.max((smallest_y as f32 * ratio.abs()) as u32);
        }
        if self.aspect_flags().test(AspectFlag::ResizeY) {
            y = smallest_y.max((smallest_x as f32 / ratio.abs()) as u32);
        }

        self.set_smallest_x(x);
        self.set_smallest_y(y);
    }

    /// `AdjustPaddingForZoom`: scale the unscaled sizes of the widget and of all widgets below it.
    pub(crate) fn adjust_padding_for_zoom(self) {
        match self.widget_class() {
            NWidgetClass::Horizontal
            | NWidgetClass::HorizontalLTR
            | NWidgetClass::Vertical
            | NWidgetClass::Matrix => {
                self.scale_pip();
                self.adjust_children_for_zoom();
            }
            NWidgetClass::Container | NWidgetClass::Stacked | NWidgetClass::Layer => {
                self.adjust_children_for_zoom();
            }
            NWidgetClass::Background => {
                self.adjust_children_for_zoom();
                self.adjust_minimal_size_for_zoom();
            }
            NWidgetClass::Spacer
            | NWidgetClass::Viewport
            | NWidgetClass::Scrollbar
            | NWidgetClass::Leaf => self.adjust_minimal_size_for_zoom(),
            _ => {}
        }
        self.set_padding(scale_gui_trad_padding(self.uz_padding()));
    }

    /// `AdjustPaddingForZoom` of each child widget.
    fn adjust_children_for_zoom(self) {
        for child_wid in self.children() {
            child_wid.adjust_padding_for_zoom();
        }
    }

    /// The part of `NWidgetResizeBase::AdjustPaddingForZoom` that is not every widget's.
    #[expect(
        clippy::cast_sign_loss,
        reason = "NWidgetResizeBase stores the int results as uint (widget.cpp)"
    )]
    fn adjust_minimal_size_for_zoom(self) {
        if self.absolute() {
            return;
        }
        let min_x = scale_gui_trad(self.uz_min_x().cast_signed()) as u32;
        let text_height = i32::from(self.uz_text_lines())
            .wrapping_mul(get_height(self.uz_text_size()))
            .wrapping_add(scale_gui_trad(self.uz_text_spacing().into()));
        let min_y = scale_gui_trad(self.uz_min_y().cast_signed()).max(text_height) as u32;
        self.set_min_x(min_x);
        self.set_min_y(min_y);
        if self.toolbar_size() > 0 {
            let image = toolbar_image_size();
            let imgbtn = widget_dimensions().imgbtn;
            let width = u32::from(self.toolbar_size()).wrapping_mul(image.width);
            self.set_min_x(min_x.max(width.wrapping_add(imgbtn.horizontal())));
            self.set_min_y(min_y.max(image.height.wrapping_add(imgbtn.vertical())));
        }
    }

    /// `StoreSizePosition`: store size and position.
    pub fn store_size_position(
        self,
        sizing: SizingType,
        x: i32,
        y: i32,
        given_width: u32,
        given_height: u32,
    ) {
        self.set_pos_x(x);
        self.set_pos_y(y);
        if sizing == SizingType::ST_SMALLEST {
            self.set_smallest_x(given_width);
            self.set_smallest_y(given_height);
        }
        self.set_current_x(given_width);
        self.set_current_y(given_height);
    }

    /// `SetupSmallestSize`: compute smallest size needed by the widget.
    ///
    /// The smallest size of a widget is the smallest size that a widget needs to display itself
    /// properly. In addition, filling and resizing of the widget are computed. The function calls
    /// `UpdateWidgetSize` of the window `w`, which owns the widget, for each leaf widget and
    /// background widget without child with a non-negative index.
    ///
    /// After the computation, the results can be queried by accessing `smallest_x` and
    /// `smallest_y` of the widget.
    pub fn setup_smallest_size(self, w: WindowRef) {
        if let Some(custom) = self.custom_table() {
            (custom.setup_smallest_size)(self.as_ptr(), w.as_ptr());
        } else {
            self.base_setup_smallest_size(w);
        }
    }

    /// `SetupSmallestSize` of the widget's own class.
    pub fn base_setup_smallest_size(self, w: WindowRef) {
        match self.widget_class() {
            NWidgetClass::Stacked => self.stacked_setup_smallest_size(w),
            NWidgetClass::Layer => self.layer_setup_smallest_size(w),
            NWidgetClass::Horizontal | NWidgetClass::HorizontalLTR | NWidgetClass::Vertical => {
                self.row_setup_smallest_size(w);
            }
            NWidgetClass::Matrix => self.matrix_setup_smallest_size(w),
            NWidgetClass::Spacer | NWidgetClass::Viewport => {
                self.set_smallest_x(self.min_x());
                self.set_smallest_y(self.min_y());
                self.apply_aspect_ratio();
            }
            NWidgetClass::Background => self.background_setup_smallest_size(w),
            NWidgetClass::Scrollbar => self.scrollbar_setup_smallest_size(),
            NWidgetClass::Leaf => self.leaf_setup_smallest_size(w),
            // Pure virtual in the original: the class of a window file overrides it.
            _ => not_reached(),
        }
    }

    /// `AssignSizePosition`: assign size and position to the widget.
    ///
    /// `sizing` is the type of resizing to perform, `x` and `y` the offsets of the widget relative
    /// to the left and the top edge of the window, `given_width` and `given_height` the size
    /// allocated to the widget, and `rtl` whether to adapt for right-to-left languages (position
    /// contents of horizontal containers backwards).
    ///
    /// Afterwards, `pos_x` and `pos_y` contain the top-left position of the widget, `smallest_x`
    /// and `smallest_y` contain the smallest size such that all widgets of the window are
    /// consistent, and `current_x` and `current_y` contain the current size.
    pub fn assign_size_position(
        self,
        sizing: SizingType,
        x: i32,
        y: i32,
        given_width: u32,
        given_height: u32,
        rtl: bool,
    ) {
        if let Some(custom) = self.custom_table() {
            let this = self.as_ptr();
            (custom.assign_size_position)(
                this,
                sizing,
                x,
                y,
                given_width,
                given_height,
                rtl.into(),
            );
        } else {
            self.base_assign_size_position(sizing, x, y, given_width, given_height, rtl);
        }
    }

    /// `AssignSizePosition` of the widget's own class.
    fn base_assign_size_position(
        self,
        sizing: SizingType,
        x: i32,
        y: i32,
        given_width: u32,
        given_height: u32,
        rtl: bool,
    ) {
        match self.widget_class() {
            NWidgetClass::Stacked | NWidgetClass::Layer => {
                self.layer_assign_size_position(sizing, x, y, given_width, given_height, rtl);
            }
            NWidgetClass::Horizontal => {
                self.horizontal_assign_size_position(sizing, x, y, given_width, given_height, rtl);
            }
            NWidgetClass::HorizontalLTR => {
                self.horizontal_assign_size_position(
                    sizing,
                    x,
                    y,
                    given_width,
                    given_height,
                    false,
                );
            }
            NWidgetClass::Vertical => {
                self.vertical_assign_size_position(sizing, x, y, given_width, given_height, rtl);
            }
            NWidgetClass::Matrix => {
                self.matrix_assign_size_position(x, y, given_width, given_height);
            }
            NWidgetClass::Background => {
                self.background_assign_size_position(sizing, x, y, given_width, given_height, rtl);
            }
            NWidgetClass::Spacer
            | NWidgetClass::Viewport
            | NWidgetClass::Scrollbar
            | NWidgetClass::Leaf => {
                self.store_size_position(sizing, x, y, given_width, given_height);
            }
            // Pure virtual in the original: the class of a window file overrides it.
            _ => not_reached(),
        }
    }

    /// `FillWidgetLookup`: fill the lookup of the window with this widget and the widgets below it.
    pub fn fill_widget_lookup(self, widget_lookup: *mut WidgetLookup) {
        if let Some(custom) = self.custom_table() {
            (custom.fill_widget_lookup)(self.as_ptr(), widget_lookup);
        } else {
            self.base_fill_widget_lookup(widget_lookup);
        }
    }

    /// `FillWidgetLookup` of the widget's own class.
    fn base_fill_widget_lookup(self, widget_lookup: *mut WidgetLookup) {
        let class = self.widget_class();
        if class == NWidgetClass::Stacked {
            // We need to update widget_lookup later.
            self.set_widget_lookup(widget_lookup);
        }

        self.insert_into(widget_lookup);
        for child_wid in self.children() {
            child_wid.fill_widget_lookup(widget_lookup);
        }

        if class == NWidgetClass::Stacked {
            self.fill_shown_plane(widget_lookup);
        }
    }

    /// `GetWidgetFromPos`: retrieve a widget by its position, relative to the left and the top edge
    /// of the window. Returns the deepest nested widget that covers the given position, or none if
    /// no widget can be found.
    #[must_use]
    pub fn get_widget_from_pos(self, x: i32, y: i32) -> Option<Self> {
        if let Some(custom) = self.custom_table() {
            Self::from_ptr((custom.get_widget_from_pos)(self.as_ptr(), x, y))
        } else {
            self.base_get_widget_from_pos(x, y)
        }
    }

    /// `GetWidgetFromPos` of the widget's own class.
    fn base_get_widget_from_pos(self, x: i32, y: i32) -> Option<Self> {
        match self.widget_class() {
            NWidgetClass::Container
            | NWidgetClass::Layer
            | NWidgetClass::Horizontal
            | NWidgetClass::HorizontalLTR
            | NWidgetClass::Vertical => {
                if !self.contains(x, y) {
                    return None;
                }
                self.children()
                    .find_map(|child_wid| child_wid.get_widget_from_pos(x, y))
            }
            NWidgetClass::Stacked => self.stacked_get_widget_from_pos(x, y),
            NWidgetClass::Matrix => self.matrix_get_widget_from_pos(x, y),
            NWidgetClass::Spacer => None,
            NWidgetClass::Background => {
                if !self.contains(x, y) {
                    return None;
                }
                let child = self.child();
                let nwid = child.and_then(|child| child.get_widget_from_pos(x, y));
                Some(nwid.unwrap_or(self))
            }
            NWidgetClass::Viewport | NWidgetClass::Scrollbar | NWidgetClass::Leaf => {
                self.contains(x, y).then_some(self)
            }
            // Pure virtual in the original: the class of a window file overrides it.
            _ => not_reached(),
        }
    }

    /// `GetWidgetOfType`: retrieve a widget by its type. Returns the first widget of the specified
    /// type, or none if no widget can be found. No class of a window file overrides it.
    pub(crate) fn get_widget_of_type(self, tp: WidgetType) -> Option<Self> {
        let this = (self.r#type() == tp).then_some(self);
        let below = || {
            self.children()
                .find_map(|child_wid| child_wid.get_widget_of_type(tp))
        };
        if self.widget_class() == NWidgetClass::Background {
            // A background comes after the widgets on it.
            below().or(this)
        } else {
            this.or_else(below)
        }
    }

    /// `SetDirty`: mark the widget as 'dirty' (in need of repaint) in the window owning it.
    pub fn set_dirty(self, w: WindowRef) {
        if self.widget_class() == NWidgetClass::Spacer {
            // Spacer widget never need repainting.
            return;
        }
        let abs_left = w.left().wrapping_add(self.pos_x());
        let abs_top = w.top().wrapping_add(self.pos_y());
        add_dirty_block(
            abs_left,
            abs_top,
            abs_left.wrapping_add_unsigned(self.current_x()),
            abs_top.wrapping_add_unsigned(self.current_y()),
        );
    }

    /// Store the sizes and steps that a widget has settled on, and apply its aspect ratio.
    fn store_smallest_size(self, size: &WidgetSize) {
        self.set_smallest_x(size.size.width);
        self.set_smallest_y(size.size.height);
        self.set_fill_x(size.fill.width);
        self.set_fill_y(size.fill.height);
        self.set_resize_x(size.resize.width);
        self.set_resize_y(size.resize.height);
        self.apply_aspect_ratio();
    }

    /// The minimal size and the steps of a leaf or of a background without a child.
    fn own_size(self) -> WidgetSize {
        WidgetSize {
            size: Dimension {
                width: self.min_x(),
                height: self.min_y(),
            },
            padding: Dimension::default(),
            fill: Dimension {
                width: self.fill_x(),
                height: self.fill_y(),
            },
            resize: Dimension {
                width: self.resize_x(),
                height: self.resize_y(),
            },
        }
    }

    /// `UpdateMultilineWidgetSize`: try to set optimum widget size for a multiline text widget.
    /// `str` is the contents that will fill the widget, and `max_lines` the maximum number of
    /// lines. The window will need to be reinited if the size is changed.
    /// Returns true iff the widget minimum size has changed.
    #[expect(
        clippy::cast_sign_loss,
        reason = "UpdateMultilineWidgetSize multiplies a uint by its int and passes an int as uint (widget.cpp)"
    )]
    #[must_use]
    pub fn update_multiline_widget_size(self, str: &[u8], max_lines: i32) -> bool {
        let y = get_string_height(str, self.current_x().cast_signed(), FontSize::FS_NORMAL);
        if y > max_lines.wrapping_mul(get_height(FontSize::FS_NORMAL)) {
            // Text at the current width is too tall, so try to guess a better width.
            let d = get_string_bounding_box(str, FontSize::FS_NORMAL);
            return self.update_size(d.width / 2, d.height.wrapping_mul(max_lines as u32));
        }
        self.update_vertical_size(y as u32)
    }

    /// `UpdateSize`: set absolute (post-scaling) minimal size of the widget. The window will need
    /// to be reinited if the size is changed.
    /// Returns true iff the widget minimum size has changed.
    fn update_size(self, min_x: u32, min_y: u32) -> bool {
        if min_x == self.min_x() && min_y == self.min_y() {
            return false;
        }
        self.set_min_x(min_x);
        self.set_min_y(min_y);
        true
    }

    /// `UpdateVerticalSize`: set absolute (post-scaling) minimal height of the widget. The window
    /// will need to be reinited if the size is changed.
    /// Returns true iff the widget minimum size has changed.
    #[must_use]
    pub fn update_vertical_size(self, min_y: u32) -> bool {
        if min_y == self.min_y() {
            return false;
        }
        self.set_min_y(min_y);
        true
    }
}

/// `NWidgetBackground`: nested widget with a child.
impl WidgetRef {
    /// The child container of a background, which is a vertical one if there was none.
    fn background_container(self) -> Self {
        self.child().unwrap_or_else(|| {
            let child = Self::make(WidgetRecord::pip_container(
                NWidgetClass::Vertical,
                WidgetType::NWID_VERTICAL,
                NWidContainerFlags::EMPTY,
                INVALID_WIDGET,
            ));
            self.own_child(child);
            child
        })
    }

    /// `Add`: append a widget to a container, or add a child to a background.
    ///
    /// A background behaves as a vertical container: you can add several children to it, and they
    /// are put underneath each other.
    pub fn add(self, wid: Self) {
        if self.widget_class() == NWidgetClass::Background {
            self.background_container().push_child(wid);
        } else {
            self.push_child(wid);
        }
    }

    fn background_setup_smallest_size(self, w: WindowRef) {
        if let Some(child) = self.child() {
            child.setup_smallest_size(w);

            self.set_smallest_x(child.smallest_x());
            self.set_smallest_y(child.smallest_y());
            self.set_fill_x(child.fill_x());
            self.set_fill_y(child.fill_y());
            self.set_resize_x(child.resize_x());
            self.set_resize_y(child.resize_y());

            if self.r#type() == WidgetType::WWT_FRAME {
                self.frame_child_padding(child, w);
            } else if self.r#type() == WidgetType::WWT_INSET {
                // Apply automatic padding for bevel thickness.
                child.set_padding(widget_dimensions().bevel);

                self.add_child_padding(child);
            }
            self.apply_aspect_ratio();
        } else {
            self.empty_background_setup_smallest_size(w);
        }
    }

    /// Account for the size of the frame's text if that exists.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "NWidgetBackground passes the height to std::max<uint8_t> (widget.cpp)"
    )]
    fn frame_child_padding(self, child: Self, w: WindowRef) {
        let text = get_string_for_widget(w, self, false);
        let text_size = if text.is_empty() {
            Dimension::default()
        } else {
            get_string_bounding_box(&text, self.text_size())
        };

        let frametext = widget_dimensions().frametext;
        let text_top = if text_size.height == 0 {
            0
        } else {
            text_size.height.wrapping_add(u32::from(frametext.top / 2))
        };
        child.set_padding(RectPadding {
            // The low byte of the height, not the nearest value that fits.
            top: frametext.top.max(text_top as u8),
            ..frametext
        });

        self.add_child_padding(child);

        let text_width = text_size.width.wrapping_add(frametext.horizontal());
        self.set_smallest_x(self.smallest_x().max(text_width));
    }

    /// Add the padding of the child to the smallest size.
    fn add_child_padding(self, child: Self) {
        let padding = child.padding();
        self.set_smallest_x(self.smallest_x().wrapping_add(padding.horizontal()));
        self.set_smallest_y(self.smallest_y().wrapping_add(padding.vertical()));
    }

    fn empty_background_setup_smallest_size(self, w: WindowRef) {
        let mut d = self.own_size();
        let scaled = widget_dimensions();
        let tp = self.r#type();
        if tp == WidgetType::WWT_FRAME || tp == WidgetType::WWT_INSET {
            let text = get_string_for_widget(w, self, false);
            if !text.is_empty() {
                let mut background = get_string_bounding_box(&text, self.text_size());
                let around = if tp == WidgetType::WWT_FRAME {
                    scaled.frametext
                } else {
                    scaled.inset
                };
                background.width = background.width.wrapping_add(around.horizontal());
                d.size = maxdim(d.size, background);
            }
        }
        if self.index() >= 0 {
            d.padding = padding_size(match tp {
                WidgetType::WWT_PANEL => scaled.framerect,
                WidgetType::WWT_FRAME => scaled.frametext,
                WidgetType::WWT_INSET => scaled.inset,
                _ => not_reached(),
            });
            w.update_widget_size(self.index(), &mut d);
        }
        self.store_smallest_size(&d);
    }

    fn background_assign_size_position(
        self,
        sizing: SizingType,
        x: i32,
        y: i32,
        given_width: u32,
        given_height: u32,
        rtl: bool,
    ) {
        self.store_size_position(sizing, x, y, given_width, given_height);

        if let Some(child) = self.child() {
            let padding = child.padding();
            let x_offset = if rtl { padding.right } else { padding.left };
            child.assign_size_position(
                sizing,
                x.wrapping_add(x_offset.into()),
                y.wrapping_add(padding.top.into()),
                given_width.wrapping_sub(padding.horizontal()),
                given_height.wrapping_sub(padding.vertical()),
                rtl,
            );
        }
    }
}

/// `NWidgetLeaf`: leaf widget.
impl WidgetRef {
    fn leaf_setup_smallest_size(self, w: WindowRef) {
        let scaled = widget_dimensions();
        let mut d = self.own_size();
        let text_padding = padding_size(scaled.framerect);
        match self.r#type() {
            WidgetType::WWT_EMPTY => {}
            WidgetType::WWT_MATRIX => d.padding = padding_size(scaled.matrix),
            WidgetType::WWT_DEBUGBOX
                if !(settings_client().gui.newgrf_developer_tools.get()
                    && w.is_newgrf_inspectable()) =>
            {
                // If the setting is disabled we don't want to see it!
                d.size.width = 0;
                d.fill.width = 0;
                d.resize.width = 0;
            }
            WidgetType::WWT_SHADEBOX
            | WidgetType::WWT_DEBUGBOX
            | WidgetType::WWT_STICKYBOX
            | WidgetType::WWT_DEFSIZEBOX
            | WidgetType::WWT_RESIZEBOX
            | WidgetType::WWT_CLOSEBOX => {
                let (size, padding) = box_dimension(self.r#type());
                d.padding = padding;
                d.size = maxdim(d.size, size);
            }
            WidgetType::WWT_EDITBOX | WidgetType::WWT_PUSHBTN => {
                if self.r#type() == WidgetType::WWT_EDITBOX {
                    d.size = edit_box_size(d.size.width);
                }
                d.padding = Dimension {
                    width: scaled.frametext.horizontal(),
                    height: scaled.framerect.vertical(),
                };
            }
            WidgetType::WWT_BOOLBTN => d.size = scrollbar::setting_button_size(),
            WidgetType::WWT_IMGBTN | WidgetType::WWT_IMGBTN_2 | WidgetType::WWT_PUSHIMGBTN => {
                d.padding = padding_size(scaled.imgbtn);
                let sprite = self.widget_data().sprite;
                let mut d2 = get_scaled_sprite_size(sprite);
                if self.r#type() == WidgetType::WWT_IMGBTN_2 {
                    d2 = maxdim(d2, get_scaled_sprite_size(sprite.wrapping_add(1)));
                }
                d.size = maxdim(d.size, padded(d2, d.padding));
            }
            WidgetType::WWT_IMGTEXTBTN | WidgetType::WWT_PUSHIMGTEXTBTN => {
                d.padding = text_padding;
                let di = get_square_scaled_sprite_size(self.widget_data().sprite);
                let dt = get_text_size(w, self);
                let d2 = Dimension {
                    width: di
                        .width
                        .wrapping_add_signed(scaled.hsep_wide)
                        .wrapping_add(dt.width),
                    height: di.height.max(dt.height),
                };
                d.size = maxdim(d.size, padded(d2, d.padding));
            }
            WidgetType::WWT_ARROWBTN | WidgetType::WWT_PUSHARROWBTN => {
                d.padding = padding_size(scaled.imgbtn);
                let d2 = larger_sprite_size(SPR_ARROW_LEFT, SPR_ARROW_RIGHT);
                d.size = maxdim(d.size, padded(d2, d.padding));
            }
            WidgetType::WWT_TEXTBTN | WidgetType::WWT_PUSHTXTBTN | WidgetType::WWT_TEXTBTN_2 => {
                d.padding = text_padding;
                d.size = maxdim(d.size, padded(get_text_size(w, self), d.padding));
            }
            WidgetType::WWT_LABEL | WidgetType::WWT_TEXT => {
                d.size = maxdim(d.size, get_text_size(w, self));
            }
            WidgetType::WWT_CAPTION => {
                d.padding = padding_size(scaled.captiontext);
                d.size = maxdim(d.size, padded(get_text_size(w, self), d.padding));
            }
            WidgetType::WWT_DROPDOWN
            | WidgetType::NWID_BUTTON_DROPDOWN
            | WidgetType::NWID_PUSHBUTTON_DROPDOWN => {
                let dropdown = dropdown_dimension();
                d.padding = Dimension {
                    width: (scaled.dropdowntext.horizontal())
                        .wrapping_add(dropdown.width)
                        .wrapping_add(scaled.fullbevel.horizontal()),
                    height: scaled.dropdowntext.vertical(),
                };
                let mut d2 = padded(get_text_size(w, self), d.padding);
                d2.height = d2.height.max(dropdown.height);
                d.size = maxdim(d.size, d2);
            }
            _ => not_reached(),
        }

        if self.index() >= 0 {
            w.update_widget_size(self.index(), &mut d);
        }

        self.store_smallest_size(&d);
    }

    /// `ButtonHit`: for a `NWID_BUTTON_DROPDOWN`, test whether `pt`, a point in the widget, refers
    /// to the button or to the drop-down. Returns whether the point refers to the button.
    ///
    /// Note: the magic constants are also used at `DrawButtonDropdown`.
    #[must_use]
    pub fn button_hit(self, pt: Point) -> bool {
        let dropdown_width = leaf_dimensions().dropdown.width;
        if current_text_dir() == TextDirection::TD_LTR {
            let button_width = self
                .pos_x()
                .wrapping_add_unsigned(self.current_x())
                .wrapping_sub_unsigned(dropdown_width);
            pt.x < button_width
        } else {
            let button_left = self.pos_x().wrapping_add_unsigned(dropdown_width);
            pt.x >= button_left
        }
    }
}

/// The size of an edit box at least `width` wide, with the button that deletes its text.
#[expect(
    clippy::cast_sign_loss,
    reason = "NWidgetLeaf adds the int ScaleGUITrad(30) to a uint (widget.cpp)"
)]
fn edit_box_size(width: u32) -> Dimension {
    let sprite_size = get_scaled_sprite_size(if current_text_dir() == TextDirection::TD_RTL {
        SPR_IMG_DELETE_RIGHT
    } else {
        SPR_IMG_DELETE_LEFT
    });
    let text_height = get_string_bounding_box(b"_", FontSize::FS_NORMAL).height;
    let framerect = widget_dimensions().framerect;
    Dimension {
        width: width.max((scale_gui_trad(30) as u32).wrapping_add(sprite_size.width)),
        height: (sprite_size.height).max(text_height.wrapping_add(framerect.vertical())),
    }
}
