/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Definitions about widgets (`widget_type.h`): the types, the record of a widget, and the
//! handles through which Rust reaches it.
//!
//! One record holds the members of every widget class of the original, and `widget_class` says
//! which of them it is. A widget belongs to the container in whose `children` it stands, or to
//! the window whose `nested_root` it is. Every other pointer to one borrows: `parent`, the
//! window's `nested_focus` and `shade_select`, the entries of a [`WidgetLookup`] and the
//! scrollbar of a matrix. After a container is cleared its caller empties the lookup and fills it
//! again.
//!
//! The safety contract of this module, of `widget.rs` and of `widget/`: a [`WidgetRef`] is used
//! while its widget is alive, on the thread that holds the game-state mutex. Each access is one
//! field-sized load or store and forms no reference, so C++ and Rust code that runs in between may
//! change the same record. A `WidgetRef` does not outlive a call that can clear its container.

use crate::geometry_type::{Dimension, Point, Rect, RectPadding};
use crate::gfx_type::{Colours, FontSize, SpriteID, StringAlignment, TextColour};
use crate::industrytype::NativeVec;
use crate::raw_field::record_accessors;
use crate::strings_type::StringID;
use crate::window_gui::WindowRecord;
use crate::window_type::{INVALID_WIDGET, WidgetID};
use openttd_core::impl_enum_bitset;
use std::ffi::c_void;
use std::ptr::NonNull;

/// `ScrollbarStepping`: stepping sizes when scrolling.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollbarStepping(u8);

impl ScrollbarStepping {
    /// Step in stepsize units.
    pub const SS_SMALL: Self = Self(1);
    /// Step in capacity units.
    pub const SS_BIG: Self = Self(2);
}

/// `ArrowWidgetValues`: values for an arrow widget.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ArrowWidgetValues(u8);
crate::enum_type::impl_underlying!(ArrowWidgetValues, u8; to_underlying);

impl ArrowWidgetValues {
    /// Arrow to the left or in case of RTL to the right
    pub const AWV_DECREASE: Self = Self(0);
    /// Arrow to the right or in case of RTL to the left
    pub const AWV_INCREASE: Self = Self(1);
    /// Force the arrow to the left
    pub const AWV_LEFT: Self = Self(2);
    /// Force the arrow to the right
    pub const AWV_RIGHT: Self = Self(3);
}

/// `ResizeWidgetValues`: `WidgetData` values for a resize box widget.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ResizeWidgetValues(u8);
crate::enum_type::impl_underlying!(ResizeWidgetValues, u8; to_underlying);

impl ResizeWidgetValues {
    /// Bevel of resize box is shown.
    pub const RWV_SHOW_BEVEL: Self = Self(0);
    /// Bevel of resize box is hidden.
    pub const RWV_HIDE_BEVEL: Self = Self(1);
}

/// `WidgetType`: window widget types, nested widget types, and nested widget part types.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct WidgetType(u8);

impl WidgetType {
    /// Empty widget, place holder to reserve space in widget tree.
    pub const WWT_EMPTY: Self = Self(0);
    /// Simple depressed panel
    pub const WWT_PANEL: Self = Self(1);
    /// Pressed (inset) panel, most commonly used as combo box _text_ area
    pub const WWT_INSET: Self = Self(2);
    /// (Toggle) Button with image
    pub const WWT_IMGBTN: Self = Self(3);
    /// (Toggle) Button with diff image when clicked
    pub const WWT_IMGBTN_2: Self = Self(4);
    /// (Toggle) Button with an arrow
    pub const WWT_ARROWBTN: Self = Self(5);
    /// (Toggle) Button with text
    pub const WWT_TEXTBTN: Self = Self(6);
    /// (Toggle) Button with diff text when clicked
    pub const WWT_TEXTBTN_2: Self = Self(7);
    /// Standard boolean toggle button.
    pub const WWT_BOOLBTN: Self = Self(8);
    /// (Toggle) Button with image and text
    pub const WWT_IMGTEXTBTN: Self = Self(9);
    /// Centered label
    pub const WWT_LABEL: Self = Self(10);
    /// Pure simple text
    pub const WWT_TEXT: Self = Self(11);
    /// Grid of rows and columns.
    pub const WWT_MATRIX: Self = Self(12);
    /// Frame
    pub const WWT_FRAME: Self = Self(13);
    /// Window caption (window title between closebox and stickybox)
    pub const WWT_CAPTION: Self = Self(14);
    /// `NewGRF` debug box (at top-right of a window, between `WWT_CAPTION` and `WWT_SHADEBOX`)
    pub const WWT_DEBUGBOX: Self = Self(15);
    /// Shade box (at top-right of a window, between `WWT_DEBUGBOX` and `WWT_DEFSIZEBOX`)
    pub const WWT_SHADEBOX: Self = Self(16);
    /// Default window size box (at top-right of a window, between `WWT_SHADEBOX` and
    /// `WWT_STICKYBOX`)
    pub const WWT_DEFSIZEBOX: Self = Self(17);
    /// Sticky box (at top-right of a window, after `WWT_DEFSIZEBOX`)
    pub const WWT_STICKYBOX: Self = Self(18);
    /// Resize box (normally at bottom-right of a window)
    pub const WWT_RESIZEBOX: Self = Self(19);
    /// Close box (at top-left of a window)
    pub const WWT_CLOSEBOX: Self = Self(20);
    /// Drop down list
    pub const WWT_DROPDOWN: Self = Self(21);
    /// a textbox for typing
    pub const WWT_EDITBOX: Self = Self(22);

    /// Last Item. use `WIDGETS_END` to fill up padding!!
    pub const WWT_LAST: Self = Self(23);

    /// Horizontal container.
    pub const NWID_HORIZONTAL: Self = Self(24);
    /// Horizontal container that doesn't change the order of the widgets for RTL languages.
    pub const NWID_HORIZONTAL_LTR: Self = Self(25);
    /// Vertical container.
    pub const NWID_VERTICAL: Self = Self(26);
    /// Matrix container.
    pub const NWID_MATRIX: Self = Self(27);
    /// Invisible widget that takes some space.
    pub const NWID_SPACER: Self = Self(28);
    /// Stacked widgets, only one visible at a time (eg in a panel with tabs).
    pub const NWID_SELECTION: Self = Self(29);
    /// Layered widgets, all visible together.
    pub const NWID_LAYER: Self = Self(30);
    /// Nested widget containing a viewport.
    pub const NWID_VIEWPORT: Self = Self(31);
    /// Button with a drop-down.
    pub const NWID_BUTTON_DROPDOWN: Self = Self(32);
    /// Horizontal scrollbar
    pub const NWID_HSCROLLBAR: Self = Self(33);
    /// Vertical scrollbar
    pub const NWID_VSCROLLBAR: Self = Self(34);
    /// General Custom widget.
    pub const NWID_CUSTOM: Self = Self(35);

