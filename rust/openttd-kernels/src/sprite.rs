/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! The sprite-layout records of `sprite.h` and `core/geometry_type.hpp`, in their native layouts,
//! and drawing them (`sprite.cpp`).
//!
//! C++ builds these records in its last constant tables (`table/*.h`); both languages read them, and
//! the `NewGRF` sprite layouts that Rust allocates, in place.
use crate::bitmath_func::{gb, has_bit};
use crate::geometry_type::Point;
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::{Colours, PalSpriteID, PaletteID, SpriteID, SpriteType};
use crate::landscape::remap_coords;
use crate::spritecache::get_sprite;
use crate::sprites::{
    PAL_NONE, PALETTE_MODIFIER_COLOUR, PALETTE_MODIFIER_TRANSPARENT, PALETTE_RECOLOUR_START,
    SPRITE_MASK, SPRITE_MODIFIER_CUSTOM_SPRITE, SPRITE_MODIFIER_OPAQUE, SPRITE_WIDTH,
};
use crate::tile_type::{TILE_HEIGHT, TILE_SIZE};
use crate::transparency::{TransparencyOption, is_invisibility_set, is_transparency_set};
use crate::viewport::sprites::{
    add_child_sprite_screen, add_sortable_sprite_to_draw, draw_ground_sprite, make_transparent,
};
use crate::zoom_func::{scale_sprite_trad, un_scale_gui};

/// `TILE_SIZE`, as the byte of a [`SpriteBounds`]' extent.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores TILE_SIZE to the uint8_t of a SpriteBounds' extent"
)]
pub(crate) const TILE_SIZE_EXTENT: u8 = TILE_SIZE as u8;
/// `TILE_HEIGHT`, as the byte of a [`SpriteBounds`]' extent.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores TILE_HEIGHT to the uint8_t of a SpriteBounds' extent"
)]
pub(crate) const TILE_HEIGHT_EXTENT: u8 = TILE_HEIGHT as u8;

/// `Coord3D<T>`: a coordinate with three dimensions.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Coord3D<T> {
    /// X coordinate.
    pub x: T,
    /// Y coordinate.
    pub y: T,
    /// Z coordinate.
    pub z: T,
}

/// `SpriteBounds`: the bounding box of a sprite.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SpriteBounds {
    /// Position of northern corner within tile.
    pub origin: Coord3D<i8>,
    /// Size of bounding box.
    pub extent: Coord3D<u8>,
    /// Relative position of sprite from bounding box.
    pub offset: Coord3D<i8>,
}

impl SpriteBounds {
    /// `{{origin}, {extent}, {}}`: a box with its sprite at its northern corner.
    pub(crate) const fn new(origin: [i8; 3], extent: [u8; 3]) -> Self {
        Self {
            origin: Coord3D {
                x: origin[0],
                y: origin[1],
                z: origin[2],
            },
            extent: Coord3D {
                x: extent[0],
                y: extent[1],
                z: extent[2],
            },
            offset: Coord3D { x: 0, y: 0, z: 0 },
        }
    }

    /// The box with its sprite at `{offset}` from its northern corner.
    pub(crate) const fn with_offset(self, offset: [i8; 3]) -> Self {
        Self {
            offset: Coord3D {
                x: offset[0],
                y: offset[1],
                z: offset[2],
            },
            ..self
        }
    }
}

/// `DrawTileSeqStruct`: a tile child sprite and palette to draw for stations etc, with 3D
/// bounding box. The members of its `SpriteBounds` base come first, as in the native layout.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DrawTileSeqStruct {
    /// Position of northern corner within tile.
    pub origin: Coord3D<i8>,
    /// Size of bounding box.
    pub extent: Coord3D<u8>,
    /// Relative position of sprite from bounding box.
    pub offset: Coord3D<i8>,
    /// The sprite and palette.
    pub image: PalSpriteID,
}

impl DrawTileSeqStruct {
    /// `DrawTileSeqStruct::IsParentSprite`: check whether this is a parent sprite with a
    /// boundingbox.
    #[expect(
        clippy::cast_sign_loss,
        reason = "static_cast<uint8_t>(this->origin.z) of IsParentSprite"
    )]
    pub const fn is_parent_sprite(&self) -> bool {
        self.origin.z as u8 != 0x80
    }

    /// The base object.
    pub(crate) const fn bounds(&self) -> SpriteBounds {
        SpriteBounds {
            origin: self.origin,
            extent: self.extent,
            offset: self.offset,
        }
    }
}

