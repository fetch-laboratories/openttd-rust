/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `rail_gui.h`: settings of the rail construction windows.

use crate::rail_type::RailType;
use crate::window_openers::openers;

/// `SignalCycleSettings`: settings for which signals are cycled through by control-clicking on
/// the signal with the signal tool.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SignalCycleSettings(u8);
crate::enum_type::impl_underlying!(SignalCycleSettings, u8; to_underlying);
impl SignalCycleSettings {
    /// Cycle through current signal group (block or path) only.
    pub const SIGNAL_CYCLE_GROUP: Self = Self(0);
    /// Cycle through all signals visible to the player.
    pub const SIGNAL_CYCLE_ALL: Self = Self(1);
}

/// `ShowBuildRailToolbar` (`rail_gui.h`): open the build rail toolbar window for a specific rail
/// type. It goes with #1513.
pub fn show_build_rail_toolbar(railtype: RailType) {
    (openers().show_build_rail_toolbar)(railtype);
}
