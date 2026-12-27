/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! GUI for road vehicles (`roadveh_gui.cpp`): the picture of one, and what its details show.

use crate::vehicle_gui::{
    CargoIconOverlay, VehicleDraw, add_cargo_icon_overlay, draw_built_value, draw_capacity,
    draw_cargo_icon_overlays, draw_part, draw_transfer_credits, give_back, integer,
    parts_of_consist, show_cargo_icon_overlay, take_out, text_of_cargo,
};
use openttd_core::strings_type::TextDirection;
use openttd_kernels::cargo_type::CargoType;
use openttd_kernels::gfx_type::{Colours, FontSize, TextColour};
use openttd_kernels::gui_api::{
    FrameFlag, FrameFlags, GameState, Point, Rect, TextStyle, VehicleRef, centre_bounds,
    draw_clipped_to, draw_frame_rect, draw_string, get_cargo_subtype_text, get_height,
    get_list_separator, get_string, iterate_sorted_cargo_specs, road, widget_dimensions,
};
use openttd_kernels::language::current_text_dir;
use openttd_kernels::strings_type::{StringID, StringParameterData};
use openttd_kernels::table::strings::{
    STR_EMPTY, STR_JUST_CARGO, STR_NULL, STR_VEHICLE_DETAILS_TRAIN_ARTICULATED_RV_CAPACITY,
};
use openttd_kernels::zoom_func::scale_sprite_trad;

/// The capacity of an articulated road vehicle, for each cargo that it can carry, with its subtype.
fn articulated_capacity(v: VehicleRef) -> Vec<u8> {
    const NUM_CARGO: usize = CargoType::NUM_CARGO.base() as usize;
    let mut max_cargo = [0_u32; NUM_CARGO];
    let mut subtype_text = [STR_NULL; NUM_CARGO];

    for u in parts_of_consist(v) {
        let cargo = usize::from(u.cargo_type().base());
        max_cargo[cargo] = max_cargo[cargo].wrapping_add(u.cargo_cap().into());
        if u.cargo_cap() > 0 {
            let text: StringID = get_cargo_subtype_text(u);
            if text != STR_EMPTY {
                subtype_text[cargo] = text;
            }
        }
    }

    let mut capacity = Vec::new();
    let list_separator = get_list_separator();

    let mut first = true;
    for cs in iterate_sorted_cargo_specs() {
        let cargo_type = cs.index();
        let cargo = usize::from(cargo_type.base());
        if max_cargo[cargo] > 0 {
            if !first {
                capacity.extend_from_slice(&list_separator);
            }

            let params = [integer(cargo_type.base()), integer(max_cargo[cargo])];
            capacity.extend(get_string(STR_JUST_CARGO, params));

            if subtype_text[cargo] != STR_NULL {
                capacity.extend(get_string(subtype_text[cargo], []));
            }

            first = false;
        }
    }
    capacity
}

/// `DrawRoadVehDetails`: draw the details for the given vehicle at the given position `r`.
pub(crate) fn draw_road_veh_details(v: VehicleRef, r: Rect) {
    let line_height = get_height(FontSize::FS_NORMAL);
    let vsep_normal = widget_dimensions().vsep_normal;
    let articulated = v.has_articulated_part();
    // Draw the first line below the sprite of an articulated RV instead of after it.
    let mut y = r.top
        + if articulated {
            scale_sprite_trad(15)
        } else {
            0
        };
    let mut feeder_share = 0_i64;

    draw_built_value(v, r, y);
    y += line_height;

    if articulated {
        let capacity = get_string(
            STR_VEHICLE_DETAILS_TRAIN_ARTICULATED_RV_CAPACITY,
            [StringParameterData::String(&articulated_capacity(v))],
        );
        let blue = TextStyle {
            colour: TextColour::TC_BLUE,
            ..TextStyle::DEFAULT
        };
        draw_string(r.left, r.right, y, &capacity, blue);
        y += line_height + vsep_normal;

        for u in parts_of_consist(v) {
            if u.cargo_cap() == 0 {
                continue;
            }

            if u.cargo_stored_count() > 0 {
                feeder_share = feeder_share.saturating_add(u.cargo_feeder_share());
            }
            draw_string(r.left, r.right, y, &text_of_cargo(u), TextStyle::DEFAULT);
            y += line_height;
        }
        y += vsep_normal;
    } else {
        draw_capacity(v, r, y);
        y += line_height + vsep_normal;

        if v.cargo_stored_count() > 0 {
            feeder_share = feeder_share.saturating_add(v.cargo_feeder_share());
        }
        draw_string(r.left, r.right, y, &text_of_cargo(v), TextStyle::DEFAULT);
        y += line_height + vsep_normal;
    }

    // Draw Transfer credits text
    draw_transfer_credits(r, y, feeder_share);
}

/// `overlays` of `DrawRoadVehImage`: list of overlays, only used if cargo icon overlays are enabled.
static OVERLAYS: GameState<Vec<CargoIconOverlay>> = GameState::new(Vec::new());

/// `DrawRoadVehImage`: draws an image of a road vehicle chain.
pub(crate) fn draw_road_veh_image(picture: &VehicleDraw) {
    let r = picture.r;
    let rtl = current_text_dir() == TextDirection::TD_RTL;
    let max_width = r.width();

    draw_clipped_to(r, || {
        let do_overlays = show_cargo_icon_overlay();
        let mut overlays = take_out(&OVERLAYS);

        let mut px = if rtl {
            max_width.wrapping_add(picture.skip)
        } else {
            picture.skip.wrapping_neg()
        };
        let y = r.height() / 2;
        for u in parts_of_consist(picture.v) {
            if !(if rtl { px > 0 } else { px < max_width }) {
                break;
            }
            let mut offset = Point::default();
            let width = road::get_display_image_width(u, Some(&mut offset));

            if if rtl {
                px.wrapping_add(width) > 0
            } else {
                px.wrapping_sub(width) < max_width
            } {
                draw_part(u, picture.image_type, px, y, offset);
            }

            if do_overlays {
                add_cargo_icon_overlay(&mut overlays, px, width, u);
            }
            px = px.wrapping_add(if rtl { -width } else { width });
        }

        if do_overlays {
            draw_cargo_icon_overlays(&overlays, y);
            overlays.clear();
        }
        give_back(&OVERLAYS, overlays);

        if picture.v.index() == picture.selection {
            // As in the original, `_cur_dpi` is still that of the area, to which the frame adds the
            // place of the area once more.
            let height = scale_sprite_trad(12);
            let top = centre_bounds(r.top, r.bottom, height);
            let (left, right) = if rtl { (px, max_width) } else { (0, px) };
            let hr = Rect {
                left: left.wrapping_add(r.left),
                top,
                right: right.wrapping_sub(1).wrapping_add(r.left),
                bottom: top + height - 1,
            };
            draw_frame_rect(
                hr.expand(widget_dimensions().bevel),
                Colours::COLOUR_WHITE,
                FrameFlags::from_element(FrameFlag::BorderOnly),
            );
        }
    });
}
