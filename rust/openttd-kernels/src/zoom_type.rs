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
}
