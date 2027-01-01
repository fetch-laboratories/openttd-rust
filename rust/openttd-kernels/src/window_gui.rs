/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The record of a window, its handler table, the dimensions of widgets and the special mouse mode
//! (`window_gui.h`). What the window system does with windows is in `window.rs`, their list in
//! `window/list.rs`.
//!
//! C++ makes every window: its `Window` inherits the record, and its constructor and destructor
//! call [`openttd_rust_window_init`] and [`openttd_rust_window_destroy`]. The safety contract: a
//! [`WindowRef`] is used while its window is alive, on the thread that holds the game-state mutex.
//! Each access is one field-sized load or store and forms no reference, so a handler may change
//! the same record. Closing a window frees nothing until the next `InputLoop`, which no handler
//! reaches.

use crate::company_identity::company_colour;
use crate::company_type::{CompanyID, MAX_COMPANIES, Owner};
use crate::game_state::{GameState, ServiceSlot};
use crate::geometry_type::{Dimension, Point, Rect, RectPadding};
use crate::gfx_func::cursor::cursor;
use crate::gfx_func::screen::{add_dirty_block, gui_scale};
use crate::gfx_func::shapes::gfx_fill_rect;
use crate::gfx_func::sprites::get_aligned_position;
use crate::gfx_func::text::{TextStyle, draw_string, get_string_bounding_box};
use crate::gfx_type::{Colours, Fill, FontSize};
use crate::industrytype::NativeVec;
use crate::palette::get_colour_gradient;
use crate::palette_func::ColourShade;
use crate::querystring_gui::{QueryStringRecord, QueryStringRef};
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::sprites::PALETTE_TO_TRANSPARENT;
use crate::strings_func::{get_string, sink_into};
use crate::strings_type::{EncodedString, StringID};
use crate::table::strings::STR_NULL;
use crate::textbuf_type::Textbuf;
use crate::tile_type::TileIndex;
use crate::tilehighlight_type::{ViewportDragDropSelectionProcess, ViewportPlaceMethod};
use crate::vehicle_type::VehicleID;
use crate::viewport_type::{Viewport, ViewportRef};
use crate::widget_type::stacked_zero_size_planes::SZSP_HORIZONTAL;
use crate::widget_type::{
    NWidgetClass, NWidgetPart, ScrollbarRef, WidgetLookup, WidgetRecord, WidgetRef, find_widget,
    lookup_widgets,
};
use crate::window::desc::{WindowDesc, WindowDescRef};
use crate::window::installed::{get_toolbar_maximal_image_size, rust_windows};
use crate::window::list;
use crate::window::rust_window::assert_none_borrowed;
use crate::window_type::{EventState, INVALID_WIDGET, WidgetID, WindowClass, WindowNumber};
use crate::zoom_func::scale_gui_trad;
use openttd_core::impl_enum_bitset;
use std::ffi::c_void;
use std::ptr::NonNull;

/// `FrameFlag`: flags to describe the look of the frame.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameFlag(u8);
impl FrameFlag {
    /// Makes the background transparent if set
    pub const Transparent: Self = Self(0);
    /// Draw border only, no background
    pub const BorderOnly: Self = Self(1);
    /// If set the frame is lowered and the background colour brighter (ie. buttons when pressed)
    pub const Lowered: Self = Self(2);
    /// If set the background is darker, allows for lowered frames with normal background colour
    /// when used with [`FrameFlag::Lowered`] (ie. dropdown boxes)
    pub const Darkened: Self = Self(3);
}

/// `FrameFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameFlags(u8);
impl_enum_bitset!(FrameFlags, FrameFlag, u8; EMPTY, from_element, set, test);

impl FrameFlags {
    /// `clicked ? FrameFlag::Lowered : FrameFlags{}`.
    pub(crate) const fn lowered_if(clicked: bool) -> Self {
        if clicked {
            Self::from_element(FrameFlag::Lowered)
        } else {
            Self::EMPTY
        }
    }
}

/// `WidgetDimensions`: distances used in drawing widgets.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct WidgetDimensions {
    /// Padding around image button image.
    pub imgbtn: RectPadding,
    /// Padding inside inset container.
    pub inset: RectPadding,
    /// Padding inside vertical scrollbar buttons.
    pub vscrollbar: RectPadding,
    /// Padding inside horizontal scrollbar buttons.
    pub hscrollbar: RectPadding,
    /// Bevel thickness, affected by "scaled bevels" game option.
    pub bevel: RectPadding,
    /// Always-scaled bevel thickness.
    pub fullbevel: RectPadding,
    /// Standard padding inside many panels.
    pub framerect: RectPadding,
    /// Padding inside frame with text.
    pub frametext: RectPadding,
    /// Padding of `WWT_MATRIX` items.
    pub matrix: RectPadding,
    /// Padding around image in shadebox widget.
    pub shadebox: RectPadding,
    /// Padding around image in stickybox widget.
    pub stickybox: RectPadding,
    /// Padding around image in debugbox widget.
    pub debugbox: RectPadding,
    /// Padding around image in defsizebox widget.
    pub defsizebox: RectPadding,
    /// Padding around image in resizebox widget.
    pub resizebox: RectPadding,
    /// Padding around image in closebox widget.
    pub closebox: RectPadding,
    /// Padding for text within caption widget.
    pub captiontext: RectPadding,
    /// Padding of drop down list item.
    pub dropdowntext: RectPadding,
    /// Padding of complete drop down list.
    pub dropdownlist: RectPadding,
    /// Spacing for popup warning/information windows.
    pub modalpopup: RectPadding,
    /// Padding for a picker (dock, station, etc) window.
    pub picker: RectPadding,
    /// Padding used for 'sparse' widget window, usually containing multiple frames.
    pub sparse: RectPadding,
    /// Padding used for a resizeable 'sparse' widget window, usually containing multiple frames.
    pub sparse_resize: RectPadding,

    /// Vertical spacing of picker-window widgets.
    pub vsep_picker: i32,
    /// Normal vertical spacing.
    pub vsep_normal: i32,
    /// Normal vertical spacing for 'sparse' widget window.
    pub vsep_sparse: i32,
    /// Wide vertical spacing.
    pub vsep_wide: i32,
    /// Normal horizontal spacing.
    pub hsep_normal: i32,
    /// Wide horizontal spacing.
    pub hsep_wide: i32,
    /// Width of indentation for tree layouts.
    pub hsep_indent: i32,
}

/// A padding, given as the original's initializers give it.
const fn padding(left: u8, top: u8, right: u8, bottom: u8) -> RectPadding {
    RectPadding {
        left,
        top,
        right,
        bottom,
    }
}

impl WidgetDimensions {
    /// `WidgetDimensions::scaled` before anything is scaled.
    const ZERO: Self = Self {
        imgbtn: RectPadding::ZERO,
        inset: RectPadding::ZERO,
        vscrollbar: RectPadding::ZERO,
        hscrollbar: RectPadding::ZERO,
        bevel: RectPadding::ZERO,
        fullbevel: RectPadding::ZERO,
        framerect: RectPadding::ZERO,
        frametext: RectPadding::ZERO,
        matrix: RectPadding::ZERO,
        shadebox: RectPadding::ZERO,
        stickybox: RectPadding::ZERO,
        debugbox: RectPadding::ZERO,
        defsizebox: RectPadding::ZERO,
        resizebox: RectPadding::ZERO,
        closebox: RectPadding::ZERO,
        captiontext: RectPadding::ZERO,
        dropdowntext: RectPadding::ZERO,
        dropdownlist: RectPadding::ZERO,
        modalpopup: RectPadding::ZERO,
        picker: RectPadding::ZERO,
        sparse: RectPadding::ZERO,
        sparse_resize: RectPadding::ZERO,
        vsep_picker: 0,
        vsep_normal: 0,
        vsep_sparse: 0,
        vsep_wide: 0,
        hsep_normal: 0,
        hsep_wide: 0,
        hsep_indent: 0,
    };

    /// `WidgetDimensions::unscaled`: unscaled widget dimensions. C++ has the same constant for its
    /// widget parts.
    pub const UNSCALED: Self = Self {
        imgbtn: padding(1, 1, 1, 1),
        inset: padding(2, 1, 2, 1),
        vscrollbar: padding(2, 3, 2, 3),
        hscrollbar: padding(3, 2, 3, 2),
        bevel: padding(1, 1, 1, 1),
        fullbevel: padding(1, 1, 1, 1),
        framerect: padding(2, 1, 2, 1),
        frametext: padding(6, 6, 6, 6),
        matrix: padding(2, 3, 2, 1),
        shadebox: padding(2, 3, 2, 3),
        stickybox: padding(2, 3, 2, 3),
        debugbox: padding(2, 3, 2, 3),
        defsizebox: padding(2, 3, 2, 3),
        resizebox: padding(2, 2, 2, 2),
        closebox: padding(2, 2, 1, 2),
        captiontext: padding(2, 2, 2, 2),
        dropdowntext: padding(2, 1, 2, 1),
        dropdownlist: padding(1, 2, 1, 2),
        modalpopup: padding(20, 10, 20, 10),
        picker: padding(3, 3, 3, 3),
        sparse: padding(10, 8, 10, 8),
        sparse_resize: padding(10, 8, 10, 0),
        vsep_picker: 1,
        vsep_normal: 2,
        vsep_sparse: 4,
        vsep_wide: 8,
        hsep_normal: 2,
        hsep_wide: 6,
        hsep_indent: 10,
    };

    /// The aspect ratio of a button with an arrow to the left or right.
    pub(crate) const ASPECT_LEFT_RIGHT_BUTTON: f32 = 8.0 / 12.0;
    /// `WidgetDimensions::ASPECT_TOGGLE_SIZE`: aspect ratio of the large/small toggle button.
    pub const ASPECT_TOGGLE_SIZE: f32 = 12.0 / 14.0;

