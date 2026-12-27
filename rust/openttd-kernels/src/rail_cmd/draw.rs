/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Drawing rail tiles (`rail_cmd.cpp`): track with its ground, fences and signals, and depots.
//!
//! A rail type either has combined sprites of ground and track ([`draw_track_bits`]) or a `NewGRF`
//! that overlays the track on the ground ([`draw_track_bits_overlay`]). The two look alike, and
//! each keeps the original's own rules for snow, slopes and reservations.

use crate::bridge_type::{BridgePillarFlag, BridgePillarFlags};
use crate::company_func::{get_company_palette, local_company};
use crate::direction_type::{Axis, DiagDirection};
use crate::elrail::draw::draw_rail_catenary;
use crate::elrail::has_rail_catenary_drawn;
use crate::geometry_type::Point;
use crate::gfx_func::screen::gui_zoom;
use crate::gfx_func::sprites::draw_sprite;
use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID, SubSprite};
use crate::landscape::foundation::draw_foundation;
use crate::landscape::get_slope_pixel_z_in_corner;
use crate::map_func::World;
use crate::movement::{self, get_rail_foundation};
use crate::newgrf_commons::TileContext;
use crate::newgrf_railtype::{get_custom_rail_sprite, get_custom_signal_sprite};
use crate::openttd::{DisplayOptions, GameMode};
use crate::pbs::has_reserved_tracks;
use crate::rail::{
    RailFenceOffset, RailTrackOffset, RailTypeFlag, RailTypeInfoRef, RailTypeSpriteGroup,
    get_rail_type_info,
};
use crate::rail_map::RailGroundType;
use crate::rail_type::RailType;
use crate::services_assert::{native_assert, not_reached, shared};
use crate::session::game_mode;
use crate::settings_type::{settings_client, settings_game};
use crate::signal_type::{SignalState, SignalType, SignalVariant};
use crate::slope_func::{
    complement_slope, get_halftile_foundation_corner, get_halftile_slope_corner,
    get_highest_slope_corner, halftile_foundation, is_halftile_slope, is_non_continuous_foundation,
    is_steep_slope, is_valid_corner, opposite_corner, remove_halftile_slope,
    slope_to_sprite_offset, slope_with_three_corners_raised,
};
use crate::slope_type::{Corner, Foundation, Slope};
use crate::sprite::{
    Coord3D, SpriteBounds, draw_rail_tile_seq, draw_rail_tile_seq_in_gui,
    ground_sprite_palette_transform,
};
use crate::sprites::{
    PAL_NONE, PALETTE_CRASH, PALETTE_TO_BARE_LAND, SPR_FLAT_BARE_LAND, SPR_FLAT_GRASS_TILE,
    SPR_FLAT_SNOW_DESERT_TILE, SPR_FLAT_WATER_TILE, SPR_ORIGINAL_SIGNALS_BASE, SPR_RAIL_DEPOT_SE_1,
    SPR_SIGNALS_BASE, SPR_TRACK_FENCE_FLAT_X,
};
use crate::table::track_land::{DEPOT_GFX_TABLE, DEPOT_INVISIBLE_GFX_TABLE};
use crate::tile_cmd::TileInfo;
use crate::tile_type::{TILE_HEIGHT, TILE_SIZE, TileIndex};
use crate::track_func::corner_to_track_bits;
use crate::track_type::{Track, TrackBits};
use crate::transparency::{TransparencyOption, is_displayed, is_invisibility_set};
use crate::tunnelbridge_cmd::draw_bridge_middle;
use crate::viewport::sprites::{add_sortable_sprite_to_draw, draw_ground_sprite, draw_tile_ground};
use crate::viewport_type::BB_HEIGHT_UNDER_BRIDGE;
use crate::water_cmd::draw::draw_shore_tile;

/// `(int)TILE_HEIGHT`.
const HEIGHT: i32 = TILE_HEIGHT.cast_signed();

/// `SignalOffsets`: enum holding the signal offset in the sprite sheet according to the side it is
/// representing.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SignalOffsets(u32);
crate::enum_type::impl_underlying!(SignalOffsets, u32; to_underlying);

impl SignalOffsets {
    /// `SIGNAL_TO_SOUTHWEST`.
    const SIGNAL_TO_SOUTHWEST: Self = Self(0);
    /// `SIGNAL_TO_NORTHEAST`.
    const SIGNAL_TO_NORTHEAST: Self = Self(1);
    /// `SIGNAL_TO_SOUTHEAST`.
    const SIGNAL_TO_SOUTHEAST: Self = Self(2);
    /// `SIGNAL_TO_NORTHWEST`.
    const SIGNAL_TO_NORTHWEST: Self = Self(3);
    /// `SIGNAL_TO_EAST`.
    const SIGNAL_TO_EAST: Self = Self(4);
    /// `SIGNAL_TO_WEST`.
    const SIGNAL_TO_WEST: Self = Self(5);
    /// `SIGNAL_TO_SOUTH`.
    pub(crate) const SIGNAL_TO_SOUTH: Self = Self(6);
    /// `SIGNAL_TO_NORTH`.
    const SIGNAL_TO_NORTH: Self = Self(7);
}

/// `_track_sloped_sprites`: the sprite of a sloped track, from its slope less one.
static TRACK_SLOPED_SPRITES: [u8; 14] = [
    14, 15, 22, 13, //
    0, 21, 17, 12, //
    23, 0, 18, 20, //
    19, 16,
];

/// `_track_sloped_sprites[tileh - 1]`.
fn track_sloped_sprite(tileh: Slope) -> SpriteID {
    TRACK_SLOPED_SPRITES[usize::from(tileh.to_underlying()) - 1].into()
}

/// Whether some of the tracks are among `bits`.
fn has_any(tracks: TrackBits, bits: TrackBits) -> bool {
    tracks & bits != TrackBits::TRACK_BIT_NONE
}

/// `GetSaveSlopeZ`: get surface height in point (x,y).
/// On tiles with halftile foundations move (x,y) to a safe point wrt. track
fn get_save_slope_z(world: &World<'_>, mut x: u32, mut y: u32, track: Track) -> i32 {
    match track {
        Track::TRACK_UPPER => {
            x &= !0xF;
            y &= !0xF;
        }
        Track::TRACK_LOWER => {
            x |= 0xF;
            y |= 0xF;
        }
        Track::TRACK_LEFT => {
            x |= 0xF;
            y &= !0xF;
        }
        Track::TRACK_RIGHT => {
            x &= !0xF;
            y |= 0xF;
        }
        _ => {}
    }
    let (x, y) = (x.cast_signed(), y.cast_signed());
    movement::table(world.shared).get_slope_pixel_z_in(world, x, y, false)
}