    /// Begin marker for attribute `NWidgetPart` types.
    pub const WPT_ATTRIBUTE_BEGIN: Self = Self(36);
    /// Widget part for specifying resizing.
    pub const WPT_RESIZE: Self = Self(37);
    /// Widget part for specifying minimal size.
    pub const WPT_MINSIZE: Self = Self(38);
    /// Widget part for specifying minimal number of lines of text.
    pub const WPT_MINTEXTLINES: Self = Self(39);
    /// Widget part for specifying fill.
    pub const WPT_FILL: Self = Self(40);
    /// Widget part for specifying data and tooltip.
    pub const WPT_DATATIP: Self = Self(41);
    /// Widget part for specifying a padding.
    pub const WPT_PADDING: Self = Self(42);
    /// Widget part for specifying pre/inter/post space for containers.
    pub const WPT_PIPSPACE: Self = Self(43);
    /// Widget part for specifying pre/inter/post ratio for containers.
    pub const WPT_PIPRATIO: Self = Self(44);
    /// Widget part for specifying text colour.
    pub const WPT_TEXTSTYLE: Self = Self(45);
    /// Widget part for specifying text/image alignment.
    pub const WPT_ALIGNMENT: Self = Self(46);
    /// Widget part for attaching a scrollbar.
    pub const WPT_SCROLLBAR: Self = Self(47);
    /// Widget part for specifying aspect ratio.
    pub const WPT_ASPECT: Self = Self(48);
    /// Widget part for specifying minimal size in terms of toolbar images.
    pub const WPT_TOOLBARSIZE: Self = Self(49);
    /// End marker for attribute `NWidgetPart` types.
    pub const WPT_ATTRIBUTE_END: Self = Self(50);
    /// Widget part for calling a user function.
    pub const WPT_FUNCTION: Self = Self(51);
    /// Widget part to denote end of a container.
    pub const WPT_ENDCONTAINER: Self = Self(52);
    /// Widget part for calling a function of Rust, which C++ makes no part of.
    pub const WPT_FUNCTION_RUST: Self = Self(53);

    /// The type without the bit of a pushable widget.
    const WWT_MASK: u8 = 0x7F;

    /// The bit of a pushable widget type.
    const WWB_PUSHBUTTON: u8 = 1 << 7;
    /// Normal push-button (no toggle button) with custom drawing
    pub const WWT_PUSHBTN: Self = Self(Self::WWT_PANEL.0 | Self::WWB_PUSHBUTTON);
    /// Normal push-button (no toggle button) with text caption
    pub const WWT_PUSHTXTBTN: Self = Self(Self::WWT_TEXTBTN.0 | Self::WWB_PUSHBUTTON);
    /// Normal push-button (no toggle button) with image caption
    pub const WWT_PUSHIMGBTN: Self = Self(Self::WWT_IMGBTN.0 | Self::WWB_PUSHBUTTON);
    /// Normal push-button (no toggle button) with arrow caption
    pub const WWT_PUSHARROWBTN: Self = Self(Self::WWT_ARROWBTN.0 | Self::WWB_PUSHBUTTON);
    /// Normal push-button (no toggle button) with image and text caption
    pub const WWT_PUSHIMGTEXTBTN: Self = Self(Self::WWT_IMGTEXTBTN.0 | Self::WWB_PUSHBUTTON);
    /// Button with a drop-down, which does not stay pressed.
    pub const NWID_PUSHBUTTON_DROPDOWN: Self =
        Self(Self::NWID_BUTTON_DROPDOWN.0 | Self::WWB_PUSHBUTTON);

    /// `type & WWB_PUSHBUTTON`: whether the widget is a push-button.
    pub(crate) const fn is_push_button(self) -> bool {
        self.0 & Self::WWB_PUSHBUTTON != 0
    }

    /// `self & WWT_MASK`: the type that a pushable widget type is made from.
    #[must_use]
    pub const fn masked(self) -> Self {
        Self(self.0 & Self::WWT_MASK)
    }
}

/// `SizingType`: different forms of sizing nested widgets, using
/// [`WidgetRef::assign_size_position`].
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SizingType(u8);

impl SizingType {
    /// Initialize nested widget tree to smallest size. Also updates `current_x` and `current_y`.
    pub const ST_SMALLEST: Self = Self(0);
    /// Resize the nested widget tree.
    pub const ST_RESIZE: Self = Self(1);
}

/// `AspectFlag`: a dimension that the aspect ratio of a widget may resize.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AspectFlag(u8);

impl AspectFlag {
    /// The width.
    pub const ResizeX: Self = Self(0);
    /// The height.
    pub const ResizeY: Self = Self(1);
}

/// `AspectFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AspectFlags(u8);
crate::enum_type::impl_underlying!(AspectFlags, u8; to_underlying);
impl_enum_bitset!(AspectFlags, AspectFlag, u8; from_element, test);

/// `NWidgetDisplayFlags`: nested widget flags that affect display and interaction with 'real'
/// widgets. Only C++ sets and tests the others until input is ported.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct NWidgetDisplayFlags(u16);
impl_enum_bitset!(NWidgetDisplayFlags, NWidgetDisplayFlag, u16; test, set, reset);

/// `NWidgetDisplayFlag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NWidgetDisplayFlag(u8);

impl NWidgetDisplayFlag {
    /// Widget is lowered (pressed down) bit.
    pub const Lowered: Self = Self(0);
    /// Widget is disabled (greyed out) bit.
    pub const Disabled: Self = Self(1);
    /// Viewport is never transparent.
    pub const NoTransparency: Self = Self(2);
    /// Shade viewport to grey-scale.
    pub const ShadeGrey: Self = Self(3);
    /// Display dimmed colours in the viewport.
    pub const ShadeDimmed: Self = Self(4);
    /// Dropdown menu of the button dropdown widget is active.
    pub const DropdownActive: Self = Self(5);
    /// Up-button is lowered bit.
    pub const ScrollbarUp: Self = Self(6);
    /// Down-button is lowered bit.
    pub const ScrollbarDown: Self = Self(7);
    /// Highlight of widget is on.
    pub const Highlight: Self = Self(8);
    /// Dropdown menu of the dropdown widget has closed.
    pub const DropdownClosed: Self = Self(9);
}