    /// Minimum width of a standard shade box widget.
    pub(crate) const WD_SHADEBOX_WIDTH: u32 = 12;
    /// Minimum width of a standard sticky box widget.
    pub(crate) const WD_STICKYBOX_WIDTH: u32 = 12;
    /// Minimum width of a standard debug box widget.
    pub(crate) const WD_DEBUGBOX_WIDTH: u32 = 12;
    /// Minimum width of a standard defsize box widget.
    pub(crate) const WD_DEFSIZEBOX_WIDTH: u32 = 12;
    /// Minimum width of a resize box widget.
    pub(crate) const WD_RESIZEBOX_WIDTH: u32 = 12;
    /// Minimum width of a close box widget.
    pub(crate) const WD_CLOSEBOX_WIDTH: u32 = 11;
    /// Minimum height of a title bar.
    pub(crate) const WD_CAPTION_HEIGHT: u32 = 14;
    /// Minimum height of a drop down widget.
    pub(crate) const WD_DROPDOWN_HEIGHT: u32 = 12;

    /// `ASPECT_LOCATION`: aspect ratio of a button that scrolls to a location.
    pub const ASPECT_LOCATION: f32 = 12.0 / 14.0;
    /// `ASPECT_RENAME`: aspect ratio of a button that renames.
    pub const ASPECT_RENAME: f32 = 12.0 / 14.0;
    /// `ASPECT_VEHICLE_ICON`: aspect ratio of a button with the icon of a vehicle.
    pub const ASPECT_VEHICLE_ICON: f32 = 15.0 / 12.0;
    /// `ASPECT_UP_DOWN_BUTTON`.
    pub const ASPECT_UP_DOWN_BUTTON: f32 = 11.0 / 12.0;
    /// `ASPECT_VEHICLE_FLAG`.
    pub const ASPECT_VEHICLE_FLAG: f32 = 11.0 / 12.0;
}

/// `WidgetDimensions::scaled`: widget dimensions scaled for current zoom level. C++ reads it in
/// place.
#[unsafe(export_name = "_widget_dimensions_scaled")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static SCALED: GameState<WidgetDimensions> = GameState::new(WidgetDimensions::ZERO);

/// `_toolbar_image_size`: cached dimension of maximal toolbar sprite size.
static TOOLBAR_IMAGE_SIZE: GameState<Dimension> = GameState::new(Dimension {
    width: 0,
    height: 0,
});

/// A copy of `WidgetDimensions::scaled`.
#[inline]
#[expect(unsafe_code, reason = "copies this module's variable")]
pub fn widget_dimensions() -> WidgetDimensions {
    // SAFETY: The module's contract; the copy takes no reference.
    unsafe { SCALED.get().read() }
}

/// The size of the largest image of the toolbars, as [`setup_widget_dimensions`] found it.
#[expect(unsafe_code, reason = "one load of this module's variable")]
pub(crate) fn toolbar_image_size() -> Dimension {
    // SAFETY: The module's contract; the copy takes no reference.
    unsafe { TOOLBAR_IMAGE_SIZE.get().read() }
}

/// `ScaleGUITrad(RectPadding)`: scale a padding at `ZOOM_BASE` (traditional "normal" interface
/// size) to GUI zoom level.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "ScaleGUITrad(RectPadding) casts each side to uint8_t (widget.cpp)"
)]
pub(crate) fn scale_gui_trad_padding(r: RectPadding) -> RectPadding {
    let scale = |value: u8| scale_gui_trad(value.into()) as u8;
    padding(scale(r.left), scale(r.top), scale(r.right), scale(r.bottom))
}

/// `SetupWidgetDimensions`: set up pre-scaled versions of Widget Dimensions.
#[expect(unsafe_code, reason = "stores to this module's variables")]
pub fn setup_widget_dimensions() {
    let unscaled = WidgetDimensions::UNSCALED;
    let scale = scale_gui_trad_padding;
    let scaled = WidgetDimensions {
        imgbtn: scale(unscaled.imgbtn),
        inset: scale(unscaled.inset),
        vscrollbar: scale(unscaled.vscrollbar),
        hscrollbar: scale(unscaled.hscrollbar),
        bevel: if settings_client().gui.scale_bevels.get() {
            scale(unscaled.bevel)
        } else {
            unscaled.bevel
        },
        fullbevel: scale(unscaled.fullbevel),
        framerect: scale(unscaled.framerect),
        frametext: scale(unscaled.frametext),
        matrix: scale(unscaled.matrix),
        shadebox: scale(unscaled.shadebox),
        stickybox: scale(unscaled.stickybox),
        debugbox: scale(unscaled.debugbox),
        defsizebox: scale(unscaled.defsizebox),
        resizebox: scale(unscaled.resizebox),
        closebox: scale(unscaled.closebox),
        captiontext: scale(unscaled.captiontext),
        dropdowntext: scale(unscaled.dropdowntext),
        dropdownlist: scale(unscaled.dropdownlist),
        modalpopup: scale(unscaled.modalpopup),

        vsep_normal: scale_gui_trad(unscaled.vsep_normal),
        vsep_wide: scale_gui_trad(unscaled.vsep_wide),
        hsep_normal: scale_gui_trad(unscaled.hsep_normal),
        hsep_wide: scale_gui_trad(unscaled.hsep_wide),
        hsep_indent: scale_gui_trad(unscaled.hsep_indent),
        // The original scales neither the other paddings nor the other spacings.
        ..widget_dimensions()
    };
    // SAFETY: The module's contract; the store takes no reference.
    unsafe { SCALED.get().write(scaled) };

    let size = get_toolbar_maximal_image_size();
    // SAFETY: As above.
    unsafe { TOOLBAR_IMAGE_SIZE.get().write(size) };
}

/// `DrawFrameRect`: draw frame rectangle.
///
/// `r` is the outside of the frame, `colour` the colour table to use, and `flags` control how to
/// draw the frame.
pub fn draw_frame_rect(r: Rect, colour: Colours, flags: FrameFlags) {
    if flags.test(FrameFlag::Transparent) {
        gfx_fill_rect(r, Fill::Recolour(PALETTE_TO_TRANSPARENT));
        return;
    }
    native_assert!(colour < Colours::COLOUR_END);

    let shade = |shade| Fill::Opaque(get_colour_gradient(colour, shade));
    let dark = shade(ColourShade::SHADE_DARK);
    let medium_dark = shade(ColourShade::SHADE_LIGHT);
    let medium_light = shade(ColourShade::SHADE_LIGHTER);
    let light = shade(ColourShade::SHADE_LIGHTEST);

    let outer = r; // Outside rectangle
    let inner = outer.shrink(widget_dimensions().bevel); // Inside rectangle
    let fill = |left: i32, top: i32, right: i32, bottom: i32, fill: Fill| {
        let area = Rect {
            left,
            top,
            right,
            bottom,
        };
        gfx_fill_rect(area, fill);
    };
    let left_of_inner = inner.left.wrapping_sub(1);
    let above_inner = inner.top.wrapping_sub(1);
    let right_of_inner = inner.right.wrapping_add(1);
    let below_inner = inner.bottom.wrapping_add(1);

    let interior = if flags.test(FrameFlag::Lowered) {
        fill(outer.left, outer.top, left_of_inner, outer.bottom, dark); // Left
        fill(inner.left, outer.top, outer.right, above_inner, dark); // Top
        fill(right_of_inner, inner.top, outer.right, inner.bottom, light); // Right
        fill(inner.left, below_inner, outer.right, outer.bottom, light); // Bottom
        if flags.test(FrameFlag::Darkened) {
            medium_dark
        } else {
            medium_light
        }
    } else {
        fill(outer.left, outer.top, left_of_inner, inner.bottom, light); // Left
        fill(inner.left, outer.top, inner.right, above_inner, light); // Top
        fill(right_of_inner, outer.top, outer.right, inner.bottom, dark); // Right
        fill(outer.left, below_inner, outer.right, outer.bottom, dark); // Bottom
        medium_dark
    };
    if !flags.test(FrameFlag::BorderOnly) {
        gfx_fill_rect(inner, interior);
    }
}

/// `DrawCaption`: draw a caption bar.
///
/// `r` is the rectangle of the bar, `colour` the colour of the window and `owner` its 'owner'. The
/// text of the bar is `str`, drawn in `style`.
pub fn draw_caption(r: Rect, colour: Colours, owner: Owner, str: &[u8], style: TextStyle) {
    let company_owned = owner.base() < MAX_COMPANIES;
    let scaled = widget_dimensions();

    draw_frame_rect(r, colour, FrameFlags::from_element(FrameFlag::BorderOnly));
    let ir = r.shrink(scaled.bevel);
    let mut flags = FrameFlags::from_element(FrameFlag::Lowered).set(FrameFlag::Darkened);
    if company_owned {
        flags = flags.set(FrameFlag::BorderOnly);
    }
    draw_frame_rect(ir, colour, flags);

    if company_owned {
        let colour = company_colour(CompanyID::from_base(owner.base()));
        gfx_fill_rect(
            ir.shrink(scaled.bevel),
            Fill::Opaque(get_colour_gradient(colour, ColourShade::SHADE_NORMAL)),
        );
    }

    if str.is_empty() {
        return;
    }

    // The original measures the text in the normal font, whichever one it draws, and leaves the
    // left space of a caption on both sides.
    let d = get_string_bounding_box(str, FontSize::FS_NORMAL);
    let p = get_aligned_position(r, d, style.align);
    let space = i32::from(scaled.captiontext.left);
    let (left, right) = (r.left.wrapping_add(space), r.right.wrapping_sub(space));
    draw_string(left, right, p.y, str, style);
}

/// `_scroller_click_timeout`: how long a held arrow of a scrollbar waits until it scrolls again.
static SCROLLER_CLICK_TIMEOUT: GameState<u8> = GameState::new(0);

/// `_window_highlight_colour`: if false, highlight is white, otherwise the by the widget defined
/// colour.
static WINDOW_HIGHLIGHT_COLOUR: GameState<bool> = GameState::new(false);

/// How the mouse took hold of the bar of a scrollbar.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ScrollbarDrag {
    /// `_cursorpos_drag_start`: where the mouse was.
    pub(crate) cursor_start: Point,
    /// `_scrollbar_start_pos`: where the bar was.
    pub(crate) start_pos: i32,
    /// `_scrollbar_size`: how far the bar can move.
    pub(crate) size: i32,
}