/// Whether signals stand on the right side of the track, by the settings.
fn is_signal_side_right() -> bool {
    let settings = settings_game();
    match settings.construction.train_signal_side.get() {
        0 => false,                                 // left
        2 => true,                                  // right
        _ => settings.vehicle.road_side.get() != 0, // driving side
    }
}

/// `DrawSingleSignal`.
fn draw_single_signal(
    world: &World<'_>,
    tile: TileIndex,
    rti: RailTypeInfoRef,
    track: Track,
    condition: SignalState,
    image: SignalOffsets,
    pos: usize,
) {
    /// `SignalPositions`.
    #[rustfmt::skip]
    static SIGNAL_POSITIONS: [[(u32, u32); 12]; 2] = [
        [ // Signals on the left side
            // LEFT   LEFT      RIGHT     RIGHT     UPPER     UPPER
            ( 8,  5), (14,  1), ( 1, 14), ( 9, 11), ( 1,  0), ( 3, 10),
            // LOWER  LOWER     X         X         Y         Y
            (11,  4), (14, 14), (11,  3), ( 4, 13), ( 3,  4), (11, 13),
        ],
        [ // Signals on the right side
            // LEFT   LEFT      RIGHT     RIGHT     UPPER     UPPER
            (14,  1), (12, 10), ( 4,  6), ( 1, 14), (10,  4), ( 0,  1),
            // LOWER  LOWER     X         X         Y         Y
            (14, 14), ( 5, 12), (11, 13), ( 4,  3), (13,  4), ( 3, 11),
        ],
    ];
    static BOUNDS: SpriteBounds = SpriteBounds {
        origin: Coord3D { x: 0, y: 0, z: 0 },
        extent: Coord3D {
            x: 1,
            y: 1,
            z: BB_HEIGHT_UNDER_BRIDGE,
        },
        offset: Coord3D { x: 0, y: 0, z: 0 },
    };

    let (dx, dy) = SIGNAL_POSITIONS[usize::from(is_signal_side_right())][pos];
    let x = world.dimensions.tile_x(tile) * TILE_SIZE + dx;
    let y = world.dimensions.tile_y(tile) * TILE_SIZE + dy;

    let r#type = world.get_signal_type(tile, track);
    let variant = world.get_signal_variant(tile, track);

    let mut sprite = get_custom_signal_sprite(rti, tile, r#type, variant, condition, false);
    if sprite == 0 {
        // Normal electric signals are stored in a different sprite block than all other signals.
        sprite = if r#type == SignalType::SIGTYPE_BLOCK && variant == SignalVariant::SIG_ELECTRIC {
            SPR_ORIGINAL_SIGNALS_BASE
        } else {
            SPR_SIGNALS_BASE - 16
        };
        sprite += u32::from(r#type.to_underlying()) * 16
            + u32::from(variant.to_underlying()) * 64
            + image.to_underlying() * 2
            + u32::from(condition.to_underlying())
            + if r#type > SignalType::SIGTYPE_LAST_NOPBS {
                64
            } else {
                0
            };
    } else {
        sprite += image.to_underlying();
    }

    let at = Coord3D {
        x: x.cast_signed(),
        y: y.cast_signed(),
        z: get_save_slope_z(world, x, y, track),
    };
    add_sortable_sprite_to_draw(sprite, PAL_NONE, at, &BOUNDS, false, None);
}

/// `FenceOffset`: offsets for drawing fences.
struct FenceOffset {
    /// The base object.
    bounds: SpriteBounds,
    /// Corner to use height offset from.
    height_ref: Corner,
}

impl FenceOffset {
    /// `FenceOffset::FenceOffset`.
    const fn new(
        height_ref: Corner,
        origin_x: i8,
        origin_y: i8,
        extent_x: u8,
        extent_y: u8,
    ) -> Self {
        Self {
            bounds: SpriteBounds {
                origin: Coord3D {
                    x: origin_x,
                    y: origin_y,
                    z: 0,
                },
                extent: Coord3D {
                    x: extent_x,
                    y: extent_y,
                    z: 4,
                },
                offset: Coord3D { x: 0, y: 0, z: 0 },
            },
            height_ref,
        }
    }
}

/// `_fence_offsets`: offsets for drawing fences.
static FENCE_OFFSETS: [FenceOffset; 16] = [
    FenceOffset::new(Corner::CORNER_INVALID, 0, 1, 16, 1), // RFO_FLAT_X_NW
    FenceOffset::new(Corner::CORNER_INVALID, 1, 0, 1, 16), // RFO_FLAT_Y_NE
    FenceOffset::new(Corner::CORNER_W, 8, 8, 1, 1),        // RFO_FLAT_LEFT
    FenceOffset::new(Corner::CORNER_N, 8, 8, 1, 1),        // RFO_FLAT_UPPER
    FenceOffset::new(Corner::CORNER_INVALID, 0, 1, 16, 1), // RFO_SLOPE_SW_NW
    FenceOffset::new(Corner::CORNER_INVALID, 1, 0, 1, 16), // RFO_SLOPE_SE_NE
    FenceOffset::new(Corner::CORNER_INVALID, 0, 1, 16, 1), // RFO_SLOPE_NE_NW
    FenceOffset::new(Corner::CORNER_INVALID, 1, 0, 1, 16), // RFO_SLOPE_NW_NE
    FenceOffset::new(Corner::CORNER_INVALID, 0, 15, 16, 1), // RFO_FLAT_X_SE
    FenceOffset::new(Corner::CORNER_INVALID, 15, 0, 1, 16), // RFO_FLAT_Y_SW
    FenceOffset::new(Corner::CORNER_E, 8, 8, 1, 1),        // RFO_FLAT_RIGHT
    FenceOffset::new(Corner::CORNER_S, 8, 8, 1, 1),        // RFO_FLAT_LOWER
    FenceOffset::new(Corner::CORNER_INVALID, 0, 15, 16, 1), // RFO_SLOPE_SW_SE
    FenceOffset::new(Corner::CORNER_INVALID, 15, 0, 1, 16), // RFO_SLOPE_SE_SW
    FenceOffset::new(Corner::CORNER_INVALID, 0, 15, 16, 1), // RFO_SLOPE_NE_SE
    FenceOffset::new(Corner::CORNER_INVALID, 15, 0, 1, 16), // RFO_SLOPE_NW_SW
];

