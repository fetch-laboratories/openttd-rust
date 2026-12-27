/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Adding the sprites of a view while it is drawn: ground sprites, sprites with a bounding box,
//! their child sprites, and foundations.
//!
//! The tile procedures and the vehicles call these through [`super`]'s exports, one at a time.
//! The functions of this module borrow the drawer for one sprite each.

use super::signs::StringSpriteToDraw;
use super::sorter::{SortedBox, Sorter};
use super::{cur_ti, draw_bounding_boxes, with_drawer};
use crate::bitmath_func::set_bit;
use crate::geometry_type::{Point, Rect};
use crate::gfx_func::sprites::draw_sprite_viewport;
use crate::gfx_type::{PaletteID, SpriteID, SpriteType, SubSprite};
use crate::landscape::remap_coords;
use crate::services_assert::{native_assert, not_reached};
use crate::sprite::{Coord3D, SpriteBounds};
use crate::spritecache::get_sprite;
use crate::sprites::{
    PALETTE_MODIFIER_TRANSPARENT, PALETTE_TO_TRANSPARENT, SPR_EMPTY_BOUNDING_BOX, SPRITE_MASK,
};
use crate::zoom_type::ZOOM_BASE;

/// The part of a sprite to draw: C++ callers pass one of their static tables.
pub(crate) type Sub = Option<&'static SubSprite>;

/// `TileSpriteToDraw`: a sprite on the ground.
#[derive(Clone, Copy, Debug)]
pub(super) struct TileSpriteToDraw {
    /// The sprite.
    image: SpriteID,
    /// Its palette.
    pal: PaletteID,
    /// only draw a rectangular part of the sprite
    sub: Sub,
    /// screen X coordinate of sprite
    x: i32,
    /// screen Y coordinate of sprite
    y: i32,
}

/// `ParentSpriteToDraw`: parent sprite that should be drawn. Its bounding box is in
/// [`ViewportDrawer::parent_boxes`].
#[derive(Clone, Copy, Debug)]
pub(super) struct ParentSpriteToDraw {
    /// sprite to draw
    image: SpriteID,
    /// palette to use
    pal: PaletteID,
    /// only draw a rectangular part of the sprite
    sub: Sub,
    /// screen X coordinate of sprite
    x: i32,
    /// screen Y coordinate of sprite
    y: i32,
    /// minimal screen X coordinate of sprite (= x + `sprite->x_offs`), reference point for child
    /// sprites
    left: i32,
    /// minimal screen Y coordinate of sprite (= y + `sprite->y_offs`), reference point for child
    /// sprites
    top: i32,
    /// the first child to draw.
    first_child: i32,
}

/// `ChildScreenSpriteToDraw`: a sprite that is drawn directly after its parent.
#[derive(Clone, Copy, Debug)]
pub(super) struct ChildScreenSpriteToDraw {
    /// The sprite.
    image: SpriteID,
    /// Its palette.
    pal: PaletteID,
    /// only draw a rectangular part of the sprite
    sub: Sub,
    /// The X offset to the parent.
    x: i32,
    /// The Y offset to the parent.
    y: i32,
    /// Whether the offsets are from the parent's sprite, not from its position.
    relative: bool,
    /// next child to draw (-1 at the end)
    next: i32,
}

/// `FoundationPart`: enumeration of multi-part foundations.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FoundationPart(u8);
impl FoundationPart {
    /// Neither foundation nor groundsprite drawn yet.
    pub(super) const FOUNDATION_PART_NONE: Self = Self(0xFF);
    /// First part (normal foundation or no foundation)
    pub(super) const FOUNDATION_PART_NORMAL: Self = Self(0);
    /// Second part (halftile foundation)
    pub(super) const FOUNDATION_PART_HALFTILE: Self = Self(1);
    /// `FOUNDATION_PART_END`.
    const FOUNDATION_PART_END: usize = 2;

    /// The part as an index into the drawer's tables, which have no entry for
    /// `FOUNDATION_PART_NONE`.
    const fn index(self) -> usize {
        self.0 as usize
    }
}