/// The dragged scrollbar.
static SCROLLBAR_DRAG: GameState<ScrollbarDrag> = GameState::new(ScrollbarDrag {
    cursor_start: Point { x: 0, y: 0 },
    start_pos: 0,
    size: 0,
});

/// `_scroller_click_timeout`.
#[expect(unsafe_code, reason = "one load of the module's static")]
pub(crate) fn scroller_click_timeout() -> u8 {
    // SAFETY: The module's contract.
    unsafe { SCROLLER_CLICK_TIMEOUT.get().read() }
}

/// `_scroller_click_timeout = timeout`.
#[expect(unsafe_code, reason = "one store of the module's static")]
pub(crate) fn set_scroller_click_timeout(timeout: u8) {
    // SAFETY: The module's contract.
    unsafe { SCROLLER_CLICK_TIMEOUT.get().write(timeout) };
}

/// Take hold of the bar of a scrollbar at the mouse.
#[expect(unsafe_code, reason = "one store of the module's static")]
pub(crate) fn start_scrollbar_drag(start_pos: i32, size: i32) {
    let drag = ScrollbarDrag {
        cursor_start: cursor().pos.get(),
        start_pos,
        size,
    };
    // SAFETY: The module's contract.
    unsafe { SCROLLBAR_DRAG.get().write(drag) };
}

/// How the mouse holds the bar of a scrollbar.
#[expect(unsafe_code, reason = "one load of the module's static")]
pub(crate) fn scrollbar_drag() -> ScrollbarDrag {
    // SAFETY: The module's contract.
    unsafe { SCROLLBAR_DRAG.get().read() }
}

/// `_window_highlight_colour`.
#[expect(unsafe_code, reason = "one load of the module's static")]
pub(crate) fn window_highlight_colour() -> bool {
    // SAFETY: The module's contract.
    unsafe { WINDOW_HIGHLIGHT_COLOUR.get().read() }
}

/// `_window_highlight_colour = colour`.
#[expect(unsafe_code, reason = "one store of the module's static")]
pub(crate) fn set_window_highlight_colour(colour: bool) {
    // SAFETY: The module's contract.
    unsafe { WINDOW_HIGHLIGHT_COLOUR.get().write(colour) };
}

/// `SortButtonState`: state of a sort direction button.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SortButtonState(u8);
impl SortButtonState {
    /// Do not sort (with this button).
    pub const SBS_OFF: Self = Self(0);
    /// Sort ascending.
    pub const SBS_DOWN: Self = Self(1);
    /// Sort descending.
    pub const SBS_UP: Self = Self(2);
}

/// `Window::SortButtonWidth`: get width of up/down arrow of sort button state.
#[must_use]
pub fn sort_button_width() -> u32 {
    crate::widget::get_vertical_dimension().width + 1
}

/// `WindowFlags`: window flags.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowFlags(u16);
impl_enum_bitset!(WindowFlags, WindowFlag, u16; test, set, reset, flip);

/// `WindowFlag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowFlag(u8);

impl WindowFlag {
    /// Window timeout counter.
    pub const Timeout: Self = Self(0);
    /// Window is being dragged.
    pub const Dragging: Self = Self(1);
    /// Window is being resized towards the right.
    pub const SizingRight: Self = Self(2);
    /// Window is being resized towards the left.
    pub const SizingLeft: Self = Self(3);
    /// Window is made sticky by user
    pub const Sticky: Self = Self(4);
    /// Window does not do autoscroll.
    pub const DisableVpScroll: Self = Self(5);
    /// Window white border counter bit mask.
    pub const WhiteBorder: Self = Self(6);
    /// Window has a widget that has a highlight.
    pub const Highlighted: Self = Self(7);
    /// Window is centered and shall stay centered after `ReInit`.
    pub const Centred: Self = Self(8);
}

/// `WHITE_BORDER_DURATION`: the initial timeout value for `WindowFlag::WhiteBorder`.
const WHITE_BORDER_DURATION: u8 = 3;
/// `TIMEOUT_DURATION`: the initial timeout value for `WindowFlag::Timeout`.
pub(crate) const TIMEOUT_DURATION: u8 = 7;

/// The address of a C++ `Window`, or null. C++ compares and follows it, so it is not the record's,
/// which `Window` has behind its vtable pointer. Only this type converts between the two.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeWindow(*mut c_void);

impl NativeWindow {
    /// `nullptr`.
    pub(crate) const NULL: Self = Self(std::ptr::null_mut());
    /// Where `Window` has its record: right behind the vtable pointer. `CheckAbi_window` compares.
    const RECORD_OFFSET: usize = size_of::<*const ()>();

    /// The address of a window, or null for none.
    pub(crate) fn from_window(w: Option<WindowRef>) -> Self {
        w.map_or(Self::NULL, |w| {
            Self(w.as_ptr().wrapping_byte_sub(Self::RECORD_OFFSET).cast())
        })
    }

    /// The window at the address, or none for null.
    pub(crate) fn window(self) -> Option<WindowRef> {
        if self == Self::NULL {
            return None;
        }
        let record = self.0.wrapping_byte_add(Self::RECORD_OFFSET);
        WindowRef::from_ptr(record.cast())
    }
}

/// `Window::querystrings`: the query strings of the edit boxes of a window by widget ID, in the
/// order of the IDs.
#[repr(C)]
#[derive(Debug)]
pub struct QueryStrings {
    /// The entries, sorted by ID.
    entries: NativeVec<QueryStringEntry>,
}

impl QueryStrings {
    /// A window without edit boxes.
    const fn new() -> Self {
        Self {
            entries: NativeVec::new(),
        }
    }

