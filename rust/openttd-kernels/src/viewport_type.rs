/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types related to viewports (`viewport_type.h`).

use crate::linkgraph::overlay::SharedLinkGraphOverlay;
use crate::raw_field::record_accessors;
use crate::vehicle_type::VehicleID;
use crate::zoom_type::ZoomLevel;
use std::ptr::NonNull;

/// `BB_HEIGHT_UNDER_BRIDGE`: everything that can be built under low bridges, must not exceed this
/// Z height. It is the byte of a `SpriteBounds`' extent.
pub(crate) const BB_HEIGHT_UNDER_BRIDGE: u8 = 6;
/// `BB_Z_SEPARATOR`: separates the bridge/tunnel from the things under/above it. It is the byte of
/// a `SpriteBounds`' origin.
pub(crate) const BB_Z_SEPARATOR: i8 = 7;

/// `ViewportScrollTarget`: target of the viewport scrolling GS method.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportScrollTarget(u8);
crate::enum_type::impl_underlying!(ViewportScrollTarget, u8; to_underlying, from_underlying);
impl ViewportScrollTarget {
    /// All players.
    pub const VST_EVERYONE: Self = Self(0);
    /// All players in specific company.
    pub const VST_COMPANY: Self = Self(1);
    /// Single player.
    pub const VST_CLIENT: Self = Self(2);
}

/// `ZoomStateChange`: directions of zooming.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoomStateChange(u8);
crate::enum_type::impl_underlying!(ZoomStateChange, u8; to_underlying, from_underlying);
impl ZoomStateChange {
    /// Zoom in (get more detailed view).
    pub const ZOOM_IN: Self = Self(0);
    /// Zoom out (get helicopter view).
    pub const ZOOM_OUT: Self = Self(1);
    /// Hack, used to update the button status.
    pub const ZOOM_NONE: Self = Self(2);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `Viewport`: data structure for viewport, display of a part of the world, with the members
    /// of the window's `ViewportData`.
    ///
    /// A viewport is either following a vehicle (its id in then in `follow_vehicle`), or it aims
    /// to display a specific location `dest_scrollpos_x`, `dest_scrollpos_y`
    /// (`follow_vehicle` is then `VehicleID::Invalid()`). The actual location being shown is
    /// `scrollpos_x`, `scrollpos_y`.
    #[derive(Clone, Copy, Debug)]
    "ViewportRecord" ["viewport"] => pub struct Viewport {
        /// Screen coordinate left edge of the viewport
        pub left: i32,
        /// Screen coordinate top edge of the viewport
        pub top: i32,
        /// Screen width of the viewport
        pub width: i32,
        /// Screen height of the viewport
        pub height: i32,

        /// Virtual left coordinate
        pub virtual_left: i32,
        /// Virtual top coordinate
        pub virtual_top: i32,
        /// width << zoom
        pub virtual_width: i32,
        /// height << zoom
        pub virtual_height: i32,

        /// The zoom level of the viewport.
        pub zoom: ZoomLevel => "ZoomLevel",

        /// Vehicle to follow if following a vehicle, `VehicleID::Invalid()` otherwise.
        pub follow_vehicle: VehicleID => "VehicleID",
        /// Currently shown x coordinate (virtual screen coordinate of topleft corner of the
        /// viewport).
        pub scrollpos_x: i32,
        /// Currently shown y coordinate (virtual screen coordinate of topleft corner of the
        /// viewport).
        pub scrollpos_y: i32,
        /// Current destination x coordinate to display (virtual screen coordinate of topleft
        /// corner of the viewport).
        pub dest_scrollpos_x: i32,
        /// Current destination y coordinate to display (virtual screen coordinate of topleft
        /// corner of the viewport).
        pub dest_scrollpos_y: i32,
    }
    /// `ViewportSign`: location information about a sign as seen on the viewport.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "ViewportSign" ["viewport_sign"] => pub struct ViewportSign {
        /// The center position of the sign
        pub center: i32,
        /// The top of the sign
        pub top: i32,
        /// The width when not zoomed out (normal font)
        pub width_normal: u16,
        /// The width when zoomed out (small font)
        pub width_small: u16,
    }
    /// `TrackedViewportSign`: a [`ViewportSign`] that tracks whether it is valid for entering into
    /// a `Kdtree`.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "TrackedViewportSign" ["viewport_sign"] => pub struct TrackedViewportSign {
        /// The members of the original's base class.
        pub base: ViewportSign,
        /// Are the sign data valid for use with the `_viewport_sign_kdtree`?
        pub kdtree_valid: bool,
    }
}

/// Heap-allocated window viewport (`Viewport` record at offset 0 followed by Rust-owned overlay).
///
/// Mirrors C++ `struct Viewport : ViewportRecord`, so `*mut OwnedViewport` and `*mut Viewport`
/// share the same address. Allocated by [`crate::viewport::alloc_window_viewport`] and freed by
/// [`crate::viewport::destroy_window_viewport`].
#[repr(C)]
pub(crate) struct OwnedViewport {
    /// The shared `ViewportRecord` fields read by both Rust and C++.
    pub base: Viewport,
    /// Link graph overlay attached to this window's viewport, if any.
    pub overlay: Option<SharedLinkGraphOverlay>,
}

