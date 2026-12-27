/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `rail_gui.h`: settings of the rail construction windows.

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