/// `SpriteCombineMode`: mode of "sprite combining", see [`start_sprite_combine`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SpriteCombineMode {
    /// Every [`add_sortable_sprite_to_draw`] start its own bounding box
    None,
    /// Sprite combining will start with the next unclipped sprite.
    Pending,
    /// Sprite combining is active. [`add_sortable_sprite_to_draw`] outputs child sprites.
    Active,
}

/// There is no `last_child` to fill.
const LAST_CHILD_NONE: i32 = -1;
/// Fill `last_child` of the most recent parent sprite.
const LAST_CHILD_PARENT: i32 = -2;

/// `ViewportDrawer`: data structure storing rendering information. The area that is drawn is
/// apart from it (`super::VD_DPI`); this has a copy of its edges.
#[derive(Debug)]
pub(super) struct ViewportDrawer {
    /// The edges of the area; the right and the bottom one are just outside.
    area: Rect,

    /// The strings of the signs and the text effects.
    pub(super) string_sprites_to_draw: Vec<StringSpriteToDraw>,
    /// The sprites on the ground.
    tile_sprites: Vec<TileSpriteToDraw>,
    /// The sprites with a bounding box.
    parent_sprites: Vec<ParentSpriteToDraw>,
    /// The bounding box of each parent sprite.
    parent_boxes: Vec<SortedBox>,
    /// The parent sprites' indices as sorted.
    parent_sprites_to_sort: Vec<u32>,
    /// The child sprites.
    child_screen_sprites: Vec<ChildScreenSpriteToDraw>,
    /// The sorter's lists.
    sorter: Sorter,

    /// The child sprite that the next one follows.
    last_child: i32,

    /// Current mode of "sprite combining", see [`start_sprite_combine`].
    combine_sprites: SpriteCombineMode,

    /// Foundation sprites (index into `parent_sprites`).
    foundation: [i32; FoundationPart::FOUNDATION_PART_END],
    /// Currently active foundation for ground sprite drawing.
    foundation_part: FoundationPart,
    /// Tail of `ChildSprite` list of the foundations. (index into `child_screen_sprites`)
    last_foundation_child: [i32; FoundationPart::FOUNDATION_PART_END],
    /// Pixel offset for ground sprites on the foundations.
    foundation_offset: [Point; FoundationPart::FOUNDATION_PART_END],
}

/// A sprite of the lists by its index, which is not negative.
#[expect(
    clippy::cast_sign_loss,
    reason = "the lists' indices are `int` in the original"
)]
const fn at(index: i32) -> usize {
    index as usize
}

/// The index of the last element of a list of sprites.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original's cast of a vector's size to `int`"
)]
const fn last_index(size: usize) -> i32 {
    (size as i32).wrapping_sub(1)
}

/// `SetBit(image, PALETTE_MODIFIER_TRANSPARENT)`, with the palette that goes with it.
pub(crate) fn make_transparent(mut image: SpriteID) -> (SpriteID, PaletteID) {
    set_bit(&mut image, PALETTE_MODIFIER_TRANSPARENT);
    (image, PALETTE_TO_TRANSPARENT)
}

/// The size and offsets of a sprite: `(x_offs, y_offs, width, height)`.
#[expect(unsafe_code, reason = "reads the header of a loaded sprite")]
fn sprite_extent(image: SpriteID) -> (i32, i32, i32, i32) {
    let sprite = get_sprite(image & SPRITE_MASK, SpriteType::Normal);
    // SAFETY: The sprite cache returned the sprite just now, and the borrow makes no call to it.
    let sprite = unsafe { &*sprite };
    (
        sprite.x_offs.into(),
        sprite.y_offs.into(),
        sprite.width.into(),
        sprite.height.into(),
    )
}

