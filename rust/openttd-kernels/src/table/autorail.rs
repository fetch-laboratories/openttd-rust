/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Highlight/sprite information for autorail (`table/autorail.h`).

/* Rail selection types (directions):
 *  / \    / \    / \    / \   / \   / \
 * /  /\  /\  \  /===\  /   \ /|  \ /  |\
 * \/  /  \  \/  \   /  \===/ \|  / \  |/
 *  \ /    \ /    \ /    \ /   \ /   \ /
 *   0      1      2      3     4     5
 */

/// The entry of a slope that has no autorail sprites.
const INVALID: [i32; 6] = [0, 1, 2, 3, 4, 5];

/// `_AutorailTilehSprite`: table maps each of the six rail directions and tileh combinations to a
/// sprite. Negative entries mark invalid tiles, which are red; invalid slopes are required to make
/// sure that this array can be quickly accessed.
#[rustfmt::skip]
pub(crate) const AUTORAIL_TILEH_SPRITE: [[i32; 6]; 31] = [
//    0    1    2    3    4    5       type
    [ 0,   8,  16,  25,  34,  42], // tileh = 0
    [ 5,  13, -22, -31,  35,  42], // tileh = 1
    [ 5,  10,  16,  26, -38, -46], // tileh = 2
    [ 5,   9, -23,  26,  35, -46], // tileh = 3
    [ 2,  10, -19, -28,  34,  43], // tileh = 4
    [ 1,   9,  17,  26,  35,  43], // tileh = 5
    [ 1,  10, -20,  26, -38,  43], // tileh = 6
    [ 1,   9,  17,  26,  35,  43], // tileh = 7
    [ 2,  13,  17,  25, -40, -48], // tileh = 8
    [ 1,  13,  17, -32,  35, -48], // tileh = 9
    [ 1,   9,  17,  26,  35,  43], // tileh = 10
    [ 1,   9,  17,  26,  35,  43], // tileh = 11
    [ 2,   9,  17, -29, -40,  43], // tileh = 12
    [ 1,   9,  17,  26,  35,  43], // tileh = 13
    [ 1,   9,  17,  26,  35,  43], // tileh = 14
    INVALID, INVALID, INVALID, INVALID, // invalid (15-18)
    INVALID, INVALID, INVALID, INVALID, // invalid (19-22)
    [ 6,  11,  17,  27, -39, -47], // tileh = 23
    INVALID, INVALID, INVALID, // invalid (24-26)
    [ 7,  15, -24, -33,  36,  44], // tileh = 27
    INVALID, // invalid (28)
    [ 3,  14,  18,  26, -41, -49], // tileh = 29
    [ 4,  12, -21, -30,  37,  45], // tileh = 30
];