/// `DrawTrackFence`: draw a track fence. `psid` is the first fence sprite, `num_sprites` the number
/// of fence sprites and `rfo` the fence to draw.
fn draw_track_fence(ti: &TileInfo, psid: PalSpriteID, num_sprites: u32, rfo: RailFenceOffset) {
    let offset = &FENCE_OFFSETS[usize::from(rfo.to_underlying())];
    let mut at = ti.position();
    if offset.height_ref != Corner::CORNER_INVALID {
        at.z += get_slope_pixel_z_in_corner(remove_halftile_slope(ti.tileh), offset.height_ref);
    }
    let sprite = psid.sprite + u32::from(rfo.to_underlying()) % num_sprites;
    add_sortable_sprite_to_draw(sprite, psid.pal, at, &offset.bounds, false, None);
}

/// The fence at a border of a tile: `flat`, or if the tile slopes along `border`, `raised` where
/// the slope has `corner` and `lowered` where it has not.
fn fence_at_border(
    tileh: Slope,
    border: Slope,
    corner: Slope,
    [flat, raised, lowered]: [RailFenceOffset; 3],
) -> RailFenceOffset {
    if tileh & border == Slope::SLOPE_FLAT {
        flat
    } else if tileh & corner == Slope::SLOPE_FLAT {
        lowered
    } else {
        raised
    }
}

/// `DrawTrackFence_NW`: draw fence at NW border matching the tile slope.
fn draw_track_fence_nw(ti: &TileInfo, psid: PalSpriteID, num_sprites: u32) {
    const FENCES: [RailFenceOffset; 3] = [
        RailFenceOffset::RFO_FLAT_X_NW,
        RailFenceOffset::RFO_SLOPE_SW_NW,
        RailFenceOffset::RFO_SLOPE_NE_NW,
    ];
    let rfo = fence_at_border(ti.tileh, Slope::SLOPE_NW, Slope::SLOPE_W, FENCES);
    draw_track_fence(ti, psid, num_sprites, rfo);
}

/// `DrawTrackFence_SE`: draw fence at SE border matching the tile slope.
fn draw_track_fence_se(ti: &TileInfo, psid: PalSpriteID, num_sprites: u32) {
    const FENCES: [RailFenceOffset; 3] = [
        RailFenceOffset::RFO_FLAT_X_SE,
        RailFenceOffset::RFO_SLOPE_SW_SE,
        RailFenceOffset::RFO_SLOPE_NE_SE,
    ];
    let rfo = fence_at_border(ti.tileh, Slope::SLOPE_SE, Slope::SLOPE_S, FENCES);
    draw_track_fence(ti, psid, num_sprites, rfo);
}

/// `DrawTrackFence_NE`: draw fence at NE border matching the tile slope.
fn draw_track_fence_ne(ti: &TileInfo, psid: PalSpriteID, num_sprites: u32) {
    const FENCES: [RailFenceOffset; 3] = [
        RailFenceOffset::RFO_FLAT_Y_NE,
        RailFenceOffset::RFO_SLOPE_SE_NE,
        RailFenceOffset::RFO_SLOPE_NW_NE,
    ];
    let rfo = fence_at_border(ti.tileh, Slope::SLOPE_NE, Slope::SLOPE_E, FENCES);
    draw_track_fence(ti, psid, num_sprites, rfo);
}

/// `DrawTrackFence_SW`: draw fence at SW border matching the tile slope.
fn draw_track_fence_sw(ti: &TileInfo, psid: PalSpriteID, num_sprites: u32) {
    const FENCES: [RailFenceOffset; 3] = [
        RailFenceOffset::RFO_FLAT_Y_SW,
        RailFenceOffset::RFO_SLOPE_SE_SW,
        RailFenceOffset::RFO_SLOPE_NW_SW,
    ];
    let rfo = fence_at_border(ti.tileh, Slope::SLOPE_SW, Slope::SLOPE_S, FENCES);
    draw_track_fence(ti, psid, num_sprites, rfo);
}

/// `DrawTrackDetails`: draw track fences.
fn draw_track_details(world: &World<'_>, ti: &TileInfo, rti: RailTypeInfoRef, pal: PaletteID) {
    // Base sprite for track fences.
    // Note: Halftile slopes only have fences on the upper part.
    let context = if is_halftile_slope(ti.tileh) {
        TileContext::TCX_UPPER_HALFTILE
    } else {
        TileContext::TCX_NORMAL
    };
    let mut num_sprites = 0;
    let fences = RailTypeSpriteGroup::RTSG_FENCES;
    let mut sprite = get_custom_rail_sprite(rti, ti.tile, fences, context, Some(&mut num_sprites));
    if sprite == 0 {
        sprite = SPR_TRACK_FENCE_FLAT_X;
        num_sprites = 8;
    }
    let psid = PalSpriteID { sprite, pal };

    native_assert!(num_sprites > 0);

    let fence = |rfo| draw_track_fence(ti, psid, num_sprites, rfo);
    match world.get_rail_ground_type(ti.tile) {
        RailGroundType::FenceNW => draw_track_fence_nw(ti, psid, num_sprites),
        RailGroundType::FenceSE => draw_track_fence_se(ti, psid, num_sprites),
        RailGroundType::FenceSENW => {
            draw_track_fence_nw(ti, psid, num_sprites);
            draw_track_fence_se(ti, psid, num_sprites);
        }
        RailGroundType::FenceNE => draw_track_fence_ne(ti, psid, num_sprites),
        RailGroundType::FenceSW => draw_track_fence_sw(ti, psid, num_sprites),
        RailGroundType::FenceNESW => {
            draw_track_fence_ne(ti, psid, num_sprites);
            draw_track_fence_sw(ti, psid, num_sprites);
        }
        RailGroundType::FenceVert1 => fence(RailFenceOffset::RFO_FLAT_LEFT),
        RailGroundType::FenceVert2 => fence(RailFenceOffset::RFO_FLAT_RIGHT),
        RailGroundType::FenceHoriz1 => fence(RailFenceOffset::RFO_FLAT_UPPER),
        RailGroundType::FenceHoriz2 => fence(RailFenceOffset::RFO_FLAT_LOWER),
        RailGroundType::HalfTileWater => {
            let track_corner = if is_halftile_slope(ti.tileh) {
                // Steep slope or one-corner-raised slope with halftile foundation
                get_halftile_slope_corner(ti.tileh)
            } else {
                // Three-corner-raised slope
                three_corner_track_corner(ti.tileh)
            };
            match track_corner {
                Corner::CORNER_W => fence(RailFenceOffset::RFO_FLAT_LEFT),
                Corner::CORNER_S => fence(RailFenceOffset::RFO_FLAT_LOWER),
                Corner::CORNER_E => fence(RailFenceOffset::RFO_FLAT_RIGHT),
                Corner::CORNER_N => fence(RailFenceOffset::RFO_FLAT_UPPER),
                _ => not_reached(),
            }
        }
        _ => {}
    }
}