impl ViewportDrawer {
    /// A drawer without sprites.
    pub(super) const fn new() -> Self {
        Self {
            area: Rect {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            },
            string_sprites_to_draw: Vec::new(),
            tile_sprites: Vec::new(),
            parent_sprites: Vec::new(),
            parent_boxes: Vec::new(),
            parent_sprites_to_sort: Vec::new(),
            child_screen_sprites: Vec::new(),
            sorter: Sorter::new(),
            last_child: LAST_CHILD_NONE,
            combine_sprites: SpriteCombineMode::None,
            foundation: [-1; _],
            foundation_part: FoundationPart::FOUNDATION_PART_NONE,
            last_foundation_child: [LAST_CHILD_NONE; _],
            foundation_offset: [Point { x: 0, y: 0 }; _],
        }
    }

    /// Begin a view of an area, whose right and bottom edge are just outside.
    pub(super) const fn begin(&mut self, area: Rect) {
        self.area = area;
        self.combine_sprites = SpriteCombineMode::None;
        self.last_child = LAST_CHILD_NONE;
    }

    /// Begin the next tile, which has no foundation yet.
    pub(super) const fn begin_tile(&mut self) {
        self.foundation_part = FoundationPart::FOUNDATION_PART_NONE;
        self.foundation = [-1; _];
        self.last_foundation_child = [LAST_CHILD_NONE; _];
    }

    /// Forget the sprites of the view; the lists keep their memory.
    pub(super) fn clear(&mut self) {
        self.tile_sprites.clear();
        self.parent_sprites.clear();
        self.parent_boxes.clear();
        self.parent_sprites_to_sort.clear();
        self.child_screen_sprites.clear();
    }

    /// Whether a sprite with these edges, of which the right and the bottom one are just outside,
    /// is outside the area.
    const fn is_clipped(&self, left: i32, top: i32, right: i32, bottom: i32) -> bool {
        left >= self.area.right
            || right <= self.area.left
            || top >= self.area.bottom
            || bottom <= self.area.top
    }

    /// `AddTileSpriteToDraw`: schedules a tile sprite for drawing at a position in world
    /// coordinates. `extra_offs` is a pixel offset for the sprite position.
    fn add_tile_sprite(
        &mut self,
        image: SpriteID,
        pal: PaletteID,
        world: Coord3D<i32>,
        sub: Sub,
        extra_offs: Point,
    ) {
        let pt = remap_coords(world.x, world.y, world.z);
        self.tile_sprites.push(TileSpriteToDraw {
            image,
            pal,
            sub,
            x: pt.x.wrapping_add(extra_offs.x),
            y: pt.y.wrapping_add(extra_offs.y),
        });
    }

    /// `AddChildSpriteScreen` without a scale: add a child sprite to a parent sprite, at an
    /// offset in screen coordinates.
    fn add_child_sprite(&mut self, mut child: ChildScreenSpriteToDraw) {
        // If the ParentSprite was clipped by the viewport bounds, do not draw the ChildSprites
        // either
        if self.last_child == LAST_CHILD_NONE {
            return;
        }

        child.next = LAST_CHILD_NONE;
        self.child_screen_sprites.push(child);
        let child_id = last_index(self.child_screen_sprites.len());
        if self.last_child == LAST_CHILD_PARENT {
            self.last_parent().first_child = child_id;
        } else {
            self.child_screen_sprites[at(self.last_child)].next = child_id;
        }

        /* Append the sprite to the active ChildSprite list.
         * If the active ParentSprite is a foundation, update last_foundation_child as well.
         * Note: ChildSprites of foundations are NOT sequential in the vector, as selection
         * sprites are added at last. */
        for last in &mut self.last_foundation_child {
            if *last == self.last_child {
                *last = child_id;
            }
        }
        self.last_child = child_id;
    }

    /// `parent_sprites_to_draw.back()`, of which there is one whenever a child is added.
    fn last_parent(&mut self) -> &mut ParentSpriteToDraw {
        self.parent_sprites
            .last_mut()
            .expect("a child follows its parent")
    }

