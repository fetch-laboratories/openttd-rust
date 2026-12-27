/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! All the data for overhead wire and pylon drawing (`table/elrail_data.h`).
//!
//! [`crate::elrail::draw`] describes the terms.

use crate::direction_type::{DiagDirection, Direction, Directions};
use crate::sprite::{Coord3D, SpriteBounds};
use crate::tile_type::TILE_HEIGHT;
use crate::track_type::Track;
use crate::viewport_type::BB_Z_SEPARATOR;

type C = RailCatenarySprite;
type DD = DiagDirection;
type S = TileSource;
type T = Track;
type W = WireSpriteOffset;

/// `TileLocationGroup`: this defines whether the X and or Y coordinate of a tile is even.
///
/// `XEVEN_YEVEN` is 0, `XEVEN_YODD` 1, `XODD_YEVEN` 2 and `XODD_YODD` 3. No code
/// uses these names: a group is worked out from the coordinates.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TileLocationGroup(u8);
crate::enum_type::impl_underlying!(TileLocationGroup, u8);

/// `TLG_END`, as the size of a table.
const TLG_END: usize = 4;

/// `TileSource`: when determining the pylon configuration on the edge, two tiles are taken into
/// account: the tile being drawn itself (the home tile, the one in `ti.tile`), and the
/// neighbouring tile.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct TileSource(u8);

impl TileSource {
    /// The tile being drawn.
    pub(crate) const TS_HOME: Self = Self(0);
    /// The tile beyond the edge.
    pub(crate) const TS_NEIGHBOUR: Self = Self(1);
}

/// `NUM_TRACKS_AT_PCP`.
const NUM_TRACKS_AT_PCP: usize = 6;

/// `DIAGDIR_END`, as the size of a table.
const DIAGDIR_END: usize = DiagDirection::DIAGDIR_END.to_underlying() as usize;
/// `DIR_END`, as the size of a table.
const DIR_END: usize = Direction::DIR_END.to_underlying() as usize;
/// `TRACK_END`, as the size of a table.
const TRACK_END: usize = Track::TRACK_END.to_underlying() as usize;

const DIR_N: Direction = Direction::DIR_N;
const DIR_NE: Direction = Direction::DIR_NE;
const DIR_E: Direction = Direction::DIR_E;
const DIR_SE: Direction = Direction::DIR_SE;
const DIR_S: Direction = Direction::DIR_S;
const DIR_SW: Direction = Direction::DIR_SW;
const DIR_W: Direction = Direction::DIR_W;
const DIR_NW: Direction = Direction::DIR_NW;

/// The set that holds the listed directions.
const fn set(directions: &[Direction]) -> Directions {
    let mut set = Directions::EMPTY;
    let mut i = 0;
    while i < directions.len() {
        set = set.with(Directions::from_element(directions[i]));
        i += 1;
    }
    set
}

/// `_allowed_ppp_on_pcp`: which PPPs are possible at all on a given PCP.
pub(crate) static ALLOWED_PPP_ON_PCP: [Directions; DIAGDIR_END] = [
    set(&[DIR_N, DIR_E, DIR_SE, DIR_S, DIR_W, DIR_NW]),
    set(&[DIR_N, DIR_NE, DIR_E, DIR_S, DIR_SW, DIR_W]),
    set(&[DIR_N, DIR_E, DIR_SE, DIR_S, DIR_W, DIR_NW]),
    set(&[DIR_N, DIR_NE, DIR_E, DIR_S, DIR_SW, DIR_W]),
];

/// `_owned_ppp_on_pcp`: which of the PPPs are inside the tile. For the two PPPs on the tile border
/// the following system is used: if you rotate the PCP so that it is in the north, the eastern PPP
/// belongs to the tile.
pub(crate) static OWNED_PPP_ON_PCP: [Directions; DIAGDIR_END] = [
    set(&[DIR_SE, DIR_S, DIR_SW, DIR_W]),
    set(&[DIR_N, DIR_SW, DIR_W, DIR_NW]),
    set(&[DIR_N, DIR_NE, DIR_E, DIR_NW]),
    set(&[DIR_NE, DIR_E, DIR_SE, DIR_S]),
];

/// `_pcp_positions`: maps a track bit onto two PCP positions.
pub(crate) static PCP_POSITIONS: [[DiagDirection; 2]; TRACK_END] = [
    [DD::DIAGDIR_NE, DD::DIAGDIR_SW], // X
    [DD::DIAGDIR_SE, DD::DIAGDIR_NW], // Y
    [DD::DIAGDIR_NW, DD::DIAGDIR_NE], // UPPER
    [DD::DIAGDIR_SE, DD::DIAGDIR_SW], // LOWER
    [DD::DIAGDIR_SW, DD::DIAGDIR_NW], // LEFT
    [DD::DIAGDIR_NE, DD::DIAGDIR_SE], // RIGHT
];

