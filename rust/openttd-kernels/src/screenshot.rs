/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `screenshot.h`: the format and the types of the screenshots.
//!
//! C++ reads and writes it in place. The game-state mutex serializes every access, and a view of
//! a string ends before the next assignment.

use crate::game_state::GameState;
use crate::industrytype::NativeVec;

/// `ScreenshotType`: type of requested screenshot.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ScreenshotType(u8);
crate::enum_type::impl_underlying!(ScreenshotType, u8; to_underlying);
#[expect(
    dead_code,
    reason = "the original's whole set; only a crash takes the raw screenshot"
)]
impl ScreenshotType {
    /// Screenshot of viewport.
    pub(crate) const SC_VIEWPORT: Self = Self(0);
    /// Raw screenshot from blitter buffer.
    pub(crate) const SC_CRASHLOG: Self = Self(1);
    /// Fully zoomed in screenshot of the visible area.
    pub(crate) const SC_ZOOMEDIN: Self = Self(2);
    /// Zoomed to default zoom level screenshot of the visible area.
    pub(crate) const SC_DEFAULTZOOM: Self = Self(3);
    /// World screenshot.
    pub(crate) const SC_WORLD: Self = Self(4);
    /// Heightmap of the world.
    pub(crate) const SC_HEIGHTMAP: Self = Self(5);
    /// Minimap screenshot.
    pub(crate) const SC_MINIMAP: Self = Self(6);
}

/// `_screenshot_format_name`: extension of the current screenshot format.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_screenshot_format_name")]
pub(crate) static SCREENSHOT_FORMAT_NAME: GameState<NativeVec<u8>> =
    GameState::new(NativeVec::new());