/// `OppositeCorner(GetHighestSlopeCorner(ComplementSlope(tileh)))`: the corner of the track on a
/// slope with three corners raised.
fn three_corner_track_corner(tileh: Slope) -> Corner {
    opposite_corner(get_highest_slope_corner(complement_slope(tileh), || {
        not_reached()
    }))
}

/// `INF`: big number compared to tilesprite size
const INF: i32 = 1000;

/// `_halftile_sub_sprite`: `SubSprite` for drawing the track halftile of
/// 'three-corners-raised'-sloped rail sprites.
static HALFTILE_SUB_SPRITE: [SubSprite; 4] = [
    // CORNER_W, clip 33 pixels from right
    SubSprite {
        left: -INF,
        top: -INF,
        right: 32 - 33,
        bottom: INF,
    },
    // CORNER_S, clip 7 pixels from top
    SubSprite {
        left: -INF,
        top: 7,
        right: INF,
        bottom: INF,
    },
    // CORNER_E, clip 33 pixels from left
    SubSprite {
        left: -31 + 33,
        top: -INF,
        right: INF,
        bottom: INF,
    },
    // CORNER_N, clip 23 pixels from bottom
    SubSprite {
        left: -INF,
        top: -INF,
        right: INF,
        bottom: 30 - 23,
    },
];

/// `&_halftile_sub_sprite[corner]`.
fn halftile_sub_sprite(corner: Corner) -> &'static SubSprite {
    &HALFTILE_SUB_SPRITE[usize::from(corner.to_underlying())]
}

/// `DrawTrackSprite`: draw a sprite of a track in a corner of the tile, higher where the slope `s`
/// of the tile is raised.
fn draw_track_sprite(sprite: SpriteID, pal: PaletteID, ti: &TileInfo, s: Slope) {
    let y = if ti.tileh & s == Slope::SLOPE_FLAT {
        0
    } else {
        -8
    };
    draw_ground_sprite(sprite, pal, None, Point { x: 0, y });
}

/// Draw the foundation of the lower part of a tile with these tracks, which is the whole tile
/// unless the foundation is non-continuous. Then the tracks lose the one of the upper part, and its
/// corner is returned, otherwise `CORNER_INVALID`.
fn draw_lower_foundation(world: &World<'_>, ti: &mut TileInfo, track: &mut TrackBits) -> Corner {
    let mut f = get_rail_foundation(ti.tileh, *track);
    let mut halftile_corner = Corner::CORNER_INVALID;

    if is_non_continuous_foundation(f) {
        let steep_both = f == Foundation::FOUNDATION_STEEP_BOTH;
        // Save halftile corner
        halftile_corner = if steep_both {
            get_highest_slope_corner(ti.tileh, || not_reached())
        } else {
            get_halftile_foundation_corner(f)
        };
        // Draw lower part first
        *track &= !corner_to_track_bits(halftile_corner);
        f = if steep_both {
            Foundation::FOUNDATION_STEEP_LOWER
        } else {
            Foundation::FOUNDATION_NONE
        };
    }

    draw_foundation(world, ti, f);
    halftile_corner
}

/// Draw the ground of a tile, or of its lower part, without a track that comes with a ground of
/// its own.
fn draw_clear_ground(rgt: RailGroundType, tileh: Slope) {
    if rgt == RailGroundType::HalfTileWater {
        if is_steep_slope(tileh) {
            // steep slope with track on upper part
            draw_shore_tile(tileh);
        } else {
            // single-corner-raised slope with track on upper part
            draw_tile_ground(SPR_FLAT_WATER_TILE, PAL_NONE);
        }
        return;
    }

    let image = match rgt {
        RailGroundType::Barren => SPR_FLAT_BARE_LAND,
        RailGroundType::SnowOrDesert => SPR_FLAT_SNOW_DESERT_TILE,
        _ => SPR_FLAT_GRASS_TILE,
    };
    draw_tile_ground(image + slope_to_sprite_offset(tileh), PAL_NONE);
}

/// A sprite of an overlay or underlay set.
fn piece(set: SpriteID, offset: RailTrackOffset) -> SpriteID {
    set + SpriteID::from(offset.to_underlying())
}

/// Draw reserved track bits from the overlay sprites.
fn draw_reserved_overlay(ti: &TileInfo, overlay: SpriteID, pbs: TrackBits) {
    let level = |rto| draw_tile_ground(piece(overlay, rto), PALETTE_CRASH);
    let corner = |rto, s| draw_track_sprite(piece(overlay, rto), PALETTE_CRASH, ti, s);
    if has_any(pbs, TrackBits::TRACK_BIT_X) {
        level(RailTrackOffset::RTO_X);
    }
    if has_any(pbs, TrackBits::TRACK_BIT_Y) {
        level(RailTrackOffset::RTO_Y);
    }
    if has_any(pbs, TrackBits::TRACK_BIT_UPPER) {
        corner(RailTrackOffset::RTO_N, Slope::SLOPE_N);
    }
    if has_any(pbs, TrackBits::TRACK_BIT_LOWER) {
        corner(RailTrackOffset::RTO_S, Slope::SLOPE_S);
    }
    if has_any(pbs, TrackBits::TRACK_BIT_RIGHT) {
        corner(RailTrackOffset::RTO_E, Slope::SLOPE_E);
    }
    if has_any(pbs, TrackBits::TRACK_BIT_LEFT) {
        corner(RailTrackOffset::RTO_W, Slope::SLOPE_W);
    }
}

/// Draw a junction tile: its ground sprite, then the track bits that are not reserved.
fn draw_junction_overlay(
    ground: SpriteID,
    overlay: SpriteID,
    mut track: TrackBits,
    pbs: TrackBits,
) {
    /// The ground sprites, as [`get_junction_ground_sprite_offset`] numbers them.
    const JUNCTIONS: [RailTrackOffset; 5] = [
        RailTrackOffset::RTO_JUNCTION_SW,
        RailTrackOffset::RTO_JUNCTION_NE,
        RailTrackOffset::RTO_JUNCTION_SE,
        RailTrackOffset::RTO_JUNCTION_NW,
        RailTrackOffset::RTO_JUNCTION_NSEW,
    ];
    let junction = JUNCTIONS[get_junction_ground_sprite_offset(track) as usize];
    draw_tile_ground(piece(ground, junction), PAL_NONE);

    // Mask out PBS bits as we shall draw them afterwards anyway.
    track &= !pbs;

    // Draw regular track bits
    for (bit, rto) in [
        (TrackBits::TRACK_BIT_X, RailTrackOffset::RTO_X),
        (TrackBits::TRACK_BIT_Y, RailTrackOffset::RTO_Y),
        (TrackBits::TRACK_BIT_UPPER, RailTrackOffset::RTO_N),
        (TrackBits::TRACK_BIT_LOWER, RailTrackOffset::RTO_S),
        (TrackBits::TRACK_BIT_RIGHT, RailTrackOffset::RTO_E),
        (TrackBits::TRACK_BIT_LEFT, RailTrackOffset::RTO_W),
    ] {
        if has_any(track, bit) {
            draw_tile_ground(piece(overlay, rto), PAL_NONE);
        }
    }
}