/// `DrawTileSprites`: ground palette sprite of a tile, together with its sprite layout, for the
/// static sprite layouts of `table/xxx_land.h` that are Rust's.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawTileSprites {
    /// Palette and sprite for the ground.
    pub(crate) ground: PalSpriteID,
    /// Child sprites.
    pub(crate) seq: &'static [DrawTileSeqStruct],
}

/// The macro `TILE_SEQ_LINE_PAL`: an image with a palette in a sequence, from its offset, its size,
/// the sprite to draw and the palette sprite.
pub(crate) const fn tile_seq_line_pal(
    origin: [i8; 3],
    extent: [u8; 3],
    img: SpriteID,
    pal: PaletteID,
) -> DrawTileSeqStruct {
    let bounds = SpriteBounds::new(origin, extent);
    DrawTileSeqStruct {
        origin: bounds.origin,
        extent: bounds.extent,
        offset: bounds.offset,
        image: PalSpriteID::new(img, pal),
    }
}

/// The macro `TILE_SEQ_LINE`: an image without a palette in a sequence.
pub(crate) const fn tile_seq_line(
    origin: [i8; 3],
    extent: [u8; 3],
    img: SpriteID,
) -> DrawTileSeqStruct {
    tile_seq_line_pal(origin, extent, img, PAL_NONE)
}

impl DrawTileSprites {
    /// `{ {sprite, PAL_NONE}, seq }`: a ground sprite without palette, and the sequence of its child
    /// sprites.
    pub(crate) const fn new(sprite: SpriteID, seq: &'static [DrawTileSeqStruct]) -> Self {
        Self {
            ground: PalSpriteID::new(sprite, PAL_NONE),
            seq,
        }
    }
}

/// The `std::span<const DrawTileSeqStruct>` of a `DrawTileSpriteSpan`.
pub type DrawTileSeqSpan = crate::industrytype::NativeSpan<DrawTileSeqStruct>;

/// `DrawTileSpriteSpan`: ground palette sprite of a tile, together with its sprite layout,
/// for static sprite layouts in the code. Its `DrawTileSprites` base has a virtual table.
#[repr(C)]
#[derive(Debug)]
pub struct DrawTileSpriteSpan {
    /// The `DrawTileSprites` virtual-table pointer, which Rust never reads.
    vtable: *const std::ffi::c_void,
    /// Palette and sprite for the ground.
    pub ground: PalSpriteID,
    /// Child sprites.
    pub seq: DrawTileSeqSpan,
}

impl DrawTileSpriteSpan {
    /// `GetSequence()`: the child sprites.
    ///
    /// # Safety
    /// `self` is a live native `DrawTileSpriteSpan`, such as an entry of a constant table, whose
    /// span names live elements for the borrow.
    #[expect(unsafe_code, reason = "views the native span's elements")]
    pub unsafe fn get_sequence(&self) -> &[DrawTileSeqStruct] {
        // SAFETY: The caller's contract.
        unsafe { self.seq.as_slice() }
    }
}

/// `DrawBuildingsTileStruct`: this structure is the same for both Industries and Houses. Buildings
/// here reference a general type of construction.
#[derive(Clone, Copy, Debug)]
pub(crate) struct DrawBuildingsTileStruct {
    /// The bounding box of the building.
    pub(crate) bounds: SpriteBounds,
    /// The ground sprite and its palette.
    pub(crate) ground: PalSpriteID,
    /// The sprite of the building and its palette.
    pub(crate) building: PalSpriteID,
    /// This allows to specify a special drawing procedure.
    pub(crate) draw_proc: u8,
}

/// `SpriteLayoutPaletteTransform`: applies `PALETTE_MODIFIER_TRANSPARENT` and
/// `PALETTE_MODIFIER_COLOUR` to a palette entry of a sprite layout entry.
///
/// Note: Not usable for OTTD internal spritelayouts from `table/xxx_land.h` as
/// `PALETTE_MODIFIER_TRANSPARENT` is only set when to use the default palette.
///
/// `image` is the sprite to draw, `pal` the palette from the sprite layout and `default_pal` the
/// default recolour sprite to use (typically company colour resp. random industry/house colour).
fn sprite_layout_palette_transform(
    image: SpriteID,
    pal: PaletteID,
    default_pal: PaletteID,
) -> PaletteID {
    if has_bit(image, PALETTE_MODIFIER_TRANSPARENT) || has_bit(image, PALETTE_MODIFIER_COLOUR) {
        if pal == 0 { default_pal } else { pal }
    } else {
        PAL_NONE
    }
}

