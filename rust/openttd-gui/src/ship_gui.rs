/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for ships (`ship_gui.cpp`): the picture of one, and what its details show.

use crate::vehicle_gui::{
    SingleSprite, VehicleDraw, draw_built_value, draw_capacity, draw_cargo_icon_overlay,
    draw_transfer_credits, text_of_cargo,
};
use openttd_kernels::gfx_type::FontSize;
use openttd_kernels::gui_api::{
    Rect, TextStyle, VehicleRef, draw_string, get_height, get_vehicle_palette, widget_dimensions,
};

/// `DrawShipImage`: draws an image of a ship.
pub(crate) fn draw_ship_image(picture: &VehicleDraw) {
    let v = picture.v;
    let sprite = SingleSprite::of(picture);
    let (x, y) = (sprite.x, sprite.y);

    sprite.seq.draw(x, y, get_vehicle_palette(v), false);
    if v.cargo_cap() > 0 {
        draw_cargo_icon_overlay(x, y, v.cargo_type());
    }

    if v.index() == picture.selection {
        sprite.draw_frame(0);
    }
}

/// `DrawShipDetails`: draw the details for the given vehicle at the given position `r`.
pub(crate) fn draw_ship_details(v: VehicleRef, r: Rect) {
    let line_height = get_height(FontSize::FS_NORMAL);
    let vsep_normal = widget_dimensions().vsep_normal;
    let mut y = r.top;

    draw_built_value(v, r, y);
    y += line_height;

    draw_capacity(v, r, y);
    y += line_height + vsep_normal;

    draw_string(r.left, r.right, y, &text_of_cargo(v), TextStyle::DEFAULT);
    y += line_height + vsep_normal;

    // Draw Transfer credits text
    draw_transfer_credits(r, y, v.cargo_feeder_share());
}