impl OwnedViewport {
    /// Create a window viewport with no overlay yet.
    pub(crate) const fn new(base: Viewport) -> Self {
        Self {
            base,
            overlay: None,
        }
    }

    /// Recover the owning [`OwnedViewport`] address from its offset-0 [`Viewport`] base pointer.
    ///
    /// Valid only for window viewports allocated via [`crate::viewport::alloc_window_viewport`],
    /// which satisfy [`OwnedViewport`]'s alignment.
    pub(crate) const fn from_base(vp: *const Viewport) -> *const Self {
        vp.cast::<std::ffi::c_void>().cast::<Self>()
    }

    /// Mutable variant of [`Self::from_base`].
    pub(crate) const fn from_base_mut(vp: *mut Viewport) -> *mut Self {
        vp.cast::<std::ffi::c_void>().cast::<Self>()
    }
}

/// The viewport of a live window, whose members C++ changes in place too.
///
/// It is a plain address,
/// used on the thread that holds the game-state mutex: each access is one field-sized load or
/// store and forms no reference.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportRef(NonNull<Viewport>);

impl ViewportRef {
    /// The viewport at an address, or none for null.
    pub(crate) const fn from_ptr(viewport: *mut Viewport) -> Option<Self> {
        match NonNull::new(viewport) {
            Some(viewport) => Some(Self(viewport)),
            None => None,
        }
    }

    /// The address of the record.
    pub(crate) const fn as_ptr(self) -> *mut Viewport {
        self.0.as_ptr()
    }

    /// A copy of the viewport as it is now.
    #[expect(unsafe_code, reason = "copies the live record")]
    pub(crate) fn get(self) -> Viewport {
        // SAFETY: The type's contract; the copy forms no reference.
        unsafe { self.0.as_ptr().read() }
    }

    record_accessors! {
        self => self.0.as_ptr();
        /// Screen coordinate left edge of the viewport
        both left, set_left: i32;
        /// Screen coordinate top edge of the viewport
        @public both top, set_top: i32;
        /// Screen width of the viewport
        both width, set_width: i32;
        /// Screen height of the viewport
        both height, set_height: i32;
        /// Virtual left coordinate
        @public both virtual_left, set_virtual_left: i32;
        /// Virtual top coordinate
        @public both virtual_top, set_virtual_top: i32;
        /// width << zoom
        @public both virtual_width, set_virtual_width: i32;
        /// height << zoom
        @public both virtual_height, set_virtual_height: i32;
        /// The zoom level of the viewport.
        @public both zoom, set_zoom: ZoomLevel;
        /// Vehicle to follow if following a vehicle, `VehicleID::Invalid` otherwise.
        @public both follow_vehicle, set_follow_vehicle: VehicleID;
        /// Currently shown x coordinate (virtual screen coordinate of topleft corner of the
        /// viewport).
        @public both scrollpos_x, set_scrollpos_x: i32;
        /// Currently shown y coordinate (virtual screen coordinate of topleft corner of the
        /// viewport).
        @public both scrollpos_y, set_scrollpos_y: i32;
        /// Current destination x coordinate to display (virtual screen coordinate of topleft
        /// corner of the viewport).
        @public both dest_scrollpos_x, set_dest_scrollpos_x: i32;
        /// Current destination y coordinate to display (virtual screen coordinate of topleft
        /// corner of the viewport).
        @public both dest_scrollpos_y, set_dest_scrollpos_y: i32;
    }
}

impl ViewportSign {
    /// The members' defaults.
    pub(crate) const fn new() -> Self {
        Self {
            center: 0,
            top: 0,
            width_normal: 0,
            width_small: 0,
        }
    }
}
impl TrackedViewportSign {
    /// The members' defaults.
    pub(crate) const fn new() -> Self {
        Self {
            base: ViewportSign::new(),
            kdtree_valid: false,
        }
    }
}

/// `ViewportStringFlag`: flags to control how Viewport Strings are rendered.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportStringFlag(u8);
impl ViewportStringFlag {
    /// Draw using the small font.
    pub const Small: Self = Self(0);
    /// Draw an extra text shadow. Should only be used with `ViewportStringFlag::Small`, as normal
    /// font already has a shadow.
    pub const Shadow: Self = Self(1);
    /// Draw a colour rect around the sign.
    pub const ColourRect: Self = Self(2);
    /// Draw a transparent rect around the sign.
    pub const TransparentRect: Self = Self(3);
    /// Draw text in colour.
    pub const TextColour: Self = Self(4);
}

/// `ViewportStringFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewportStringFlags(u8);
openttd_core::impl_enum_bitset!(
    ViewportStringFlags, ViewportStringFlag, u8;
    EMPTY, from_element, set, test
);