/// `NWidContainerFlag`: nested widget container flags.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NWidContainerFlag(u8);

impl NWidContainerFlag {
    /// Containers should keep all their (resizing) children equally large.
    pub const EqualSize: Self = Self(0);
    /// Allocate space to biggest resize first.
    pub const BigFirst: Self = Self(1);
}

/// `NWidContainerFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NWidContainerFlags(u8);
impl_enum_bitset!(NWidContainerFlags, NWidContainerFlag, u8; EMPTY, from_element, test);

/// `StackedZeroSizePlanes`: display planes with zero size for a stacked widget.
pub mod stacked_zero_size_planes {
    /// Display plane with zero size horizontally, and filling and resizing vertically.
    pub const SZSP_VERTICAL: i32 = i32::MAX / 2;
    /// Display plane with zero size vertically, and filling and resizing horizontally.
    pub const SZSP_HORIZONTAL: i32 = SZSP_VERTICAL + 1;
    /// Display plane with zero size in both directions (none filling and resizing).
    pub const SZSP_NONE: i32 = SZSP_HORIZONTAL + 1;
    /// First zero-size plane.
    pub(crate) const SZSP_BEGIN: i32 = SZSP_VERTICAL;
}

/// The class of a widget in the original.
///
/// A class and those derived from it are neighbours, so
/// that a cast to it in C++ (`NWidgetCast`) is a test of a range. Of the classes of window files,
/// which derive from `NWidgetCustom`, it is the class below that one; `NWidgetBase` is 0.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NWidgetClass(u8);

impl NWidgetClass {
    /// `NWidgetBase`, of a class in a window file that does not inherit `NWidgetContainer`.
    pub const Base: Self = Self(0);
    /// `NWidgetContainer`, of a class in a window file.
    pub const Container: Self = Self(1);
    /// `NWidgetStacked`.
    pub const Stacked: Self = Self(2);
    /// `NWidgetLayer`.
    pub const Layer: Self = Self(3);
    /// `NWidgetHorizontal`.
    pub const Horizontal: Self = Self(4);
    /// `NWidgetHorizontalLTR`.
    pub const HorizontalLTR: Self = Self(5);
    /// `NWidgetVertical`.
    pub const Vertical: Self = Self(6);
    /// `NWidgetMatrix`.
    pub const Matrix: Self = Self(7);
    /// `NWidgetSpacer`, the first of the classes derived from `NWidgetResizeBase`.
    pub const Spacer: Self = Self(8);
    /// `NWidgetBackground`, the first of the classes derived from `NWidgetCore`.
    pub const Background: Self = Self(9);
    /// `NWidgetViewport`.
    pub const Viewport: Self = Self(10);
    /// `NWidgetScrollbar`.
    pub const Scrollbar: Self = Self(11);
    /// `NWidgetLeaf`.
    pub const Leaf: Self = Self(12);

    /// Whether it derives from `NWidgetContainer`, the base class for container widgets.
    pub(crate) fn is_container(self) -> bool {
        (Self::Container..=Self::Matrix).contains(&self)
    }

    /// Whether it derives from `NWidgetPIPContainer`, a container with pre/inter/post child space.
    pub(crate) fn is_pip_container(self) -> bool {
        (Self::Horizontal..=Self::Matrix).contains(&self)
    }

    /// Whether it derives from `NWidgetResizeBase`, the base class for a resizable nested widget.
    pub(crate) fn is_resize_base(self) -> bool {
        self >= Self::Spacer
    }

    /// Whether it derives from `NWidgetCore`, the base class for a 'real' widget.
    #[must_use]
    pub fn is_core(self) -> bool {
        self >= Self::Background
    }
}

/// `WidgetData`: container with the data associated to a single widget.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct WidgetData {
    /// The text.
    pub string: StringID,
    /// The image.
    pub sprite: SpriteID,
    /// Where an arrow points.
    pub arrow_widget_type: ArrowWidgetValues,
    /// How a resize box looks.
    pub resize_widget_type: ResizeWidgetValues,
    /// The other colour of a boolean button.
    pub alternate_colour: Colours,
    /// The columns and rows of a matrix.
    pub matrix: Dimension,
}

impl WidgetData {
    /// `WidgetData{}`.
    pub const NONE: Self = Self {
        string: StringID::from_base(0),
        sprite: 0,
        arrow_widget_type: ArrowWidgetValues(0),
        resize_widget_type: ResizeWidgetValues::RWV_SHOW_BEVEL,
        alternate_colour: Colours::INVALID_COLOUR,
        matrix: Dimension {
            width: 0,
            height: 0,
        },
    };
}

/// `WidgetLookup`: lookup between widget IDs and widgets, in the order of the IDs.
#[repr(C)]
#[derive(Debug)]
pub struct WidgetLookup {
    /// The entries, sorted by ID.
    entries: NativeVec<WidgetLookupEntry>,
}

impl WidgetLookup {
    /// A lookup without entries.
    pub(crate) const fn new() -> Self {
        Self {
            entries: NativeVec::new(),
        }
    }

    /// `widget_lookup.clear()`, which keeps the memory.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
    }

    /// `widget_lookup[index] = widget`: the last widget that is filled in wins.
    fn insert(&mut self, index: WidgetID, widget: WidgetRef) {
        let entry = WidgetLookupEntry {
            first: index,
            second: widget.as_ptr(),
        };
        match self
            .entries
            .binary_search_by_key(&index, |entry| entry.first)
        {
            Ok(position) => self.entries[position] = entry,
            Err(position) => self.entries.insert(position, entry),
        }
    }

    /// The widget of the entry at a position, if there are that many.
    fn at(&self, position: usize) -> Option<WidgetRef> {
        WidgetRef::from_ptr(self.entries.get(position)?.second)
    }

    /// The widget with an ID, if it is instantiated.
    fn find(&self, index: WidgetID) -> Option<WidgetRef> {
        let position = self
            .entries
            .binary_search_by_key(&index, |entry| entry.first)
            .ok()?;
        WidgetRef::from_ptr(self.entries[position].second)
    }
}

/// `NWidgetPartDataTip`: widget part for storing data and tooltip information.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NWidgetPartDataTip {
    /// Data value of the widget.
    pub data: WidgetData,
    /// Tooltip of the widget.
    pub tooltip: StringID,
}

/// `NWidgetPartWidget`: widget part for storing basic widget information.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NWidgetPartWidget {
    /// Widget colour.
    pub colour: Colours,
    /// Index of the widget.
    pub index: WidgetID,
}