    /// `querystrings[index]`: the place of the query string, which is null when it is new.
    fn entry(&mut self, index: WidgetID) -> &mut *mut QueryStringRecord {
        let found = self
            .entries
            .binary_search_by_key(&index, |entry| entry.first);
        let position = found.unwrap_or_else(|position| {
            let entry = QueryStringEntry {
                first: index,
                second: std::ptr::null_mut(),
            };
            self.entries.insert(position, entry);
            position
        });
        &mut self.entries[position].second
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "QueryStrings" ["window"] => QueryStrings { entries => items };
    "WidgetDimensions" ["widget"] => WidgetDimensions {
        imgbtn, inset, vscrollbar, hscrollbar, bevel, fullbevel, framerect, frametext, matrix,
        shadebox, stickybox, debugbox, defsizebox, resizebox, closebox, captiontext, dropdowntext,
        dropdownlist, modalpopup, picker, sparse, sparse_resize, vsep_picker, vsep_normal,
        vsep_sparse, vsep_wide, hsep_normal, hsep_wide, hsep_indent
    };
}

crate::abi::shared_records! {
    fn abi_record;
    /// `ResizeInfo`: data structure for resizing a window.
    #[derive(Clone, Copy, Debug)]
    "ResizeInfo" ["window"] => pub struct ResizeInfo {
        /// Step-size of width resize changes
        pub step_width: u32,
        /// Step-size of height resize changes
        pub step_height: u32,
    }
    /// The members of a `Window` that Rust owns. The record ends without padding: compilers differ
    /// in whether a derived class may use it.
    #[derive(Debug)]
    "OpenTTDWindow" ["window"] => pub struct WindowRecord {
        /// The window in front of this one in the list, which every walk reads.
        pub z_next: *mut WindowRecord => "OpenTTDWindow *",
        /// Window class
        pub window_class: WindowClass => "WindowClass",
        /// Whether the window is closed. It keeps its place in the list until it is freed, but no
        /// walk finds it.
        pub closed: bool,
        /// Set if window has been resized.
        pub scheduled_resize: bool,
        /// Window number within the window class
        pub window_number: WindowNumber => "WindowNumber",
        /// The window behind this one in the list.
        pub z_previous: *mut WindowRecord => "OpenTTDWindow *",
        /// The callbacks of the window.
        pub handler: *const WindowHandlerTable => "const OpenTTDWindowHandler *",
        /// Currently focused nested widget, or null if no nested widget has focus.
        pub nested_focus: *const WidgetRecord => "const NWidgetCore *",
        /// Root of the nested tree, which the window owns.
        pub nested_root: *mut WidgetRecord => "NWidgetBase *",
        /// Indexed access to the nested widget tree. Do not access directly, use
        /// [`WindowRef::widget`] instead.
        pub widget_lookup: WidgetLookup => "WidgetLookup",
        /// Selection widget (`NWID_SELECTION`) to use for shading the window. If null, window
        /// cannot shade.
        pub shade_select: *mut WidgetRecord => "NWidgetStacked *",
        /// Pointer to viewport data, if present. Rust allocates and drops an `OwnedViewport`
        /// whose `ViewportRecord` sits at offset 0.
        pub viewport: *mut Viewport => "ViewportRecord *",
        /// `QueryString` associated to `WWT_EDITBOX` widgets.
        pub querystrings: QueryStrings => "QueryStrings",
        /// Data of scheduled `OnInvalidateData()` calls.
        pub scheduled_invalidation_data: NativeVec<i32> => "RustVector<int32_t>",
        /// Window description
        pub window_desc: *mut WindowDesc => "OpenTTDWindowDesc *",
        /// Parent window.
        pub parent: NativeWindow => "Window *",
        /// The own data of a window that is Rust (`window/rust_window.rs`), or null.
        pub state: *mut c_void,
        /// Scale of this window -- used to determine how to resize.
        pub scale: i32,
        /// x position of left edge of the window
        pub left: i32,
        /// y position of top edge of the window
        pub top: i32,
        /// width of the window (number of pixels to the right in x direction)
        pub width: i32,
        /// Height of the window (number of pixels down in y direction)
        pub height: i32,
        /// Resize information
        pub resize: ResizeInfo,
        /// Last known unshaded size (only valid while shaded).
        pub unshaded_size: Dimension => "Dimension",
        /// ID of current mouse capture widget (e.g. dragged scrollbar). `INVALID_WIDGET` if no
        /// widget has mouse capture.
        pub mouse_capture_widget: WidgetID,
        /// Window flags
        pub flags: WindowFlags => "WindowFlags",
        /// Timer value of the `WindowFlag::Timeout` for flags.
        pub timeout_timer: u8,
        /// Timer value of the `WindowFlag::WhiteBorder` for flags.
        pub white_border_timer: u8,
        /// The owner of the content shown in this window. Company colour is acquired from this
        /// variable.
        pub owner: Owner => "Owner",
        /// In place of padding.
        pub unused: [u8; 3],
    }
    /// An entry of [`QueryStrings`], with the names of a `std::map`'s.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDQueryStringEntry" ["querystring"] => pub struct QueryStringEntry {
        /// The index of the edit box.
        pub first: WidgetID,
        /// Its query string.
        pub second: *mut QueryStringRecord => "QueryString *",
    }
    /// The size of a widget, as `UpdateWidgetSize` gets and changes it.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDWidgetSize" ["window"] => pub struct WidgetSize {
        /// Size of the widget.
        pub size: Dimension => "Dimension",
        /// Recommended amount of space between the widget content and the widget edge.
        pub padding: Dimension => "Dimension",
        /// Fill step of the widget.
        pub fill: Dimension => "Dimension",
        /// Resize step of the widget.
        pub resize: Dimension => "Dimension",
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The callbacks of a kind of window. Each entry takes the window first. There is one table
    /// for all windows of C++, whose entries make the virtual calls.
    "OpenTTDWindowHandler" ["window_gui"] => pub struct WindowHandlerTable {
        /// `Close(data)`.
        pub close: extern "C" fn(*mut WindowRecord, i32),
        /// Delete the window, with its record.
        pub destroy: extern "C" fn(*mut WindowRecord),
        /// `DrawWidget(r, widget)`.
        pub draw_widget: extern "C" fn(*const WindowRecord, *const Rect, WidgetID),
        /// `FindWindowPlacementAndResize(def_width, def_height, allow_resize)`.
        pub find_window_placement_and_resize: extern "C" fn(*mut WindowRecord, i32, i32, u8),
        /// `GetCaretPosition()`, whose result goes to the last two: `x` and `y`.
        pub get_caret_position: extern "C" fn(*const WindowRecord, *mut i32, *mut i32),
        /// `GetWidgetString(widget, stringid)`, whose bytes go to the sink.
        pub get_widget_string: extern "C" fn(*const WindowRecord, WidgetID, StringID, extern "C" fn(*mut c_void, *const u8, usize), *mut c_void),
        /// `InsertTextString(wid, str, marked, caret)`, with null for no `caret`.
        pub insert_text_string: extern "C" fn(*mut WindowRecord, WidgetID, ByteSpan, u8, *const usize),
        /// `IsNewGRFInspectable()`.
        pub is_newgrf_inspectable: extern "C" fn(*const WindowRecord) -> u8,
        /// `OnClick(pt, widget, click_count)`.
        pub on_click: extern "C" fn(*mut WindowRecord, Point, WidgetID, i32),
        /// `OnCTRLStateChange()`.
        pub on_ctrl_state_change: extern "C" fn(*mut WindowRecord) -> EventState,
        /// `OnDragDrop(pt, widget)`.
        pub on_drag_drop: extern "C" fn(*mut WindowRecord, Point, WidgetID),
        /// `OnDropdownClose(pt, widget, index, click_result, instant_close)`.
        pub on_dropdown_close: extern "C" fn(*mut WindowRecord, Point, WidgetID, i32, i32, u8),
        /// `OnDropdownSelect(widget, index, click_result)`.
        pub on_dropdown_select: extern "C" fn(*mut WindowRecord, WidgetID, i32, i32),
        /// `OnEditboxChanged(widget)`.
        pub on_editbox_changed: extern "C" fn(*mut WindowRecord, WidgetID),
        /// `OnFocus()`.
        pub on_focus: extern "C" fn(*mut WindowRecord),
        /// `OnFocusLost(closing)`.
        pub on_focus_lost: extern "C" fn(*mut WindowRecord, u8),
        /// `OnGameTick()`.
        pub on_game_tick: extern "C" fn(*mut WindowRecord),
        /// `OnHotkey(hotkey)`.
        pub on_hotkey: extern "C" fn(*mut WindowRecord, i32) -> EventState,
        /// `OnInit()`.
        pub on_init: extern "C" fn(*mut WindowRecord),
        /// `OnInitialPosition(sm_width, sm_height, window_number)`, whose result goes to the
        /// last two: `x` and `y`.
        pub on_initial_position: extern "C" fn(*mut WindowRecord, i16, i16, i32, *mut i32, *mut i32),
        /// `OnInvalidateData(data, gui_scope)`.
        pub on_invalidate_data: extern "C" fn(*mut WindowRecord, i32, u8),
        /// `OnKeyPress(key, keycode)`.
        pub on_key_press: extern "C" fn(*mut WindowRecord, u32, u16) -> EventState,
        /// `OnMouseDrag(pt, widget)`.
        pub on_mouse_drag: extern "C" fn(*mut WindowRecord, Point, WidgetID),
        /// `OnMouseLoop()`.
        pub on_mouse_loop: extern "C" fn(*mut WindowRecord),
        /// `OnMouseOver(pt, widget)`.
        pub on_mouse_over: extern "C" fn(*mut WindowRecord, Point, WidgetID),
        /// `OnMouseWheel(wheel, widget)`.
        pub on_mouse_wheel: extern "C" fn(*mut WindowRecord, i32, WidgetID),
        /// `OnPaint()`.
        pub on_paint: extern "C" fn(*mut WindowRecord),
        /// `OnPlaceDrag(select_method, select_proc, pt)`.
        pub on_place_drag: extern "C" fn(*mut WindowRecord, u8, u8, Point),
        /// `OnPlaceMouseUp(select_method, select_proc, pt, start_tile, end_tile)`.
        pub on_place_mouse_up: extern "C" fn(*mut WindowRecord, u8, u8, Point, u32, u32),
        /// `OnPlaceObject(pt, tile)`.
        pub on_place_object: extern "C" fn(*mut WindowRecord, Point, u32),
        /// `OnPlaceObjectAbort()`.
        pub on_place_object_abort: extern "C" fn(*mut WindowRecord),
        /// `OnPlacePresize(pt, tile)`.
        pub on_place_presize: extern "C" fn(*mut WindowRecord, Point, u32),
        /// `OnQueryTextFinished(str)`, with null when the user cancelled.
        pub on_query_text_finished: extern "C" fn(*mut WindowRecord, *const ByteSpan),
        /// `OnRealtimeTick(delta_ms)`.
        pub on_realtime_tick: extern "C" fn(*mut WindowRecord, u32),
        /// `OnResize()`.
        pub on_resize: extern "C" fn(*mut WindowRecord),
        /// `OnRightClick(pt, widget)`.
        pub on_right_click: extern "C" fn(*mut WindowRecord, Point, WidgetID) -> u8,
        /// `OnScroll(delta)`.
        pub on_scroll: extern "C" fn(*mut WindowRecord, Point),
        /// `OnScrollbarScroll(widget)`.
        pub on_scrollbar_scroll: extern "C" fn(*mut WindowRecord, WidgetID),
        /// `OnTimeout()`.
        pub on_timeout: extern "C" fn(*mut WindowRecord),
        /// `OnTooltip(pt, widget, close_cond)`.
        pub on_tooltip: extern "C" fn(*mut WindowRecord, Point, WidgetID, u8) -> u8,
        /// `OnVehicleSelect(v)`, with the ID of the vehicle.
        pub on_vehicle_select: extern "C" fn(*mut WindowRecord, u32) -> u8,
        /// `OnVehicleSelect(begin, end)`, with the IDs of the vehicles and their number.
        pub on_vehicles_select: extern "C" fn(*mut WindowRecord, *const VehicleID, usize) -> u8,
        /// `ShowNewGRFInspectWindow()`.
        pub show_newgrf_inspect_window: extern "C" fn(*const WindowRecord),
        /// `UpdateWidgetSize(widget, size, padding, fill, resize)`.
        pub update_widget_size: extern "C" fn(*mut WindowRecord, WidgetID, *mut WidgetSize),
    }
    /// What the window system calls in C++, apart from windows.
    "OpenTTDWindowSystemServices" ["window_gui"] => pub struct Services {
        /// Call the function of a part of type `WPT_FUNCTION`. Rust owns the widget that it
        /// returns, or gets null.
        pub make_function_widget: extern "C" fn(*const NWidgetPart) -> *mut WidgetRecord,
        /// `ProcessPendingPerformanceMeasurements()`.
        pub process_pending_performance_measurements: extern "C" fn(),
    }
}

/// `SpecialMouseMode`: mouse modes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SpecialMouseMode(u8);
crate::enum_type::impl_underlying!(SpecialMouseMode, u8; to_underlying);
impl SpecialMouseMode {
    /// No special mouse mode.
    pub const WSM_NONE: Self = Self(0);
    /// Drag&drop an object.
    pub const WSM_DRAGDROP: Self = Self(1);
    /// Sizing mode.
    pub const WSM_SIZING: Self = Self(2);
    /// Presizing mode (docks, tunnels).
    pub const WSM_PRESIZE: Self = Self(3);
    /// Dragging mode (trees).
    pub const WSM_DRAGGING: Self = Self(4);
}

/// `_special_mouse_mode`: mode of the mouse, which C++ reads.
#[expect(unsafe_code, reason = "exports the storage under its C++ name")]
#[unsafe(export_name = "_special_mouse_mode")]
static SPECIAL_MOUSE_MODE: GameState<SpecialMouseMode> = GameState::new(SpecialMouseMode::WSM_NONE);

/// `_special_mouse_mode`.
#[expect(unsafe_code, reason = "one load of the module's static")]
#[must_use]
pub fn special_mouse_mode() -> SpecialMouseMode {
    // SAFETY: The module's contract.
    unsafe { SPECIAL_MOUSE_MODE.get().read() }
}

