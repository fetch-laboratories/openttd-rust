/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Types related to zooming in and out, from `zoom_type.h`.

/// `ZoomLevel`: all zoom levels we know. The underlying type is signed so subtract-and-Clamp
/// works without need for casting.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ZoomLevel(i8);
crate::enum_type::impl_underlying!(ZoomLevel, i8; #[cfg(test)] from_underlying, #[cfg(test)] to_underlying);

impl ZoomLevel {
    /// Begin for iteration; the minimum zoom level.
    pub(crate) const BEGIN: Self = Self(0);
    /// The normal zoom level.
    #[expect(
        non_upper_case_globals,
        reason = "the enumerator name of the original ZoomLevel (zoom_type.h)"
    )]
    pub(crate) const Normal: Self = Self(2);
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

/// `ZOOM_BASE_SHIFT`; the pin's `uint`, held as the `int` the enumeration's `operator +` takes.
pub(crate) const ZOOM_BASE_SHIFT: i32 = ZoomLevel::Normal.0 as i32;
/// `ZOOM_BASE`; the pin's `uint`, held as the `int` the products with it are stored to.
pub(crate) const ZOOM_BASE: i32 = 1 << ZOOM_BASE_SHIFT;