/// `NWidgetPartContainer`: widget part for a container.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NWidgetPartContainer {
    /// Flags of the container.
    pub flags: NWidContainerFlags,
    /// Index of the container.
    pub index: WidgetID,
}

/// `NWidgetPartPIP`: widget part for storing pre/inter/post spaces.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NWidgetPartPIP {
    /// Amount of space before the first child widget.
    pub pre: u8,
    /// Amount of space between child widgets.
    pub inter: u8,
    /// Amount of space after the last child widget.
    pub post: u8,
}

/// `NWidgetPartTextLines`: widget part for storing minimal text line data.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NWidgetPartTextLines {
    /// Number of text lines.
    pub lines: u8,
    /// Extra spacing around lines.
    pub spacing: u8,
    /// Font size of text lines.
    pub size: FontSize,
}

/// `NWidgetPartTextStyle`: widget part for storing text colour.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NWidgetPartTextStyle {
    /// `TextColour` for `DrawString`.
    pub colour: TextColour,
    /// Font size of text.
    pub size: FontSize,
}

/// `NWidgetPartAspect`: widget part for the aspect ratio.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct NWidgetPartAspect {
    /// Desired aspect ratio.
    pub ratio: f32,
    /// Dimensions which should be resized.
    pub flags: AspectFlags,
}

/// `NWidgetPartUnion`: the data of a part, of which the type of the part selects the member.
#[repr(C)]
#[derive(Clone, Copy)]
pub union NWidgetPartUnion {
    /// Part with an x/y size.
    pub xy: Point,
    /// Part with a data/tooltip.
    pub data_tip: NWidgetPartDataTip,
    /// Part with a start of a widget.
    pub widget: NWidgetPartWidget,
    /// Part with paddings.
    pub padding: RectPadding,
    /// Part with pre/inter/post spaces.
    pub pip: NWidgetPartPIP,
    /// Part with text line data.
    pub text_lines: NWidgetPartTextLines,
    /// Part with text style data.
    pub text_style: NWidgetPartTextStyle,
    /// Part with internal alignment.
    pub align: StringAlignment,
    /// Part with a function call, which only C++ makes: the function returns a class.
    pub func_ptr: *const c_void,
    /// Part with a call of a Rust function.
    pub(crate) rust_func_ptr: fn() -> Option<WidgetRef>,
    /// Part with container flags.
    pub container: NWidgetPartContainer,
    /// Part to set aspect ratio.
    pub aspect: NWidgetPartAspect,
}

/// `NWidgetPart`: partial widget specification to allow `NWidget`s to be written nested.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct NWidgetPart {
    /// Type of the part.
    pub r#type: WidgetType,
    /// The data that goes with the type.
    pub u: NWidgetPartUnion,
}

impl std::fmt::Debug for NWidgetPartUnion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NWidgetPartUnion").finish_non_exhaustive()
    }
}