    /// `AddChildSpriteToFoundation`: adds a child sprite to a foundation.
    ///
    /// The pixel offset of the sprite relative to the `ParentSprite` is the sum of the offset
    /// passed to [`offset_ground_sprite`] and `extra_offs`.
    fn add_child_sprite_to_foundation(
        &mut self,
        image: SpriteID,
        pal: PaletteID,
        sub: Sub,
        part: FoundationPart,
        extra_offs: Point,
    ) {
        native_assert!(part.index() < FoundationPart::FOUNDATION_PART_END);
        native_assert!(self.foundation[part.index()] != -1);
        let offs = self.foundation_offset[part.index()];

        // Change the active ChildSprite list to the one of the foundation
        let backup = std::mem::replace(
            &mut self.last_child,
            self.last_foundation_child[part.index()],
        );
        self.add_child_sprite(ChildScreenSpriteToDraw {
            image,
            pal,
            sub,
            x: offs.x.wrapping_add(extra_offs.x),
            y: offs.y.wrapping_add(extra_offs.y),
            relative: false,
            next: LAST_CHILD_NONE,
        });
        self.last_child = backup;
    }

    /// `DrawGroundSpriteAt` for the tile at `tile`.
    fn draw_ground_sprite(
        &mut self,
        image: SpriteID,
        pal: PaletteID,
        offset: Coord3D<i32>,
        sub: Sub,
        extra_offs: Point,
    ) {
        // Switch to first foundation part, if no foundation was drawn
        if self.foundation_part == FoundationPart::FOUNDATION_PART_NONE {
            self.foundation_part = FoundationPart::FOUNDATION_PART_NORMAL;
        }

        let extra_offs = Point {
            x: extra_offs.x.wrapping_mul(ZOOM_BASE),
            y: extra_offs.y.wrapping_mul(ZOOM_BASE),
        };
        if self.foundation[self.foundation_part.index()] == -1 {
            let tile = cur_ti();
            let world = Coord3D {
                x: tile.x.wrapping_add(offset.x),
                y: tile.y.wrapping_add(offset.y),
                z: tile.z.wrapping_add(offset.z),
            };
            self.add_tile_sprite(image, pal, world, sub, extra_offs);
        } else {
            let pt = remap_coords(offset.x, offset.y, offset.z);
            let extra_offs = Point {
                x: pt.x.wrapping_add(extra_offs.x),
                y: pt.y.wrapping_add(extra_offs.y),
            };
            self.add_child_sprite_to_foundation(image, pal, sub, self.foundation_part, extra_offs);
        }
    }

    /// `DrawSelectionSprite`: draws sprites between ground sprite and everything above.
    ///
    /// The sprite is either drawn as `TileSprite` or as `ChildSprite` of the active foundation.
    /// `z_offset` is relative to the groundsprite at `world`, and only used for the sprite
    /// position, not for sprite sorting.
    pub(super) fn draw_selection_sprite(
        &mut self,
        image: SpriteID,
        pal: PaletteID,
        world: Coord3D<i32>,
        z_offset: i32,
        part: FoundationPart,
    ) {
        if self.foundation[part.index()] == -1 {
            // draw on real ground
            let z = world.z.wrapping_add(z_offset);
            self.add_tile_sprite(image, pal, Coord3D { z, ..world }, None, Point::default());
        } else {
            // draw on top of foundation
            let y = z_offset.wrapping_mul(ZOOM_BASE).wrapping_neg();
            self.add_child_sprite_to_foundation(image, pal, None, part, Point { x: 0, y });
        }
    }

    /// `OffsetGroundSprite`.
    fn offset_ground_sprite(&mut self, x: i32, y: i32) {
        // Switch to next foundation part
        self.foundation_part = match self.foundation_part {
            FoundationPart::FOUNDATION_PART_NONE => FoundationPart::FOUNDATION_PART_NORMAL,
            FoundationPart::FOUNDATION_PART_NORMAL => FoundationPart::FOUNDATION_PART_HALFTILE,
            _ => not_reached(),
        };
        let part = self.foundation_part.index();

        // `last_child` is LAST_CHILD_NONE if foundation sprite was clipped by the viewport bounds
        if self.last_child != LAST_CHILD_NONE {
            self.foundation[part] = last_index(self.parent_sprites.len());
        }

        self.foundation_offset[part] = Point {
            x: x.wrapping_mul(ZOOM_BASE),
            y: y.wrapping_mul(ZOOM_BASE),
        };
        self.last_foundation_child[part] = self.last_child;
    }

