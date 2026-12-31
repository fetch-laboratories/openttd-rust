/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing objects (`object_cmd.cpp`, `newgrf_object.cpp`), on their tiles and in the window that
//! builds them (`object_gui.cpp`).
//!
//! An object of the original takes a row of [`OBJECTS`], and the headquarters one of [`OBJECT_HQ`]
//! by its size and its tile, in the colour of the tile's owner. An object of a `NewGRF` has the
//! layout that its sprite groups resolve to, in its own colour. So does one that no `NewGRF` defines
//! any more, as a transmitter.
//!
//! The contract is that of the parent module.

use super::{
    ObjectResolverArgs, ObjectResolverObject, get_company_hq_size, get_foundation_object, shared,
};
use crate::bridge_type::BridgePillarFlags;
use crate::clear_cmd::draw_clear_land_tile;
use crate::company::CompanyRef;
use crate::company_base::{get_company_recolour_offset, is_valid_id};
use crate::company_func::{get_company_palette, local_company};
use crate::company_type::Owner;
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::PaletteID;
use crate::landscape::foundation::draw_foundation;
use crate::livery::LiveryScheme;
use crate::map_func::World;
use crate::newgrf_object::{ObjectFlag, ObjectSpecRef, is_enabled};
use crate::newgrf_spritegroup::{ResolverObjectMethods, process_registers};
use crate::object_base::ObjectRef;
use crate::object_map::get_object_type;
use crate::object_type::ObjectType;
use crate::sprite::{
    DrawTileSprites, draw_newgrf_tile_seq, draw_newgrf_tile_seq_in_gui, draw_orig_tile_seq_in_gui,
    newgrf_ground_sprite,
};
use crate::sprites::{
    PAL_NONE, PALETTE_RECOLOUR_START, SPR_2CCMAP_BASE, SPR_FLAT_1_THIRD_GRASS_TILE,
    SPR_FLAT_2_THIRD_GRASS_TILE, SPR_FLAT_BARE_LAND, SPR_FLAT_GRASS_TILE,
};
use crate::table::object_land::{OBJECT_HQ, OBJECTS};
use crate::tile_cmd::TileInfo;
use crate::tile_type::TileIndex;
use crate::transparency::{TransparencyOption, is_invisibility_set, is_transparency_set};
use crate::tunnelbridge_cmd::draw::draw_bridge_middle;
use crate::viewport::sprites::{add_sortable_sprite_to_draw, draw_tile_ground};
use crate::water_cmd::draw::draw_ground_sprite_or_water;
use std::ptr;

/// `DrawTile_Object`: `ti` is a copy of `_cur_ti`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_object(world: &World<'_>, ti: &mut TileInfo) {
    let mut r#type = get_object_type(world, ti.tile);
    let spec = ObjectSpecRef::get(r#type);

    // Fall back for when the object doesn't exist anymore.
    if !is_enabled(spec.as_ptr()) {
        r#type = ObjectType::OBJECT_TRANSMITTER;
    }

    let f = get_foundation_object(world, ti.tile, ti.tileh);
    draw_foundation(world, ti, f);

    if r#type < ObjectType::NEW_OBJECT_OFFSET {
        draw_original_object(world, ti, r#type, spec);
    } else {
        draw_new_object_tile(world, ti, spec);
    }

    draw_bridge_middle(world, ti, BridgePillarFlags::EMPTY);
}

