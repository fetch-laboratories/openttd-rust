/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI Functions related to companies (`company_gui.h`).

use crate::company_func::get_company_palette;
use crate::company_type::{CompanyID, CompanyManagerFace};
use crate::geometry_type::Rect;
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::Colours;
use crate::sprites::SPR_COMPANY_ICON;
use crate::window_openers::openers;

/// `DrawCompanyIcon` (`company_cmd.cpp`): draw the icon of company `c` at `x` and `y`.
pub fn draw_company_icon(c: CompanyID, x: i32, y: i32) {
    draw_sprite(
        SPR_COMPANY_ICON,
        get_company_palette(c),
        x,
        y,
        None,
        gui_zoom(),
    );
}

/// `DrawCompanyIcon`, for the C++ windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_company_icon(c: u8, x: i32, y: i32) {
    draw_company_icon(CompanyID::from_base(c), x, y);
}

/// `DrawCompanyManagerFace` (`company_manager_face.h`): draws the face of a company manager's face.
///
/// `cmf` is the company manager's face, `colour` the (background) colour of the gradient, and `r` the
/// rectangle to draw it in. It goes with #1515.
pub fn draw_company_manager_face(cmf: &CompanyManagerFace, colour: Colours, r: Rect) {
    (openers().draw_company_manager_face)(cmf, colour, &raw const r);
}

/// `ShowCompanyFinances` (`company_gui.h`): open the finances window of a company. It goes with
/// #1515.
pub fn show_company_finances(company: CompanyID) {
    (openers().show_company_finances)(company);
}

/// `ShowCompanyStations` (`company_gui.h`): open the list of stations of a company. It goes with
/// #1516.
pub fn show_company_stations(company: CompanyID) {
    (openers().show_company_stations)(company);
}