/// `_special_mouse_mode = mode`.
#[expect(unsafe_code, reason = "one store of the module's static")]
pub(crate) fn set_special_mouse_mode(mode: SpecialMouseMode) {
    // SAFETY: The module's contract.
    unsafe { SPECIAL_MOUSE_MODE.get().write(mode) }
}

/// `TooltipCloseCondition`: how a tip is closed.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TooltipCloseCondition(u8);
crate::enum_type::impl_underlying!(TooltipCloseCondition, u8; to_underlying, from_underlying);
impl TooltipCloseCondition {
    /// The tip goes when the right button does.
    pub const TCC_RIGHT_CLICK: Self = Self(0);
    /// The tip goes when the mouse no longer rests.
    pub const TCC_HOVER: Self = Self(1);
    /// The tip goes when the mouse leaves the viewport.
    pub const TCC_EXIT_VIEWPORT: Self = Self(3);
}

/// `GuiShowTooltips` (`misc_gui.cpp`): shows a tooltip. `parent` is the window this tooltip is
/// related to, if there is one, and `text` an encoded string.
pub fn gui_show_tooltips(
    parent: Option<WindowRef>,
    text: &EncodedString,
    close_tooltip: TooltipCloseCondition,
) {
    (rust_windows().gui_show_tooltips)(parent, text, close_tooltip);
}

pub(crate) static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: Bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

/// The widget that the function of a part of type `WPT_FUNCTION` makes, if it makes one.
pub(crate) fn make_function_widget(part: &NWidgetPart) -> Option<WidgetRef> {
    WidgetRef::from_ptr((services().make_function_widget)(part))
}

impl WindowRecord {
    /// A window with the original's initial values of all members.
    pub(crate) fn new(handler: *const WindowHandlerTable, window_desc: *mut WindowDesc) -> Self {
        Self {
            z_next: std::ptr::null_mut(),
            window_class: WindowClass::WC_NONE,
            closed: false,
            scheduled_resize: false,
            window_number: WindowNumber::from_base(0),
            z_previous: std::ptr::null_mut(),
            handler,
            nested_focus: std::ptr::null(),
            nested_root: std::ptr::null_mut(),
            widget_lookup: WidgetLookup::new(),
            shade_select: std::ptr::null_mut(),
            viewport: std::ptr::null_mut(),
            querystrings: QueryStrings::new(),
            scheduled_invalidation_data: NativeVec::new(),
            window_desc,
            parent: NativeWindow::NULL,
            state: std::ptr::null_mut(),
            scale: gui_scale(),
            left: 0,
            top: 0,
            width: 0,
            height: 0,
            resize: ResizeInfo {
                step_width: 0,
                step_height: 0,
            },
            unshaded_size: Dimension {
                width: 0,
                height: 0,
            },
            mouse_capture_widget: INVALID_WIDGET,
            flags: WindowFlags(0),
            timeout_timer: 0,
            white_border_timer: 0,
            owner: Owner::INVALID_OWNER,
            unused: [0; 3],
        }
    }
}

/// A live window. It is a plain address: a copy of it owns nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowRef(NonNull<WindowRecord>);

impl WindowRef {
    /// The window at an address, which is not null.
    ///
    /// # Panics
    /// The address is null.
    #[must_use]
    pub const fn new(window: *mut WindowRecord) -> Self {
        Self::from_ptr(window).expect("a widget is sized, drawn and clicked in a window")
    }

    /// The window at an address, or none for null.
    #[must_use]
    pub const fn from_ptr(window: *mut WindowRecord) -> Option<Self> {
        match NonNull::new(window) {
            Some(window) => Some(Self(window)),
            None => None,
        }
    }

    /// The address of the record.
    #[must_use]
    pub const fn as_ptr(self) -> *mut WindowRecord {
        self.0.as_ptr()
    }

