/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions, definitions and such used only by the GUI (`window_gui.h`).

/// `FrameFlag`: flags to describe the look of the frame.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameFlag(u8);
impl FrameFlag {
    /// Makes the background transparent if set
    pub const Transparent: Self = Self(0);
}

/// `FrameFlags`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameFlags(u8);
openttd_core::impl_enum_bitset!(FrameFlags, FrameFlag, u8; EMPTY, from_element);