    /// `AddCombinedSprite`: adds a child sprite to a parent sprite.
    /// In contrast to [`add_child_sprite_screen`] the sprite position `pt` is that of world
    /// coordinates.
    fn add_combined_sprite(&mut self, image: SpriteID, pal: PaletteID, pt: Point, sub: Sub) {
        let (x_offs, y_offs, width, height) = sprite_extent(image);
        let (left, top) = (pt.x.wrapping_add(x_offs), pt.y.wrapping_add(y_offs));
        if self.is_clipped(
            left,
            top,
            left.wrapping_add(width),
            top.wrapping_add(height),
        ) {
            return;
        }

        let pstd = *self.last_parent();
        self.add_child_sprite(ChildScreenSpriteToDraw {
            image,
            pal,
            sub,
            x: pt.x.wrapping_sub(pstd.left),
            y: pt.y.wrapping_sub(pstd.top),
            relative: true,
            next: LAST_CHILD_NONE,
        });
    }

    /// `AddSortableSpriteToDraw`.
    fn add_sortable_sprite(
        &mut self,
        mut image: SpriteID,
        mut pal: PaletteID,
        world: Coord3D<i32>,
        bounds: &SpriteBounds,
        transparent: bool,
        sub: Sub,
    ) {
        // Move to bounding box.
        let x = world.x.wrapping_add(bounds.origin.x.into());
        let y = world.y.wrapping_add(bounds.origin.y.into());
        let z = world.z.wrapping_add(bounds.origin.z.into());

        // make the sprites transparent with the right palette
        if transparent {
            (image, pal) = make_transparent(image);
        }

        let position = remap_coords(
            x.wrapping_add(bounds.offset.x.into()),
            y.wrapping_add(bounds.offset.y.into()),
            z.wrapping_add(bounds.offset.z.into()),
        );
        if self.combine_sprites == SpriteCombineMode::Active {
            self.add_combined_sprite(image, pal, position, sub);
            return;
        }

        self.last_child = LAST_CHILD_NONE;

        // The corner at the far end of the box.
        let end = Coord3D {
            x: x.wrapping_add(bounds.extent.x.into()),
            y: y.wrapping_add(bounds.extent.y.into()),
            z: z.wrapping_add(bounds.extent.z.into()),
        };
        // The box's edges on the screen; the right and the bottom one are just outside.
        let box_edges = || Rect {
            left: remap_coords(end.x, y, z).x,
            right: remap_coords(x, end.y, z).x.wrapping_add(1),
            top: remap_coords(x, y, end.z).y,
            bottom: remap_coords(end.x, end.y, z).y.wrapping_add(1),
        };

        // Compute screen extents of sprite
        let (sprite, extent);
        if image == SPR_EMPTY_BOUNDING_BOX {
            sprite = box_edges();
            extent = sprite;
        } else {
            let (x_offs, y_offs, width, height) = sprite_extent(image);
            let (left, top) = (
                position.x.wrapping_add(x_offs),
                position.y.wrapping_add(y_offs),
            );
            sprite = Rect {
                left,
                top,
                right: left.wrapping_add(width),
                bottom: top.wrapping_add(height),
            };
            extent = if draw_bounding_boxes() {
                // Compute maximal extents of sprite and its bounding box
                let edges = box_edges();
                Rect {
                    left: sprite.left.min(edges.left),
                    top: sprite.top.min(edges.top),
                    right: sprite.right.max(edges.right),
                    bottom: sprite.bottom.max(edges.bottom),
                }
            } else {
                sprite
            };
        }

        // Do not add the sprite to the viewport, if it is outside
        if self.is_clipped(extent.left, extent.top, extent.right, extent.bottom) {
            return;
        }

        self.parent_sprites.push(ParentSpriteToDraw {
            image,
            pal,
            sub,
            x: position.x,
            y: position.y,
            left: sprite.left,
            top: sprite.top,
            first_child: LAST_CHILD_NONE,
        });
        self.parent_boxes.push(SortedBox::new(
            [x, y, z],
            [end.x, end.y, end.z].map(|end| end.wrapping_sub(1)),
        ));

        self.last_child = LAST_CHILD_PARENT;

        if self.combine_sprites == SpriteCombineMode::Pending {
            self.combine_sprites = SpriteCombineMode::Active;
        }
    }

