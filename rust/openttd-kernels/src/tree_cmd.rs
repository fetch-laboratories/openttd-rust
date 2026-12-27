/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing and describing tree tiles (`tree_cmd.cpp`). The command and the tile loop of trees are in
//! [`crate::trees`].

use crate::bitmath_func::gb;
use crate::clear_cmd::{draw_clear_land_tile, draw_hilly_land_tile};
use crate::gfx_type::PalSpriteID;
use crate::map_func::World;
use crate::math::is_inside_mm;
use crate::services_assert::native_assert;
use crate::slope_func::{get_slope_max_pixel_z, slope_to_sprite_offset};
use crate::sprite::{Coord3D, SpriteBounds, TILE_SIZE_EXTENT};
use crate::sprites::PAL_NONE;
use crate::table::clear_land::CLEAR_LAND_SPRITES_SNOW_DESERT;
use crate::table::strings::{
    STR_LAI_TREE_NAME_CACTUS_PLANTS, STR_LAI_TREE_NAME_RAINFOREST, STR_LAI_TREE_NAME_TREES,
};
use crate::table::tree_land::{TREE_LAYOUT_SPRITE, TREE_LAYOUT_XY};
use crate::tile_cmd::{TileDesc, TileInfo};
use crate::tile_type::TileIndex;
use crate::transparency::{TransparencyOption, is_invisibility_set, is_transparency_set};
use crate::tree_map::{
    TreeGround, TreeGrowthStage, TreeType, get_tree_count, get_tree_density, get_tree_ground,
    get_tree_growth, get_tree_type,
};
use crate::viewport::sprites::{
    add_sortable_sprite_to_draw, draw_tile_ground, end_sprite_combine, start_sprite_combine,
};
use crate::water_cmd::draw::draw_shore_tile;

/// `TreeListEnt`: a tree to draw, and its place in the tile.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct TreeListEnt {
    /// The sprite and its palette.
    image: PalSpriteID,
    /// X coordinate.
    x: i8,
    /// Y coordinate.
    y: i8,
}

/// Take the first of the trees that are the farthest from the viewer out of a list that has one,
/// and replace the removed one with the last one.
fn take_farthest(te: &mut [TreeListEnt]) -> TreeListEnt {
    let distance = |tree: &TreeListEnt| i32::from(tree.x) + i32::from(tree.y);
    let mut min = distance(&te[0]);
    let mut mi = 0;
    for (i, tree) in te.iter().enumerate().skip(1) {
        if distance(tree) < min {
            min = distance(tree);
            mi = i;
        }
    }
    let farthest = te[mi];
    te[mi] = te[te.len() - 1];
    farthest
}

/// `tree_type << 2`: the first of the four layouts of a tree type.
const fn layouts(tree_type: TreeType) -> usize {
    (tree_type.to_underlying() as usize) << 2
}

