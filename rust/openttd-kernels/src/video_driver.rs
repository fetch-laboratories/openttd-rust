/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The settings that `video/video_driver.cpp` and `video/win32_v.cpp` define, and what Rust asks of
//! the active video driver.
//!
//! C++ reads and writes them in place. The game-state mutex serializes every access.

use crate::game_state::GameState;

/// `_video_hw_accel`: whether to consider hardware accelerated video drivers on startup.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_video_hw_accel")]
pub(crate) static VIDEO_HW_ACCEL: GameState<bool> = GameState::new(false);
/// `_video_vsync`: whether we should use vsync (only if active video driver supports HW
/// acceleration).
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_video_vsync")]
pub(crate) static VIDEO_VSYNC: GameState<bool> = GameState::new(false);
/// `_window_maximize`: whether the game starts in a maximized window.
#[cfg(windows)]
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_window_maximize")]
pub(crate) static WINDOW_MAXIMIZE: GameState<bool> = GameState::new(false);

/// `VideoDriver::GetInstance()->HasGUI()`: whether the video driver has a graphical user interface
/// with the end user.
pub(crate) fn has_gui() -> bool {
    (crate::openttd::startup_services().video_has_gui)() != 0
}

/// `VideoDriver::GetInstance() == nullptr || VideoDriver::GetInstance()->HasGUI()`.
pub(crate) fn no_driver_or_has_gui() -> bool {
    !crate::driver::has_video_driver() || has_gui()
}