/// `_preferred_ppp_of_track_at_pcp`: preferred points of each trackbit. Those are the ones
/// perpendicular to the track, plus the point in extension of the track (to mark end-of-track).
/// PCPs which are not on either end of the track are fully preferred.
///
/// See [`PCP_POSITIONS`].
pub(crate) static PREFERRED_PPP_OF_TRACK_AT_PCP: [[Directions; DIAGDIR_END]; TRACK_END] = [
    [
        // X
        set(&[DIR_NE, DIR_SE, DIR_NW]), // NE
        Directions::DIRECTIONS_ALL,     // SE
        set(&[DIR_SE, DIR_SW, DIR_NW]), // SW
        Directions::DIRECTIONS_ALL,     // NE
    ],
    [
        // Y
        Directions::DIRECTIONS_ALL,
        set(&[DIR_NE, DIR_SE, DIR_SW]),
        Directions::DIRECTIONS_ALL,
        set(&[DIR_SW, DIR_NW, DIR_NE]),
    ],
    [
        // UPPER
        set(&[DIR_E, DIR_N, DIR_S]),
        Directions::DIRECTIONS_ALL,
        Directions::DIRECTIONS_ALL,
        set(&[DIR_W, DIR_N, DIR_S]),
    ],
    [
        // LOWER
        Directions::DIRECTIONS_ALL,
        set(&[DIR_E, DIR_N, DIR_S]),
        set(&[DIR_W, DIR_N, DIR_S]),
        Directions::DIRECTIONS_ALL,
    ],
    [
        // LEFT
        Directions::DIRECTIONS_ALL,
        Directions::DIRECTIONS_ALL,
        set(&[DIR_S, DIR_E, DIR_W]),
        set(&[DIR_N, DIR_E, DIR_W]),
    ],
    [
        // RIGHT
        set(&[DIR_N, DIR_E, DIR_W]),
        set(&[DIR_S, DIR_E, DIR_W]),
        Directions::DIRECTIONS_ALL,
        Directions::DIRECTIONS_ALL,
    ],
];

/// `NUM_IGNORE_GROUPS`.
const NUM_IGNORE_GROUPS: usize = 3;

/// `_ignored_pcp`: in case we have a straight line, we place pylon only every two tiles, so there
/// are certain tiles which we ignore. A straight line is found if we have exactly two PPPs.
pub(crate) static IGNORED_PCP: [[[Directions; DIAGDIR_END]; TLG_END]; NUM_IGNORE_GROUPS] = [
    [
        // Ignore group 1, X and Y tracks
        [
            // X even, Y even
            Directions::DIRECTIONS_ALL,
            set(&[DIR_NE, DIR_SW]),
            set(&[DIR_NW, DIR_SE]),
            Directions::DIRECTIONS_ALL,
        ],
        [
            // X even, Y odd
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
            set(&[DIR_NW, DIR_SE]),
            set(&[DIR_NE, DIR_SW]),
        ],
        [
            // X odd,  Y even
            set(&[DIR_NW, DIR_SE]),
            set(&[DIR_NE, DIR_SW]),
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
        ],
        [
            // X odd,  Y odd
            set(&[DIR_NW, DIR_SE]),
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
            set(&[DIR_NE, DIR_SW]),
        ],
    ],
    [
        // Ignore group 2, LEFT and RIGHT tracks
        [
            set(&[DIR_E, DIR_W]),
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
            set(&[DIR_E, DIR_W]),
        ],
        [
            Directions::DIRECTIONS_ALL,
            set(&[DIR_E, DIR_W]),
            set(&[DIR_E, DIR_W]),
            Directions::DIRECTIONS_ALL,
        ],
        [
            Directions::DIRECTIONS_ALL,
            set(&[DIR_E, DIR_W]),
            set(&[DIR_E, DIR_W]),
            Directions::DIRECTIONS_ALL,
        ],
        [
            set(&[DIR_E, DIR_W]),
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
            set(&[DIR_E, DIR_W]),
        ],
    ],
    [
        // Ignore group 3, UPPER and LOWER tracks
        [
            set(&[DIR_N, DIR_S]),
            set(&[DIR_N, DIR_S]),
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
        ],
        [
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
            set(&[DIR_N, DIR_S]),
            set(&[DIR_N, DIR_S]),
        ],
        [
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
            set(&[DIR_N, DIR_S]),
            set(&[DIR_N, DIR_S]),
        ],
        [
            set(&[DIR_N, DIR_S]),
            set(&[DIR_N, DIR_S]),
            Directions::DIRECTIONS_ALL,
            Directions::DIRECTIONS_ALL,
        ],
    ],
];

