/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Test-only: the sprite fonts, and a setting.

use super::{fcsettings, load_font_caches};
use crate::gfx_type::FontSizes;

/// Load the sprite fonts, at the interface scale of the bound `gfxinit` table.
pub(crate) fn install() {
    load_font_caches(FontSizes::EMPTY);
}

/// `_fcsettings.global_aa = true`.
#[expect(
    unsafe_code,
    reason = "a store to the static of the test's own process"
)]
pub(crate) fn set_global_aa() {
    // SAFETY: Each test has its own process.
    unsafe { (*fcsettings()).global_aa = true };
}