/// `DrawTile_Trees`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_trees(world: &World<'_>, ti: &TileInfo) {
    let tile = ti.tile;
    let ground = world.asserted(move |m| get_tree_ground(m, tile));
    let density = world.asserted(move |m| get_tree_density(m, tile));
    match ground {
        TreeGround::TREE_GROUND_SHORE => draw_shore_tile(ti.tileh),
        TreeGround::TREE_GROUND_GRASS => draw_clear_land_tile(ti.tileh, density),
        TreeGround::TREE_GROUND_ROUGH => draw_hilly_land_tile(ti),
        _ => draw_tile_ground(
            CLEAR_LAND_SPRITES_SNOW_DESERT[usize::from(density)] + slope_to_sprite_offset(ti.tileh),
            PAL_NONE,
        ),
    }

    // Do not draw trees when the invisible trees setting is set
    if is_invisibility_set(TransparencyOption::TO_TREES) {
        return;
    }

    let tmp = tile
        .base()
        .wrapping_add_signed(ti.x)
        .wrapping_add_signed(ti.y)
        .count_ones();
    let tree_type = world.asserted(move |m| get_tree_type(m, tile));
    let mut index = gb(tmp, 0, 2) as usize + layouts(tree_type);

    // different tree styles above one of the grounds
    if (ground == TreeGround::TREE_GROUND_SNOW_DESERT
        || ground == TreeGround::TREE_GROUND_ROUGH_SNOW)
        && density >= 2
        && is_inside_mm(
            index,
            layouts(TreeType::TREE_SUB_ARCTIC),
            layouts(TreeType::TREE_RAINFOREST),
        )
    {
        index += 164 - layouts(TreeType::TREE_SUB_ARCTIC);
    }

    native_assert!(index < TREE_LAYOUT_SPRITE.len());

    let s = &TREE_LAYOUT_SPRITE[index];
    let d = &TREE_LAYOUT_XY[gb(tmp, 2, 2) as usize];

    // combine trees into one sprite object
    start_sprite_combine();

    // put the trees to draw in a list
    let trees = usize::from(world.asserted(move |m| get_tree_count(m, tile)));
    let growth = world.asserted(move |m| get_tree_growth(m, tile));
    let mut te = [TreeListEnt::default(); 4];
    for (i, ent) in te[..trees].iter_mut().enumerate() {
        let stage = if i == trees - 1 {
            growth
        } else {
            TreeGrowthStage::Grown
        };
        *ent = TreeListEnt {
            image: PalSpriteID {
                sprite: s[i].sprite + u32::from(stage.to_underlying()),
                pal: s[i].pal,
            },
            x: d[i].x.cast_signed(),
            y: d[i].y.cast_signed(),
        };
    }

    // draw them in a sorted way
    let world = Coord3D {
        x: ti.x,
        y: ti.y,
        z: ti.z.wrapping_add(get_slope_max_pixel_z(ti.tileh) / 2),
    };
    for trees in (1..=trees).rev() {
        let TreeListEnt { image, x, y } = take_farthest(&mut te[..trees]);
        let bounds = SpriteBounds {
            origin: Coord3D::default(),
            extent: Coord3D {
                x: TILE_SIZE_EXTENT,
                y: TILE_SIZE_EXTENT,
                z: 48,
            },
            offset: Coord3D { x, y, z: 0 },
        };
        let transparent = is_transparency_set(TransparencyOption::TO_TREES);
        add_sortable_sprite_to_draw(image.sprite, image.pal, world, &bounds, transparent, None);
    }

    end_sprite_combine();
}

/// `GetTileDesc_Trees`.
pub(crate) fn get_tile_desc_trees(world: &World<'_>, tile: TileIndex, td: &mut TileDesc) {
    let tt = world.asserted(move |m| get_tree_type(m, tile));

    td.str = if is_inside_mm(
        usize::from(tt.to_underlying()),
        usize::from(TreeType::TREE_RAINFOREST.to_underlying()),
        usize::from(TreeType::TREE_CACTUS.to_underlying()),
    ) {
        STR_LAI_TREE_NAME_RAINFOREST
    } else if tt == TreeType::TREE_CACTUS {
        STR_LAI_TREE_NAME_CACTUS_PLANTS
    } else {
        STR_LAI_TREE_NAME_TREES
    };

    td.owner[0] = world.owner(tile);
}

#[cfg(test)]
mod tests {
    use super::{PalSpriteID, TreeListEnt, take_farthest};

    /// Of the trees at the same distance the first is drawn first, and the last tree of the list
    /// takes its place. No layout of the original has two trees at one distance.
    #[test]
    fn trees_at_one_distance_keep_the_original_order() {
        let mut te = [(1, 9, 1), (2, 3, 4), (3, 5, 2), (4, 0, 7)].map(|(sprite, x, y)| {
            let image = PalSpriteID { sprite, pal: 0 };
            TreeListEnt { image, x, y }
        });
        let order = [4, 3, 2, 1].map(|trees| take_farthest(&mut te[..trees]).image.sprite);
        // The fourth tree moves to the place of the second, before the third.
        assert_eq!(order, [2, 4, 3, 1]);
    }
}