impl std::fmt::Debug for NWidgetPart {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NWidgetPart")
            .field("type", &self.r#type)
            .finish_non_exhaustive()
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "NWidgetPart" ["widget"] => NWidgetPart { r#type => type, u } width u: NWidgetPartUnion;
    "NWidgetPartAspect" ["widget"] => NWidgetPartAspect { ratio, flags };
    "NWidgetPartContainer" ["widget"] => NWidgetPartContainer { flags, index };
    "NWidgetPartDataTip" ["widget"] => NWidgetPartDataTip { data, tooltip };
    "NWidgetPartPIP" ["widget"] => NWidgetPartPIP { pre, inter, post };
    "NWidgetPartTextLines" ["widget"] => NWidgetPartTextLines { lines, spacing, size };
    "NWidgetPartTextStyle" ["widget"] => NWidgetPartTextStyle { colour, size };
    "NWidgetPartWidget" ["widget"] => NWidgetPartWidget { colour, index };
    "WidgetData" ["widget"] => WidgetData {
        string, sprite, arrow_widget_type, resize_widget_type, alternate_colour, matrix
    };
    "WidgetLookup" ["widget"] => WidgetLookup { entries => items };
}

crate::abi::shared_records! {
    fn abi_record;
    /// The members of `NWidgetPIPContainer`: a container with pre/inter/post child space.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDNWidgetPip" ["widget"] => pub struct PipRecord {
        /// Flags of the container.
        pub flags: NWidContainerFlags => "NWidContainerFlags",
        /// Amount of space before first widget.
        pub pip_pre: u8,
        /// Amount of space between widgets.
        pub pip_inter: u8,
        /// Amount of space after last widget.
        pub pip_post: u8,
        /// Ratio of remaining space before first widget.
        pub pip_ratio_pre: u8,
        /// Ratio of remaining space between widgets.
        pub pip_ratio_inter: u8,
        /// Ratio of remaining space after last widget.
        pub pip_ratio_post: u8,
        /// Unscaled space before first widget.
        pub uz_pip_pre: u8,
        /// Unscaled space between widgets.
        pub uz_pip_inter: u8,
        /// Unscaled space after last widget.
        pub uz_pip_post: u8,
        /// Number of gaps between widgets.
        pub gaps: u8,
    }
    /// The members of `NWidgetMatrix`: a matrix container with implicitly equal sized (virtual)
    /// sub-widgets. Its colour is the widget's.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDNWidgetMatrix" ["widget"] => pub struct MatrixRecord {
        /// The scrollbar we're associated with.
        pub sb: *mut WidgetRecord => "NWidgetScrollbar *",
        /// The currently clicked element.
        pub clicked: i32,
        /// Amount of valid elements.
        pub count: i32,
        /// The element currently being processed.
        pub current_element: i32,
        /// The width of the child widget including inter spacing.
        pub widget_w: i32,
        /// The height of the child widget including inter spacing.
        pub widget_h: i32,
        /// The number of visible widgets in horizontal direction.
        pub widgets_x: i32,
        /// The number of visible widgets in vertical direction.
        pub widgets_y: i32,
    }
    /// The members of `Scrollbar`.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDNWidgetScrollbar" ["widget"] => pub struct ScrollbarRecord {
        /// Number of elements in the list.
        pub count: i32,
        /// Number of visible elements of the scroll bar.
        pub cap: i32,
        /// Index of first visible item of the list.
        pub pos: i32,
        /// Distance to scroll, when pressing the buttons or using the wheel.
        pub stepsize: i32,
        /// Scrollbar has vertical orientation.
        pub is_vertical: bool,
    }
    /// A nested widget of any class. The record ends without padding: compilers differ in whether
    /// a derived class may use it.
    #[derive(Debug)]
    "OpenTTDNWidget" ["widget"] => pub struct WidgetRecord {
        /// What the class of a window file overrides, or null for any other widget.
        pub custom: *const CustomWidget => "const OpenTTDCustomWidget *",
        /// Parent widget of this widget, automatically filled in when added to container.
        pub parent: *mut WidgetRecord => "NWidgetBase *",
        /// Child widgets in container, which it owns. The child widget of a background is the only
        /// element.
        pub children: NativeVec<*mut WidgetRecord> => "RustVector<NWidgetBase *>",
        /// Window's widget lookup, updated when a stacked widget changes its plane.
        pub widget_lookup: *mut WidgetLookup => "WidgetLookup *",
        /// The members of a matrix.
        pub matrix: MatrixRecord,
        /// Index of the nested widget (`INVALID_WIDGET` means 'not used').
        pub index: WidgetID,
        /// Horizontal fill stepsize (from initial size, `0` means not resizable).
        pub fill_x: u32,
        /// Vertical fill stepsize (from initial size, `0` means not resizable).
        pub fill_y: u32,
        /// Horizontal resize step (`0` means not resizable).
        pub resize_x: u32,
        /// Vertical resize step (`0` means not resizable).
        pub resize_y: u32,
        /// Smallest horizontal size of the widget in a filled window. Computed by
        /// [`WidgetRef::setup_smallest_size`] followed by [`WidgetRef::assign_size_position`].
        pub smallest_x: u32,
        /// Smallest vertical size of the widget in a filled window.
        pub smallest_y: u32,
        /// Current horizontal size (after resizing).
        pub current_x: u32,
        /// Current vertical size (after resizing).
        pub current_y: u32,
        /// Desired aspect ratio of widget.
        pub aspect_ratio: f32 => "float",
        /// Horizontal position of top-left corner of the widget in the window.
        pub pos_x: i32,
        /// Vertical position of top-left corner of the widget in the window.
        pub pos_y: i32,
        /// Minimal horizontal size of only this widget.
        pub min_x: u32,
        /// Minimal vertical size of only this widget.
        pub min_y: u32,
        /// Unscaled Minimal horizontal size of only this widget.
        pub uz_min_x: u32,
        /// Unscaled Minimal vertical size of only this widget.
        pub uz_min_y: u32,
        /// Plane being displayed (for `NWID_SELECTION` only).
        pub shown_plane: i32,
        /// Data of the widget.
        pub widget_data: WidgetData => "WidgetData",
        /// Tooltip of the widget.
        pub tool_tip: StringID => "StringID",
        /// Index of an attached scrollbar.
        pub scrollbar_index: WidgetID,
        /// The members of a scrollbar.
        pub scrollbar: ScrollbarRecord,
        /// Padding added to the widget. Managed by parent container widget. (parent container may
        /// swap left and right for RTL)
        pub padding: RectPadding => "RectPadding",
        /// Unscaled padding, for resize calculation.
        pub uz_padding: RectPadding => "RectPadding",
        /// Flags that affect display and interaction with the widget.
        pub disp_flags: NWidgetDisplayFlags => "NWidgetDisplayFlags",
        /// Colour of highlight.
        pub highlight_colour: TextColour => "TextColour",
        /// Colour of text within widget.
        pub text_colour: TextColour => "TextColour",
        /// The members of a container with spacing.
        pub pip: PipRecord,
        /// Type of the widget / nested widget.
        pub r#type: WidgetType => "WidgetType",
        /// Class of the widget, which decides what C++ can cast it to and which body of an
        /// operation is its own. What differs within a class, such as the kinds of buttons, goes
        /// by `type`. Only the constructors write either, so that they always agree.
        pub widget_class: NWidgetClass => "NWidgetClass",
        /// Which dimensions can be resized.
        pub aspect_flags: AspectFlags => "AspectFlags",
        /// Set if minimum size is fixed and should not be resized.
        pub absolute: bool,
        /// 'Unscaled' text lines, stored for resize calculation.
        pub uz_text_lines: u8,
        /// 'Unscaled' text padding, stored for resize calculation.
        pub uz_text_spacing: u8,
        /// 'Unscaled' font size, stored for resize calculation.
        pub uz_text_size: FontSize => "FontSize",
        /// Minimal size in terms of toolbar images.
        pub toolbar_size: u8,
        /// Colour of this widget.
        pub colour: Colours => "Colours",
        /// Size of text within widget.
        pub text_size: FontSize => "FontSize",
        /// Alignment of text/image within widget.
        pub align: StringAlignment => "StringAlignment",
    }
    /// An entry of a [`WidgetLookup`], with the names of a `std::map`'s.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDWidgetLookupEntry" ["widget"] => pub struct WidgetLookupEntry {
        /// The index of the widget.
        pub first: WidgetID,
        /// The widget.
        pub second: *mut WidgetRecord => "NWidgetBase *",
    }
    /// The cached sizes of the boxes of a window's title bar and of the drop-down button. A width
    /// of zero marks one that is still to be measured.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDNWidgetLeafDimensions" ["widget"] => pub struct LeafDimensions {
        /// Cached size of a shadebox widget.
        pub shadebox: Dimension => "Dimension",
        /// Cached size of a debugbox widget.
        pub debugbox: Dimension => "Dimension",
        /// Cached size of a defsizebox widget.
        pub defsizebox: Dimension => "Dimension",
        /// Cached size of a stickybox widget.
        pub stickybox: Dimension => "Dimension",
        /// Cached size of a resizebox widget.
        pub resizebox: Dimension => "Dimension",
        /// Cached size of a closebox widget.
        pub closebox: Dimension => "Dimension",
        /// Cached size of a dropdown widget.
        pub dropdown: Dimension => "Dimension",
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The methods of the widget classes in window files, which derive from `NWidgetCustom`. Each
    /// entry takes the widget first and makes one virtual call. `SetDirty` is not among them, as
    /// no such class overrides it.
    "OpenTTDCustomWidget" ["widget"] => pub struct CustomWidget {
        /// `AssignSizePosition(sizing, x, y, given_width, given_height, rtl)`.
        pub assign_size_position: extern "C" fn(*mut WidgetRecord, SizingType, i32, i32, u32, u32, u8),
        /// Delete the widget, with its record and its children.
        pub destroy: extern "C" fn(*mut WidgetRecord),
        /// `Draw(w)`.
        pub draw: extern "C" fn(*mut WidgetRecord, *const WindowRecord),
        /// `FillWidgetLookup(widget_lookup)`.
        pub fill_widget_lookup: extern "C" fn(*mut WidgetRecord, *mut WidgetLookup),
        /// `GetWidgetFromPos(x, y)`.
        pub get_widget_from_pos: extern "C" fn(*mut WidgetRecord, i32, i32) -> *mut WidgetRecord,
        /// `SetupSmallestSize(w)`.
        pub setup_smallest_size: extern "C" fn(*mut WidgetRecord, *mut WindowRecord),
    }
}

