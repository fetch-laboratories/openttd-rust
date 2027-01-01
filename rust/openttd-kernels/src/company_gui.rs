/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI Functions related to companies (`company_gui.h`).

use crate::bitmath_func::SetBitIterator;
use crate::company_func::get_company_palette;
use crate::company_manager_face::{
    FaceVarType, get_active_face_vars, get_company_manager_face_vars,
};
use crate::company_type::{CompanyID, CompanyManagerFace};
use crate::geometry_type::{Rect, centre_bounds};
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::{draw_sprite, get_sprite_size};
use crate::gfx_type::Colours;
use crate::services_assert::not_reached;
use crate::sprite::get_colour_palette;
use crate::sprites::{
    PAL_NONE, PALETTE_TO_BLUE, PALETTE_TO_BROWN, PALETTE_TO_GREEN, SPR_COMPANY_ICON, SPR_GRADIENT,
};
use crate::window_func::set_window_dirty;
use crate::window_openers::openers;
use crate::window_type::{WindowClass, WindowNumber};

/// `DirtyCompanyInfrastructureWindows` (`company_gui.h`): mark the company and company
/// infrastructure windows of `company` dirty.
pub(crate) fn dirty_company_infrastructure_windows(company: CompanyID) {
    set_window_dirty(WindowClass::WC_COMPANY, WindowNumber::from(company));
    set_window_dirty(
        WindowClass::WC_COMPANY_INFRASTRUCTURE,
        WindowNumber::from(company),
    );
}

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

/// `DrawCompanyManagerFace` (`company_gui.cpp`): draws the face of a company manager's face.
///
/// `cmf` is the company manager's face, `colour` the (background) colour of the gradient, and `r` the
/// rectangle to draw it in.
pub fn draw_company_manager_face(cmf: &CompanyManagerFace, colour: Colours, r: Rect) {
    let zoom = gui_zoom();
    // Determine offset from centre of drawing rect.
    let (d, _) = get_sprite_size(SPR_GRADIENT, zoom);
    let x = centre_bounds(r.left, r.right, d.width.cast_signed());
    let y = centre_bounds(r.top, r.bottom, d.height.cast_signed());

    let vars = get_company_manager_face_vars(cmf.style);

    // First determine which parts are enabled.
    let active_vars = get_active_face_vars(cmf, vars);

    let mut palettes = [PAL_NONE; 64];

    // Second, get palettes.
    for var in SetBitIterator::new(active_vars) {
        let info = &vars[usize::from(var)];
        if info.r#type != FaceVarType::Palette {
            continue;
        }

        let pal = match info.get_bits(cmf) {
            0 => PALETTE_TO_BROWN,
            1 => PALETTE_TO_BLUE,
            2 => PALETTE_TO_GREEN,
            _ => not_reached(),
        };
        for affected_var in SetBitIterator::new(info.data.affected_vars) {
            palettes[usize::from(affected_var)] = pal;
        }
    }

    // Draw the gradient (background)
    draw_sprite(SPR_GRADIENT, get_colour_palette(colour), x, y, None, zoom);

    // Thirdly, draw sprites.
    for var in SetBitIterator::new(active_vars) {
        let info = &vars[usize::from(var)];
        if info.r#type != FaceVarType::Sprite {
            continue;
        }

        let pal = palettes[usize::from(var)];
        draw_sprite(info.get_sprite(cmf), pal, x, y, None, zoom);
    }
}

/// `DrawCompanyManagerFace`, for the C++ windows of `company_gui.cpp` until #1515 PR 4.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_company_manager_face(
    cmf: &CompanyManagerFace,
    colour: u8,
    r: &Rect,
) {
    draw_company_manager_face(cmf, Colours::from_underlying(colour), *r);
}

/// `ShowCompanyFinances` (`company_gui.h`): open the finances window of a company. It goes with
/// #1515.
pub fn show_company_finances(company: CompanyID) {
    (openers().show_company_finances)(company);
}
