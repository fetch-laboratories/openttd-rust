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

use crate::company_type::Owner;
use crate::game_state::{GameState, ServiceSlot};
use crate::geometry_type::{Dimension, Point, RectPadding};
use crate::gfx_func::screen::{add_dirty_block, gui_scale};
use crate::industrytype::NativeVec;
use crate::raw_field::{read_field, record_accessors, write_field};
use crate::services_assert::native_assert;
use crate::settings_type::settings_client;
use crate::strings_func::sink_into;
use crate::strings_type::{EncodedString, StringID};
use crate::tile_type::TileIndex;
use crate::tilehighlight_type::{ViewportDragDropSelectionProcess, ViewportPlaceMethod};
use crate::viewport_type::{Viewport, ViewportRef};
use crate::widget_type::{WidgetLookup, WidgetRecord, WidgetRef, find_widget, widget_at};
use crate::window::list;
use crate::window_openers::openers;
use crate::window_type::{INVALID_WIDGET, WidgetID, WindowClass, WindowNumber};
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
}

/// `FrameFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameFlags(u8);
openttd_core::impl_enum_bitset!(FrameFlags, FrameFlag, u8; EMPTY, from_element);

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
    pub(crate) const UNSCALED: Self = Self {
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
pub(crate) fn widget_dimensions() -> WidgetDimensions {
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
pub(crate) fn setup_widget_dimensions() {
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

    let mut size = Dimension::default();
    (services().get_toolbar_maximal_image_size)(&raw mut size);
    // SAFETY: As above.
    unsafe { TOOLBAR_IMAGE_SIZE.get().write(size) };
}

/// `WindowFlags`: window flags. Only C++ sets and tests the others until windows are ported.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowFlags(u16);
impl_enum_bitset!(WindowFlags, WindowFlag, u16; test, set, reset);

/// `WindowFlag`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowFlag(u8);

impl WindowFlag {
    /// Window is made sticky by user
    pub const Sticky: Self = Self(4);
    /// Window has a widget that has a highlight.
    pub const Highlighted: Self = Self(7);
}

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
/// order of the IDs. A `QueryString` is C++'s.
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
    fn entry(&mut self, index: WidgetID) -> &mut *mut c_void {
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
        /// Pointer to viewport data, if present. C++ makes and frees it, for its member `overlay`.
        pub viewport: *mut Viewport => "ViewportData *",
        /// `QueryString` associated to `WWT_EDITBOX` widgets.
        pub querystrings: QueryStrings => "QueryStrings",
        /// Data of scheduled `OnInvalidateData()` calls.
        pub scheduled_invalidation_data: NativeVec<i32> => "RustVector<int32_t>",
        /// Parent window.
        pub parent: NativeWindow => "Window *",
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
        pub second: *mut c_void => "QueryString *",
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
        /// `GetWidgetString(widget, stringid)`, whose bytes go to the sink.
        pub get_widget_string: extern "C" fn(*const WindowRecord, WidgetID, StringID, extern "C" fn(*mut c_void, *const u8, usize), *mut c_void),
        /// `IsNewGRFInspectable()`.
        pub is_newgrf_inspectable: extern "C" fn(*const WindowRecord) -> u8,
        /// `OnFocus()`.
        pub on_focus: extern "C" fn(*mut WindowRecord),
        /// `OnFocusLost(closing)`.
        pub on_focus_lost: extern "C" fn(*mut WindowRecord, u8),
        /// `OnGameTick()`.
        pub on_game_tick: extern "C" fn(*mut WindowRecord),
        /// `OnInvalidateData(data, gui_scope)`.
        pub on_invalidate_data: extern "C" fn(*mut WindowRecord, i32, u8),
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
        /// `OnResize()`.
        pub on_resize: extern "C" fn(*mut WindowRecord),
        /// `UpdateWidgetSize(widget, size, padding, fill, resize)`.
        pub update_widget_size: extern "C" fn(*mut WindowRecord, WidgetID, *mut WidgetSize),
    }
    /// What the window system calls in C++, apart from windows.
    "OpenTTDWindowSystemServices" ["window_gui"] => pub struct Services {
        /// `VideoDriver::GetInstance()->EditBoxGainedFocus()`.
        pub edit_box_gained_focus: extern "C" fn(),
        /// `VideoDriver::GetInstance()->EditBoxLostFocus()`.
        pub edit_box_lost_focus: extern "C" fn(),
        /// `GetToolbarMaximalImageSize()`.
        pub get_toolbar_maximal_image_size: extern "C" fn(*mut Dimension),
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
pub(crate) fn special_mouse_mode() -> SpecialMouseMode {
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
crate::enum_type::impl_underlying!(TooltipCloseCondition, u8; to_underlying);
impl TooltipCloseCondition {
    /// The tip goes when the mouse leaves the viewport.
    pub const TCC_EXIT_VIEWPORT: Self = Self(3);
}

/// `GuiShowTooltips` (`misc_gui.cpp`): shows a tooltip. `parent` is the window this tooltip is
/// related to, if there is one, and `text` an encoded string.
pub(crate) fn gui_show_tooltips(
    parent: Option<WindowRef>,
    text: &EncodedString,
    close_tooltip: TooltipCloseCondition,
) {
    let parent = parent.map_or(std::ptr::null_mut(), WindowRef::as_ptr);
    (openers().gui_show_tooltips)(parent, text.span(), close_tooltip.to_underlying());
}

static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The bound native table.
#[expect(unsafe_code, reason = "reads the bound native table")]
pub(crate) fn services() -> &'static Services {
    // SAFETY: Bound before `main`, for the process.
    unsafe { SERVICES.table() }
}

impl WindowRecord {
    /// A window with the original's initial values of all members.
    pub(crate) fn new(handler: *const WindowHandlerTable) -> Self {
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
            parent: NativeWindow::NULL,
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
pub(crate) struct WindowRef(NonNull<WindowRecord>);

impl WindowRef {
    /// The window at an address, which is not null.
    pub(crate) const fn new(window: *mut WindowRecord) -> Self {
        Self::from_ptr(window).expect("a widget is sized, drawn and clicked in a window")
    }

    /// The window at an address, or none for null.
    pub(crate) const fn from_ptr(window: *mut WindowRecord) -> Option<Self> {
        match NonNull::new(window) {
            Some(window) => Some(Self(window)),
            None => None,
        }
    }

    /// The address of the record.
    pub(crate) const fn as_ptr(self) -> *mut WindowRecord {
        self.0.as_ptr()
    }

    record_accessors! {
        self => self.0.as_ptr();
        /// x position of left edge of the window
        get left: i32;
        /// y position of top edge of the window
        get top: i32;
        /// width of the window (number of pixels to the right in x direction)
        get width: i32;
        /// Height of the window (number of pixels down in y direction)
        get height: i32;
        /// Window number within the window class
        get window_number: WindowNumber;
        /// Window class
        get window_class: WindowClass;
        /// Window flags
        both flags, set_flags: WindowFlags;
        /// Set if window has been resized.
        both scheduled_resize, set_scheduled_resize: bool;
        /// The owner of the content shown in this window.
        both owner, set_owner: Owner;
        @private get handler: *const WindowHandlerTable;
        @private get nested_root: *mut WidgetRecord;
    }

    /// The callbacks of the window.
    #[expect(unsafe_code, reason = "borrows a table of the process")]
    fn callbacks(self) -> &'static WindowHandlerTable {
        // SAFETY: The constructor of the window stored the address of a static table.
        unsafe { &*self.handler() }
    }

    /// `GetWidget`: get the nested widget with a number from the nested widget tree, if it is
    /// instantiated.
    #[expect(unsafe_code, reason = "names a member of the live record")]
    pub(crate) fn widget(self, widnum: WidgetID) -> Option<WidgetRef> {
        // SAFETY: The module's contract; naming the member forms no reference.
        find_widget(unsafe { &raw const (*self.as_ptr()).widget_lookup }, widnum)
    }

    /// Load each widget of the lookup when it is reached, in the order of the IDs.
    pub(crate) fn widgets(self) -> impl Iterator<Item = WidgetRef> {
        (0..).map_while(move |position| self.widget_at(position))
    }

    /// The widget at a position of the lookup, if there are that many.
    #[expect(unsafe_code, reason = "names a member of the live record")]
    fn widget_at(self, position: usize) -> Option<WidgetRef> {
        // SAFETY: The module's contract; naming the member forms no reference.
        widget_at(
            unsafe { &raw const (*self.as_ptr()).widget_lookup },
            position,
        )
    }

    /// `w->nested_root`: the root of the nested tree, once it is created.
    pub(crate) fn root(self) -> Option<WidgetRef> {
        WidgetRef::from_ptr(self.nested_root())
    }

    /// `w->nested_focus`: the nested widget that has the focus in this window, if one has.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn nested_focus(self) -> Option<WidgetRef> {
        WidgetRef::from_ptr(read_field!(self.as_ptr(), nested_focus).cast_mut())
    }

    /// `w->nested_focus = widget`.
    #[expect(unsafe_code, reason = "a field-sized store to the live record")]
    pub(crate) fn set_nested_focus(self, widget: Option<WidgetRef>) {
        let widget = widget.map_or(std::ptr::null(), |widget| widget.as_ptr().cast_const());
        write_field!(self.as_ptr(), nested_focus, widget);
    }

    /// `w->parent`: the parent window, if there is one.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn parent(self) -> Option<Self> {
        read_field!(self.as_ptr(), parent).window()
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
    pub(crate) fn close(self, data: i32) {
        (self.callbacks().close)(self.as_ptr(), data);
    }

    /// Delete the window, whose address nothing uses afterwards.
    pub(crate) fn destroy(self) {
        (self.callbacks().destroy)(self.as_ptr());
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

    /// `w->viewport`: the viewport of the window, if it has one.
    #[expect(unsafe_code, reason = "a field-sized load of the live record")]
    pub(crate) fn viewport(self) -> Option<ViewportRef> {
        ViewportRef::from_ptr(read_field!(self.as_ptr(), viewport))
    }

    /// `SetDirty`: mark entire window as dirty (in need of re-paint).
    pub(crate) fn set_dirty(self) {
        add_dirty_block(
            self.left(),
            self.top(),
            self.left().wrapping_add(self.width()),
            self.top().wrapping_add(self.height()),
        );
    }

    /// `SetWidgetDisabledState`: sets the enabled/disabled status of a widget.
    pub(crate) fn set_widget_disabled_state(self, widget_index: WidgetID, disab_stat: bool) {
        if let Some(widget) = self.widget(widget_index) {
            widget.set_disabled(disab_stat);
        }
    }

    /// `RaiseWidgetWhenLowered`: marks a widget as raised and dirty (redraw), when it is marked
    /// as lowered.
    pub(crate) fn raise_widget_when_lowered(self, widget_index: WidgetID) {
        if let Some(widget) = self.widget(widget_index)
            && widget.is_lowered()
        {
            widget.set_lowered(false);
            widget.set_dirty(self);
        }
    }

    /// `SetWidgetDirty`: invalidate a widget, i.e. mark it as being changed and in need of
    /// redraw.
    pub(crate) fn set_widget_dirty(self, widget_index: WidgetID) {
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
    pub(crate) fn get_row_from_widget(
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

/// `SetupWidgetDimensions`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_setup_widget_dimensions() {
    setup_widget_dimensions();
}

/// The constructor of `Window`: write the record and put the window in front of all others.
///
/// # Safety
/// `window` is the record of a window under construction, and `handler` lives for the process.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export that writes the caller's record")]
pub unsafe extern "C" fn openttd_rust_window_init(
    window: *mut WindowRecord,
    handler: *const WindowHandlerTable,
) {
    // SAFETY: This function's contract: the memory is the caller's and holds no record yet.
    unsafe { window.write(WindowRecord::new(handler)) };
    list::push_front(WindowRef::new(window));
}

/// The destructor of `Window`, but for the viewport: take the window out of the list, and free
/// what it owns.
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
    // The lookup ends before the widgets that it names.
    // SAFETY: This function's contract; the window owns these members.
    unsafe {
        std::ptr::drop_in_place(&raw mut (*window).querystrings);
        std::ptr::drop_in_place(&raw mut (*window).scheduled_invalidation_data);
        std::ptr::drop_in_place(&raw mut (*window).widget_lookup);
    }
    if let Some(root) = root {
        root.delete();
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
) -> *mut *mut c_void {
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
