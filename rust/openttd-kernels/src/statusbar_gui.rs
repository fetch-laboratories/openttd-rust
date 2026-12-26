/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions, definitions and such used only by the GUI (`statusbar_gui.h`).

/* StatusBarInvalidate: data for the invalidation of the status bar. */

/// `SBI_SAVELOAD_START`: started saving.
pub(crate) const SBI_SAVELOAD_START: i32 = 0;
/// `SBI_SAVELOAD_FINISH`: finished saving.
pub(crate) const SBI_SAVELOAD_FINISH: i32 = 1;