/// `_disallowed_ppp_of_track_at_pcp`: which pylons can definitely NOT be built.
pub(crate) static DISALLOWED_PPP_OF_TRACK_AT_PCP: [[Directions; DIAGDIR_END]; TRACK_END] = [
    [
        set(&[DIR_SW, DIR_NE]),
        Directions::EMPTY,
        set(&[DIR_SW, DIR_NE]),
        Directions::EMPTY,
    ], // X
    [
        Directions::EMPTY,
        set(&[DIR_NW, DIR_SE]),
        Directions::EMPTY,
        set(&[DIR_NW, DIR_SE]),
    ], // Y
    [
        set(&[DIR_W, DIR_E]),
        Directions::EMPTY,
        Directions::EMPTY,
        set(&[DIR_W, DIR_E]),
    ], // UPPER
    [
        Directions::EMPTY,
        set(&[DIR_W, DIR_E]),
        set(&[DIR_W, DIR_E]),
        Directions::EMPTY,
    ], // LOWER
    [
        Directions::EMPTY,
        Directions::EMPTY,
        set(&[DIR_S, DIR_N]),
        set(&[DIR_N, DIR_S]),
    ], // LEFT
    [
        set(&[DIR_S, DIR_N]),
        set(&[DIR_S, DIR_N]),
        Directions::EMPTY,
        Directions::EMPTY,
    ], // RIGHT
];

/// `_tracks_at_pcp`: which track bits can meet at a tile edge.
pub(crate) static TRACKS_AT_PCP: [[Track; NUM_TRACKS_AT_PCP]; DIAGDIR_END] = [
    [
        T::TRACK_X,
        T::TRACK_X,
        T::TRACK_UPPER,
        T::TRACK_LOWER,
        T::TRACK_LEFT,
        T::TRACK_RIGHT,
    ],
    [
        T::TRACK_Y,
        T::TRACK_Y,
        T::TRACK_UPPER,
        T::TRACK_LOWER,
        T::TRACK_LEFT,
        T::TRACK_RIGHT,
    ],
    [
        T::TRACK_X,
        T::TRACK_X,
        T::TRACK_UPPER,
        T::TRACK_LOWER,
        T::TRACK_LEFT,
        T::TRACK_RIGHT,
    ],
    [
        T::TRACK_Y,
        T::TRACK_Y,
        T::TRACK_UPPER,
        T::TRACK_LOWER,
        T::TRACK_LEFT,
        T::TRACK_RIGHT,
    ],
];

/// `_track_source_tile`: takes each of the 6 track bits from the array above and assigns it to the
/// home tile or neighbour tile.
pub(crate) static TRACK_SOURCE_TILE: [[TileSource; NUM_TRACKS_AT_PCP]; DIAGDIR_END] = [
    [
        S::TS_HOME,
        S::TS_NEIGHBOUR,
        S::TS_HOME,
        S::TS_NEIGHBOUR,
        S::TS_NEIGHBOUR,
        S::TS_HOME,
    ],
    [
        S::TS_HOME,
        S::TS_NEIGHBOUR,
        S::TS_NEIGHBOUR,
        S::TS_HOME,
        S::TS_NEIGHBOUR,
        S::TS_HOME,
    ],
    [
        S::TS_HOME,
        S::TS_NEIGHBOUR,
        S::TS_NEIGHBOUR,
        S::TS_HOME,
        S::TS_HOME,
        S::TS_NEIGHBOUR,
    ],
    [
        S::TS_HOME,
        S::TS_NEIGHBOUR,
        S::TS_HOME,
        S::TS_NEIGHBOUR,
        S::TS_HOME,
        S::TS_NEIGHBOUR,
    ],
];

/// `_ppp_order`: several PPPs maybe exist, here they are sorted in order of preference.
pub(crate) static PPP_ORDER: [[[Direction; DIR_END]; TLG_END]; DIAGDIR_END] = [
    //  X  -  Y
    [
        // PCP 0
        [DIR_NE, DIR_NW, DIR_SE, DIR_SW, DIR_N, DIR_E, DIR_S, DIR_W], // evn - evn
        [DIR_NE, DIR_SE, DIR_SW, DIR_NW, DIR_S, DIR_W, DIR_N, DIR_E], // evn - odd
        [DIR_SW, DIR_NW, DIR_NE, DIR_SE, DIR_S, DIR_W, DIR_N, DIR_E], // odd - evn
        [DIR_SW, DIR_SE, DIR_NE, DIR_NW, DIR_N, DIR_E, DIR_S, DIR_W], // odd - odd
    ],
    [
        // PCP 1
        [DIR_NE, DIR_NW, DIR_SE, DIR_SW, DIR_S, DIR_E, DIR_N, DIR_W], // evn - evn
        [DIR_NE, DIR_SE, DIR_SW, DIR_NW, DIR_N, DIR_W, DIR_S, DIR_E], // evn - odd
        [DIR_SW, DIR_NW, DIR_NE, DIR_SE, DIR_N, DIR_W, DIR_S, DIR_E], // odd - evn
        [DIR_SW, DIR_SE, DIR_NE, DIR_NW, DIR_S, DIR_E, DIR_N, DIR_W], // odd - odd
    ],
    [
        // PCP 2
        [DIR_NE, DIR_NW, DIR_SE, DIR_SW, DIR_S, DIR_W, DIR_N, DIR_E], // evn - evn
        [DIR_NE, DIR_SE, DIR_SW, DIR_NW, DIR_N, DIR_E, DIR_S, DIR_W], // evn - odd
        [DIR_SW, DIR_NW, DIR_NE, DIR_SE, DIR_N, DIR_E, DIR_S, DIR_W], // odd - evn
        [DIR_SW, DIR_SE, DIR_NE, DIR_NW, DIR_S, DIR_W, DIR_N, DIR_E], // odd - odd
    ],
    [
        // PCP 3
        [DIR_NE, DIR_NW, DIR_SE, DIR_SW, DIR_N, DIR_W, DIR_S, DIR_E], // evn - evn
        [DIR_NE, DIR_SE, DIR_SW, DIR_NW, DIR_S, DIR_E, DIR_N, DIR_W], // evn - odd
        [DIR_SW, DIR_NW, DIR_NE, DIR_SE, DIR_S, DIR_E, DIR_N, DIR_W], // odd - evn
        [DIR_SW, DIR_SE, DIR_NE, DIR_NW, DIR_N, DIR_W, DIR_S, DIR_E], // odd - odd
    ],
];

