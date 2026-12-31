/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types related to zooming in and out, from `zoom_type.h`.
use openttd_core::base_bitset_type;

/// `ZoomLevel`: all zoom levels we know. The underlying type is signed so subtract-and-Clamp
/// works without need for casting.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ZoomLevel(i8);
crate::enum_type::impl_underlying!(ZoomLevel, i8);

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

    /// `++zoom`: one level further out.
    pub(crate) const fn incremented(self) -> Self {
        Self(self.0.wrapping_add(1))
    }

    /// `--zoom`: one level further in.
    pub(crate) const fn decremented(self) -> Self {
        Self(self.0.wrapping_sub(1))
    }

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

/// The `BaseBitSet` methods the callers use. `impl_enum_bitset!` takes an unsigned element;
/// `ZoomLevel` is signed, and the levels in a set are not negative.
impl ZoomLevels {
    /// `Test`: whether `zoom` is set.
    #[must_use]
    pub const fn test(self, zoom: ZoomLevel) -> bool {
        base_bitset_type::test(self.0 as u64, zoom.0.cast_unsigned())
    }

    /// `Set`: this set with `zoom` added.
    #[must_use]
    pub const fn set(self, zoom: ZoomLevel) -> Self {
        Self(base_bitset_type::set_u8(self.0, zoom.0.cast_unsigned()))
    }

    /// `None`: whether no level is set.
    #[must_use]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The levels that are set, from the most detailed one.
    pub fn iter(self) -> impl Iterator<Item = ZoomLevel> {
        ZoomLevel::range_inclusive(ZoomLevel::Min, ZoomLevel::Max)
            .filter(move |&zoom| self.test(zoom))
    }
}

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

/// `operator -`, as `operator +`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the operator's static_cast of the int difference to the int8_t enumeration"
)]
impl std::ops::Sub<i32> for ZoomLevel {
    type Output = Self;
    fn sub(self, rhs: i32) -> Self {
        Self(i32::from(self.0).wrapping_sub(rhs) as i8)
    }
}

/// `ZOOM_BASE_SHIFT`; the pin's `uint`, held as the `int` the enumeration's `operator +` takes.
pub(crate) const ZOOM_BASE_SHIFT: i32 = ZoomLevel::Normal.0 as i32;
/// `ZOOM_BASE`; the pin's `uint`, held as the `int` the products with it are stored to.
pub(crate) const ZOOM_BASE: i32 = 1 << ZOOM_BASE_SHIFT;

/// `MIN_INTERFACE_SCALE`.
pub(crate) const MIN_INTERFACE_SCALE: i32 = 100;
/// `MAX_INTERFACE_SCALE`.
pub(crate) const MAX_INTERFACE_SCALE: i32 = 500;
