/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The record of a window and its handler table (`window_gui.h`).
//!
//! C++ makes every window: its `Window` inherits the record. The safety contract: a [`WindowRef`]
//! is used while its window is alive, on the thread that holds the game-state mutex. Each access
//! is one field-sized load or store and forms no reference, so a handler may change the same
//! record. Closing a window frees nothing until the next `InputLoop`, which no handler reaches.

use crate::game_state::GameState;
use crate::geometry_type::Point;
use crate::raw_field::record_accessors;
use crate::strings_type::EncodedString;
use crate::tile_type::TileIndex;
use crate::tilehighlight_type::{ViewportDragDropSelectionProcess, ViewportPlaceMethod};
use crate::viewport_type::ViewportRef;
use crate::window_openers::openers;
use crate::window_type::{WidgetID, WindowClass, WindowNumber};
use std::ptr::NonNull;

crate::abi::shared_records! {
    fn abi_record;
    /// `Window`: data structure for an opened window.
    #[derive(Debug)]
    "OpenTTDWindow" ["window"] => pub struct WindowRecord {
        /// The callbacks of the window.
        pub handler: *const WindowHandlerTable => "const OpenTTDWindowHandler *",
        /// x position of left edge of the window
        pub left: i32,
        /// y position of top edge of the window
        pub top: i32,
        /// width of the window (number of pixels to the right in x direction)
        pub width: i32,
        /// Height of the window (number of pixels down in y direction)
        pub height: i32,
        /// Window number within the window class
        pub window_number: WindowNumber => "WindowNumber",
        /// Window class
        pub window_class: WindowClass => "WindowClass",
        /// The place of the members that are still C++'s, in place of padding.
        pub unused: [u8; 2],
    }
}

crate::abi::service_table! {
    fn abi_service_table;
    /// The callbacks of a kind of window. Each entry takes the window first. There is one table
    /// for all windows of C++, whose entries make the virtual calls.
    #[expect(clippy::struct_field_names, reason = "the names of the original's callbacks")]
    "OpenTTDWindowHandler" ["window_gui"] => pub struct WindowHandlerTable {
        /// `OnPlaceDrag(select_method, select_proc, pt)`.
        pub on_place_drag: extern "C" fn(*mut WindowRecord, u8, u8, Point),
        /// `OnPlaceMouseUp(select_method, select_proc, pt, start_tile, end_tile)`.
        pub on_place_mouse_up: extern "C" fn(*mut WindowRecord, u8, u8, Point, u32, u32),
        /// `OnPlaceObject(pt, tile)`.
        pub on_place_object: extern "C" fn(*mut WindowRecord, Point, u32),
        /// `OnPlaceObjectAbort()`.
        pub on_place_object_abort: extern "C" fn(*mut WindowRecord),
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

/// A live window. It is a plain address: a copy of it owns nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WindowRef(NonNull<WindowRecord>);

impl WindowRef {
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
        @private get handler: *const WindowHandlerTable;
    }

    /// The callbacks of the window.
    #[expect(unsafe_code, reason = "borrows a table of the process")]
    fn callbacks(self) -> &'static WindowHandlerTable {
        // SAFETY: The constructor of the window stored the address of a static table.
        unsafe { &*self.handler() }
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
    pub(crate) fn viewport(self) -> Option<ViewportRef> {
        ViewportRef::from_ptr((crate::window_func::services().window_viewport)(
            self.as_ptr(),
        ))
    }

    /// `SetWidgetDisabledState`: sets the enabled/disabled status of a widget.
    pub(crate) fn set_widget_disabled_state(self, widget_index: WidgetID, disab_stat: bool) {
        (crate::window_func::services().set_widget_disabled_state)(
            self.as_ptr(),
            widget_index,
            disab_stat,
        );
    }

    /// `RaiseWidgetWhenLowered`: marks a widget as raised and dirty (redraw), when it is marked
    /// as lowered.
    pub(crate) fn raise_widget_when_lowered(self, widget_index: WidgetID) {
        (crate::window_func::services().raise_widget_when_lowered)(self.as_ptr(), widget_index);
    }

    /// `SetWidgetDirty`: invalidate a widget, i.e. mark it as being changed and in need of
    /// redraw.
    pub(crate) fn set_widget_dirty(self, widget_index: WidgetID) {
        (crate::window_func::services().set_widget_dirty)(self.as_ptr(), widget_index);
    }
}
