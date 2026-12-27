/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing houses (`town_cmd.cpp`, `newgrf_house.cpp`), on their tiles and in the window that places
//! them (`town_gui.cpp`).
//!
//! A house of the original takes a row of [`TOWN_DRAW_TILE_DATA`], and so does a `NewGRF` house
//! without sprite groups, that of its substitute. Any other `NewGRF` house has the layout that its
//! groups resolve to.
//!
//! Drawing changes no tile and no random state: the variant of a house comes from the place of its
//! tile, and its random bits, its lift and its animation frame from the map.

use super::Town;
use super::record::get_by_tile;
use super::resolver::{
    CallbackArgs, HouseResolverObject, get_house_callback, get_house_callback_args, services,
};
use crate::bitmath_func::{gb, has_bit};
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::{Colours, PaletteID};
use crate::house::{BuildingFlag, HouseSpec, NEW_HOUSE_OFFSET, TOWN_HOUSE_COMPLETED};
use crate::house_type::HouseID;
use crate::landscape::foundation::draw_foundation;
use crate::landscape::remap_coords;
use crate::map_func::World;
use crate::newgrf::GRFFileRef;
use crate::newgrf_callbacks::{CALLBACK_FAILED, CallbackID, HouseCallbackMask};
use crate::newgrf_commons::convert_boolean_callback;
use crate::newgrf_spritegroup::{RegisterSpan, ResolverObjectMethods, process_registers};
use crate::slope_type::{Foundation, Slope};
use crate::sprite::{
    DrawBuildingsTileStruct, draw_newgrf_tile_seq, draw_newgrf_tile_seq_in_gui, get_colour_palette,
    newgrf_ground_sprite,
};
use crate::sprites::{PAL_NONE, SPR_2CCMAP_BASE, SPR_LIFT};
use crate::table::town_land::TOWN_DRAW_TILE_DATA;
use crate::tile_cmd::TileInfo;
use crate::tile_map::tile_hash_2bit;
use crate::tile_type::{TILE_PIXELS, TileIndex};
use crate::transparency::{TransparencyOption, is_invisibility_set, is_transparency_set};
use crate::viewport::sprites::{
    add_child_sprite_screen, add_sortable_sprite_to_draw, draw_tile_ground,
};
use crate::zoom_func::{scale_sprite_trad, un_scale_gui};

/// The row of [`TOWN_DRAW_TILE_DATA`] for a variant and a stage of an original house.
fn town_draw_tile_data(
    house_id: HouseID,
    variant: u32,
    stage: u8,
) -> &'static DrawBuildingsTileStruct {
    let row = u32::from(house_id) << 4 | variant << 2 | u32::from(stage);
    &TOWN_DRAW_TILE_DATA[row as usize]
}

/// The original house whose sprites stand for a house, or `None` if the house has sprite groups.
///
/// Houses don't necessarily need new graphics. If they don't have a spritegroup associated with
/// them, then the sprite for the substitute house id is drawn instead.
#[expect(unsafe_code, reason = "field-sized loads of the house's spec")]
fn original_graphics(house_id: HouseID) -> Option<HouseID> {
    if house_id < NEW_HOUSE_OFFSET {
        return Some(house_id);
    }
    let hs = HouseSpec::get(house_id);
    // SAFETY: The spec storage's contract (`house.rs`).
    unsafe { (!(*hs).grf_prop.has_sprite_groups()).then(|| (*hs).grf_prop.subst_id) }
}

/// The palette of a `NewGRF` house: what its callback for the colour gives, or that of its random
/// colour for a variant. `callback` asks the house, if the house has the callback.
#[expect(unsafe_code, reason = "field-sized loads of the house's spec")]
fn house_palette(
    house_id: HouseID,
    variant: u32,
    callback: impl FnOnce(CallbackID) -> u16,
) -> PaletteID {
    let hs = HouseSpec::get(house_id);
    // SAFETY: The spec storage's contract (`house.rs`).
    let (random_colour, callback_mask): ([Colours; 4], _) =
        unsafe { ((*hs).random_colour, (*hs).callback_mask) };
    if callback_mask.test(HouseCallbackMask::Colour) {
        let callback = callback(CallbackID::CBID_HOUSE_COLOUR);
        if callback != CALLBACK_FAILED {
            // If bit 14 is set, we should use a 2cc colour map, else use the callback value.
            let callback = u32::from(callback);
            return if has_bit(callback, 14) {
                gb(callback, 0, 8) + SPR_2CCMAP_BASE
            } else {
                callback
            };
        }
    }
    get_colour_palette(random_colour[variant as usize])
}