/// `_x_pcp_offsets`: geometric placement of the PCP relative to the tile origin, along the X axis.
pub(crate) static X_PCP_OFFSETS: [i8; DIAGDIR_END] = [0, 8, 16, 8];

/// `_y_pcp_offsets`: as [`X_PCP_OFFSETS`], along the Y axis.
pub(crate) static Y_PCP_OFFSETS: [i8; DIAGDIR_END] = [8, 16, 8, 0];

/// `_x_ppp_offsets`: geometric placement of the PPP relative to the PCP, along the X axis.
pub(crate) static X_PPP_OFFSETS: [i8; DIR_END] = [-2, -4, -2, 0, 2, 4, 2, 0];

/// `_y_ppp_offsets`: as [`X_PPP_OFFSETS`], along the Y axis.
pub(crate) static Y_PPP_OFFSETS: [i8; DIR_END] = [-2, 0, 2, 4, 2, 0, -2, -4];

/// `PylonSpriteOffset`: offset for pylon sprites from the base pylon sprite.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PylonSpriteOffset(u8);
crate::enum_type::impl_underlying!(PylonSpriteOffset, u8; to_underlying);

impl PylonSpriteOffset {
    /// Track along Y, pylon to the north-east.
    pub(crate) const PSO_Y_NE: Self = Self(0);
    /// Track along Y, pylon to the south-west.
    pub(crate) const PSO_Y_SW: Self = Self(1);
    /// Track along X, pylon to the north-west.
    pub(crate) const PSO_X_NW: Self = Self(2);
    /// Track along X, pylon to the south-east.
    pub(crate) const PSO_X_SE: Self = Self(3);
    /// Track from east to west, pylon to the north.
    pub(crate) const PSO_EW_N: Self = Self(4);
    /// Track from east to west, pylon to the south.
    pub(crate) const PSO_EW_S: Self = Self(5);
    /// Track from north to south, pylon to the west.
    pub(crate) const PSO_NS_W: Self = Self(6);
    /// Track from north to south, pylon to the east.
    pub(crate) const PSO_NS_E: Self = Self(7);
}

/// `_pylon_sprites`: the type of pylon to draw at each PPP.
pub(crate) static PYLON_SPRITES: [PylonSpriteOffset; DIR_END] = [
    PylonSpriteOffset::PSO_EW_N,
    PylonSpriteOffset::PSO_Y_NE,
    PylonSpriteOffset::PSO_NS_E,
    PylonSpriteOffset::PSO_X_SE,
    PylonSpriteOffset::PSO_EW_S,
    PylonSpriteOffset::PSO_Y_SW,
    PylonSpriteOffset::PSO_NS_W,
    PylonSpriteOffset::PSO_X_NW,
];

/// `WireSpriteOffset`: offset for wire sprites from the base wire sprite.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WireSpriteOffset(u8);
crate::enum_type::impl_underlying!(WireSpriteOffset, u8; to_underlying);

