/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing `NewGRF` airport tiles (`newgrf_airporttiles.cpp`).

use super::{AirportTileResolverObject, AirportTileSpec, get_airport_tile_callback};
use crate::base_station_base::{self, BaseStation, Station};
use crate::company_base;
use crate::landscape::foundation::draw_foundation;
use crate::map_func::World;
use crate::newgrf::GRFFileRef;
use crate::newgrf_callbacks::{AirportTileCallbackMask, CALLBACK_FAILED, CallbackID};
use crate::newgrf_commons::convert_boolean_callback;
use crate::newgrf_spritegroup::{RegisterSpan, ResolverObjectMethods, process_registers};
use crate::slope_type::{Foundation, Slope};
use crate::sprite::{draw_newgrf_tile_seq, get_colour_palette, newgrf_ground_sprite};
use crate::tile_cmd::TileInfo;
use crate::transparency::TransparencyOption;
use crate::water_cmd::draw::draw_newgrf_ground_sprite;

/// Whether the leveled foundation is drawn below an airport tile on a slope: what its callback
/// says, if it has the callback. `airts` is the spec of the tile.
#[expect(unsafe_code, reason = "field-sized loads of a spec slot, and its file")]
fn draws_foundation(
    world: &World<'_>,
    airts: *const AirportTileSpec,
    st: *mut BaseStation,
    ti: &TileInfo,
) -> bool {
    // SAFETY: The module's contract: a slot of the static array.
    let callback_mask = unsafe { (*airts).callback_mask };
    if !callback_mask.test(AirportTileCallbackMask::DrawFoundations) {
        return true;
    }
    // Called to determine the type (if any) of foundation to draw
    let callback = CallbackID::CBID_AIRPTILE_DRAW_FOUNDATIONS;
    let callback_res =
        get_airport_tile_callback(callback, 0, 0, airts, st, ti.tile, RegisterSpan::EMPTY);
    if callback_res == CALLBACK_FAILED {
        return true;
    }
    // SAFETY: As above. A tile whose callback answered has a file, which is live while games run.
    let grffile = unsafe { GRFFileRef::of(world.shared, (*airts).grf_prop.props.grffile.cast()) };
    convert_boolean_callback(grffile, callback, callback_res)
}

/// `DrawNewAirportTile`: draw an airport tile with sprite groups. `airts` is its spec. Returns false
/// if the groups give no layout.
#[expect(unsafe_code, reason = "a field-sized load of the owner's record")]
pub(crate) fn draw_new_airport_tile(
    world: &World<'_>,
    ti: &mut TileInfo,
    airts: *const AirportTileSpec,
) -> bool {
    let st = Station::get_by_tile(world, ti.tile);
    if ti.tileh != Slope::SLOPE_FLAT && draws_foundation(world, airts, st, ti) {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let no_callback = CallbackID::CBID_NO_CALLBACK;
    let mut object = AirportTileResolverObject::new(airts, ti.tile, st, no_callback, 0, 0);
    let Some(group) = object.resolve_tile_layout_sprite_group() else {
        return false;
    };

    let processor = process_registers(group, None);
    let (ground, seq) = processor.get_layout();

    // `AirportDrawTileLayout`
    let company = company_base::get(world.shared, base_station_base::owner(st));
    // SAFETY: The live company that owns the station; one field-sized load.
    let palette = get_colour_palette(unsafe { (*company).colour });
    if let Some(ground) = newgrf_ground_sprite(ground, 0, palette) {
        draw_newgrf_ground_sprite(world, ti, ground, false);
    }
    let to = TransparencyOption::TO_BUILDINGS;
    draw_newgrf_tile_seq(ti.position(), seq, to, 0, palette);
    true
}