/// The offsets of a matrix that are influenced by scrolling.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScrollOffsets {
    /// The start position in columns (index of the left-most column, swapped in RTL).
    pub(crate) start_x: i32,
    /// The start position in rows.
    pub(crate) start_y: i32,
    /// The base horizontal offset in pixels (X position of the column `start_x`).
    pub(crate) base_offs_x: i32,
    /// The base vertical offset in pixels (Y position of the column `start_y`).
    pub(crate) base_offs_y: i32,
}

impl LeafDimensions {
    /// Sizes that are all still to be measured.
    pub(crate) const UNKNOWN: Self = {
        let unknown = Dimension {
            width: 0,
            height: 0,
        };
        Self {
            shadebox: unknown,
            debugbox: unknown,
            defsizebox: unknown,
            stickybox: unknown,
            resizebox: unknown,
            closebox: unknown,
            dropdown: unknown,
        }
    };
}

impl WidgetRecord {
    /// A widget of a class with the original's initial values of all members.
    pub(crate) const fn new(widget_class: NWidgetClass, tp: WidgetType, index: WidgetID) -> Self {
        Self {
            custom: std::ptr::null(),
            parent: std::ptr::null_mut(),
            children: NativeVec::new(),
            widget_lookup: std::ptr::null_mut(),
            matrix: MatrixRecord {
                sb: std::ptr::null_mut(),
                clicked: -1,
                count: 0,
                current_element: 0,
                widget_w: 0,
                widget_h: 0,
                widgets_x: 0,
                widgets_y: 0,
            },
            index,
            fill_x: 0,
            fill_y: 0,
            resize_x: 0,
            resize_y: 0,
            smallest_x: 0,
            smallest_y: 0,
            current_x: 0,
            current_y: 0,
            aspect_ratio: 0.0,
            pos_x: 0,
            pos_y: 0,
            min_x: 0,
            min_y: 0,
            uz_min_x: 0,
            uz_min_y: 0,
            shown_plane: 0,
            widget_data: WidgetData::NONE,
            tool_tip: StringID::from_base(0),
            scrollbar_index: INVALID_WIDGET,
            scrollbar: ScrollbarRecord {
                count: 0,
                cap: 0,
                pos: 0,
                stepsize: 1,
                is_vertical: false,
            },
            padding: RectPadding::ZERO,
            uz_padding: RectPadding::ZERO,
            disp_flags: NWidgetDisplayFlags(0),
            highlight_colour: TextColour::TC_BLUE,
            text_colour: TextColour::TC_BLUE,
            pip: PipRecord {
                flags: NWidContainerFlags::EMPTY,
                pip_pre: 0,
                pip_inter: 0,
                pip_post: 0,
                pip_ratio_pre: 0,
                pip_ratio_inter: 0,
                pip_ratio_post: 0,
                uz_pip_pre: 0,
                uz_pip_inter: 0,
                uz_pip_post: 0,
                gaps: 0,
            },
            r#type: tp,
            widget_class,
            aspect_flags: AspectFlags::from_element(AspectFlag::ResizeX),
            absolute: false,
            uz_text_lines: 0,
            uz_text_spacing: 0,
            uz_text_size: FontSize::FS_NORMAL,
            toolbar_size: 0,
            colour: Colours::INVALID_COLOUR,
            text_size: FontSize::FS_NORMAL,
            align: StringAlignment::SA_CENTER,
        }
    }
}

/// A live widget. It is a plain address: a copy of it owns nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WidgetRef(NonNull<WidgetRecord>);

impl WidgetRef {
    /// The widget at an address, or none for null.
    pub(crate) const fn from_ptr(widget: *mut WidgetRecord) -> Option<Self> {
        match NonNull::new(widget) {
            Some(widget) => Some(Self(widget)),
            None => None,
        }
    }

    /// The address of the record.
    pub(crate) const fn as_ptr(self) -> *mut WidgetRecord {
        self.0.as_ptr()
    }

