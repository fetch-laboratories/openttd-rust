/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing industry tiles (`industry_cmd.cpp`, `newgrf_industrytiles.cpp`).
//!
//! A tile of the original takes a row of [`INDUSTRY_DRAW_TILE_DATA`], by its construction stage or
//! its animation frame, and five of them draw more for each frame. A `NewGRF` tile has the layout
//! that its sprite groups resolve to, or else the row of its substitute.
//!
//! # Contract
//!
//! The spec of each graphics ID is an element of a static array, which only loading `NewGRF`s
//! changes, and the industry of a drawn tile is live. No draw reaches either change.

use super::random_colour;
use super::record::{Industry, get_by_tile, industry_services};
use super::resolver::{IndustryTileResolverArgs, IndustryTileResolverObject};
use super::tile::draws_foundation;
use crate::gfx_type::{PalSpriteID, SpriteID};
use crate::industry_type::{INDUSTRY_COMPLETED, IndustryGfx};
use crate::industrytype::{IndustryTileSpec, get_industry_tile_spec};
use crate::landscape::foundation::draw_foundation;
use crate::map_func::World;
use crate::newgrf_spritegroup::{ResolverObjectMethods, process_registers};
use crate::raw_field::read_field;
use crate::slope_type::{Foundation, Slope};
use crate::sprite::{
    draw_newgrf_tile_seq, get_colour_palette, ground_sprite_palette_transform,
    newgrf_ground_sprite, sprite_layout_palette_transform,
};
use crate::sprites::{
    PAL_NONE, SPR_IT_BUBBLE_GENERATOR_BUBBLE, SPR_IT_BUBBLE_GENERATOR_SPRING,
    SPR_IT_POWER_PLANT_TRANSFORMERS, SPR_IT_SUGAR_MINE_CLOUDS, SPR_IT_SUGAR_MINE_PILE,
    SPR_IT_SUGAR_MINE_SIEVE, SPR_IT_TOFFEE_QUARRY_SHOVEL, SPR_IT_TOFFEE_QUARRY_TOFFEE,
    SPR_IT_TOY_FACTORY_CLAY, SPR_IT_TOY_FACTORY_ROBOT, SPR_IT_TOY_FACTORY_STAMP,
    SPR_IT_TOY_FACTORY_STAMP_HOLDER,
};
use crate::table::industry_land::{
    COAL_PLANT_SPARKS, DRAW_INDUSTRY_SPEC1, DRAWTILE_PROC1, INDUSTRY_ANIM_OFFS_BUBBLES,
    INDUSTRY_ANIM_OFFS_TOFFEE, INDUSTRY_ANIM_OFFS_TOYS, INDUSTRY_DRAW_TILE_DATA,
};
use crate::tile_cmd::TileInfo;
use crate::tile_type::TileIndex;
use crate::transparency::{TransparencyOption, is_invisibility_set, is_transparency_set};
use crate::viewport::sprites::{add_child_sprite_screen, add_sortable_sprite_to_draw};
use crate::water_cmd::draw::draw_ground_sprite_or_water;

/// The entry of a table for a tile's animation frame.
///
/// A tile of a `NewGRF` without a picture draws its substitute by its own frame, which may lie past
/// the frames of the substitute. The original then reads past its table. Here the tile has the
/// entry of frame 0, with which each animation starts and ends.
fn at_frame<T>(table: &'static [T], world: &World<'_>, tile: TileIndex) -> &'static T {
    let frame = usize::from(world.get_animation_frame(tile));
    table.get(frame).unwrap_or(&table[0])
}

/// `AddChildSpriteScreen(image, PAL_NONE, x, y)`.
fn add_child(image: SpriteID, x: i32, y: i32) {
    add_child_sprite_screen(image, PAL_NONE, x, y, false);
}