    /// Sort the parent sprites.
    pub(super) fn sort(&mut self) {
        self.sorter
            .sort(&self.parent_boxes, &mut self.parent_sprites_to_sort);
    }

    /// `ViewportDrawTileSprites`.
    pub(super) fn draw_tile_sprites(&self) {
        for ts in &self.tile_sprites {
            draw_sprite_viewport(ts.image, ts.pal, ts.x, ts.y, ts.sub.copied());
        }
    }

    /// `ViewportDrawParentSprites`.
    pub(super) fn draw_parent_sprites(&self) {
        for &sprite in &self.parent_sprites_to_sort {
            let ps = &self.parent_sprites[sprite as usize];
            if ps.image != SPR_EMPTY_BOUNDING_BOX {
                draw_sprite_viewport(ps.image, ps.pal, ps.x, ps.y, ps.sub.copied());
            }

            let mut child_idx = ps.first_child;
            while child_idx >= 0 {
                let cs = &self.child_screen_sprites[at(child_idx)];
                child_idx = cs.next;
                let (x, y) = if cs.relative {
                    (ps.left, ps.top)
                } else {
                    (ps.x, ps.y)
                };
                draw_sprite_viewport(
                    cs.image,
                    cs.pal,
                    x.wrapping_add(cs.x),
                    y.wrapping_add(cs.y),
                    cs.sub.copied(),
                );
            }
        }
    }

    /// The images of the tile sprites and those of the parent sprites, as they were added.
    #[cfg(test)]
    pub(super) fn images(&self) -> (Vec<SpriteID>, Vec<SpriteID>) {
        (
            self.tile_sprites.iter().map(|ts| ts.image).collect(),
            self.parent_sprites.iter().map(|ps| ps.image).collect(),
        )
    }

    /// The boxes of the parent sprites, as sorted.
    pub(super) fn sorted_boxes(&self) -> impl Iterator<Item = &SortedBox> {
        self.parent_sprites_to_sort
            .iter()
            .map(|&sprite| &self.parent_boxes[sprite as usize])
    }
}

/// `DrawGroundSpriteAt`: draws a ground sprite at a specific world-coordinate relative to the
/// current tile.
/// If the current tile is drawn on top of a foundation the sprite is added as child sprite to the
/// "foundation"-`ParentSprite`. `extra_offs` is a pixel offset for the sprite position.
pub(crate) fn draw_ground_sprite_at(
    image: SpriteID,
    pal: PaletteID,
    offset: Coord3D<i32>,
    sub: Sub,
    extra_offs: Point,
) {
    with_drawer(|vd| vd.draw_ground_sprite(image, pal, offset, sub, extra_offs));
}

/// `DrawGroundSprite`: draws a ground sprite for the current tile.
/// If the current tile is drawn on top of a foundation the sprite is added as child sprite to the
/// "foundation"-`ParentSprite`.
pub(crate) fn draw_ground_sprite(image: SpriteID, pal: PaletteID, sub: Sub, extra_offs: Point) {
    draw_ground_sprite_at(image, pal, Coord3D::default(), sub, extra_offs);
}

/// `DrawGroundSprite(image, pal)`, with the original's defaults: the whole sprite, at its place.
pub(crate) fn draw_tile_ground(image: SpriteID, pal: PaletteID) {
    draw_ground_sprite(image, pal, None, Point::default());
}

