/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI stuff related to terraforming (`terraform_gui.h`), which is still C++ (#1514).

use crate::window_gui::WindowRef;
use crate::window_openers::openers;

/// `ShowTerraformToolbar`: show the toolbar for terraforming in the game. `link` is the toolbar we
/// might want to link to, which then moves beside it.
pub fn show_terraform_toolbar(link: Option<WindowRef>) {
    let link = link.map_or(std::ptr::null_mut(), WindowRef::as_ptr);
    (openers().show_terraform_toolbar)(link);
}