/// `IndustryDrawSugarMine`.
fn industry_draw_sugar_mine(world: &World<'_>, ti: &TileInfo) {
    if !world.is_industry_completed(ti.tile) {
        return;
    }

    let d = at_frame(&DRAW_INDUSTRY_SPEC1, world, ti.tile);

    add_child(SPR_IT_SUGAR_MINE_SIEVE + SpriteID::from(d.image_1), d.x, 0);

    if d.image_2 != 0 {
        let image = SPR_IT_SUGAR_MINE_CLOUDS + SpriteID::from(d.image_2) - 1;
        add_child(image, 8, 41);
    }

    if d.image_3 != 0 {
        let image = SPR_IT_SUGAR_MINE_PILE + SpriteID::from(d.image_3) - 1;
        let at = DRAWTILE_PROC1[usize::from(d.image_3) - 1];
        add_child(image, at.x.into(), at.y.into());
    }
}

/// `IndustryDrawToffeeQuarry`.
fn industry_draw_toffee_quarry(world: &World<'_>, ti: &TileInfo) {
    let mut x = 0;

    if world.is_industry_completed(ti.tile) {
        x = *at_frame(&INDUSTRY_ANIM_OFFS_TOFFEE, world, ti.tile);
        if x == 0xFF {
            x = 0;
        }
    }

    let x = i32::from(x);
    add_child(SPR_IT_TOFFEE_QUARRY_SHOVEL, 22 - x, 24 + x);
    add_child(SPR_IT_TOFFEE_QUARRY_TOFFEE, 6, 14);
}

/// `IndustryDrawBubbleGenerator`.
fn industry_draw_bubble_generator(world: &World<'_>, ti: &TileInfo) {
    if world.is_industry_completed(ti.tile) {
        let y = *at_frame(&INDUSTRY_ANIM_OFFS_BUBBLES, world, ti.tile);
        add_child(SPR_IT_BUBBLE_GENERATOR_BUBBLE, 5, y.into());
    }
    add_child(SPR_IT_BUBBLE_GENERATOR_SPRING, 3, 67);
}

/// `IndustryDrawToyFactory`.
fn industry_draw_toy_factory(world: &World<'_>, ti: &TileInfo) {
    let d = at_frame(&INDUSTRY_ANIM_OFFS_TOYS, world, ti.tile);

    if d.image_1 != 0xFF {
        add_child(SPR_IT_TOY_FACTORY_CLAY, d.x, 96 + i32::from(d.image_1));
    }

    if d.image_2 != 0xFF {
        let image_2 = i32::from(d.image_2);
        add_child(SPR_IT_TOY_FACTORY_ROBOT, 16 - image_2 * 2, 100 + image_2);
    }

    add_child(SPR_IT_TOY_FACTORY_STAMP, 7, d.image_3.into());
    add_child(SPR_IT_TOY_FACTORY_STAMP_HOLDER, 0, 42);
}

/// `IndustryDrawCoalPlantSparks`.
fn industry_draw_coal_plant_sparks(world: &World<'_>, ti: &TileInfo) {
    if world.is_industry_completed(ti.tile) {
        let image = world.get_animation_frame(ti.tile);

        if image != 0 && image < 7 {
            let at = COAL_PLANT_SPARKS[usize::from(image) - 1];
            add_child(
                SpriteID::from(image) + SPR_IT_POWER_PLANT_TRANSFORMERS,
                at.x.into(),
                at.y.into(),
            );
        }
    }
}