/// `DrawTrackBitsOverlay`.
fn draw_track_bits_overlay(
    world: &World<'_>,
    ti: &mut TileInfo,
    mut track: TrackBits,
    rti: RailTypeInfoRef,
) {
    let rgt = world.get_rail_ground_type(ti.tile);
    let halftile_corner = draw_lower_foundation(world, ti, &mut track);
    // draw_lower_foundation modifies ti

    // Draw ground
    if rgt == RailGroundType::HalfTileWater && track != TrackBits::TRACK_BIT_NONE {
        // three-corner-raised slope
        draw_shore_tile(ti.tileh);
    } else {
        draw_clear_ground(rgt, ti.tileh);
    }

    let tile = ti.tile;
    let custom = |rtsg, context| get_custom_rail_sprite(rti, tile, rtsg, context, None);

    let no_combine =
        ti.tileh == Slope::SLOPE_FLAT && rti.flags().test(RailTypeFlag::NoSpriteCombine);
    let overlay = custom(RailTypeSpriteGroup::RTSG_OVERLAY, TileContext::TCX_NORMAL);
    let ground_group = if no_combine {
        RailTypeSpriteGroup::RTSG_GROUND_COMPLETE
    } else {
        RailTypeSpriteGroup::RTSG_GROUND
    };
    let ground = custom(ground_group, TileContext::TCX_NORMAL);
    let show_reservation = settings_client().gui.show_track_reservation.get();
    let pbs = if show_reservation {
        world.get_rail_reservation_track_bits(tile)
    } else {
        TrackBits::TRACK_BIT_NONE
    };

    let sloped = match (ti.tileh, track) {
        (Slope::SLOPE_NW, TrackBits::TRACK_BIT_Y) => Some(RailTrackOffset::RTO_SLOPE_NW),
        (Slope::SLOPE_NE, TrackBits::TRACK_BIT_X) => Some(RailTrackOffset::RTO_SLOPE_NE),
        (Slope::SLOPE_SE, TrackBits::TRACK_BIT_Y) => Some(RailTrackOffset::RTO_SLOPE_SE),
        (Slope::SLOPE_SW, TrackBits::TRACK_BIT_X) => Some(RailTrackOffset::RTO_SLOPE_SW),
        _ => None,
    };
    if track == TrackBits::TRACK_BIT_NONE {
        // Half-tile foundation, no track here?
    } else if no_combine {
        // Use trackbits as direct index from ground sprite, subtract 1
        // because there is no sprite for no bits.
        draw_tile_ground(ground + u32::from(track.to_underlying()) - 1, PAL_NONE);

        // Draw reserved track bits
        draw_reserved_overlay(ti, overlay, pbs);
    } else if let Some(rto) = sloped {
        draw_tile_ground(piece(ground, rto), PAL_NONE);
        if pbs != TrackBits::TRACK_BIT_NONE {
            draw_tile_ground(piece(overlay, rto), PALETTE_CRASH);
        }
    } else {
        let level = |rto| draw_tile_ground(piece(ground, rto), PAL_NONE);
        let corner = |rto, s| draw_track_sprite(piece(ground, rto), PAL_NONE, ti, s);
        match track {
            // Draw single ground sprite when not overlapping. No track overlay
            // is necessary for these sprites.
            TrackBits::TRACK_BIT_X => level(RailTrackOffset::RTO_X),
            TrackBits::TRACK_BIT_Y => level(RailTrackOffset::RTO_Y),
            TrackBits::TRACK_BIT_UPPER => corner(RailTrackOffset::RTO_N, Slope::SLOPE_N),
            TrackBits::TRACK_BIT_LOWER => corner(RailTrackOffset::RTO_S, Slope::SLOPE_S),
            TrackBits::TRACK_BIT_RIGHT => corner(RailTrackOffset::RTO_E, Slope::SLOPE_E),
            TrackBits::TRACK_BIT_LEFT => corner(RailTrackOffset::RTO_W, Slope::SLOPE_W),
            TrackBits::TRACK_BIT_CROSS => level(RailTrackOffset::RTO_CROSSING_XY),
            TrackBits::TRACK_BIT_HORZ => {
                corner(RailTrackOffset::RTO_N, Slope::SLOPE_N);
                corner(RailTrackOffset::RTO_S, Slope::SLOPE_S);
            }
            TrackBits::TRACK_BIT_VERT => {
                corner(RailTrackOffset::RTO_E, Slope::SLOPE_E);
                corner(RailTrackOffset::RTO_W, Slope::SLOPE_W);
            }
            // We're drawing a junction tile
            _ => draw_junction_overlay(ground, overlay, track, pbs),
        }

        // Draw reserved track bits
        draw_reserved_overlay(ti, overlay, pbs);
    }

    if is_valid_corner(halftile_corner) {
        draw_foundation(world, ti, halftile_foundation(halftile_corner));
        let overlay = custom(
            RailTypeSpriteGroup::RTSG_OVERLAY,
            TileContext::TCX_UPPER_HALFTILE,
        );
        let ground = custom(
            RailTypeSpriteGroup::RTSG_GROUND,
            TileContext::TCX_UPPER_HALFTILE,
        );
        draw_upper_halftile_overlay(world, ti, rgt, halftile_corner, ground, overlay);
    }
}