/// `DrawTile_Town`: draw a house and its tile. This is a tile callback routine. `ti` is a copy of
/// `_cur_ti`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_town(world: &World<'_>, ti: &mut TileInfo) {
    let house_id = world.get_house_type(ti.tile);
    let Some(original) = original_graphics(house_id) else {
        draw_new_house_tile(world, ti, house_id);
        return;
    };

    // Retrieve pointer to the draw town tile struct
    let variant = tile_hash_2bit(ti.x.cast_unsigned(), ti.y.cast_unsigned());
    let stage = world.get_house_building_stage(ti.tile);
    let dcts = town_draw_tile_data(original, variant, stage);

    if ti.tileh != Slope::SLOPE_FLAT {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    draw_tile_ground(dcts.ground.sprite, dcts.ground.pal);

    // If houses are invisible, do not draw the upper part
    if is_invisibility_set(TransparencyOption::TO_HOUSES) {
        return;
    }

    // Add a house on top of the ground?
    let image = dcts.building.sprite;
    if image != 0 {
        let transparent = is_transparency_set(TransparencyOption::TO_HOUSES);
        add_sortable_sprite_to_draw(
            image,
            dcts.building.pal,
            ti.position(),
            &dcts.bounds,
            transparent,
            None,
        );

        if transparent {
            return;
        }
    }

    // The one special drawing procedure of the original's table `_town_draw_tile_procs`.
    if dcts.draw_proc != 0 {
        town_draw_house_lift(world, ti);
    }
}

/// `TownDrawHouseLift`.
fn town_draw_house_lift(world: &World<'_>, ti: &TileInfo) {
    let position = i32::from(world.get_lift_position(ti.tile));
    add_child_sprite_screen(SPR_LIFT, PAL_NONE, 14, 60 - position, false);
}

/// Ask a house on its tile, whose town `town` is, for a callback without parameters.
#[expect(unsafe_code, reason = "passes the tile's live town")]
fn ask_house(cbid: CallbackID, house_id: HouseID, town: *mut Town, tile: TileIndex) -> u16 {
    // SAFETY: The town of a house tile is live.
    unsafe { get_house_callback(cbid, 0, 0, house_id, town, tile, false) }
}

/// Whether the leveled foundation is drawn below a `NewGRF` house on a slope.
#[expect(unsafe_code, reason = "field-sized loads of the house's spec")]
fn draws_foundation(house_id: HouseID, town: *mut Town, tile: TileIndex) -> bool {
    let hs = HouseSpec::get(house_id);
    // SAFETY: The spec storage's contract (`house.rs`).
    if !unsafe { (*hs).callback_mask }.test(HouseCallbackMask::DrawFoundations) {
        return true;
    }
    // Called to determine the type (if any) of foundation to draw for the house tile
    let cbid = CallbackID::CBID_HOUSE_DRAW_FOUNDATIONS;
    let callback_res = ask_house(cbid, house_id, town, tile);
    if callback_res == CALLBACK_FAILED {
        return true;
    }
    // SAFETY: The spec storage's contract (`house.rs`); a house whose callback answered has a live
    // file.
    let grffile =
        unsafe { GRFFileRef::of(services().shared(), (*hs).grf_prop.props.grffile.cast()) };
    convert_boolean_callback(grffile, cbid, callback_res)
}

