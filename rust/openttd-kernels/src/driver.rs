/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The settings that `driver.cpp` defines: the drivers' names, the resolution and the emulated
//! right click.
//!
//! C++ reads and writes them in place. The game-state mutex serializes every access, and a view of
//! a string ends before the next assignment.

use crate::game_state::GameState;
use crate::industrytype::NativeVec;

/// `Dimension` (`geometry_type.hpp`): dimensions (a width and height) of a rectangle in 2D.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Dimension {
    /// The width.
    pub width: u32,
    /// The height.
    pub height: u32,
}

/// `_ini_videodriver`: the video driver as stored in the configuration file.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_ini_videodriver")]
pub(crate) static INI_VIDEODRIVER: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_cur_resolution`: the current resolution.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_cur_resolution")]
pub(crate) static CUR_RESOLUTION: GameState<Dimension> = GameState::new(Dimension {
    width: 0,
    height: 0,
});
/// `_rightclick_emulate`: whether right clicking is emulated.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_rightclick_emulate")]
pub(crate) static RIGHTCLICK_EMULATE: GameState<bool> = GameState::new(false);
/// `_ini_sounddriver`: the sound driver as stored in the configuration file.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_ini_sounddriver")]
pub(crate) static INI_SOUNDDRIVER: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_ini_musicdriver`: the music driver as stored in the configuration file.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_ini_musicdriver")]
pub(crate) static INI_MUSICDRIVER: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
/// `_ini_blitter`: the blitter as stored in the configuration file.
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
#[unsafe(export_name = "_ini_blitter")]
pub(crate) static INI_BLITTER: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());