/// `GroundSpritePaletteTransform`: applies `PALETTE_MODIFIER_COLOUR` to a palette entry of a ground
/// sprite.
///
/// Note: Not usable for OTTD internal spritelayouts from `table/xxx_land.h` as
/// `PALETTE_MODIFIER_TRANSPARENT` is only set when to use the default palette.
///
/// The parameters are those of [`sprite_layout_palette_transform`].
pub(crate) fn ground_sprite_palette_transform(
    image: SpriteID,
    pal: PaletteID,
    default_pal: PaletteID,
) -> PaletteID {
    if has_bit(image, PALETTE_MODIFIER_COLOUR) {
        if pal == 0 { default_pal } else { pal }
    } else {
        PAL_NONE
    }
}

/// How the sprites of a sequence are drawn.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TileSeqStyle {
    /// Sprite-Offset for original sprites
    pub(crate) orig_offset: i32,
    /// Sprite-Offset for `NewGRF` defined sprites
    pub(crate) newgrf_offset: u32,
    /// The default recolour sprite to use (typically company colour)
    pub(crate) default_palette: PaletteID,
    /// Whether child sprite offsets are interpreted signed or unsigned
    pub(crate) child_offset_is_unsigned: bool,
}

impl TileSeqStyle {
    /// The sprite and the palette of an entry, which has a sprite.
    fn image(&self, entry: &DrawTileSeqStruct) -> (SpriteID, PaletteID) {
        let PalSpriteID {
            sprite: mut image,
            mut pal,
        } = entry.image;
        image = image.wrapping_add(if has_bit(image, SPRITE_MODIFIER_CUSTOM_SPRITE) {
            self.newgrf_offset
        } else {
            self.orig_offset.cast_unsigned()
        });
        if has_bit(pal, SPRITE_MODIFIER_CUSTOM_SPRITE) {
            pal = pal.wrapping_add(self.newgrf_offset);
        }
        let pal = sprite_layout_palette_transform(image, pal, self.default_palette);
        (image, pal)
    }

    /// The offset of a child sprite.
    #[expect(
        clippy::cast_sign_loss,
        reason = "the original's static_cast<uint8_t> of an offset"
    )]
    fn child_offset(&self, entry: &DrawTileSeqStruct) -> Point {
        let offset = |value: i8| {
            if self.child_offset_is_unsigned {
                i32::from(value as u8)
            } else {
                i32::from(value)
            }
        };
        Point {
            x: offset(entry.origin.x),
            y: offset(entry.origin.y),
        }
    }
}

/// Whether an entry has no sprite: TTD sprite 0 means no sprite.
fn has_no_sprite(image: SpriteID) -> bool {
    gb(image, 0, SPRITE_WIDTH) == 0 && !has_bit(image, SPRITE_MODIFIER_CUSTOM_SPRITE)
}

/// `DrawCommonTileSeq`: draws a tile sprite sequence. `world` is the position of the tile to draw
/// on, `seq` the sprite and subsprites to draw, and `to` the transparency bit that toggles drawing
/// of these sprites.
pub(crate) fn draw_common_tile_seq(
    world: Coord3D<i32>,
    seq: &[DrawTileSeqStruct],
    to: TransparencyOption,
    style: &TileSeqStyle,
) {
    let mut parent_sprite_encountered = false;
    let mut skip_childs = false;
    for dtss in seq {
        if skip_childs {
            if !dtss.is_parent_sprite() {
                continue;
            }
            skip_childs = false;
        }

        let image = dtss.image.sprite;
        if has_no_sprite(image)
            || (is_invisibility_set(to) && !has_bit(image, SPRITE_MODIFIER_OPAQUE))
        {
            skip_childs = dtss.is_parent_sprite();
            continue;
        }

        let (image, pal) = style.image(dtss);
        let transparent = !has_bit(image, SPRITE_MODIFIER_OPAQUE) && is_transparency_set(to);

        if dtss.is_parent_sprite() {
            parent_sprite_encountered = true;
            add_sortable_sprite_to_draw(image, pal, world, &dtss.bounds(), transparent, None);
        } else {
            let offs = style.child_offset(dtss);
            if parent_sprite_encountered {
                add_child_sprite_screen(image, pal, offs.x, offs.y, transparent);
            } else {
                let (image, pal) = if transparent {
                    make_transparent(image)
                } else {
                    (image, pal)
                };
                draw_ground_sprite(image, pal, None, offs);
            }
        }
    }
}

