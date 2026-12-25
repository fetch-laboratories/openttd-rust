/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types related to zooming in and out, from `zoom_type.h`.

/// `ZoomLevel`: all zoom levels we know. The underlying type is signed so subtract-and-Clamp
/// works without need for casting.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ZoomLevel(i8);
crate::enum_type::impl_underlying!(ZoomLevel, i8);

#[expect(
    non_upper_case_globals,
    reason = "the enumerator names of the original ZoomLevel (zoom_type.h)"
)]
impl ZoomLevel {
    // Our possible zoom-levels
    /// Begin for iteration.
    pub const Begin: Self = Self(0);
    /// Minimum zoom level.
    pub const Min: Self = Self::Begin;
    /// Zoomed 4 times in.
    pub const In4x: Self = Self::Begin;
    /// Zoomed 2 times in.
    pub const In2x: Self = Self(1);
    /// The normal zoom level.
    pub const Normal: Self = Self(2);
    /// Zoomed 2 times out.
    pub const Out2x: Self = Self(3);
    /// Zoomed 4 times out.
    pub const Out4x: Self = Self(4);
    /// Zoomed 8 times out.
    pub const Out8x: Self = Self(5);
    /// Maximum zoom level.
    pub const Max: Self = Self::Out8x;
    /// End for iteration.
    pub const End: Self = Self(6);

    // Here we define in which zoom viewports are
    /// Default zoom level for viewports.
    pub const Viewport: Self = Self::Normal;
    /// Default zoom level for the news messages.
    pub const News: Self = Self::Normal;
    /// Default zoom level for the industry view.
    pub const Industry: Self = Self::Out2x;
    /// Default zoom level for the town view.
    pub const Town: Self = Self::Normal;
    /// Default zoom level for the aircraft view.
    pub const Aircraft: Self = Self::Normal;
    /// Default zoom level for the ship view.
    pub const Ship: Self = Self::Normal;
    /// Default zoom level for the train view.
    pub const Train: Self = Self::Normal;
    /// Default zoom level for the road vehicle view.
    pub const RoadVehicle: Self = Self::Normal;
    /// Default zoom level for the world screen shot.
    pub const WorldScreenshot: Self = Self::Normal;

    /// All zoom levels below or equal to this will result in details on the screen, like
    /// road-work, ...
    pub const Detail: Self = Self::Out2x;
    /// All zoom levels above this will not show text effects.
    pub const TextEffect: Self = Self::Out2x;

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

/// `operator +` of `DECLARE_ENUM_AS_SEQUENTIAL(ZoomLevel)`, which casts the promoted `int` sum
/// back to the underlying type.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the operator's static_cast of the int sum to the int8_t enumeration"
)]
impl std::ops::Add<i32> for ZoomLevel {
    type Output = Self;
    fn add(self, rhs: i32) -> Self {
        Self(i32::from(self.0).wrapping_add(rhs) as i8)
    }
}

/// `ZOOM_BASE_SHIFT`; the pin's `uint`, held as the `int` the enumeration's `operator +` takes.
pub(crate) const ZOOM_BASE_SHIFT: i32 = ZoomLevel::Normal.0 as i32;
/// `ZOOM_BASE`; the pin's `uint`, held as the `int` the products with it are stored to.
pub(crate) const ZOOM_BASE: i32 = 1 << ZOOM_BASE_SHIFT;