impl WireSpriteOffset {
    /// Along the X axis, pylons on both ends.
    pub(crate) const WSO_X_SHORT: Self = Self(0);
    /// Along the Y axis, pylons on both ends.
    pub(crate) const WSO_Y_SHORT: Self = Self(1);
    /// From east to west, pylons on both ends.
    pub(crate) const WSO_EW_SHORT: Self = Self(2);
    /// From north to south, pylons on both ends.
    pub(crate) const WSO_NS_SHORT: Self = Self(3);
    /// Along the X axis, pitch down, pylons on both ends.
    pub(crate) const WSO_X_SHORT_DOWN: Self = Self(4);
    /// Along the Y axis, pitch up, pylons on both ends.
    pub(crate) const WSO_Y_SHORT_UP: Self = Self(5);
    /// Along the X axis, pitch up, pylons on both ends.
    pub(crate) const WSO_X_SHORT_UP: Self = Self(6);
    /// Along the Y axis, pitch down, pylons on both ends.
    pub(crate) const WSO_Y_SHORT_DOWN: Self = Self(7);
    /// Along the X axis, pylon on the south-west end.
    pub(crate) const WSO_X_SW: Self = Self(8);
    /// Along the Y axis, pylon on the south-east end.
    pub(crate) const WSO_Y_SE: Self = Self(9);
    /// From east to west, pylon on the east end.
    pub(crate) const WSO_EW_E: Self = Self(10);
    /// From north to south, pylon on the south end.
    pub(crate) const WSO_NS_S: Self = Self(11);
    /// Along the X axis, pitch down, pylon on the south-west end.
    pub(crate) const WSO_X_SW_DOWN: Self = Self(12);
    /// Along the Y axis, pitch up, pylon on the south-east end.
    pub(crate) const WSO_Y_SE_UP: Self = Self(13);
    /// Along the X axis, pitch up, pylon on the south-west end.
    pub(crate) const WSO_X_SW_UP: Self = Self(14);
    /// Along the Y axis, pitch down, pylon on the south-east end.
    pub(crate) const WSO_Y_SE_DOWN: Self = Self(15);
    /// Along the X axis, pylon on the north-east end.
    pub(crate) const WSO_X_NE: Self = Self(16);
    /// Along the Y axis, pylon on the north-west end.
    pub(crate) const WSO_Y_NW: Self = Self(17);
    /// From east to west, pylon on the west end.
    pub(crate) const WSO_EW_W: Self = Self(18);
    /// From north to south, pylon on the north end.
    pub(crate) const WSO_NS_N: Self = Self(19);
    /// Along the X axis, pitch down, pylon on the north-east end.
    pub(crate) const WSO_X_NE_DOWN: Self = Self(20);
    /// Along the Y axis, pitch up, pylon on the north-west end.
    pub(crate) const WSO_Y_NW_UP: Self = Self(21);
    /// Along the X axis, pitch up, pylon on the north-east end.
    pub(crate) const WSO_X_NE_UP: Self = Self(22);
    /// Along the Y axis, pitch down, pylon on the north-west end.
    pub(crate) const WSO_Y_NW_DOWN: Self = Self(23);
    /// Wire of a depot or tunnel that opens to the south-west.
    pub(crate) const WSO_ENTRANCE_SW: Self = Self(24);
    /// Wire of a depot or tunnel that opens to the north-west.
    pub(crate) const WSO_ENTRANCE_NW: Self = Self(25);
    /// Wire of a depot or tunnel that opens to the north-east.
    pub(crate) const WSO_ENTRANCE_NE: Self = Self(26);
    /// Wire of a depot or tunnel that opens to the south-east.
    pub(crate) const WSO_ENTRANCE_SE: Self = Self(27);
}

/// `SortableSpriteStruct`: a wire's sprite and its bounding box.
#[derive(Clone, Copy, Debug)]
pub(crate) struct SortableSpriteStruct {
    /// Offset from the base wire sprite.
    pub(crate) image_offset: WireSpriteOffset,
    /// The members of its `SpriteBounds` base.
    pub(crate) bounds: SpriteBounds,
}

/// A wire whose bounding box is at the sprite: the box starts at `x`, `y` and `z` and has the
/// extent `size`.
const fn wire(
    image_offset: WireSpriteOffset,
    (x, y): (i8, i8),
    size: (u8, u8, u8),
    z: i8,
) -> SortableSpriteStruct {
    SortableSpriteStruct {
        image_offset,
        bounds: SpriteBounds {
            origin: Coord3D { x, y, z },
            extent: Coord3D {
                x: size.0,
                y: size.1,
                z: size.2,
            },
            offset: Coord3D { x: 0, y: 0, z: 0 },
        },
    }
}

/// `ELRAIL_ELEVATION`: distance between wire and rail.
const ELRAIL_ELEVATION: i8 = 10;
/// `ELRAIL_ELEVRAISE`: wires that a draw one level higher than the north corner.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores ELRAIL_ELEVRAISE to the int8_t of a SpriteBounds' origin"
)]
const ELRAIL_ELEVRAISE: i8 = ELRAIL_ELEVATION + TILE_HEIGHT.cast_signed() as i8 + 1;
/// `ELRAIL_ELEVLOWER`: wires that a draw one level lower than the north corner.
const ELRAIL_ELEVLOWER: i8 = ELRAIL_ELEVATION - 1;

