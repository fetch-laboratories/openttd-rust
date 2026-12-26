/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Types related to viewports (`viewport_type.h`).

use crate::vehicle_type::VehicleID;
use crate::zoom_type::ZoomLevel;

/// `ZoomStateChange`: directions of zooming. `ZOOM_NONE` joins with its first Rust user.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ZoomStateChange(u8);
crate::enum_type::impl_underlying!(ZoomStateChange, u8; to_underlying);
impl ZoomStateChange {
    /// Zoom in (get more detailed view).
    pub(crate) const ZOOM_IN: Self = Self(0);
    /// Zoom out (get helicopter view).
    pub(crate) const ZOOM_OUT: Self = Self(1);
}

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
}

/// `TrackedViewportSign`: a viewport sign that tracks whether it is valid for entering into a
/// `Kdtree`, with the members of its base `ViewportSign`: location information about a sign as
/// seen on the viewport.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackedViewportSign {
    /// The center position of the sign
    pub center: i32,
    /// The top of the sign
    pub top: i32,
    /// The width when not zoomed out (normal font)
    pub width_normal: u16,
    /// The width when zoomed out (small font)
    pub width_small: u16,
    /// Are the sign data valid for use with the `_viewport_sign_kdtree`?
    pub kdtree_valid: bool,
}
impl TrackedViewportSign {
    /// The members' defaults.
    pub(crate) const fn new() -> Self {
        Self {
            center: 0,
            top: 0,
            width_normal: 0,
            width_small: 0,
            kdtree_valid: false,
        }
    }
}

crate::abi::layouts! {
    fn abi_layout;
    "TrackedViewportSign" ["signs_base"] => TrackedViewportSign {
        center,
        top,
        width_normal,
        width_small,
        kdtree_valid,
    };
}
