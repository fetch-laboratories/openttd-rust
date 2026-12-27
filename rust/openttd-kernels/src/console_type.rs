/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Globally used console related types (`console_type.h`).

use crate::gfx_type::TextColour;

/// `IConsoleModes`: modes of the in-game console.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IConsoleModes(u8);
impl IConsoleModes {
    /// In-game console is opened, whole screen.
    pub const ICONSOLE_FULL: Self = Self(0);
    /// In-game console is opened, upper 1/3 of the screen.
    pub const ICONSOLE_OPENED: Self = Self(1);
    /// In-game console is closed.
    pub const ICONSOLE_CLOSED: Self = Self(2);
}

/* Colours of the console messages. */
/// Default colour of the console.
pub const CC_DEFAULT: TextColour = TextColour::TC_SILVER;
/// Colour for error lines.
pub const CC_ERROR: TextColour = TextColour::TC_RED;
/// Colour for warning lines.
pub const CC_WARNING: TextColour = TextColour::TC_LIGHT_BLUE;
/// Colour for help lines.
pub const CC_HELP: TextColour = TextColour::TC_LIGHT_BLUE;
/// Colour for information lines.
pub const CC_INFO: TextColour = TextColour::TC_YELLOW;
/// Colour for debug output.
pub const CC_DEBUG: TextColour = TextColour::TC_LIGHT_BROWN;
/// Colour for the console's commands.
pub const CC_COMMAND: TextColour = TextColour::TC_GOLD;
/// White console lines for various things such as the welcome.
pub const CC_WHITE: TextColour = TextColour::TC_WHITE;