    record_accessors! {
        self => self.0.as_ptr();
        /// What the class of a window file overrides, or null for any other widget.
        get custom: *const CustomWidget;
        /// Class of the widget.
        @public get widget_class: NWidgetClass;
        /// Type of the widget / nested widget.
        @public get r#type: WidgetType;
        /// Index of the nested widget (`INVALID_WIDGET` means 'not used').
        @public both index, set_index: WidgetID;
        @private both parent, set_parent: *mut WidgetRecord;
        /// Window's widget lookup, updated when a stacked widget changes its plane.
        both widget_lookup, set_widget_lookup: *mut WidgetLookup;
        /// Horizontal fill stepsize (from initial size, `0` means not resizable).
        @public both fill_x, set_fill_x: u32;
        /// Vertical fill stepsize (from initial size, `0` means not resizable).
        @public both fill_y, set_fill_y: u32;
        /// Horizontal resize step (`0` means not resizable).
        @public both resize_x, set_resize_x: u32;
        /// Vertical resize step (`0` means not resizable).
        @public both resize_y, set_resize_y: u32;
        /// Smallest horizontal size of the widget in a filled window.
        @public both smallest_x, set_smallest_x: u32;
        /// Smallest vertical size of the widget in a filled window.
        @public both smallest_y, set_smallest_y: u32;
        /// Current horizontal size (after resizing).
        @public both current_x, set_current_x: u32;
        /// Current vertical size (after resizing).
        @public both current_y, set_current_y: u32;
        /// Desired aspect ratio of widget.
        both aspect_ratio, set_aspect_ratio: f32;
        /// Which dimensions can be resized.
        both aspect_flags, set_aspect_flags: AspectFlags;
        /// Horizontal position of top-left corner of the widget in the window.
        @public both pos_x, set_pos_x: i32;
        /// Vertical position of top-left corner of the widget in the window.
        @public both pos_y, set_pos_y: i32;
        /// Padding added to the widget.
        @public both padding, set_padding: RectPadding;
        /// Unscaled padding, for resize calculation.
        both uz_padding, set_uz_padding: RectPadding;
        /// Minimal horizontal size of only this widget.
        both min_x, set_min_x: u32;
        /// Minimal vertical size of only this widget.
        @public both min_y, set_min_y: u32;
        /// Set if minimum size is fixed and should not be resized.
        both absolute, set_absolute: bool;
        /// Unscaled Minimal horizontal size of only this widget.
        both uz_min_x, set_uz_min_x: u32;
        /// Unscaled Minimal vertical size of only this widget.
        both uz_min_y, set_uz_min_y: u32;
        /// 'Unscaled' text lines, stored for resize calculation.
        both uz_text_lines, set_uz_text_lines: u8;
        /// 'Unscaled' text padding, stored for resize calculation.
        both uz_text_spacing, set_uz_text_spacing: u8;
        /// 'Unscaled' font size, stored for resize calculation.
        both uz_text_size, set_uz_text_size: FontSize;
        /// Minimal size in terms of toolbar images.
        both toolbar_size, set_toolbar_size: u8;
        /// Plane being displayed (for `NWID_SELECTION` only).
        @public both shown_plane, set_shown_plane: i32;
        @private set highlight_colour, set_highlight_colour: TextColour;
        @private both disp_flags, set_disp_flags: NWidgetDisplayFlags;
        /// Data of the widget.
        @public both widget_data, set_widget_data: WidgetData;
        /// Tooltip of the widget.
        @public both tool_tip, set_tool_tip: StringID;
        /// Index of an attached scrollbar.
        both scrollbar_index, set_scrollbar_index: WidgetID;
        /// Colour of this widget.
        @public both colour, set_colour: Colours;
        /// Colour of highlight.
        get highlight_colour: TextColour;
        /// Colour of text within widget.
        @public both text_colour, set_text_colour: TextColour;
        /// Size of text within widget.
        @public both text_size, set_text_size: FontSize;
        /// Alignment of text/image within widget.
        both align, set_align: StringAlignment;
    }
    record_accessors! {
        self => self.0.as_ptr(), widget_data;
        /// `NWidgetCore::GetString`: the string of the nested widget.
        @public both string, set_string: StringID;
        /// `SetSprite`: set sprite of the nested widget.
        @public set sprite, set_sprite: SpriteID;
        /// `SetMatrixDimension`: set the matrix dimension, the number of columns and that of rows,
        /// each 0 for autoscaling.
        @public set matrix, set_matrix_dimension: Dimension;
    }

    record_accessors! {
        self => self.0.as_ptr(), pip;
        /// Flags of the container.
        get flags: NWidContainerFlags;
        /// Amount of space before first widget.
        both pip_pre, set_pip_pre: u8;
        /// Amount of space between widgets.
        both pip_inter, set_pip_inter: u8;
        /// Amount of space after last widget.
        both pip_post, set_pip_post: u8;
        /// Ratio of remaining space before first widget.
        both pip_ratio_pre, set_pip_ratio_pre: u8;
        /// Ratio of remaining space between widgets.
        both pip_ratio_inter, set_pip_ratio_inter: u8;
        /// Ratio of remaining space after last widget.
        both pip_ratio_post, set_pip_ratio_post: u8;
        /// Unscaled space before first widget.
        both uz_pip_pre, set_uz_pip_pre: u8;
        /// Unscaled space between widgets.
        both uz_pip_inter, set_uz_pip_inter: u8;
        /// Unscaled space after last widget.
        both uz_pip_post, set_uz_pip_post: u8;
        /// Number of gaps between widgets.
        both gaps, set_gaps: u8;
    }
    record_accessors! {
        self => self.0.as_ptr(), matrix;
        /// The currently clicked element.
        both clicked, set_clicked_element: i32;
        /// Amount of valid elements.
        both count, set_element_count: i32;
        /// The element currently being processed.
        @public both current_element, set_current_element: i32;
        /// The width of the child widget including inter spacing.
        both widget_w, set_widget_w: i32;
        /// The height of the child widget including inter spacing.
        both widget_h, set_widget_h: i32;
        /// The number of visible widgets in horizontal direction.
        both widgets_x, set_widgets_x: i32;
        /// The number of visible widgets in vertical direction.
        both widgets_y, set_widgets_y: i32;
        @private both sb, set_sb: *mut WidgetRecord;
    }

    /// `disp_flags.Test`: whether a flag is set.
    pub(crate) fn has_disp_flag(self, flag: NWidgetDisplayFlag) -> bool {
        self.disp_flags().test(flag)
    }

    /// `disp_flags.Set`: set a flag.
    pub fn set_disp_flag(self, flag: NWidgetDisplayFlag) {
        self.set_disp_flags(self.disp_flags().set(flag));
    }

    /// `disp_flags.Reset`: reset a flag.
    pub(crate) fn reset_disp_flag(self, flag: NWidgetDisplayFlag) {
        self.set_disp_flags(self.disp_flags().reset(flag));
    }

    /// `GetCurrentRect`: the place of the widget in its window.
    #[must_use]
    pub fn get_current_rect(self) -> Rect {
        let edge = |start: i32, size: u32| start.wrapping_add_unsigned(size).wrapping_sub(1);
        Rect {
            left: self.pos_x(),
            top: self.pos_y(),
            right: edge(self.pos_x(), self.current_x()),
            bottom: edge(self.pos_y(), self.current_y()),
        }
    }

    /// `SetLowered`: lower or raise the widget.
    pub fn set_lowered(self, lowered: bool) {
        let flags = self.disp_flags();
        self.set_disp_flags(if lowered {
            flags.set(NWidgetDisplayFlag::Lowered)
        } else {
            flags.reset(NWidgetDisplayFlag::Lowered)
        });
    }

    /// `IsLowered`: return whether the widget is lowered.
    pub(crate) fn is_lowered(self) -> bool {
        self.disp_flags().test(NWidgetDisplayFlag::Lowered)
    }

    /// `IsHighlighted`: return whether the widget is highlighted.
    pub(crate) fn is_highlighted(self) -> bool {
        self.disp_flags().test(NWidgetDisplayFlag::Highlight)
    }

    /// `SetHighlighted`: highlight the widget (blink) in a colour, or not for `TC_INVALID`. Only a
    /// 'real' widget can be highlighted.
    pub(crate) fn set_highlighted(self, highlight_colour: TextColour) {
        if !self.widget_class().is_core() {
            return;
        }
        let flags = self.disp_flags();
        self.set_disp_flags(if highlight_colour == TextColour::TC_INVALID {
            flags.reset(NWidgetDisplayFlag::Highlight)
        } else {
            flags.set(NWidgetDisplayFlag::Highlight)
        });
        self.set_highlight_colour(highlight_colour);
    }