/// `_rail_catenary_sprite_data`: the wires, by [`RailCatenarySprite`].
pub(crate) static RAIL_CATENARY_SPRITE_DATA: [SortableSpriteStruct; 30] = [
    // X direction
    // Flat tiles:
    // Wires
    // 0: Wire in X direction, pylon on the SW end only
    wire(W::WSO_X_SW, (0, 7), (15, 1, 1), ELRAIL_ELEVATION),
    // 1: Wire in X direction, pylon on the NE end
    wire(W::WSO_X_NE, (0, 7), (15, 1, 1), ELRAIL_ELEVATION),
    // 2: Wire in X direction, pylon on both ends
    wire(W::WSO_X_SHORT, (0, 7), (15, 1, 1), ELRAIL_ELEVATION),
    // "up" tiles
    // Wires
    // 3: Wire in X pitch up, pylon on the SW end only
    wire(W::WSO_X_SW_UP, (0, 7), (15, 8, 1), ELRAIL_ELEVRAISE),
    // 4: Wire in X pitch up, pylon on the NE end
    wire(W::WSO_X_NE_UP, (0, 7), (15, 8, 1), ELRAIL_ELEVRAISE),
    // 5: Wire in X pitch up, pylon on both ends
    wire(W::WSO_X_SHORT_UP, (0, 7), (15, 8, 1), ELRAIL_ELEVRAISE),
    // "down" tiles
    // Wires
    // 6: Wire in X pitch down, pylon on the SW end
    wire(W::WSO_X_SW_DOWN, (0, 7), (15, 8, 1), ELRAIL_ELEVLOWER),
    // 7: Wire in X pitch down, pylon on the NE end
    wire(W::WSO_X_NE_DOWN, (0, 7), (15, 8, 1), ELRAIL_ELEVLOWER),
    // 8: Wire in X pitch down, pylon on both ends
    wire(W::WSO_X_SHORT_DOWN, (0, 7), (15, 8, 1), ELRAIL_ELEVLOWER),
    // Y direction
    // Flat tiles:
    // Wires
    // 9: Wire in Y direction, pylon on the SE end only
    wire(W::WSO_Y_SE, (7, 0), (1, 15, 1), ELRAIL_ELEVATION),
    // 10: Wire in Y direction, pylon on the NW end
    wire(W::WSO_Y_NW, (7, 0), (1, 15, 1), ELRAIL_ELEVATION),
    // 11: Wire in Y direction, pylon on both ends
    wire(W::WSO_Y_SHORT, (7, 0), (1, 15, 1), ELRAIL_ELEVATION),
    // "up" tiles
    // Wires
    // 12: Wire in Y pitch up, pylon on the SE end only
    wire(W::WSO_Y_SE_UP, (7, 0), (8, 15, 1), ELRAIL_ELEVRAISE),
    // 13: Wire in Y pitch up, pylon on the NW end
    wire(W::WSO_Y_NW_UP, (7, 0), (8, 15, 1), ELRAIL_ELEVRAISE),
    // 14: Wire in Y pitch up, pylon on both ends
    wire(W::WSO_Y_SHORT_UP, (7, 0), (8, 15, 1), ELRAIL_ELEVRAISE),
    // "down" tiles
    // Wires
    // 15: Wire in Y pitch down, pylon on the SE end
    wire(W::WSO_Y_SE_DOWN, (7, 0), (8, 15, 1), ELRAIL_ELEVLOWER),
    // 16: Wire in Y pitch down, pylon on the NW end
    wire(W::WSO_Y_NW_DOWN, (7, 0), (8, 15, 1), ELRAIL_ELEVLOWER),
    // 17: Wire in Y pitch down, pylon on both ends
    wire(W::WSO_Y_SHORT_DOWN, (7, 0), (8, 15, 1), ELRAIL_ELEVLOWER),
    // NS Direction
    // 18: LEFT  trackbit wire, pylon on both ends
    wire(W::WSO_NS_SHORT, (8, 0), (8, 8, 1), ELRAIL_ELEVATION),
    // 19: RIGHT trackbit wire, pylon on both ends
    wire(W::WSO_NS_SHORT, (0, 8), (8, 8, 1), ELRAIL_ELEVATION),
    // 20: LEFT  trackbit wire, pylon on N end
    wire(W::WSO_NS_N, (8, 0), (8, 8, 1), ELRAIL_ELEVATION),
    // 21: RIGHT trackbit wire, pylon on N end
    wire(W::WSO_NS_N, (0, 8), (8, 8, 1), ELRAIL_ELEVATION),
    // 22: LEFT  trackbit wire, pylon on S end
    wire(W::WSO_NS_S, (8, 0), (8, 8, 1), ELRAIL_ELEVATION),
    // 23: RIGHT trackbit wire, pylon on S end
    wire(W::WSO_NS_S, (0, 8), (8, 8, 1), ELRAIL_ELEVATION),
    // EW Direction
    // 24: UPPER trackbit wire, pylon on both ends
    wire(W::WSO_EW_SHORT, (7, 0), (1, 1, 1), ELRAIL_ELEVATION),
    // 25: LOWER trackbit wire, pylon on both ends
    wire(W::WSO_EW_SHORT, (15, 8), (3, 3, 1), ELRAIL_ELEVATION),
    // 28: UPPER trackbit wire, pylon on both ends
    wire(W::WSO_EW_W, (7, 0), (1, 1, 1), ELRAIL_ELEVATION),
    // 29: LOWER trackbit wire, pylon on both ends
    wire(W::WSO_EW_W, (15, 8), (3, 3, 1), ELRAIL_ELEVATION),
    // 32: UPPER trackbit wire, pylon on both ends
    wire(W::WSO_EW_E, (7, 0), (1, 1, 1), ELRAIL_ELEVATION),
    // 33: LOWER trackbit wire, pylon on both ends
    wire(W::WSO_EW_E, (15, 8), (3, 3, 1), ELRAIL_ELEVATION),
];