/// Draw the ground and the track of the upper part of a tile from the sprites of a set.
fn draw_upper_halftile_overlay(
    world: &World<'_>,
    ti: &TileInfo,
    rgt: RailGroundType,
    halftile_corner: Corner,
    ground: SpriteID,
    overlay: SpriteID,
) {
    // Draw higher halftile-overlay: Use the sloped sprites with three corners raised. They probably best fit the lightning.
    let fake_slope = slope_with_three_corners_raised(opposite_corner(halftile_corner));

    let mut image = match rgt {
        RailGroundType::Barren => SPR_FLAT_BARE_LAND,
        RailGroundType::SnowOrDesert | RailGroundType::HalfTileSnow => SPR_FLAT_SNOW_DESERT_TILE,
        _ => SPR_FLAT_GRASS_TILE,
    };

    image += slope_to_sprite_offset(fake_slope);

    let sub = Some(halftile_sub_sprite(halftile_corner));
    draw_ground_sprite(image, PAL_NONE, sub, Point::default());

    let track = corner_to_track_bits(halftile_corner);

    let offset = match track {
        TrackBits::TRACK_BIT_UPPER => RailTrackOffset::RTO_N,
        TrackBits::TRACK_BIT_LOWER => RailTrackOffset::RTO_S,
        TrackBits::TRACK_BIT_RIGHT => RailTrackOffset::RTO_E,
        TrackBits::TRACK_BIT_LEFT => RailTrackOffset::RTO_W,
        _ => not_reached(),
    };

    draw_track_sprite(piece(ground, offset), PAL_NONE, ti, fake_slope);
    if settings_client().gui.show_track_reservation.get()
        && has_reserved_tracks(world, ti.tile, track)
    {
        draw_track_sprite(piece(overlay, offset), PALETTE_CRASH, ti, fake_slope);
    }
}

/// `GetJunctionGroundSpriteOffset`: returns which of the 5 junction-'Rail underlays' to use for the
/// given track bits: the offset in the five junction ground sprites.
/// See <https://newgrf-specs.tt-wiki.net/wiki/Action3/Railtypes> for the cases.
/// The track bits describe a junction, so at least two bits are set.
fn get_junction_ground_sprite_offset(track: TrackBits) -> u32 {
    // If none of the tracks end up in the NE corner, return the ground sprite
    // where the NE of the tile is not covered. Repeat for the other directions.
    // What remains are junctions where all directions are covered.
    if !has_any(track, TrackBits::TRACK_BIT_3WAY_NE) {
        0
    } else if !has_any(track, TrackBits::TRACK_BIT_3WAY_SW) {
        1
    } else if !has_any(track, TrackBits::TRACK_BIT_3WAY_NW) {
        2
    } else if !has_any(track, TrackBits::TRACK_BIT_3WAY_SE) {
        3
    } else {
        4
    }
}

/// `_game_mode != GM_MENU && _settings_client.gui.show_track_reservation`: whether reserved tracks
/// are drawn darker, for the rail types without an overlay.
fn is_reservation_shown() -> bool {
    game_mode() != GameMode::GM_MENU && settings_client().gui.show_track_reservation.get()
}

/// `DrawTrackBits`: draw ground sprite and track bits.
fn draw_track_bits(world: &World<'_>, ti: &mut TileInfo, mut track: TrackBits) {
    let rti = get_rail_type_info(world.get_rail_type(ti.tile));

    if rti.uses_overlay() {
        draw_track_bits_overlay(world, ti, track, rti);
        return;
    }

    let rgt = world.get_rail_ground_type(ti.tile);
    let halftile_corner = draw_lower_foundation(world, ti, &mut track);
    // draw_lower_foundation modifies ti

    if track == TrackBits::TRACK_BIT_NONE {
        // Clear ground (only track on halftile foundation)
        draw_clear_ground(rgt, ti.tileh);
    } else {
        draw_combined_track(ti, track, rgt, rti);
    }

    // PBS debugging, draw reserved tracks darker
    if is_reservation_shown() {
        // Get reservation, but mask track on halftile slope
        let pbs = world.get_rail_reservation_track_bits(ti.tile) & track;
        draw_reserved_track(ti, pbs, rti);
    }

    if is_valid_corner(halftile_corner) {
        draw_foundation(world, ti, halftile_foundation(halftile_corner));
        draw_upper_halftile(world, ti.tile, rgt, halftile_corner, rti);
    }
}

/// Draw the tracks of a tile, or of its lower part, from the sprites of track with ground.
fn draw_combined_track(ti: &TileInfo, track: TrackBits, rgt: RailGroundType, rti: RailTypeInfoRef) {
    let mut pal = PAL_NONE;
    let mut sub = None;
    let mut junction = false;

    // Select the sprite to use.
    let mut image = if ti.tileh == Slope::SLOPE_FLAT {
        // track on flat ground
        match track {
            // single track, select combined track + ground sprite
            TrackBits::TRACK_BIT_Y => rti.track_y(),
            TrackBits::TRACK_BIT_X => rti.track_y() + 1,
            TrackBits::TRACK_BIT_UPPER => rti.track_y() + 2,
            TrackBits::TRACK_BIT_LOWER => rti.track_y() + 3,
            TrackBits::TRACK_BIT_RIGHT => rti.track_y() + 4,
            TrackBits::TRACK_BIT_LEFT => rti.track_y() + 5,
            TrackBits::TRACK_BIT_CROSS => rti.track_y() + 6,

            // double diagonal track, select combined track + ground sprite
            TrackBits::TRACK_BIT_HORZ => rti.track_ns(),
            TrackBits::TRACK_BIT_VERT => rti.track_ns() + 1,

            // junction, select only ground sprite, handle track sprite later
            _ => {
                junction = true;
                rti.ground() + get_junction_ground_sprite_offset(track)
            }
        }
    } else {
        // track on non-flat ground
        track_sloped_sprite(ti.tileh) + rti.track_y()
    };

    match rgt {
        RailGroundType::Barren => pal = PALETTE_TO_BARE_LAND,
        RailGroundType::SnowOrDesert => image += rti.snow_offset(),
        RailGroundType::HalfTileWater => {
            // three-corner-raised slope
            draw_shore_tile(ti.tileh);
            sub = Some(halftile_sub_sprite(three_corner_track_corner(ti.tileh)));
        }
        _ => {}
    }

    if image != 0 {
        draw_ground_sprite(image, pal, sub, Point::default());
    }

    // Draw track pieces individually for junction tiles
    if junction {
        if has_any(track, TrackBits::TRACK_BIT_X) {
            draw_tile_ground(rti.single_x(), PAL_NONE);
        }
        if has_any(track, TrackBits::TRACK_BIT_Y) {
            draw_tile_ground(rti.single_y(), PAL_NONE);
        }
        if has_any(track, TrackBits::TRACK_BIT_UPPER) {
            draw_tile_ground(rti.single_n(), PAL_NONE);
        }
        if has_any(track, TrackBits::TRACK_BIT_LOWER) {
            draw_tile_ground(rti.single_s(), PAL_NONE);
        }
        if has_any(track, TrackBits::TRACK_BIT_LEFT) {
            draw_tile_ground(rti.single_w(), PAL_NONE);
        }
        if has_any(track, TrackBits::TRACK_BIT_RIGHT) {
            draw_tile_ground(rti.single_e(), PAL_NONE);
        }
    }
}