    /// `static_cast<CompanyID>(this->window_number)`: the company this window displays.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "static_cast<CompanyID>(this->window_number)"
    )]
    #[must_use]
    pub fn company_number(self) -> CompanyID {
        CompanyID::from_base(self.window_number().base() as u8)
    }

    record_accessors! {
        self => self.0.as_ptr();
        /// x position of left edge of the window
        @public both left, set_left: i32;
        /// y position of top edge of the window
        @public both top, set_top: i32;
        /// width of the window (number of pixels to the right in x direction)
        @public both width, set_width: i32;
        /// Height of the window (number of pixels down in y direction)
        @public both height, set_height: i32;
        /// Window number within the window class
        @public both window_number, set_window_number: WindowNumber;
        /// Window class
        @public both window_class, set_window_class: WindowClass;
        /// Window flags
        @public both flags, set_flags: WindowFlags;
        /// Set if window has been resized.
        both scheduled_resize, set_scheduled_resize: bool;
        /// The owner of the content shown in this window.
        @public both owner, set_owner: Owner;
        /// ID of current mouse capture widget (e.g. dragged scrollbar). `INVALID_WIDGET` if no
        /// widget has mouse capture.
        @public both mouse_capture_widget, set_mouse_capture_widget: WidgetID;
        /// Scale of this window -- used to determine how to resize.
        both scale, set_scale: i32;
        /// Resize information
        @public both resize, set_resize: ResizeInfo;
        /// Last known unshaded size (only valid while shaded).
        both unshaded_size, set_unshaded_size: Dimension;
        /// Timer value of the `WindowFlag::Timeout` for flags.
        @public both timeout_timer, set_timeout_timer: u8;
        /// Timer value of the `WindowFlag::WhiteBorder` for flags.
        both white_border_timer, set_white_border_timer: u8;
        /// The own data of a window that is Rust, or null.
        both state, set_state: *mut c_void;
        @private get handler: *const WindowHandlerTable;
        @private get nested_root: *mut WidgetRecord;
    }

    /// The callbacks of the window. Whoever takes them is about to enter it.
    #[expect(unsafe_code, reason = "borrows a table of the process")]
    fn callbacks(self) -> &'static WindowHandlerTable {
        assert_none_borrowed();
        // SAFETY: The constructor of the window stored the address of a static table.
        unsafe { &*self.handler() }
    }

    /// `GetWidget`: get the nested widget with a number from the nested widget tree, if it is
    /// instantiated.
    #[expect(unsafe_code, reason = "names a member of the live record")]
    #[must_use]
    pub fn widget(self, widnum: WidgetID) -> Option<WidgetRef> {
        // SAFETY: The module's contract; naming the member forms no reference.
        find_widget(unsafe { &raw const (*self.as_ptr()).widget_lookup }, widnum)
    }

    /// `GetWidget<NWidgetViewport>`: the widget of the window's viewport, which has the number
    /// `widnum`.
    ///
    /// # Panics
    /// The window has no such widget.
    #[must_use]
    pub fn viewport_widget(self, widnum: WidgetID) -> WidgetRef {
        let widget = self.widget(widnum).expect("the window has the widget");
        native_assert!(widget.widget_class() == NWidgetClass::Viewport);
        widget
    }

    /// `GetScrollbar`: return the scrollbar to a widget index.
    ///
    /// # Panics
    /// The window has no such widget.
    #[must_use]
    pub fn scrollbar(self, widnum: WidgetID) -> ScrollbarRef {
        let widget = self.widget(widnum).expect("the window has the scrollbar");
        native_assert!(widget.widget_class() == NWidgetClass::Scrollbar);
        ScrollbarRef(widget)
    }

    /// `GetWidget<NWidgetCore>`, of a widget that the window has.
    ///
    /// # Panics
    /// The window has no such widget.
    #[must_use]
    pub fn core_widget(self, widnum: WidgetID) -> WidgetRef {
        let widget = self.widget(widnum).expect("the window has the widget");
        native_assert!(widget.widget_class().is_core());
        widget
    }

    /// The widgets that have an ID, in the order of the IDs.
    #[expect(unsafe_code, reason = "names a member of the live record")]
    pub(crate) fn widgets(self) -> impl Iterator<Item = WidgetRef> {
        // SAFETY: The module's contract; naming the member forms no reference.
        lookup_widgets(unsafe { &raw const (*self.as_ptr()).widget_lookup })
    }

    /// The root of the nested tree.
    pub(crate) fn root(self) -> Option<WidgetRef> {
        WidgetRef::from_ptr(self.nested_root())
    }

    /// `w->nested_focus`: the nested widget that has the focus in this window, if one has.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    #[must_use]
    pub fn nested_focus(self) -> Option<WidgetRef> {
        WidgetRef::from_ptr(read_field!(self.as_ptr(), nested_focus).cast_mut())
    }

    /// `IsWidgetFocused`: check if the given widget has focus within this window.
    #[must_use]
    pub fn is_widget_focused(self, widget: WidgetID) -> bool {
        self.nested_focus()
            .is_some_and(|focused| focused.index() == widget)
    }

    /// `w->nested_focus = widget`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_nested_focus(self, widget: Option<WidgetRef>) {
        let widget = widget.map_or(std::ptr::null(), |widget| widget.as_ptr().cast_const());
        write_field!(self.as_ptr(), nested_focus, widget);
    }

    /// `w->parent`: the parent window, if there is one.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    #[must_use]
    pub fn parent(self) -> Option<Self> {
        read_field!(self.as_ptr(), parent).window()
    }

    /// `w->parent = parent`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub fn set_parent(self, parent: Option<Self>) {
        write_field!(self.as_ptr(), parent, NativeWindow::from_window(parent));
    }

    /// `w->window_desc`: window description.
    ///
    /// # Panics
    /// The window has no description.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    #[must_use]
    pub fn window_desc(self) -> WindowDescRef {
        WindowDescRef::from_ptr(read_field!(self.as_ptr(), window_desc))
            .expect("every window has a description")
    }

    /// `w->nested_root = root`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_nested_root(self, root: WidgetRef) {
        write_field!(self.as_ptr(), nested_root, root.as_ptr());
    }

    /// `w->shade_select`: the selection widget to use for shading the window, if it can shade.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn shade_select(self) -> Option<WidgetRef> {
        WidgetRef::from_ptr(read_field!(self.as_ptr(), shade_select))
    }

    /// `w->shade_select = select`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_shade_select(self, select: Option<WidgetRef>) {
        let select = select.map_or(std::ptr::null_mut(), WidgetRef::as_ptr);
        write_field!(self.as_ptr(), shade_select, select);
    }

    /// `&w->widget_lookup`.
    #[expect(unsafe_code, reason = "names a member of the live record")]
    pub(crate) fn widget_lookup(self) -> *mut WidgetLookup {
        // SAFETY: The module's contract; naming the member forms no reference.
        unsafe { &raw mut (*self.as_ptr()).widget_lookup }
    }

    /// `SetWhiteBorder`: set the white border flag of the window and initiate the timer.
    pub(crate) fn set_white_border(self) {
        self.set_flags(self.flags().set(WindowFlag::WhiteBorder));
        self.set_white_border_timer(WHITE_BORDER_DURATION);
    }

    /// `SetTimeout`: set the timeout flag of the window and initiate the timer.
    pub fn set_timeout(self) {
        self.set_flags(self.flags().set(WindowFlag::Timeout));
        self.set_timeout_timer(TIMEOUT_DURATION);
    }

    /// `UpdateQueryStringSize`: update size of all query strings of this window.
    pub(crate) fn update_query_string_size(self) {
        let entries = (0..).map_while(|position| self.query_string_at(position));
        for query in entries.filter_map(|entry| QueryStringRef::from_ptr(entry.second)) {
            query.with_text(Textbuf::update_size);
        }
    }

    /// The entry of `w->querystrings` at a position, if there are that many.
    #[expect(unsafe_code, reason = "loads one entry of a member")]
    pub(crate) fn query_string_at(self, position: usize) -> Option<QueryStringEntry> {
        // SAFETY: The module's contract; the borrow ends with the load.
        unsafe { &(*self.as_ptr()).querystrings.entries }
            .get(position)
            .copied()
    }

    /// `w->querystrings[widget] = query`.
    #[expect(unsafe_code, reason = "changes a member under a borrow of its own")]
    pub(crate) fn set_query_string_entry(self, widget: WidgetID, query: *mut QueryStringRecord) {
        // SAFETY: As for `clear_querystrings`.
        *unsafe { &mut (*self.as_ptr()).querystrings }.entry(widget) = query;
    }

    /// `w->querystrings.clear()`.
    #[expect(unsafe_code, reason = "changes a member under a borrow of its own")]
    pub(crate) fn clear_querystrings(self) {
        // SAFETY: The module's contract; the borrow ends with the call, which enters no other code.
        unsafe { &mut (*self.as_ptr()).querystrings.entries }.clear();
    }

    /// `w->scheduled_invalidation_data.push_back(data)`.
    #[expect(unsafe_code, reason = "changes a member under a borrow of its own")]
    pub(crate) fn push_scheduled_invalidation(self, data: i32) {
        // SAFETY: As for `clear_querystrings`.
        unsafe { &mut (*self.as_ptr()).scheduled_invalidation_data }.push(data);
    }

    /// `w->scheduled_invalidation_data.clear()`.
    #[expect(unsafe_code, reason = "changes a member under a borrow of its own")]
    pub(crate) fn clear_scheduled_invalidations(self) {
        // SAFETY: As for `clear_querystrings`.
        unsafe { &mut (*self.as_ptr()).scheduled_invalidation_data }.clear();
    }

    /// `w->scheduled_invalidation_data.size()`.
    #[expect(unsafe_code, reason = "loads one element of a member")]
    pub(crate) fn scheduled_invalidations(self) -> usize {
        // SAFETY: The module's contract; naming the member forms no reference.
        unsafe { NativeVec::raw_parts(&raw const (*self.as_ptr()).scheduled_invalidation_data) }.1
    }

    /// `w->scheduled_invalidation_data[position]`, if there are that many.
    #[expect(unsafe_code, reason = "loads one element of a member")]
    pub(crate) fn scheduled_invalidation(self, position: usize) -> Option<i32> {
        // SAFETY: As for `scheduled_invalidations`, and the element is one of those counted.
        unsafe {
            let (data, count) =
                NativeVec::raw_parts(&raw const (*self.as_ptr()).scheduled_invalidation_data);
            (position < count).then(|| data.add(position).read())
        }
    }

    /// `IsShaded`: is window shaded currently?
    #[must_use]
    pub fn is_shaded(self) -> bool {
        self.shade_select()
            .is_some_and(|select| select.shown_plane() == SZSP_HORIZONTAL)
    }

    /// `DrawWidget`: draw the contents of a nested widget in its rectangle `r`.
    pub fn draw_widget(self, r: Rect, widget: WidgetID) {
        (self.callbacks().draw_widget)(self.as_ptr(), &raw const r, widget);
    }

    /// Draw the edit box of a widget, if the window has one there.
    pub(crate) fn draw_edit_box(self, widget: WidgetID) {
        if let Some(query) = self.query_string(widget) {
            query.draw_edit_box(self, widget);
        }
    }

    /// `GetCaretPosition`: get the current caret position if an edit box has the focus.
    #[cfg(all(windows, not(openttd_dedicated)))]
    pub(crate) fn get_caret_position(self) -> Point {
        let mut pt = Point { x: 0, y: 0 };
        let get = self.callbacks().get_caret_position;
        get(self.as_ptr(), &raw mut pt.x, &raw mut pt.y);
        pt
    }

    /// `InsertTextString`: insert a text string at the cursor position into the edit box widget.
    #[cfg(all(not(openttd_dedicated), any(windows, feature = "sdl2")))]
    pub(crate) fn insert_text_string(
        self,
        wid: WidgetID,
        str: &[u8],
        marked: bool,
        caret: Option<usize>,
    ) {
        let caret = caret.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
        let insert = self.callbacks().insert_text_string;
        insert(self.as_ptr(), wid, ByteSpan::of(str), marked.into(), caret);
    }

    /// `OnKeyPress`: a key has been pressed. `key` is the Unicode value of the key, and `keycode`
    /// the untranslated key code including shift state. Returns `ES_HANDLED` if the key press has
    /// been handled and no other window should receive the event.
    #[cfg(all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    ))]
    pub(crate) fn on_key_press(self, key: u32, keycode: u16) -> EventState {
        (self.callbacks().on_key_press)(self.as_ptr(), key, keycode)
    }

    /// `OnHotkey`: a hotkey has been pressed.
    #[must_use]
    pub fn on_hotkey(self, hotkey: i32) -> EventState {
        (self.callbacks().on_hotkey)(self.as_ptr(), hotkey)
    }

    /// `OnCTRLStateChange`: the state of the control key has changed.
    #[cfg(all(
        not(openttd_dedicated),
        any(windows, feature = "sdl2", feature = "allegro")
    ))]
    pub(crate) fn on_ctrl_state_change(self) -> EventState {
        (self.callbacks().on_ctrl_state_change)(self.as_ptr())
    }

    /// `OnMouseLoop`: called for every mouse loop run, which is at least once per (game) tick.
    pub fn on_mouse_loop(self) {
        (self.callbacks().on_mouse_loop)(self.as_ptr());
    }

    /// `OnRealtimeTick`: called periodically.
    pub(crate) fn on_realtime_tick(self, delta_ms: u32) {
        (self.callbacks().on_realtime_tick)(self.as_ptr(), delta_ms);
    }

    /// `OnTimeout`: called when this window's timeout has been reached.
    pub(crate) fn on_timeout(self) {
        (self.callbacks().on_timeout)(self.as_ptr());
    }

    /// `OnScrollbarScroll`: notify window that a scrollbar position has been updated.
    pub(crate) fn on_scrollbar_scroll(self, widget: WidgetID) {
        (self.callbacks().on_scrollbar_scroll)(self.as_ptr(), widget);
    }

    /// `OnRightClick`: a click with the right mouse button has been made on the window. Returns
    /// whether the click is handled.
    pub(crate) fn on_right_click(self, pt: Point, widget: WidgetID) -> bool {
        (self.callbacks().on_right_click)(self.as_ptr(), pt, widget) != 0
    }

    /// `OnTooltip`: event to display a custom tooltip. `close_cond` is how it is closed. Returns
    /// whether the window has shown one, or has made sure that none is shown.
    pub(crate) fn on_tooltip(
        self,
        pt: Point,
        widget: WidgetID,
        close_cond: TooltipCloseCondition,
    ) -> bool {
        (self.callbacks().on_tooltip)(self.as_ptr(), pt, widget, close_cond.to_underlying()) != 0
    }

    /// `OnMouseDrag`: an 'object' is being dragged at the provided position, highlight the target
    /// if possible.
    pub(crate) fn on_mouse_drag(self, pt: Point, widget: WidgetID) {
        (self.callbacks().on_mouse_drag)(self.as_ptr(), pt, widget);
    }

    /// `OnDragDrop`: a dragged 'object' has been released.
    pub(crate) fn on_drag_drop(self, pt: Point, widget: WidgetID) {
        (self.callbacks().on_drag_drop)(self.as_ptr(), pt, widget);
    }

    /// `OnMouseOver`: the mouse is currently moving over the window or has just moved outside of
    /// the window. `pt` is the point inside the window that the mouse hovers over.
    pub(crate) fn on_mouse_over(self, pt: Point, widget: WidgetID) {
        (self.callbacks().on_mouse_over)(self.as_ptr(), pt, widget);
    }

    /// `OnMouseWheel`: the mouse wheel has been turned. `wheel` is the amount of movement of the
    /// mouse wheel.
    pub(crate) fn on_mouse_wheel(self, wheel: i32, widget: WidgetID) {
        (self.callbacks().on_mouse_wheel)(self.as_ptr(), wheel, widget);
    }

    /// `OnScroll`: handle the request for (viewport) scrolling. `delta` is how much the viewport
    /// must be scrolled.
    pub(crate) fn on_scroll(self, delta: Point) {
        (self.callbacks().on_scroll)(self.as_ptr(), delta);
    }

    /// `OnClick`: a click with the left mouse button has been made on the window. `pt` is the point
    /// inside the window that has been clicked, and `click_count` the number of fast consecutive
    /// clicks at same position.
    pub fn on_click(self, pt: Point, widget: WidgetID, click_count: i32) {
        (self.callbacks().on_click)(self.as_ptr(), pt, widget, click_count);
    }

    /// `OnVehicleSelect(v)`: the user clicked on a vehicle while `HT_VEHICLE` has been set. Returns
    /// whether the click was handled.
    pub(crate) fn on_vehicle_select(self, v: VehicleID) -> bool {
        (self.callbacks().on_vehicle_select)(self.as_ptr(), v.base()) != 0
    }

    /// `OnVehicleSelect(begin, end)`: the user clicked on a line of vehicles while `HT_VEHICLE` has
    /// been set. All are live. Returns whether the click was handled.
    pub(crate) fn on_vehicles_select(self, vehicles: &[VehicleID]) -> bool {
        (self.callbacks().on_vehicles_select)(self.as_ptr(), vehicles.as_ptr(), vehicles.len()) != 0
    }

    /// `OnDropdownSelect`: a dropdown option associated to this window has been selected. `widget`
    /// is the button that the dropdown is associated with, and `index` the element that is
    /// selected.
    pub fn on_dropdown_select(self, widget: WidgetID, index: i32, click_result: i32) {
        (self.callbacks().on_dropdown_select)(self.as_ptr(), widget, index, click_result);
    }

    /// `OnEditboxChanged`: the text in an editbox has been edited.
    pub fn on_editbox_changed(self, widget: WidgetID) {
        (self.callbacks().on_editbox_changed)(self.as_ptr(), widget);
    }

    /// `OnQueryTextFinished`: the query window opened from this window has closed. `str` is the new
    /// value of the string, or none if the window was cancelled.
    pub fn on_query_text_finished(self, str: Option<&[u8]>) {
        let str = str.map(ByteSpan::of);
        let str = str.as_ref().map_or(std::ptr::null(), std::ptr::from_ref);
        (self.callbacks().on_query_text_finished)(self.as_ptr(), str);
    }

    /// `OnDropdownClose`: a dropdown window associated to this window has been closed. `pt` is the
    /// point inside the window the mouse resides on after closure, and `instant_close` whether the
    /// dropdown was configured to close on mouse up.
    pub fn on_dropdown_close(
        self,
        pt: Point,
        widget: WidgetID,
        index: i32,
        click_result: i32,
        instant_close: bool,
    ) {
        let close = self.callbacks().on_dropdown_close;
        let instant_close = instant_close.into();
        close(
            self.as_ptr(),
            pt,
            widget,
            index,
            click_result,
            instant_close,
        );
    }

    /// `UpdateWidgetSize`: update size and resize step of a widget in the window.
    pub(crate) fn update_widget_size(self, widget: WidgetID, size: &mut WidgetSize) {
        (self.callbacks().update_widget_size)(self.as_ptr(), widget, size);
    }

    /// `GetWidgetString`: get the raw string for a widget, to which `stringid` is assigned.
    pub(crate) fn get_widget_string(self, widget: WidgetID, stringid: StringID) -> Vec<u8> {
        let mut text = Vec::new();
        let (sink, target) = sink_into(&mut text);
        (self.callbacks().get_widget_string)(self.as_ptr(), widget, stringid, sink, target);
        text
    }

    /// `Close`: hide the window and all its child windows, and mark them for a later deletion.
    pub fn close(self, data: i32) {
        (self.callbacks().close)(self.as_ptr(), data);
    }

    /// Delete the window, whose address nothing uses afterwards.
    pub(crate) fn destroy(self) {
        (self.callbacks().destroy)(self.as_ptr());
    }

    /// `FindWindowPlacementAndResize`: resize window towards the default size, and move it where
    /// it is visible.
    pub fn find_window_placement_and_resize(
        self,
        def_width: i32,
        def_height: i32,
        allow_resize: bool,
    ) {
        (self.callbacks().find_window_placement_and_resize)(
            self.as_ptr(),
            def_width,
            def_height,
            allow_resize.into(),
        );
    }

    /// `OnInit`: notification that the nested widget tree gets initialized. The event can be used
    /// to perform general computations.
    pub(crate) fn on_init(self) {
        (self.callbacks().on_init)(self.as_ptr());
    }

    /// `OnInitialPosition`: compute the initial position of the window, from its smallest size,
    /// which the original passes as `int16_t`.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original narrows it so"
    )]
    pub(crate) fn on_initial_position(
        self,
        sm_width: i32,
        sm_height: i32,
        window_number: WindowNumber,
    ) -> Point {
        let mut pt = Point { x: 0, y: 0 };
        (self.callbacks().on_initial_position)(
            self.as_ptr(),
            sm_width as i16,
            sm_height as i16,
            window_number.base(),
            &raw mut pt.x,
            &raw mut pt.y,
        );
        pt
    }

    /// `OnFocus`: the window has gained focus.
    pub(crate) fn on_focus(self) {
        (self.callbacks().on_focus)(self.as_ptr());
    }

    /// `OnFocusLost`: the window has lost focus. `closing` is true iff it has lost focus in the
    /// process of closing.
    pub(crate) fn on_focus_lost(self, closing: bool) {
        (self.callbacks().on_focus_lost)(self.as_ptr(), closing.into());
    }

    /// `OnGameTick`: called once per (game) tick.
    pub(crate) fn on_game_tick(self) {
        (self.callbacks().on_game_tick)(self.as_ptr());
    }

    /// `OnInvalidateData`: some data on this window has become invalid. `gui_scope` is whether the
    /// call is done from GUI scope: you may not do everything when not in GUI scope.
    pub(crate) fn on_invalidate_data(self, data: i32, gui_scope: bool) {
        (self.callbacks().on_invalidate_data)(self.as_ptr(), data, gui_scope.into());
    }

    /// `OnPaint`: the window must be repainted.
    pub(crate) fn on_paint(self) {
        (self.callbacks().on_paint)(self.as_ptr());
    }

    /// `OnResize`: called after the window got resized.
    pub(crate) fn on_resize(self) {
        (self.callbacks().on_resize)(self.as_ptr());
    }

    /// `IsNewGRFInspectable`: is the data related to this window `NewGRF` inspectable?
    pub(crate) fn is_newgrf_inspectable(self) -> bool {
        (self.callbacks().is_newgrf_inspectable)(self.as_ptr()) != 0
    }

    /// `ShowNewGRFInspectWindow`: show the `NewGRF` inspection window.
    pub(crate) fn show_newgrf_inspect_window(self) {
        (self.callbacks().show_newgrf_inspect_window)(self.as_ptr());
    }

    /// `OnPlacePresize`: the user moves over the map when a tile highlight mode has been set when
    /// the special mouse mode has been set to 'PRESIZE' mode. An example of this is the tile
    /// highlight for dock building. `pt` is the exact point on the map where the mouse is.
    pub(crate) fn on_place_presize(self, pt: Point, tile: TileIndex) {
        (self.callbacks().on_place_presize)(self.as_ptr(), pt, tile.base());
    }

    /// `OnPlaceDrag`: the user is dragging over the map when the tile highlight mode has been
    /// set. `pt` is the exact point on the map where the mouse is.
    pub(crate) fn on_place_drag(
        self,
        select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
    ) {
        (self.callbacks().on_place_drag)(
            self.as_ptr(),
            select_method.to_underlying(),
            select_proc.to_underlying(),
            pt,
        );
    }

    /// `OnPlaceMouseUp`: the user has dragged over the map when the tile highlight mode has been
    /// set. `pt` is the exact point on the map where the mouse was released.
    pub(crate) fn on_place_mouse_up(
        self,
        select_method: ViewportPlaceMethod,
        select_proc: ViewportDragDropSelectionProcess,
        pt: Point,
        start_tile: TileIndex,
        end_tile: TileIndex,
    ) {
        (self.callbacks().on_place_mouse_up)(
            self.as_ptr(),
            select_method.to_underlying(),
            select_proc.to_underlying(),
            pt,
            start_tile.base(),
            end_tile.base(),
        );
    }

    /// `OnPlaceObject`: the user clicked some place on the map when a tile highlight mode has
    /// been set. `pt` is the exact point on the map that has been clicked.
    pub(crate) fn on_place_object(self, pt: Point, tile: TileIndex) {
        (self.callbacks().on_place_object)(self.as_ptr(), pt, tile.base());
    }

    /// `OnPlaceObjectAbort`: the user cancelled a tile highlight mode that has been set.
    pub(crate) fn on_place_object_abort(self) {
        (self.callbacks().on_place_object_abort)(self.as_ptr());
    }

    /// `Window::GetWidgetString`: get the raw string for a widget, to which `stringid` is assigned.
    #[must_use]
    pub fn base_get_widget_string(stringid: StringID) -> Vec<u8> {
        if stringid == STR_NULL {
            return Vec::new();
        }
        get_string(stringid, [])
    }

    /// `w->viewport.get()`: the viewport of a window that has one, as the original follows the
    /// pointer without a check.
    ///
    /// # Panics
    /// The window has no viewport.
    #[must_use]
    pub fn viewport_data(self) -> ViewportRef {
        self.viewport().expect("the window has a viewport")
    }

    /// `w->viewport.reset(viewport)`, for a window without one.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_viewport(self, viewport: ViewportRef) {
        write_field!(self.as_ptr(), viewport, viewport.as_ptr());
    }

    /// `w->viewport`: the viewport of the window, if it has one.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    #[must_use]
    pub fn viewport(self) -> Option<ViewportRef> {
        ViewportRef::from_ptr(read_field!(self.as_ptr(), viewport))
    }

    /// `flags.Set(flag)`.
    pub fn set_flag(self, flag: WindowFlag) {
        self.set_flags(self.flags().set(flag));
    }

    /// `flags.Reset(flag)`.
    pub fn reset_flag(self, flag: WindowFlag) {
        self.set_flags(self.flags().reset(flag));
    }

    /// `SetDirty`: mark entire window as dirty (in need of re-paint).
    pub fn set_dirty(self) {
        add_dirty_block(
            self.left(),
            self.top(),
            self.left().wrapping_add(self.width()),
            self.top().wrapping_add(self.height()),
        );
    }

    /// `SetWidgetDisabledState`: sets the enabled/disabled status of a widget.
    pub fn set_widget_disabled_state(self, widget_index: WidgetID, disab_stat: bool) {
        if let Some(widget) = self.widget(widget_index) {
            widget.set_disabled(disab_stat);
        }
    }

    /// `DisableWidget`: sets a widget to disabled.
    pub fn disable_widget(self, widget_index: WidgetID) {
        self.set_widget_disabled_state(widget_index, true);
    }

    /// `EnableWidget`: sets a widget to enabled.
    pub fn enable_widget(self, widget_index: WidgetID) {
        self.set_widget_disabled_state(widget_index, false);
    }

    /// `IsWidgetDisabled`: gets the enabled/disabled status of a widget.
    #[must_use]
    pub fn is_widget_disabled(self, widget_index: WidgetID) -> bool {
        self.core_widget(widget_index).is_disabled()
    }

    /// `SetWidgetLoweredState`: sets the lowered/raised status of a widget.
    pub fn set_widget_lowered_state(self, widget_index: WidgetID, lowered_stat: bool) {
        self.core_widget(widget_index).set_lowered(lowered_stat);
    }

    /// `ToggleWidgetLoweredState`: invert the lowered/raised status of a widget.
    pub fn toggle_widget_lowered_state(self, widget_index: WidgetID) {
        let lowered_state = self.is_widget_lowered(widget_index);
        self.set_widget_lowered_state(widget_index, !lowered_state);
    }

    /// `SetWidgetsDisabledState`: sets the enabled/disabled status of a list of widgets.
    pub fn set_widgets_disabled_state(self, disab_stat: bool, widgets: &[WidgetID]) {
        for &widget in widgets {
            self.set_widget_disabled_state(widget, disab_stat);
        }
    }

    /// `SetWidgetsLoweredState`: sets the lowered/raised status of a list of widgets.
    pub fn set_widgets_lowered_state(self, lowered_stat: bool, widgets: &[WidgetID]) {
        for &widget in widgets {
            self.set_widget_lowered_state(widget, lowered_stat);
        }
    }

    /// `LowerWidget`: marks a widget as lowered.
    pub fn lower_widget(self, widget_index: WidgetID) {
        self.set_widget_lowered_state(widget_index, true);
    }

    /// `RaiseWidget`: marks a widget as raised.
    pub fn raise_widget(self, widget_index: WidgetID) {
        self.set_widget_lowered_state(widget_index, false);
    }

    /// `IsWidgetLowered`: gets the lowered state of a widget.
    #[must_use]
    pub fn is_widget_lowered(self, widget_index: WidgetID) -> bool {
        self.core_widget(widget_index).is_lowered()
    }

    /// `RaiseWidgetWhenLowered`: marks a widget as raised and dirty (redraw), when it is marked
    /// as lowered.
    pub fn raise_widget_when_lowered(self, widget_index: WidgetID) {
        if let Some(widget) = self.widget(widget_index)
            && widget.is_lowered()
        {
            widget.set_lowered(false);
            widget.set_dirty(self);
        }
    }

    /// `SetWidgetDirty`: invalidate a widget, i.e. mark it as being changed and in need of
    /// redraw.
    pub fn set_widget_dirty(self, widget_index: WidgetID) {
        // Sometimes this function is called before the window is even fully initialized
        if let Some(widget) = self.widget(widget_index) {
            widget.set_dirty(self);
        }
    }

    /// `Window::GetRowFromWidget`: compute the row of a widget that a user clicked in.
    ///
    /// `clickpos` is the vertical position of the mouse click, `widget` the widget number of the
    /// widget clicked in, `padding` the amount of empty space between the widget edge and the top
    /// of the first row, and `line_height` the height of a single row. A negative value means
    /// using the vertical resize step of the widget.
    /// Returns the row number clicked at. If clicked at a wrong position, `i32::MAX` is returned.
    ///
    /// The widget does not know where a list printed at the widget ends, so below a list is not a
    /// wrong position.
    ///
    /// # Panics
    /// The window has no such widget.
    #[must_use]
    pub fn get_row_from_widget(
        self,
        clickpos: i32,
        widget: WidgetID,
        padding: i32,
        mut line_height: i32,
    ) -> i32 {
        let wid = self
            .widget(widget)
            .expect("the window has the widget that was clicked");
        if line_height < 0 {
            line_height = wid.resize_y().cast_signed();
        }
        if clickpos < wid.pos_y().wrapping_add(padding) {
            return i32::MAX;
        }
        clickpos.wrapping_sub(wid.pos_y()).wrapping_sub(padding) / line_height
    }
}

