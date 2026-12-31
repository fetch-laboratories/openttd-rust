/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions, definitions and such used only by the GUI (`statusbar_gui.h`).

/// `StatusBarInvalidate`: what of the statusbar must be invalidated?
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StatusBarInvalidate(u8);
crate::enum_type::impl_underlying!(StatusBarInvalidate, u8; to_underlying, from_underlying);
impl StatusBarInvalidate {
    /// Started saving.
    pub const SBI_SAVELOAD_START: Self = Self(0);
    /// Finished saving.
    pub const SBI_SAVELOAD_FINISH: Self = Self(1);
    /// Start scrolling news.
    pub const SBI_SHOW_TICKER: Self = Self(2);
    /// Show a reminder (dot on the right side of the statusbar).
    pub const SBI_SHOW_REMINDER: Self = Self(3);
    /// Abort current news display (active news were deleted).
    pub const SBI_NEWS_DELETED: Self = Self(4);
}