/// `_rail_catenary_sprite_data_depot`: the wire of a depot, by the direction of its exit.
pub(crate) static RAIL_CATENARY_SPRITE_DATA_DEPOT: [SortableSpriteStruct; DIAGDIR_END] = [
    // Wire for NE depot exit
    wire(W::WSO_ENTRANCE_NE, (0, 7), (15, 1, 1), ELRAIL_ELEVATION),
    // Wire for SE depot exit
    wire(W::WSO_ENTRANCE_SE, (7, 0), (1, 15, 1), ELRAIL_ELEVATION),
    // Wire for SW depot exit
    wire(W::WSO_ENTRANCE_SW, (0, 7), (15, 1, 1), ELRAIL_ELEVATION),
    // Wire for NW depot exit
    wire(W::WSO_ENTRANCE_NW, (7, 0), (1, 15, 1), ELRAIL_ELEVATION),
];

/// `ELRAIL_TUNNEL_OFFSET`: in tunnelheads, the bounding box for wires covers nearly the full tile,
/// and is lowered a bit. This is the difference between visual position and bounding box.
const ELRAIL_TUNNEL_OFFSET: i8 = ELRAIL_ELEVATION - BB_Z_SEPARATOR;

/// A wire in a tunnel head, whose box has the extent `x` by `y` and whose sprite is `offset` from
/// the box.
const fn tunnel_wire(
    image_offset: WireSpriteOffset,
    (x, y): (u8, u8),
    offset: (i8, i8),
) -> SortableSpriteStruct {
    SortableSpriteStruct {
        image_offset,
        bounds: SpriteBounds {
            origin: Coord3D {
                x: 0,
                y: 0,
                z: BB_Z_SEPARATOR,
            },
            extent: Coord3D { x, y, z: 1 },
            offset: Coord3D {
                x: offset.0,
                y: offset.1,
                z: ELRAIL_TUNNEL_OFFSET,
            },
        },
    }
}

/// `_rail_catenary_sprite_data_tunnel`: the wire of a tunnel head, by the direction into the
/// tunnel.
pub(crate) static RAIL_CATENARY_SPRITE_DATA_TUNNEL: [SortableSpriteStruct; DIAGDIR_END] = [
    // Wire for NE tunnel (SW facing exit)
    tunnel_wire(W::WSO_ENTRANCE_SW, (16, 15), (0, 7)),
    // Wire for SE tunnel (NW facing exit)
    tunnel_wire(W::WSO_ENTRANCE_NW, (15, 16), (7, 0)),
    // Wire for SW tunnel (NE facing exit)
    tunnel_wire(W::WSO_ENTRANCE_NE, (16, 15), (0, 7)),
    // Wire for NW tunnel (SE facing exit)
    tunnel_wire(W::WSO_ENTRANCE_SE, (15, 16), (7, 0)),
];

/// `RailCatenarySprite`: refers to a certain element of the catenary.
/// Identifiers for wires:
/// 1. Direction of the wire
/// 2. Slope of the tile for diagonals, placement inside the track for horiz/vertical pieces
/// 3. Place where a pylon should be
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct RailCatenarySprite(u8);
crate::enum_type::impl_underlying!(RailCatenarySprite, u8; to_underlying);