/// `DrawCommonTileSeqInGUI`: draws a tile sprite sequence in the GUI. `x` and `y` are the position
/// to draw to, and `seq` the sprite and subsprites to draw.
#[expect(unsafe_code, reason = "reads the header of a loaded sprite")]
pub(crate) fn draw_common_tile_seq_in_gui(
    x: i32,
    y: i32,
    seq: &[DrawTileSeqStruct],
    style: &TileSeqStyle,
) {
    let mut child_offset = Point { x: 0, y: 0 };

    let mut skip_childs = false;
    for dtss in seq {
        if skip_childs {
            if !dtss.is_parent_sprite() {
                continue;
            }
            skip_childs = false;
        }

        if has_no_sprite(dtss.image.sprite) {
            skip_childs = dtss.is_parent_sprite();
            continue;
        }

        let (image, pal) = style.image(dtss);
        let zoom = gui_zoom();

        if dtss.is_parent_sprite() {
            let pt = remap_coords(
                dtss.origin.x.into(),
                dtss.origin.y.into(),
                dtss.origin.z.into(),
            );
            draw_sprite(
                image,
                pal,
                x.wrapping_add(un_scale_gui(pt.x)),
                y.wrapping_add(un_scale_gui(pt.y)),
                None,
                zoom,
            );

            let spr = get_sprite(image & SPRITE_MASK, SpriteType::Normal);
            // SAFETY: The sprite cache returned the sprite just now, and the borrow makes no call
            // to it.
            let spr = unsafe { &*spr };
            child_offset.x = un_scale_gui(pt.x.wrapping_add(spr.x_offs.into()));
            child_offset.y = un_scale_gui(pt.y.wrapping_add(spr.y_offs.into()));
        } else {
            let offs = style.child_offset(dtss);
            draw_sprite(
                image,
                pal,
                x.wrapping_add(child_offset.x)
                    .wrapping_add(scale_sprite_trad(offs.x)),
                y.wrapping_add(child_offset.y)
                    .wrapping_add(scale_sprite_trad(offs.y)),
                None,
                zoom,
            );
        }
    }
}

/// `DrawRailTileSeq`: draw tile sprite sequence on tile with railroad specifics. `total_offset` is
/// the spriteoffset from normal rail to current railtype and `newgrf_offset` the startsprite of the
/// Action1 to use.
pub(crate) fn draw_rail_tile_seq(
    world: Coord3D<i32>,
    seq: &[DrawTileSeqStruct],
    to: TransparencyOption,
    total_offset: i32,
    newgrf_offset: u32,
    default_palette: PaletteID,
) {
    let style = TileSeqStyle {
        orig_offset: total_offset,
        newgrf_offset,
        default_palette,
        child_offset_is_unsigned: false,
    };
    draw_common_tile_seq(world, seq, to, &style);
}

/// `DrawRailTileSeqInGUI`: draw tile sprite sequence in GUI with railroad specifics. The offsets
/// are those of [`draw_rail_tile_seq`].
pub(crate) fn draw_rail_tile_seq_in_gui(
    x: i32,
    y: i32,
    seq: &[DrawTileSeqStruct],
    total_offset: i32,
    newgrf_offset: u32,
    default_palette: PaletteID,
) {
    let style = TileSeqStyle {
        orig_offset: total_offset,
        newgrf_offset,
        default_palette,
        child_offset_is_unsigned: false,
    };
    draw_common_tile_seq_in_gui(x, y, seq, &style);
}

/// `DrawOrigTileSeqInGUI`: draw TTD sprite sequence in GUI.
pub(crate) fn draw_orig_tile_seq_in_gui(
    x: i32,
    y: i32,
    dts: &DrawTileSprites,
    default_palette: PaletteID,
) {
    let style = TileSeqStyle {
        orig_offset: 0,
        newgrf_offset: 0,
        default_palette,
        child_offset_is_unsigned: false,
    };
    draw_common_tile_seq_in_gui(x, y, dts.seq, &style);
}

/// The ground sprite of a `NewGRF` sprite layout and its palette, which each `DrawTileLayout` of the
/// original works out before it draws it, or `None` if the layout has no ground sprite.
///
/// `ground` is the ground sprite of the layout, `stage` the sprite inside the Action1 spritesets to
/// use, i.e. construction stage, and `default_palette` the default recolour sprite to use.
pub(crate) fn newgrf_ground_sprite(
    ground: PalSpriteID,
    stage: u32,
    default_palette: PaletteID,
) -> Option<PalSpriteID> {
    let PalSpriteID {
        sprite: mut image,
        mut pal,
    } = ground;
    if has_bit(image, SPRITE_MODIFIER_CUSTOM_SPRITE) {
        image = image.wrapping_add(stage);
    }
    if has_bit(pal, SPRITE_MODIFIER_CUSTOM_SPRITE) {
        pal = pal.wrapping_add(stage);
    }

    (gb(image, 0, SPRITE_WIDTH) != 0).then(|| PalSpriteID {
        sprite: image,
        pal: ground_sprite_palette_transform(image, pal, default_palette),
    })
}

