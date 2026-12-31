/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing custom road stops (`newgrf_roadstop.cpp`): the layout of a stop on its tile, and its
//! picture in the windows that place it.

use super::{
    RoadStopDrawMode, RoadStopDrawModes, RoadStopResolverObject, RoadStopScopeResolver,
    RoadStopSpec, RoadStopSpecFlag,
};
use crate::company_func::{get_company_palette, local_company};
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::newgrf_callbacks::CallbackID;
use crate::newgrf_commons::SpriteLayoutProcessor;
use crate::newgrf_spritegroup::{ResolverObjectMethods, get_register, process_registers};
use crate::road::get_road_type_info;
use crate::road_type::RoadType;
use crate::services_assert::{native_assert, shared};
use crate::sprite::{draw_newgrf_tile_seq_in_gui, newgrf_ground_sprite};
use crate::sprites::{PAL_NONE, SPR_ROAD_PAVED_STRAIGHT_X};
use crate::station_cmd::draw::{
    draw_bay_road_in_gui, draw_drive_through_road_in_gui, with_road_stop_spec,
};
use crate::station_type::StationType;
use crate::tile_type::TileIndex;
use std::ptr;

/// `static_cast<RoadStopDrawModes>(object.GetRegister(0x100))`.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "the original converts the register to the uint8_t of RoadStopDrawModes"
)]
fn draw_mode_register() -> RoadStopDrawModes {
    RoadStopDrawModes::from_base(get_register(0x100) as u8)
}

/// `GetRoadStopLayout`: the layout that the groups of a road stop resolve to, with its registers
/// applied, and the draw mode of register 0x100. `object` is over the stop, without a callback.
pub(crate) fn get_road_stop_layout(
    object: &mut RoadStopResolverObject,
) -> Option<(SpriteLayoutProcessor<'_>, RoadStopDrawModes)> {
    let group = object.resolve_tile_layout_sprite_group()?;
    let register = draw_mode_register();
    Some((process_registers(group, None), register))
}

/// `DrawRoadStopTile`: draw representation of a road stop tile for GUI purposes. `x` and `y` are the
/// position of the image, `roadtype` the `RoadType` of the underlying road, `spec` the road stop's
/// spec, `type` its station type and `view` its view.
fn draw_road_stop_tile(
    x: i32,
    y: i32,
    roadtype: RoadType,
    spec: *const RoadStopSpec,
    r#type: StationType,
    view: u8,
) {
    native_assert!(roadtype != RoadType::INVALID_ROADTYPE);
    native_assert!(!spec.is_null());
    with_road_stop_spec(spec, |spec| {
        let spec = spec.expect("a road stop to draw");
        draw_road_stop_tile_of(x, y, roadtype, spec, r#type, view);
    });
}

/// [`draw_road_stop_tile`] with its spec.
fn draw_road_stop_tile_of(
    x: i32,
    y: i32,
    roadtype: RoadType,
    spec: &RoadStopSpec,
    r#type: StationType,
    view: u8,
) {
    let st = ptr::null_mut();
    let scope =
        RoadStopScopeResolver::new(st, spec, TileIndex::INVALID_TILE, roadtype, r#type, view);
    let mut object = RoadStopResolverObject::new(scope, CallbackID::CBID_NO_CALLBACK, 0, 0);
    let Some((processor, register)) = get_road_stop_layout(&mut object) else {
        return;
    };
    let (ground, seq) = processor.get_layout();

    let palette = get_company_palette(local_company(shared()));
    let draw_mode = if spec.flags.test(RoadStopSpecFlag::DrawModeRegister) {
        register
    } else {
        spec.draw_mode
    };

    let is_waypoint = r#type == StationType::RoadWaypoint;
    if is_waypoint {
        draw_sprite(SPR_ROAD_PAVED_STRAIGHT_X, PAL_NONE, x, y, None, gui_zoom());
    }
    if (!is_waypoint || draw_mode.test(RoadStopDrawMode::WaypGround))
        && let Some(ground) = newgrf_ground_sprite(ground, 0, palette)
    {
        draw_sprite(ground.sprite, ground.pal, x, y, None, gui_zoom());
    }

    if view >= 4 {
        // Drive-through stop
        if is_waypoint || draw_mode.test(RoadStopDrawMode::Overlay) {
            draw_drive_through_road_in_gui(x, y, roadtype, view.into());
        }
    } else if draw_mode.test(RoadStopDrawMode::Road) {
        // Bay stop
        draw_bay_road_in_gui(x, y, get_road_type_info(roadtype), view.into());
    }

    draw_newgrf_tile_seq_in_gui(x, y, seq, 0, palette);
}

/// `DrawRoadStopTile`, for the C++ window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_road_stop_tile(
    x: i32,
    y: i32,
    roadtype: RoadType,
    spec: *const RoadStopSpec,
    r#type: StationType,
    view: u8,
) {
    draw_road_stop_tile(x, y, roadtype, spec, r#type, view);
}