/// `DrawTile_Industry`: `ti` is a copy of `_cur_ti`.
#[inline(never)] // Callgrind names it.
#[expect(
    unsafe_code,
    reason = "field-sized loads of a spec of the static array"
)]
pub(crate) fn draw_tile_industry(world: &World<'_>, ti: &mut TileInfo) {
    let mut gfx = world.get_industry_gfx(ti.tile);
    let ind = get_by_tile(&world.types, ti.tile);
    let mut indts: *const IndustryTileSpec = get_industry_tile_spec(gfx);

    // Retrieve pointer to the draw industry tile struct
    if gfx >= IndustryGfx::NEW_INDUSTRYTILEOFFSET {
        /* Draw the tile using the specialized method of newgrf industrytile.
         * DrawNewIndustry will return false if ever the resolver could not
         * find any sprite to display.  So in this case, we will jump on the
         * substitute gfx instead. */
        // SAFETY: The module's contract; the borrow ends with the test.
        let has_sprite_groups = unsafe { (*indts).grf_prop.has_sprite_groups() };
        if has_sprite_groups && draw_new_industry_tile(world, ti, ind, gfx, indts) {
            return;
        }
        /* No sprite group (or no valid one) found, meaning no graphics associated.
         * Use the substitute one instead */
        let subst_id = IndustryGfx::from_base(read_field!(indts, grf_prop.subst_id));
        if subst_id != IndustryGfx::INVALID_INDUSTRYTILE {
            gfx = subst_id;
            // And point the industrytile spec accordingly
            indts = get_industry_tile_spec(gfx);
        }
    }

    let stage = if read_field!(indts, anim_state) {
        i32::from(world.get_animation_frame(ti.tile)) & INDUSTRY_COMPLETED
    } else {
        world.get_industry_construction_stage(ti.tile).into()
    };
    let row = usize::from(gfx.base()) << 2 | stage.cast_unsigned() as usize;
    let dits = &INDUSTRY_DRAW_TILE_DATA[row];

    // draw_foundation() modifies ti.z and ti.tileh
    if ti.tileh != Slope::SLOPE_FLAT {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let PalSpriteID { sprite: image, pal } = dits.ground;
    draw_ground_sprite_or_water(world, ti, image, false, || {
        ground_sprite_palette_transform(image, pal, get_colour_palette(random_colour(ind)))
    });

    // If industries are transparent and invisible, do not draw the upper part
    if is_invisibility_set(TransparencyOption::TO_INDUSTRIES) {
        return;
    }

    // Add industry on top of the ground?
    let PalSpriteID { sprite: image, pal } = dits.building;
    if image != 0 {
        let transparent = is_transparency_set(TransparencyOption::TO_INDUSTRIES);
        let palette = get_colour_palette(random_colour(ind));
        let pal = sprite_layout_palette_transform(image, pal, palette);
        add_sortable_sprite_to_draw(image, pal, ti.position(), &dits.bounds, transparent, None);

        if transparent {
            return;
        }
    }

    // `_industry_draw_tile_procs[dits->draw_proc - 1]`
    match dits.draw_proc {
        1 => industry_draw_sugar_mine(world, ti),
        2 => industry_draw_toffee_quarry(world, ti),
        3 => industry_draw_bubble_generator(world, ti),
        4 => industry_draw_toy_factory(world, ti),
        5 => industry_draw_coal_plant_sparks(world, ti),
        _ => {}
    }
}

/// `DrawNewIndustryTile`: draw an industry tile with sprite groups. `i` is its industry, `gfx` its
/// graphics and `inds` their spec. Returns false if the groups give no layout.
fn draw_new_industry_tile(
    world: &World<'_>,
    ti: &mut TileInfo,
    i: *mut Industry,
    gfx: IndustryGfx,
    inds: *const IndustryTileSpec,
) -> bool {
    let services = industry_services().resolver();
    if ti.tileh != Slope::SLOPE_FLAT
        && draws_foundation(world, inds, gfx, ti.tile, || (services, i))
    {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let args = IndustryTileResolverArgs::new(gfx, ti.tile, i);
    let mut object = IndustryTileResolverObject::new(services, &args);

    let Some(group) = object.resolve_tile_layout_sprite_group() else {
        return false;
    };

    // Limit the building stage to the number of stages supplied.
    let mut stage = u32::from(world.get_industry_construction_stage(ti.tile));
    let processor = process_registers(group, Some(&mut stage));
    let (ground, seq) = processor.get_layout();

    // `IndustryDrawTileLayout`
    let palette = get_colour_palette(random_colour(i));
    if let Some(ground) = newgrf_ground_sprite(ground, stage, palette) {
        draw_ground_sprite_or_water(world, ti, ground.sprite, false, || ground.pal);
    }
    let to = TransparencyOption::TO_INDUSTRIES;
    draw_newgrf_tile_seq(ti.position(), seq, to, stage, palette);
    true
}