/// The style of a `NewGRF` sprite layout: `stage` selects the sprite inside the Action1 spritesets.
const fn newgrf_tile_seq_style(stage: u32, default_palette: PaletteID) -> TileSeqStyle {
    TileSeqStyle {
        orig_offset: 0,
        newgrf_offset: stage,
        default_palette,
        child_offset_is_unsigned: true,
    }
}

/// `DrawNewGRFTileSeq`: draw `NewGRF` industrytile or house sprite layout. `stage` is the sprite
/// inside the Action1 spritesets to use, i.e. construction stage.
pub(crate) fn draw_newgrf_tile_seq(
    world: Coord3D<i32>,
    seq: &[DrawTileSeqStruct],
    to: TransparencyOption,
    stage: u32,
    default_palette: PaletteID,
) {
    let style = newgrf_tile_seq_style(stage, default_palette);
    draw_common_tile_seq(world, seq, to, &style);
}

/// `DrawNewGRFTileSeqInGUI`: draw `NewGRF` object in GUI. `stage` is that of
/// [`draw_newgrf_tile_seq`].
pub(crate) fn draw_newgrf_tile_seq_in_gui(
    x: i32,
    y: i32,
    seq: &[DrawTileSeqStruct],
    stage: u32,
    default_palette: PaletteID,
) {
    let style = newgrf_tile_seq_style(stage, default_palette);
    draw_common_tile_seq_in_gui(x, y, seq, &style);
}

/// `GetColourPalette`: get recolour palette for a colour.
pub(crate) fn get_colour_palette(colour: Colours) -> PaletteID {
    PALETTE_RECOLOUR_START + PaletteID::from(colour.to_underlying())
}

/// `GetColourPalette`, for the C++ drawing and windows.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_colour_palette(colour: Colours) -> PaletteID {
    get_colour_palette(colour)
}

/// `DrawCommonTileSeq`, whose sequence is a span of a constant table or of a `NewGRF`'s layout.
///
/// # Safety
/// `ti` is readable, and `seq` names a span of live elements.
#[expect(unsafe_code, reason = "a C ABI export that borrows the caller's span")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_common_tile_seq(
    ti: *const Coord3D<i32>,
    seq: *const DrawTileSeqSpan,
    to: TransparencyOption,
    orig_offset: i32,
    newgrf_offset: u32,
    default_palette: u32,
    child_offset_is_unsigned: bool,
) {
    let style = TileSeqStyle {
        orig_offset,
        newgrf_offset,
        default_palette,
        child_offset_is_unsigned,
    };
    // SAFETY: This function's contract.
    let (world, seq) = unsafe { (ti.read(), (*seq).as_slice()) };
    draw_common_tile_seq(world, seq, to, &style);
}

/// `DrawCommonTileSeqInGUI`, as [`openttd_rust_draw_common_tile_seq`].
///
/// # Safety
/// `seq` names a span of live elements.
#[expect(unsafe_code, reason = "a C ABI export that borrows the caller's span")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_draw_common_tile_seq_in_gui(
    x: i32,
    y: i32,
    seq: *const DrawTileSeqSpan,
    orig_offset: i32,
    newgrf_offset: u32,
    default_palette: u32,
    child_offset_is_unsigned: bool,
) {
    let style = TileSeqStyle {
        orig_offset,
        newgrf_offset,
        default_palette,
        child_offset_is_unsigned,
    };
    // SAFETY: This function's contract.
    let seq = unsafe { (*seq).as_slice() };
    draw_common_tile_seq_in_gui(x, y, seq, &style);
}

crate::abi::layouts! {
    fn abi_layout;
    "Coord3D<int8_t>" ["sprite"] => Coord3D<i8> { x, y, z };
    "DrawTileSeqStruct" ["sprite"] => DrawTileSeqStruct { origin, extent, offset, image };
    "DrawTileSpriteSpan" ["sprite"] => DrawTileSpriteSpan { ground, seq };
    "SpriteBounds" ["sprite"] => SpriteBounds { origin, extent, offset };
}
