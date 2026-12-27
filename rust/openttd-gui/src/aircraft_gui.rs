/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for aircraft (`aircraft_gui.cpp`): the picture of one, and what its details show.

use crate::vehicle_gui::{
    SingleSprite, VehicleDraw, cargo_from, draw_built_value, draw_capacity,
    draw_cargo_icon_overlay, draw_transfer_credits, integer, palette_in_gui, parts_of_consist,
    rotor_image,
};
use openttd_kernels::gfx_type::FontSize;
use openttd_kernels::gui_api::{
    AircraftSubType, PAL_NONE, Rect, TextStyle, VehState, VehicleRef, draw_string,
    get_cargo_subtype_text, get_height, get_largest_cargo_icon_size, get_string,
    is_normal_aircraft, widget_dimensions,
};
use openttd_kernels::table::strings::STR_VEHICLE_INFO_CAPACITY_CAPACITY;
use openttd_kernels::zoom_func::scale_sprite_trad;

/// The part after a normal aircraft: its shadow, which can carry cargo too.
fn shadow(v: VehicleRef) -> VehicleRef {
    v.next().expect("an aircraft has a shadow")
}

/// `DrawAircraftDetails`: draw the details for the given vehicle at the given position `r`.
pub(crate) fn draw_aircraft_details(v: VehicleRef, r: Rect) {
    let line_height = get_height(FontSize::FS_NORMAL);
    let vsep_normal = widget_dimensions().vsep_normal;
    let mut feeder_share = 0_i64;

    let mut y = r.top;
    for u in parts_of_consist(v) {
        if is_normal_aircraft(u.subtype()) {
            draw_built_value(u, r, y);
            y += line_height;

            let mail = shadow(u);
            if mail.cargo_cap() == 0 {
                draw_capacity(u, r, y);
            } else {
                let capacity = get_string(
                    STR_VEHICLE_INFO_CAPACITY_CAPACITY,
                    [
                        integer(u.cargo_type().base()),
                        integer(u.cargo_cap()),
                        integer(mail.cargo_type().base()),
                        integer(mail.cargo_cap()),
                        integer(get_cargo_subtype_text(u).base()),
                    ],
                );
                draw_string(r.left, r.right, y, &capacity, TextStyle::DEFAULT);
            }
            y += line_height + vsep_normal;
        }

        if u.cargo_cap() != 0 {
            let cargo_count = u.cargo_stored_count();

            if cargo_count != 0 {
                // Cargo names (fix pluralness)
                let text = cargo_from(u.cargo_type(), cargo_count, u.cargo_first_station());
                draw_string(r.left, r.right, y, &text, TextStyle::DEFAULT);
                y += line_height;
                feeder_share = feeder_share.saturating_add(u.cargo_feeder_share());
            }
        }
    }

    y += vsep_normal;
    draw_transfer_credits(r, y, feeder_share);
}

/// `DrawAircraftImage`: draws an image of an aircraft.
pub(crate) fn draw_aircraft_image(picture: &VehicleDraw) {
    let v = picture.v;
    let sprite = SingleSprite::of(picture);
    let (x, y) = (sprite.x, sprite.y);
    let helicopter = v.subtype() == AircraftSubType::AIR_HELICOPTER.to_underlying();

    let mut heli_offs = 0;

    let crashed = v.vehstatus().test(VehState::Crashed);
    let pal = palette_in_gui(v, crashed);
    sprite.seq.draw(x, y, pal, crashed);

    // Aircraft can store cargo in their shadow, show this if present.
    let u = shadow(v);
    let mut dx = 0;
    if u.cargo_cap() > 0 && u.cargo_type() != v.cargo_type() {
        dx = (get_largest_cargo_icon_size().width / 2).cast_signed();
        draw_cargo_icon_overlay(x + dx, y, u.cargo_type());
    }
    if v.cargo_cap() > 0 {
        draw_cargo_icon_overlay(x - dx, y, v.cargo_type());
    }

    if helicopter {
        heli_offs = scale_sprite_trad(5);
        rotor_image(v, picture.image_type).draw(x, y - heli_offs, PAL_NONE, false);
    }
    if v.index() == picture.selection {
        sprite.draw_frame(heli_offs);
    }
}