/// `DrawNewHouseTile`.
fn draw_new_house_tile(world: &World<'_>, ti: &mut TileInfo, house_id: HouseID) {
    let town = get_by_tile(world, ti.tile);
    if ti.tileh != Slope::SLOPE_FLAT && draws_foundation(house_id, town, ti.tile) {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let mut object = HouseResolverObject::new(&CallbackArgs::new(house_id, ti.tile, town));

    if let Some(group) = object.resolve_tile_layout_sprite_group() {
        // Limit the building stage to the number of stages supplied.
        let mut stage = u32::from(world.get_house_building_stage(ti.tile));
        let processor = process_registers(group, Some(&mut stage));
        let (ground, seq) = processor.get_layout();

        // `DrawTileLayout`. The registers are applied, so a callback may clear them.
        let variant = tile_hash_2bit(ti.x.cast_unsigned(), ti.y.cast_unsigned());
        let palette = house_palette(house_id, variant, |cbid| {
            ask_house(cbid, house_id, town, ti.tile)
        });
        if let Some(ground) = newgrf_ground_sprite(ground, stage, palette) {
            draw_tile_ground(ground.sprite, ground.pal);
        }
        let to = TransparencyOption::TO_HOUSES;
        draw_newgrf_tile_seq(ti.position(), seq, to, stage, palette);
    }
}

/// `DrawNewHouseTileInGUI`: draw representation of a house tile for GUI purposes. `x` and `y` are
/// the position of the image, `house_id` the house ID to draw and `view` the house's 'view'.
fn draw_new_house_tile_in_gui(x: i32, y: i32, house_id: HouseID, view: i32) {
    let no_callback = CallbackID::CBID_NO_CALLBACK;
    let mut object = HouseResolverObject::new(&CallbackArgs::in_gui(house_id, no_callback, view));
    let Some(group) = object.resolve_tile_layout_sprite_group() else {
        return;
    };

    let mut stage = u32::from(TOWN_HOUSE_COMPLETED);
    let processor = process_registers(group, Some(&mut stage));
    let (ground, seq) = processor.get_layout();

    let palette = house_palette(house_id, 0, |cbid| {
        get_house_callback_args(
            &CallbackArgs::in_gui(house_id, cbid, view),
            RegisterSpan::EMPTY,
        )
    });

    if let Some(ground) = newgrf_ground_sprite(ground, stage, palette) {
        draw_sprite(ground.sprite, ground.pal, x, y, None, gui_zoom());
    }

    draw_newgrf_tile_seq_in_gui(x, y, seq, stage, palette);
}

/// Draw one tile of a house that does not exist.
fn draw_house_tile_in_gui(x: i32, y: i32, house_id: HouseID, view: i32) {
    let Some(original) = original_graphics(house_id) else {
        draw_new_house_tile_in_gui(x, y, house_id, view);
        return;
    };

    // Retrieve data from the draw town tile struct
    let dcts = town_draw_tile_data(original, view.cast_unsigned(), TOWN_HOUSE_COMPLETED);
    let zoom = gui_zoom();
    draw_sprite(dcts.ground.sprite, dcts.ground.pal, x, y, None, zoom);

    // Add a house on top of the ground?
    if dcts.building.sprite != 0 {
        let origin = dcts.bounds.origin;
        let pt = remap_coords(origin.x.into(), origin.y.into(), origin.z.into());
        draw_sprite(
            dcts.building.sprite,
            dcts.building.pal,
            x + un_scale_gui(pt.x),
            y + un_scale_gui(pt.y),
            None,
            zoom,
        );
    }
}

/// `DrawHouseInGUI`: draw a house that does not exist. `x` and `y` are the position of the image,
/// `house_id` the house ID to draw and `view` the house's 'view'.
#[expect(unsafe_code, reason = "a field-sized load of the house's spec")]
fn draw_house_in_gui(x: i32, y: i32, house_id: HouseID, view: i32) {
    let draw = |x, y, part: HouseID| draw_house_tile_in_gui(x, y, house_id + part, view);

    /* Houses can have 1x1, 1x2, 2x1 and 2x2 layouts which are individual HouseIDs. For the GUI we
     * need draw all of the tiles with appropriate positions. */
    let x_delta = scale_sprite_trad(TILE_PIXELS);
    let y_delta = scale_sprite_trad(TILE_PIXELS / 2);

    let hs = HouseSpec::get(house_id);
    // SAFETY: The spec storage's contract (`house.rs`); one field-sized load.
    let building_flags = unsafe { (*hs).building_flags };
    if building_flags.test(BuildingFlag::Size2x2) {
        draw(x, y - y_delta - y_delta, 0); // North corner.
        draw(x + x_delta, y - y_delta, 1); // West corner.
        draw(x - x_delta, y - y_delta, 2); // East corner.
        draw(x, y, 3); // South corner.
    } else if building_flags.test(BuildingFlag::Size2x1) {
        draw(x + x_delta / 2, y - y_delta, 0); // North east tile.
        draw(x - x_delta / 2, y, 1); // South west tile.
    } else if building_flags.test(BuildingFlag::Size1x2) {
        draw(x - x_delta / 2, y - y_delta, 0); // North west tile.
        draw(x + x_delta / 2, y, 1); // South east tile.
    } else {
        draw(x, y, 0);
    }
}

/// `DrawHouseInGUI`, for the C++ window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_house_in_gui(x: i32, y: i32, house_id: HouseID, view: i32) {
    draw_house_in_gui(x, y, house_id, view);
}