/// The row of a tile of a headquarters.
fn object_hq(world: &World<'_>, tile: TileIndex) -> &'static DrawTileSprites {
    let diff = tile - ObjectRef::get_by_tile(world, tile).location_tile();
    let part = world.dimensions.tile_y(diff) << 1 | world.dimensions.tile_x(diff);
    &OBJECT_HQ[usize::from(get_company_hq_size(world, tile)) << 2 | part as usize]
}

/// Draw an object of the original, or one that no `NewGRF` defines any more. `spec` is the spec of
/// the tile, which is not that of `r#type` then.
fn draw_original_object(world: &World<'_>, ti: &TileInfo, r#type: ObjectType, spec: ObjectSpecRef) {
    // `GetTileOwner`
    let to = world.owner(ti.tile);
    let palette = if to == Owner::OWNER_NONE {
        PAL_NONE
    } else {
        get_company_palette(to)
    };

    let dts = if r#type == ObjectType::OBJECT_HQ {
        object_hq(world, ti.tile)
    } else {
        &OBJECTS[usize::from(r#type.base())]
    };

    let ground = dts.ground.sprite;
    // If an object has no foundation, but tries to draw a (flat) ground
    // type... we have to be nice and convert that for them.
    let set = match ground {
        _ if !spec.flags().test(ObjectFlag::HasNoFoundation) => None,
        SPR_FLAT_BARE_LAND => Some(0),
        SPR_FLAT_1_THIRD_GRASS_TILE => Some(1),
        SPR_FLAT_2_THIRD_GRASS_TILE => Some(2),
        SPR_FLAT_GRASS_TILE => Some(3),
        _ => None,
    };
    if let Some(set) = set {
        draw_clear_land_tile(ti.tileh, set);
    } else {
        draw_tile_ground(ground, palette);
    }

    let to = TransparencyOption::TO_STRUCTURES;
    if !is_invisibility_set(to) {
        for dtss in dts.seq {
            add_sortable_sprite_to_draw(
                dtss.image.sprite,
                palette,
                ti.position(),
                &dtss.bounds(),
                is_transparency_set(to),
                None,
            );
        }
    }
}

/// The first palette of an object of a `NewGRF`, which wants one colour or two.
fn base_palette(spec: ObjectSpecRef) -> PaletteID {
    if spec.flags().test(ObjectFlag::Uses2CC) {
        SPR_2CCMAP_BASE
    } else {
        PALETTE_RECOLOUR_START
    }
}

/// `DrawNewObjectTile`: draw an object on the map. `spec` is the object spec to draw.
fn draw_new_object_tile(world: &World<'_>, ti: &TileInfo, spec: ObjectSpecRef) {
    let o = ObjectRef::get_by_tile(world, ti.tile);
    let mut object =
        ObjectResolverObject::new(&ObjectResolverArgs::new(spec.as_ptr(), o.0, ti.tile));

    let Some(group) = object.resolve_tile_layout_sprite_group() else {
        return;
    };

    let processor = process_registers(group, None);
    let (ground, seq) = processor.get_layout();

    // `DrawTileLayout`
    let palette = base_palette(spec) + PaletteID::from(o.colour());
    if let Some(ground) = newgrf_ground_sprite(ground, 0, palette) {
        let draw_water = spec.flags().test(ObjectFlag::DrawWater);
        draw_ground_sprite_or_water(world, ti, ground.sprite, draw_water, || ground.pal);
    }
    let to = TransparencyOption::TO_STRUCTURES;
    draw_newgrf_tile_seq(ti.position(), seq, to, 0, palette);
}

/// `DrawNewObjectTileInGUI`: draw representation of an object (tile) for GUI purposes. `x` and `y`
/// are the position of the image, `spec` the object spec to draw and `view` the object's view.
fn draw_new_object_tile_in_gui(x: i32, y: i32, spec: ObjectSpecRef, view: u8) {
    let mut object = ObjectResolverObject::new(&ObjectResolverArgs {
        view,
        ..ObjectResolverArgs::new(spec.as_ptr(), ptr::null_mut(), TileIndex::INVALID_TILE)
    });
    let Some(group) = object.resolve_tile_layout_sprite_group() else {
        return;
    };

    let processor = process_registers(group, None);
    let (ground, seq) = processor.get_layout();

    let company = local_company(shared());
    let palette = if is_valid_id(shared(), company) {
        // Get the colours of our company!
        if spec.flags().test(ObjectFlag::Uses2CC) {
            let c = CompanyRef::get(shared(), company);
            let offset = get_company_recolour_offset(c, LiveryScheme::LS_DEFAULT, true);
            SPR_2CCMAP_BASE + PaletteID::from(offset)
        } else {
            get_company_palette(company)
        }
    } else {
        // There's no company, so just take the base palette.
        base_palette(spec)
    };

    if let Some(ground) = newgrf_ground_sprite(ground, 0, palette) {
        draw_sprite(ground.sprite, ground.pal, x, y, None, gui_zoom());
    }

    draw_newgrf_tile_seq_in_gui(x, y, seq, 0, palette);
}

/// Draw an object that does not exist, one tile of it: what the window for building objects writes
/// out twice. `x` and `y` are the position of the image, and `view` the object's view.
pub fn draw_object_in_gui(x: i32, y: i32, spec: ObjectSpecRef, view: u8) {
    if spec.has_grf_file() {
        draw_new_object_tile_in_gui(x, y, spec, view);
    } else {
        let dts = &OBJECTS[usize::from(spec.local_id())];
        draw_orig_tile_seq_in_gui(x, y, dts, PAL_NONE);
    }
}