/// Draw reserved tracks darker, from the sprites of track without ground.
fn draw_reserved_track(ti: &TileInfo, pbs: TrackBits, rti: RailTypeInfoRef) {
    let straight = |level: SpriteID| {
        let image = if ti.tileh == Slope::SLOPE_FLAT || ti.tileh == Slope::SLOPE_ELEVATED {
            level
        } else {
            track_sloped_sprite(ti.tileh) + rti.single_sloped() - 20
        };
        draw_tile_ground(image, PALETTE_CRASH);
    };
    let corner = |sprite, s| {
        let raised = ti.tileh & s != Slope::SLOPE_FLAT;
        let y = if raised { -HEIGHT } else { 0 };
        draw_ground_sprite(sprite, PALETTE_CRASH, None, Point { x: 0, y });
    };
    if has_any(pbs, TrackBits::TRACK_BIT_X) {
        straight(rti.single_x());
    }
    if has_any(pbs, TrackBits::TRACK_BIT_Y) {
        straight(rti.single_y());
    }
    if has_any(pbs, TrackBits::TRACK_BIT_UPPER) {
        corner(rti.single_n(), Slope::SLOPE_N);
    }
    if has_any(pbs, TrackBits::TRACK_BIT_LOWER) {
        corner(rti.single_s(), Slope::SLOPE_S);
    }
    if has_any(pbs, TrackBits::TRACK_BIT_LEFT) {
        corner(rti.single_w(), Slope::SLOPE_W);
    }
    if has_any(pbs, TrackBits::TRACK_BIT_RIGHT) {
        corner(rti.single_e(), Slope::SLOPE_E);
    }
}

/// Draw the track of the upper part of a tile from the sprites of track with ground.
fn draw_upper_halftile(
    world: &World<'_>,
    tile: TileIndex,
    rgt: RailGroundType,
    halftile_corner: Corner,
    rti: RailTypeInfoRef,
) {
    // Draw higher halftile-overlay: Use the sloped sprites with three corners raised. They probably best fit the lightning.
    let fake_slope = slope_with_three_corners_raised(opposite_corner(halftile_corner));
    let mut image = track_sloped_sprite(fake_slope) + rti.track_y();
    let mut pal = PAL_NONE;
    match rgt {
        RailGroundType::Barren => pal = PALETTE_TO_BARE_LAND,
        // higher part has snow in this case too
        RailGroundType::SnowOrDesert | RailGroundType::HalfTileSnow => image += rti.snow_offset(),
        _ => {}
    }
    let sub = Some(halftile_sub_sprite(halftile_corner));
    draw_ground_sprite(image, pal, sub, Point::default());

    if is_reservation_shown()
        && has_reserved_tracks(world, tile, corner_to_track_bits(halftile_corner))
    {
        /// `_corner_to_track_sprite`.
        static CORNER_TO_TRACK_SPRITE: [u8; 4] = [3, 1, 2, 0];
        let track = CORNER_TO_TRACK_SPRITE[usize::from(halftile_corner.to_underlying())];
        let sprite = u32::from(track) + rti.single_n();
        draw_ground_sprite(sprite, PALETTE_CRASH, None, Point { x: 0, y: -HEIGHT });
    }
}

/// `DrawSignals`.
fn draw_signals(world: &World<'_>, tile: TileIndex, rails: TrackBits, rti: RailTypeInfoRef) {
    type O = SignalOffsets;
    let maybe_draw_signal = |signalbit, image, pos, track| {
        if world.is_signal_present(tile, signalbit) {
            let state = world.get_single_signal_state(tile, signalbit);
            draw_single_signal(world, tile, rti, track, state, image, pos);
        }
    };

    if has_any(rails, TrackBits::TRACK_BIT_Y) {
        maybe_draw_signal(3, O::SIGNAL_TO_SOUTHEAST, 10, Track::TRACK_Y);
        maybe_draw_signal(2, O::SIGNAL_TO_NORTHWEST, 11, Track::TRACK_Y);
    } else if has_any(rails, TrackBits::TRACK_BIT_X) {
        maybe_draw_signal(3, O::SIGNAL_TO_SOUTHWEST, 8, Track::TRACK_X);
        maybe_draw_signal(2, O::SIGNAL_TO_NORTHEAST, 9, Track::TRACK_X);
    } else {
        if has_any(rails, TrackBits::TRACK_BIT_LEFT) {
            maybe_draw_signal(2, O::SIGNAL_TO_NORTH, 0, Track::TRACK_LEFT);
            maybe_draw_signal(3, O::SIGNAL_TO_SOUTH, 1, Track::TRACK_LEFT);
        }
        if has_any(rails, TrackBits::TRACK_BIT_RIGHT) {
            maybe_draw_signal(0, O::SIGNAL_TO_NORTH, 2, Track::TRACK_RIGHT);
            maybe_draw_signal(1, O::SIGNAL_TO_SOUTH, 3, Track::TRACK_RIGHT);
        }
        if has_any(rails, TrackBits::TRACK_BIT_UPPER) {
            maybe_draw_signal(3, O::SIGNAL_TO_WEST, 4, Track::TRACK_UPPER);
            maybe_draw_signal(2, O::SIGNAL_TO_EAST, 5, Track::TRACK_UPPER);
        }
        if has_any(rails, TrackBits::TRACK_BIT_LOWER) {
            maybe_draw_signal(1, O::SIGNAL_TO_WEST, 6, Track::TRACK_LOWER);
            maybe_draw_signal(0, O::SIGNAL_TO_EAST, 7, Track::TRACK_LOWER);
        }
    }
}

/// `DrawTile_Track`. `ti` is a copy of `_cur_ti`.
#[inline(never)] // Callgrind names it.
pub(crate) fn draw_tile_track(world: &World<'_>, ti: &mut TileInfo) {
    let rail_type = world.get_rail_type(ti.tile);
    let rti = get_rail_type_info(rail_type);
    let mut blocked_pillars = BridgePillarFlags::EMPTY;
    let pal = get_company_palette(world.owner(ti.tile));

    if world.is_plain_rail(ti.tile) {
        let rails = world.get_track_bits(ti.tile);

        draw_track_bits(world, ti, rails);

        if is_displayed(DisplayOptions::DO_FULL_DETAIL) {
            draw_track_details(world, ti, rti, pal);
        }

        if has_rail_catenary_drawn(rail_type) {
            draw_rail_catenary(world, ti);
        }

        if world.has_signals(ti.tile) {
            draw_signals(world, ti.tile, rails, rti);
        }

        if world.is_bridge_above(ti.tile) {
            for (tracks, edge) in [
                (TrackBits::TRACK_BIT_3WAY_NE, BridgePillarFlag::EdgeNE),
                (TrackBits::TRACK_BIT_3WAY_SE, BridgePillarFlag::EdgeSE),
                (TrackBits::TRACK_BIT_3WAY_SW, BridgePillarFlag::EdgeSW),
                (TrackBits::TRACK_BIT_3WAY_NW, BridgePillarFlag::EdgeNW),
            ] {
                if has_any(rails, tracks) {
                    blocked_pillars = blocked_pillars.set(edge);
                }
            }
        }
    } else {
        draw_depot(world, ti, rail_type, rti, pal);
        // Depots can't have bridges above so no blocked pillars.
    }
    draw_bridge_middle(world, ti, blocked_pillars);
}