/// Bind the native table.
///
/// # Safety
/// `services` lives for the process.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub unsafe extern "C" fn openttd_rust_window_system_bind(services: *const Services) {
    SERVICES.exchange(services);
}

/// `DrawFrameRect`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_draw_frame_rect(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    colour: Colours,
    flags: FrameFlags,
) {
    let r = Rect {
        left,
        top,
        right,
        bottom,
    };
    draw_frame_rect(r, colour, flags);
}

/// The constructor of `Window`: write the record and put the window in front of all others.
///
/// # Safety
/// `window` is the record of a window under construction, `handler` lives for the process, and
/// `window_desc` is a description that outlives the window.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that writes the caller's record")]
pub unsafe extern "C" fn openttd_rust_window_init(
    window: *mut WindowRecord,
    handler: *const WindowHandlerTable,
    window_desc: *mut WindowDesc,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { window.write(WindowRecord::new(handler, window_desc)) };
    list::push_front(WindowRef::new(window));
}

/// The destructor of `Window`: take the window out of the list, and free what it owns, including
/// its heap-allocated viewport (`OwnedViewport`).
///
/// # Safety
/// `window` is the record of a window under destruction, which nothing uses afterwards.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that ends the caller's record")]
pub unsafe extern "C" fn openttd_rust_window_destroy(window: *mut WindowRecord) {
    let w = WindowRef::new(window);
    // Make sure the window is closed, deletion is allowed only in `delete_closed_windows`.
    native_assert!(w.closed());
    list::remove(w);
    let root = w.root();
    let vp = w.viewport();
    // The lookup ends before the widgets that it names.
    // SAFETY: This function's contract; the window owns these members.
    unsafe {
        (*window).viewport = std::ptr::null_mut();
        std::ptr::drop_in_place(&raw mut (*window).querystrings);
        std::ptr::drop_in_place(&raw mut (*window).scheduled_invalidation_data);
        std::ptr::drop_in_place(&raw mut (*window).widget_lookup);
    }
    if let Some(root) = root {
        root.delete();
    }
    if let Some(vp) = vp {
        crate::viewport::destroy_window_viewport(vp);
    }
}