impl RailCatenarySprite {
    /// Along the X axis, pylon on the south-west end.
    pub(crate) const WIRE_X_FLAT_SW: Self = Self(0);
    /// Along the X axis, pylon on the north-east end.
    pub(crate) const WIRE_X_FLAT_NE: Self = Self(1);
    /// Along the X axis, pylons on both ends.
    pub(crate) const WIRE_X_FLAT_BOTH: Self = Self(2);
    /// Along the X axis, pitch up, pylon on the south-west end.
    pub(crate) const WIRE_X_UP_SW: Self = Self(3);
    /// Along the X axis, pitch up, pylon on the north-east end.
    pub(crate) const WIRE_X_UP_NE: Self = Self(4);
    /// Along the X axis, pitch up, pylons on both ends.
    pub(crate) const WIRE_X_UP_BOTH: Self = Self(5);
    /// Along the X axis, pitch down, pylon on the south-west end.
    pub(crate) const WIRE_X_DOWN_SW: Self = Self(6);
    /// Along the X axis, pitch down, pylon on the north-east end.
    pub(crate) const WIRE_X_DOWN_NE: Self = Self(7);
    /// Along the X axis, pitch down, pylons on both ends.
    pub(crate) const WIRE_X_DOWN_BOTH: Self = Self(8);
    /// Along the Y axis, pylon on the south-east end.
    pub(crate) const WIRE_Y_FLAT_SE: Self = Self(9);
    /// Along the Y axis, pylon on the north-west end.
    pub(crate) const WIRE_Y_FLAT_NW: Self = Self(10);
    /// Along the Y axis, pylons on both ends.
    pub(crate) const WIRE_Y_FLAT_BOTH: Self = Self(11);
    /// Along the Y axis, pitch up, pylon on the south-east end.
    pub(crate) const WIRE_Y_UP_SE: Self = Self(12);
    /// Along the Y axis, pitch up, pylon on the north-west end.
    pub(crate) const WIRE_Y_UP_NW: Self = Self(13);
    /// Along the Y axis, pitch up, pylons on both ends.
    pub(crate) const WIRE_Y_UP_BOTH: Self = Self(14);
    /// Along the Y axis, pitch down, pylon on the south-east end.
    pub(crate) const WIRE_Y_DOWN_SE: Self = Self(15);
    /// Along the Y axis, pitch down, pylon on the north-west end.
    pub(crate) const WIRE_Y_DOWN_NW: Self = Self(16);
    /// Along the Y axis, pitch down, pylons on both ends.
    pub(crate) const WIRE_Y_DOWN_BOTH: Self = Self(17);
    /// Left track, pylons on both ends.
    pub(crate) const WIRE_NS_W_BOTH: Self = Self(18);
    /// Right track, pylons on both ends.
    pub(crate) const WIRE_NS_E_BOTH: Self = Self(19);
    /// Left track, pylon on the north end.
    pub(crate) const WIRE_NS_W_N: Self = Self(20);
    /// Right track, pylon on the north end.
    pub(crate) const WIRE_NS_E_N: Self = Self(21);
    /// Left track, pylon on the south end.
    pub(crate) const WIRE_NS_W_S: Self = Self(22);
    /// Right track, pylon on the south end.
    pub(crate) const WIRE_NS_E_S: Self = Self(23);
    /// Upper track, pylons on both ends.
    pub(crate) const WIRE_EW_N_BOTH: Self = Self(24);
    /// Lower track, pylons on both ends.
    pub(crate) const WIRE_EW_S_BOTH: Self = Self(25);
    /// Upper track, pylon on the west end.
    pub(crate) const WIRE_EW_N_W: Self = Self(26);
    /// Lower track, pylon on the west end.
    pub(crate) const WIRE_EW_S_W: Self = Self(27);
    /// Upper track, pylon on the east end.
    pub(crate) const WIRE_EW_N_E: Self = Self(28);
    /// Lower track, pylon on the east end.
    pub(crate) const WIRE_EW_S_E: Self = Self(29);
    /// No wire.
    pub(crate) const INVALID_CATENARY: Self = Self(0xFF);
}

/// `_rail_wires`: selects a wire (with white and grey ends) depending on whether:
/// - none (should never happen)
/// - the first
/// - the second
/// - both
///
/// PCP exists. The first index is the slope: a third of a slope that is inclined, else 0.
pub(crate) static RAIL_WIRES: [[[RailCatenarySprite; 4]; TRACK_END]; 5] = [
    [
        // Tileh == 0
        [
            C::INVALID_CATENARY,
            C::WIRE_X_FLAT_NE,
            C::WIRE_X_FLAT_SW,
            C::WIRE_X_FLAT_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::WIRE_Y_FLAT_SE,
            C::WIRE_Y_FLAT_NW,
            C::WIRE_Y_FLAT_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::WIRE_EW_N_W,
            C::WIRE_EW_N_E,
            C::WIRE_EW_N_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::WIRE_EW_S_E,
            C::WIRE_EW_S_W,
            C::WIRE_EW_S_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::WIRE_NS_W_S,
            C::WIRE_NS_W_N,
            C::WIRE_NS_W_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::WIRE_NS_E_N,
            C::WIRE_NS_E_S,
            C::WIRE_NS_E_BOTH,
        ],
    ],
    [
        // Tileh == 3
        [
            C::INVALID_CATENARY,
            C::WIRE_X_UP_NE,
            C::WIRE_X_UP_SW,
            C::WIRE_X_UP_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
    ],
    [
        // Tileh == 6
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::WIRE_Y_UP_SE,
            C::WIRE_Y_UP_NW,
            C::WIRE_Y_UP_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
    ],
    [
        // Tileh == 9
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::WIRE_Y_DOWN_SE,
            C::WIRE_Y_DOWN_NW,
            C::WIRE_Y_DOWN_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
    ],
    [
        // Tileh == 12
        [
            C::INVALID_CATENARY,
            C::WIRE_X_DOWN_NE,
            C::WIRE_X_DOWN_SW,
            C::WIRE_X_DOWN_BOTH,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
        [
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
            C::INVALID_CATENARY,
        ],
    ],
];