/// `OffsetGroundSprite`: called when a foundation has been drawn for the current tile.
/// Successive ground sprites for the current tile will be drawn as child sprites of the
/// "foundation"-`ParentSprite`, not as `TileSprites`. `x` and `y` are the offsets (screen
/// coordinates) of ground sprites relative to the "foundation"-`ParentSprite`.
pub(crate) fn offset_ground_sprite(x: i32, y: i32) {
    with_drawer(|vd| vd.offset_ground_sprite(x, y));
}

/// `AddSortableSpriteToDraw`: draw a (transparent) sprite at given coordinates with a given
/// bounding box.
/// The bounding box extends from `world + bounds.origin` to `world + bounds.origin +
/// bounds.extent - 1`, both corners included. Bounding boxes with an extent of 0 are allowed and
/// produce thin slices.
///
/// Note: Bounding boxes are normally specified with an offset of 0. The extent of the bounding box
/// in negative direction is defined by the sprite offset in the grf file.
/// However if modifying the sprite offsets is not suitable (e.g. when using existing graphics),
/// the bounding box can be tuned by `bounds.offset`.
///
/// If `transparent`, switch the palette between the provided palette and the transparent palette.
pub(crate) fn add_sortable_sprite_to_draw(
    image: SpriteID,
    pal: PaletteID,
    world: Coord3D<i32>,
    bounds: &SpriteBounds,
    transparent: bool,
    sub: Sub,
) {
    with_drawer(|vd| vd.add_sortable_sprite(image, pal, world, bounds, transparent, sub));
}

/// `StartSpriteCombine`: starts a block of sprites, which are "combined" into a single bounding
/// box.
///
/// Subsequent calls to [`add_sortable_sprite_to_draw`] will be drawn into the same bounding box.
/// That is: The first sprite that is not clipped by the viewport defines the bounding box, and
/// the following sprites will be child sprites to that one.
///
/// That implies:
///  - The drawing order is definite. No other sprites will be sorted between those of the block.
///  - You have to provide a valid bounding box for all sprites,
///    as you won't know which one is the first non-clipped one.
///    Preferable you use the same bounding box for all.
///  - You cannot use [`add_child_sprite_screen`] inside the block, as its result will be
///    indefinite.
///
/// The block is terminated by [`end_sprite_combine`].
///
/// You cannot nest "combined" blocks.
pub(crate) fn start_sprite_combine() {
    with_drawer(|vd| {
        native_assert!(vd.combine_sprites == SpriteCombineMode::None);
        vd.combine_sprites = SpriteCombineMode::Pending;
    });
}

/// `EndSpriteCombine`: terminates a block of sprites started by [`start_sprite_combine`].
/// Take a look there for details.
pub(crate) fn end_sprite_combine() {
    with_drawer(|vd| {
        native_assert!(vd.combine_sprites != SpriteCombineMode::None);
        vd.combine_sprites = SpriteCombineMode::None;
    });
}