/// `querystrings[index]`: the place of the query string of an edit box, which is null when it is
/// new. It lasts until the next call for the same window.
///
/// # Safety
/// `querystrings` is a member of a live window.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that changes the caller's live window")]
pub unsafe extern "C" fn openttd_rust_window_query_string(
    querystrings: *mut QueryStrings,
    index: WidgetID,
) -> *mut *mut QueryStringRecord {
    // SAFETY: This function's contract; the borrow ends with the call.
    unsafe { &mut *querystrings }.entry(index)
}

/// `Window::GetRowFromWidget`.
///
/// # Safety
/// `window` is the record of a live window.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live window")]
pub unsafe extern "C" fn openttd_rust_window_get_row_from_widget(
    window: *const WindowRecord,
    clickpos: i32,
    widget: WidgetID,
    padding: i32,
    line_height: i32,
) -> i32 {
    WindowRef::new(window.cast_mut()).get_row_from_widget(clickpos, widget, padding, line_height)
}

/// `AllEqual`: check if all elements of `items` are equal with respect to `pred`.
///
/// Tests adjacent pairs (`std::adjacent_find(..., std::not_fn(pred)) == end`), carrying each
/// resolved item forward so every visited element is produced once and mismatches short-circuit.
#[must_use]
pub fn all_equal<T>(
    items: impl IntoIterator<Item = T>,
    mut pred: impl FnMut(&T, &T) -> bool,
) -> bool {
    let mut iter = items.into_iter();
    let Some(mut left) = iter.next() else {
        return true;
    };
    for right in iter {
        if !pred(&left, &right) {
            return false;
        }
        left = right;
    }
    true
}

#[cfg(test)]
pub(crate) mod testing {
    //! What a test sets of the dimensions of widgets. Each test has a process of its own.

    use super::{SCALED, WidgetDimensions};

    /// Make `WidgetDimensions::scaled` the unscaled dimensions.
    #[expect(unsafe_code, reason = "stores to the parent module's variable")]
    pub(crate) fn install_unscaled_dimensions() {
        // SAFETY: The parent module's contract; the store takes no reference.
        unsafe { SCALED.get().write(WidgetDimensions::UNSCALED) };
    }
}

#[cfg(test)]
mod tests {
    use super::all_equal;

    #[test]
    fn all_equal_tests_adjacent_pairs_once_per_visited_element() {
        assert!(all_equal(std::iter::empty::<i32>(), |a, b| a == b));
        assert!(all_equal([7], |a, b| a == b));

        // Non-transitive predicate: adjacent pairs match even though first and last differ.
        let mut visited = Vec::new();
        assert!(all_equal(
            [0_i32, 1, 2].into_iter().inspect(|&x| visited.push(x)),
            |a, b| (b - a).abs() <= 1,
        ));
        assert_eq!(visited, [0, 1, 2]);

        // Short-circuits on the first failing adjacent pair without visiting later elements.
        let mut visited = Vec::new();
        assert!(!all_equal(
            [1_i32, 1, 4, 4].into_iter().inspect(|&x| visited.push(x)),
            |a, b| a == b,
        ));
        assert_eq!(visited, [1, 1, 4]);
    }
}