/// Draw depot.
fn draw_depot(
    world: &World<'_>,
    ti: &mut TileInfo,
    rail_type: RailType,
    rti: RailTypeInfoRef,
    pal: PaletteID,
) {
    let dir = world.get_rail_depot_direction(ti.tile);

    if ti.tileh != Slope::SLOPE_FLAT {
        draw_foundation(world, ti, Foundation::FOUNDATION_LEVELED);
    }

    let invisible = is_invisibility_set(TransparencyOption::TO_BUILDINGS);
    let table = if invisible {
        // Draw rail instead of depot
        &DEPOT_INVISIBLE_GFX_TABLE
    } else {
        &DEPOT_GFX_TABLE
    };
    let dts = &table[usize::from(dir.to_underlying())];

    let mut image;
    if rti.uses_overlay() {
        image = SPR_FLAT_GRASS_TILE;
    } else {
        image = dts.ground.sprite;
        if image != SPR_FLAT_GRASS_TILE {
            image += rti.get_railtype_sprite_offset();
        }
    }

    // Adjust ground tile for desert and snow.
    if world.is_snow_rail_ground(ti.tile) {
        if image == SPR_FLAT_GRASS_TILE {
            image = SPR_FLAT_SNOW_DESERT_TILE; // flat ground
        } else {
            image += rti.snow_offset(); // tile with tracks
        }
    }

    draw_tile_ground(image, ground_sprite_palette_transform(image, PAL_NONE, pal));

    // The axis of the depot's track, or none where the depot hides it.
    let axis = match dir {
        DiagDirection::DIAGDIR_NE if invisible => Some(Axis::AXIS_X),
        DiagDirection::DIAGDIR_SW => Some(Axis::AXIS_X),
        DiagDirection::DIAGDIR_NW if invisible => Some(Axis::AXIS_Y),
        DiagDirection::DIAGDIR_SE => Some(Axis::AXIS_Y),
        _ => None,
    };
    let custom = |rtsg| get_custom_rail_sprite(rti, ti.tile, rtsg, TileContext::TCX_NORMAL, None);
    if rti.uses_overlay() {
        let rto = axis.map(|axis| {
            if axis == Axis::AXIS_X {
                RailTrackOffset::RTO_X
            } else {
                RailTrackOffset::RTO_Y
            }
        });
        let ground = custom(RailTypeSpriteGroup::RTSG_GROUND);

        if let Some(rto) = rto {
            draw_tile_ground(piece(ground, rto), PAL_NONE);
        }

        if settings_client().gui.show_track_reservation.get()
            && world.has_depot_reservation(ti.tile)
        {
            let overlay = custom(RailTypeSpriteGroup::RTSG_OVERLAY);

            if let Some(rto) = rto {
                draw_tile_ground(piece(overlay, rto), PALETTE_CRASH);
            }
        }
    } else {
        // PBS debugging, draw reserved tracks darker
        if is_reservation_shown()
            && world.has_depot_reservation(ti.tile)
            && let Some(axis) = axis
        {
            let image = if axis == Axis::AXIS_X {
                rti.single_x()
            } else {
                rti.single_y()
            };
            draw_tile_ground(image, PALETTE_CRASH);
        }
    }
    let depot_sprite = custom(RailTypeSpriteGroup::RTSG_DEPOT);
    let relocation = depot_relocation(rti, depot_sprite);

    if has_rail_catenary_drawn(rail_type) {
        draw_rail_catenary(world, ti);
    }

    let to = TransparencyOption::TO_BUILDINGS;
    draw_rail_tile_seq(ti.position(), dts, to, relocation, 0, pal);
}

/// The distance from the sprites of a depot in the table to those of a rail type, whose custom
/// sprite is `depot_sprite` or 0.
fn depot_relocation(rti: RailTypeInfoRef, depot_sprite: SpriteID) -> i32 {
    let relocation = if depot_sprite == 0 {
        rti.get_railtype_sprite_offset()
    } else {
        depot_sprite.wrapping_sub(SPR_RAIL_DEPOT_SE_1)
    };
    relocation.cast_signed()
}

/// `DrawTrainDepotSprite`: draw a train depot in a window.
fn draw_train_depot_sprite(x: i32, y: i32, dir: DiagDirection, railtype: RailType) {
    let dts = &DEPOT_GFX_TABLE[usize::from(dir.to_underlying())];
    let rti = get_rail_type_info(railtype);
    let mut image = if rti.uses_overlay() {
        SPR_FLAT_GRASS_TILE
    } else {
        dts.ground.sprite
    };
    let custom = |rtsg| {
        let tile = TileIndex::INVALID_TILE;
        get_custom_rail_sprite(rti, tile, rtsg, TileContext::TCX_NORMAL, None)
    };

    if image != SPR_FLAT_GRASS_TILE {
        image += rti.get_railtype_sprite_offset();
    }
    let palette = get_company_palette(local_company(shared()));

    draw_sprite(image, PAL_NONE, x, y, None, gui_zoom());

    if rti.uses_overlay() {
        let ground = custom(RailTypeSpriteGroup::RTSG_GROUND);

        let rto = match dir {
            DiagDirection::DIAGDIR_SW => Some(RailTrackOffset::RTO_X),
            DiagDirection::DIAGDIR_SE => Some(RailTrackOffset::RTO_Y),
            _ => None,
        };
        if let Some(rto) = rto {
            draw_sprite(piece(ground, rto), PAL_NONE, x, y, None, gui_zoom());
        }
    }
    let depot_sprite = custom(RailTypeSpriteGroup::RTSG_DEPOT);
    let offset = depot_relocation(rti, depot_sprite);

    draw_rail_tile_seq_in_gui(x, y, dts, offset, 0, palette);
}

/// `DrawTrainDepotSprite`, for the C++ window.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_draw_train_depot_sprite(
    x: i32,
    y: i32,
    dir: DiagDirection,
    railtype: RailType,
) {
    draw_train_depot_sprite(x, y, dir, railtype);
}

#[cfg(test)]
mod tests;