/// `AddChildSpriteScreen(image, pal, x, y, transparent)`: add a child sprite to a parent sprite,
/// at offsets in screen coordinates that are relative to the parent sprite's offsets and scaled
/// to the base zoom level.
/// If `transparent`, switch the palette between the provided palette and the transparent palette.
pub(crate) fn add_child_sprite_screen(
    mut image: SpriteID,
    mut pal: PaletteID,
    x: i32,
    y: i32,
    transparent: bool,
) {
    // make the sprites transparent with the right palette
    if transparent {
        (image, pal) = make_transparent(image);
    }
    with_drawer(|vd| {
        vd.add_child_sprite(ChildScreenSpriteToDraw {
            image,
            pal,
            sub: None,
            x: x.wrapping_mul(ZOOM_BASE),
            y: y.wrapping_mul(ZOOM_BASE),
            relative: true,
            next: LAST_CHILD_NONE,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::{
        ChildScreenSpriteToDraw, FoundationPart, TileSpriteToDraw, ViewportDrawer,
        add_child_sprite_screen, add_sortable_sprite_to_draw, draw_ground_sprite,
        offset_ground_sprite,
    };
    use crate::geometry_type::{Point, Rect};
    use crate::gfx_type::SpriteID;
    use crate::sprite::{Coord3D, SpriteBounds};
    use crate::sprites::{PAL_NONE, SPR_EMPTY_BOUNDING_BOX};
    use crate::viewport::with_drawer;

    /// Begin a tile of a view that shows 1,000 virtual pixels to each side of the map's north
    /// corner.
    fn begin() {
        with_drawer(|vd| {
            vd.clear();
            vd.begin(Rect {
                left: -1000,
                top: -1000,
                right: 1000,
                bottom: 1000,
            });
            vd.begin_tile();
        });
    }

    /// Add a parent sprite that has a box and no image, at a position along the X axis.
    fn add_parent(x: i32) {
        let bounds = SpriteBounds {
            extent: Coord3D { x: 16, y: 16, z: 7 },
            ..SpriteBounds::default()
        };
        let world = Coord3D { x, y: 0, z: 0 };
        add_sortable_sprite_to_draw(
            SPR_EMPTY_BOUNDING_BOX,
            PAL_NONE,
            world,
            &bounds,
            false,
            None,
        );
    }

    /// A world X coordinate that the view does not show.
    const OUTSIDE: i32 = 5000;

    fn ground(image: SpriteID) {
        draw_ground_sprite(image, PAL_NONE, None, Point { x: 1, y: 2 });
    }
    fn selection(image: SpriteID, part: FoundationPart) {
        with_drawer(|vd| {
            vd.draw_selection_sprite(image, PAL_NONE, Coord3D::default(), 7, part);
        });
    }

    /// The images and offsets of each parent's children, in the order they are drawn.
    fn children(vd: &ViewportDrawer) -> Vec<Vec<(SpriteID, i32, i32)>> {
        let chain = |first: i32| {
            let child = |index: i32| -> Option<&ChildScreenSpriteToDraw> {
                Some(&vd.child_screen_sprites[usize::try_from(index).ok()?])
            };
            std::iter::successors(child(first), |sprite| child(sprite.next))
                .map(|sprite| (sprite.image, sprite.x, sprite.y))
                .collect()
        };
        vd.parent_sprites
            .iter()
            .map(|ps| chain(ps.first_child))
            .collect()
    }

    /// Ground sprites follow the second foundation part, selection sprites the part they name,
    /// and a building's children the building. Those of a clipped building are dropped, not given
    /// to the parent before it.
    #[test]
    fn children_follow_their_parent_or_foundation_part() {
        begin();
        add_parent(0);
        offset_ground_sprite(31, 1);
        ground(1);
        add_parent(1);
        offset_ground_sprite(31, 9);
        ground(2);
        add_parent(2);
        add_child_sprite_screen(3, PAL_NONE, 5, 6, false);
        add_parent(OUTSIDE);
        add_child_sprite_screen(4, PAL_NONE, 5, 6, false);
        ground(5);
        selection(6, FoundationPart::FOUNDATION_PART_NORMAL);
        selection(7, FoundationPart::FOUNDATION_PART_HALFTILE);
        with_drawer(|vd| {
            assert_eq!(
                children(vd),
                [
                    // The offset of the part, then that of the sprite, or 7 pixels up.
                    vec![(1, 128, 12), (6, 124, -24)],
                    vec![(2, 128, 44), (5, 128, 44), (7, 124, 8)],
                    vec![(3, 20, 24)],
                ]
            );
            assert!(vd.tile_sprites.is_empty());
        });
    }

    /// Where the view clips the foundation, the ground sprites go to the ground.
    #[test]
    fn a_clipped_foundation_leaves_the_ground_to_the_tile() {
        begin();
        add_parent(OUTSIDE);
        offset_ground_sprite(31, 1);
        ground(1);
        with_drawer(|vd| {
            assert!(vd.parent_sprites.is_empty() && vd.child_screen_sprites.is_empty());
            let [
                TileSpriteToDraw {
                    image: 1,
                    x: 4,
                    y: 8,
                    ..
                },
            ] = *vd.tile_sprites
            else {
                panic!("one ground sprite: {:?}", vd.tile_sprites);
            };
        });
    }
}