    /// `IsDisabled`: return whether the widget is disabled.
    #[must_use]
    pub fn is_disabled(self) -> bool {
        self.has_disp_flag(NWidgetDisplayFlag::Disabled)
    }

    /// `SetDisabled`: disable (grey-out) or enable the widget.
    pub(crate) fn set_disabled(self, disabled: bool) {
        let flags = self.disp_flags();
        self.set_disp_flags(if disabled {
            flags.set(NWidgetDisplayFlag::Disabled)
        } else {
            flags.reset(NWidgetDisplayFlag::Disabled)
        });
    }

    /// The scrollbar of a matrix.
    pub(crate) fn matrix_scrollbar(self) -> Option<ScrollbarRef> {
        Self::from_ptr(self.sb()).map(ScrollbarRef)
    }

    /// `SetScrollbar`: assign a scrollbar to a matrix.
    pub fn set_matrix_scrollbar(self, sb: ScrollbarRef) {
        self.set_sb(sb.0.as_ptr());
    }

    /// The child widget at a position of the container, if there are that many.
    #[expect(unsafe_code, reason = "loads one element of the children")]
    fn child_at(self, position: usize) -> Option<Self> {
        // SAFETY: The module's contract: the record is live, and so are the elements it counts.
        let child = unsafe {
            let (children, count) = NativeVec::raw_parts(&raw const (*self.as_ptr()).children);
            if position >= count {
                return None;
            }
            *children.add(position)
        };
        Self::from_ptr(child)
    }

    /// The first child widget: the only one of a background or a matrix.
    pub(crate) fn child(self) -> Option<Self> {
        self.child_at(0)
    }

    /// The child widgets, each read when it is reached.
    pub fn children(self) -> impl Iterator<Item = Self> {
        (0..).map_while(move |position| self.child_at(position))
    }

    /// The child widgets from the last to the first.
    #[expect(unsafe_code, reason = "loads the number of the children")]
    pub(crate) fn children_from_last(self) -> impl Iterator<Item = Self> {
        // SAFETY: The module's contract: the record is live.
        let (_, count) = unsafe { NativeVec::raw_parts(&raw const (*self.as_ptr()).children) };
        (0..count)
            .rev()
            .filter_map(move |position| self.child_at(position))
    }

    /// The child widget of the plane that a stacked widget shows, if that is one of its children.
    #[expect(
        clippy::cast_sign_loss,
        reason = "NWidgetStacked compares static_cast<size_t>(shown_plane) (widget.cpp)"
    )]
    pub(crate) fn shown_child(self) -> Option<Self> {
        self.child_at(self.shown_plane() as usize)
    }

    /// Append a widget to the children, which then own it.
    pub(crate) fn push_child(self, child: Self) {
        child.set_parent(self.as_ptr());
        self.own_child(child);
    }

    /// Append a widget to the children, which then own it, but leave its parent as it is.
    #[expect(unsafe_code, reason = "changes the children under a borrow of its own")]
    pub(crate) fn own_child(self, child: Self) {
        // SAFETY: The module's contract; the borrow ends with the call, which enters no other code.
        unsafe { (*self.as_ptr()).children.push(child.as_ptr()) };
    }

    /// `parent`: the widget this one stands in, or none for the root.
    #[must_use]
    pub fn parent_widget(self) -> Option<Self> {
        Self::from_ptr(self.parent())
    }

    /// Set the widget this one stands in.
    pub(crate) fn set_parent_widget(self, parent: Self) {
        self.set_parent(parent.as_ptr());
    }

    /// Take all children out of the container.
    #[expect(unsafe_code, reason = "changes the children under a borrow of its own")]
    pub(crate) fn take_children(self) -> NativeVec<*mut WidgetRecord> {
        // SAFETY: As for `own_child`.
        unsafe { std::mem::take(&mut (*self.as_ptr()).children) }
    }

    /// Fill in this widget alone.
    #[expect(unsafe_code, reason = "changes the lookup under a borrow of its own")]
    pub(crate) fn insert_into(self, widget_lookup: *mut WidgetLookup) {
        if self.index() >= 0 {
            // SAFETY: The lookup belongs to a live window, and the borrow ends with the call, which
            // enters no other code.
            unsafe { &mut *widget_lookup }.insert(self.index(), self);
        }
    }

    /// `GetHorizontalStepSize`: get the horizontal sizing step for a type of resize.
    #[must_use]
    pub fn get_horizontal_step_size(self, sizing: SizingType) -> u32 {
        if sizing == SizingType::ST_RESIZE {
            self.resize_x()
        } else {
            self.fill_x()
        }
    }

    /// `GetVerticalStepSize`: get the vertical sizing step for a type of resize.
    #[must_use]
    pub fn get_vertical_step_size(self, sizing: SizingType) -> u32 {
        if sizing == SizingType::ST_RESIZE {
            self.resize_y()
        } else {
            self.fill_y()
        }
    }
}

/// The widget with an ID in a lookup, if it is instantiated.
#[expect(unsafe_code, reason = "reads the lookup under a borrow of its own")]
pub(crate) fn find_widget(
    widget_lookup: *const WidgetLookup,
    index: WidgetID,
) -> Option<WidgetRef> {
    // SAFETY: The lookup belongs to a live window, and the borrow ends with the call.
    unsafe { &*widget_lookup }.find(index)
}

/// The widgets of a lookup in the order of their IDs, each read when it is reached.
#[expect(unsafe_code, reason = "reads the lookup under borrows of its own")]
pub(crate) fn lookup_widgets(
    widget_lookup: *const WidgetLookup,
) -> impl Iterator<Item = WidgetRef> {
    // SAFETY: The lookup belongs to a live window, and each borrow ends with its load.
    (0..).map_while(move |position| unsafe { &*widget_lookup }.at(position))
}

/// `Scrollbar`: the scrollbar part of a scrollbar widget. It holds the address of the whole widget.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollbarRef(pub(crate) WidgetRef);

impl ScrollbarRef {
    record_accessors! {
        self => self.0.as_ptr(), scrollbar;
        /// `GetCount`: number of elements in the list.
        @public both count, store_count: i32;
        /// `GetCapacity`: number of visible elements of the scroll bar.
        @public get cap: i32;
        set cap, store_cap: i32;
        /// `GetPosition`: index of first visible item of the list.
        @public both pos, store_pos: i32;
        /// Distance to scroll, when pressing the buttons or using the wheel.
        both stepsize, store_stepsize: i32;
        /// `IsVertical`: whether the scrollbar is vertical.
        get is_vertical: bool;
    }
}
