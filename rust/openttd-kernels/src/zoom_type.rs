/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types related to zooming in and out, from `zoom_type.h`.

/// `ZoomLevel`: all zoom levels we know. The underlying type is signed so subtract-and-Clamp
/// works without need for casting.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ZoomLevel(i8);
crate::enum_type::impl_underlying!(ZoomLevel, i8);

impl ZoomLevel {
    // Our possible zoom-levels
    /// Begin for iteration.
    pub const BEGIN: Self = Self(0);
    /// Minimum zoom level.
    pub const MIN: Self = Self::BEGIN;
    /// Zoomed 4 times in.
    pub const IN_4X: Self = Self::BEGIN;
    /// Zoomed 2 times in.
    pub const IN_2X: Self = Self(1);
    /// The normal zoom level.
    pub const NORMAL: Self = Self(2);
    /// Zoomed 2 times out.
    pub const OUT_2X: Self = Self(3);
    /// Zoomed 4 times out.
    pub const OUT_4X: Self = Self(4);
    /// Zoomed 8 times out.
    pub const OUT_8X: Self = Self(5);
    /// Maximum zoom level.
    pub const MAX: Self = Self::OUT_8X;
    /// End for iteration.
    pub const END: Self = Self(6);

    // Here we define in which zoom viewports are
    /// Default zoom level for viewports.
    pub const VIEWPORT: Self = Self::NORMAL;
    /// Default zoom level for the news messages.
    pub const NEWS: Self = Self::NORMAL;
    /// Default zoom level for the industry view.
    pub const INDUSTRY: Self = Self::OUT_2X;
    /// Default zoom level for the town view.
    pub const TOWN: Self = Self::NORMAL;
    /// Default zoom level for the aircraft view.
    pub const AIRCRAFT: Self = Self::NORMAL;
    /// Default zoom level for the ship view.
    pub const SHIP: Self = Self::NORMAL;
    /// Default zoom level for the train view.
    pub const TRAIN: Self = Self::NORMAL;
    /// Default zoom level for the road vehicle view.
    pub const ROAD_VEHICLE: Self = Self::NORMAL;
    /// Default zoom level for the world screen shot.
    pub const WORLD_SCREENSHOT: Self = Self::NORMAL;

    /// All zoom levels below or equal to this will result in details on the screen, like
    /// road-work, ...
    pub const DETAIL: Self = Self::OUT_2X;
    /// All zoom levels above this will not show text effects.
    pub const TEXT_EFFECT: Self = Self::OUT_2X;

    /// `for (ZoomLevel i = first; i <= last; i++)`.
    pub fn range_inclusive(first: Self, last: Self) -> impl Iterator<Item = Self> {
        (first.0..=last.0).map(Self)
    }
}

/// `ZoomLevels`: a set of zoom levels.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ZoomLevels(u8);
crate::enum_type::impl_underlying!(ZoomLevels, u8);

/// `ZOOM_BASE_SHIFT`.
pub const ZOOM_BASE_SHIFT: u32 = ZoomLevel::NORMAL.0 as u32;
/// `ZOOM_BASE`.
pub const ZOOM_BASE: u32 = 1 << ZOOM_BASE_SHIFT;
