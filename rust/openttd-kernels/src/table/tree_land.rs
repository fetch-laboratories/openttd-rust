/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/tree_land.h`: sprites to use and how to display them for tree tiles.

use crate::gfx_type::{PalSpriteID, PaletteID, SpriteID};
use crate::sprites::{
    PAL_NONE, PALETTE_TO_BROWN, PALETTE_TO_CREAM, PALETTE_TO_GREEN, PALETTE_TO_GREY,
    PALETTE_TO_MAUVE, PALETTE_TO_ORANGE, PALETTE_TO_PALE_GREEN, PALETTE_TO_PINK, PALETTE_TO_PURPLE,
    PALETTE_TO_RED, PALETTE_TO_WHITE, PALETTE_TO_YELLOW,
};

/// `_tree_base_by_landscape`: the first tree type of each landscape.
pub(crate) const TREE_BASE_BY_LANDSCAPE: [u8; 4] = [0, 12, 20, 32];
/// `_tree_count_by_landscape`: the number of tree types of each landscape.
pub(crate) const TREE_COUNT_BY_LANDSCAPE: [u8; 4] = [12, 8, 12, 9];

/// `TreePos`: the place of a tree in its tile.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TreePos {
    /// X coordinate.
    pub(crate) x: u8,
    /// Y coordinate.
    pub(crate) y: u8,
}

/// The place `{ x, y }`.
const fn at(x: u8, y: u8) -> TreePos {
    TreePos { x, y }
}

/// `_tree_layout_xy`.
pub(crate) static TREE_LAYOUT_XY: [[TreePos; 4]; 4] = [
    [at(9, 3), at(1, 8), at(0, 0), at(8, 9)],
    [at(4, 4), at(9, 1), at(6, 9), at(0, 9)],
    [at(9, 1), at(0, 9), at(6, 6), at(3, 0)],
    [at(3, 9), at(8, 2), at(9, 9), at(1, 5)],
];

/// The four trees of a layout without a palette.
const fn plain(sprites: [SpriteID; 4]) -> [PalSpriteID; 4] {
    let [a, b, c, d] = sprites;
    recoloured([(a, PAL_NONE), (b, PAL_NONE), (c, PAL_NONE), (d, PAL_NONE)])
}

/// The four trees of a layout, each with its palette.
const fn recoloured(trees: [(SpriteID, PaletteID); 4]) -> [PalSpriteID; 4] {
    let [a, b, c, d] = trees;
    [tree(a), tree(b), tree(c), tree(d)]
}

/// One tree.
const fn tree((sprite, pal): (SpriteID, PaletteID)) -> PalSpriteID {
    PalSpriteID { sprite, pal }
}

/// `_tree_layout_sprite`: the trees of each tree type, four layouts for each, and from 164 on
/// those of the sub-arctic types under snow.
pub(crate) static TREE_LAYOUT_SPRITE: [[PalSpriteID; 4]; 164 + (79 - 48 + 1)] = [
    plain([0x652, 0x659, 0x660, 0x667]), // 0
    plain([0x652, 0x667, 0x66e, 0x675]), // 1
    plain([0x652, 0x66e, 0x659, 0x675]), // 2
    plain([0x652, 0x652, 0x660, 0x66e]), // 3
    plain([0x660, 0x667, 0x659, 0x652]), // 4
    plain([0x660, 0x675, 0x660, 0x660]), // 5
    plain([0x660, 0x652, 0x652, 0x66e]), // 6
    plain([0x660, 0x675, 0x667, 0x659]), // 7
    plain([0x675, 0x660, 0x675, 0x675]), // 8
    plain([0x675, 0x659, 0x652, 0x652]), // 9
    plain([0x675, 0x66e, 0x652, 0x652]), // 10
    plain([0x675, 0x667, 0x659, 0x667]), // 11
    plain([0x628, 0x652, 0x660, 0x62f]), // 12
    plain([0x628, 0x636, 0x675, 0x644]), // 13
    plain([0x628, 0x652, 0x63d, 0x66e]), // 14
    plain([0x628, 0x667, 0x644, 0x652]), // 15
    plain([0x644, 0x659, 0x660, 0x628]), // 16
    plain([0x644, 0x64b, 0x659, 0x636]), // 17
    plain([0x644, 0x675, 0x652, 0x63d]), // 18
    plain([0x644, 0x63d, 0x66e, 0x652]), // 19
    plain([0x636, 0x636, 0x628, 0x636]), // 20
    plain([0x636, 0x63d, 0x636, 0x636]), // 21
    plain([0x636, 0x64b, 0x636, 0x636]), // 22
    plain([0x636, 0x636, 0x636, 0x636]), // 23
    plain([0x64b, 0x628, 0x62f, 0x636]), // 24
    plain([0x64b, 0x63d, 0x644, 0x636]), // 25
    plain([0x64b, 0x636, 0x63d, 0x628]), // 26
    plain([0x64b, 0x64b, 0x636, 0x63d]), // 27
    plain([0x62f, 0x644, 0x644, 0x636]), // 28
    plain([0x62f, 0x62f, 0x636, 0x628]), // 29
    plain([0x62f, 0x64b, 0x636, 0x636]), // 30
    plain([0x62f, 0x636, 0x62f, 0x636]), // 31
    plain([0x67c, 0x675, 0x683, 0x67c]), // 32
    plain([0x67c, 0x69f, 0x67c, 0x659]), // 33
    plain([0x67c, 0x67c, 0x67c, 0x6a6]), // 34
    plain([0x67c, 0x691, 0x66e, 0x68a]), // 35
    plain([0x68a, 0x68a, 0x698, 0x68a]), // 36
    plain([0x68a, 0x698, 0x683, 0x68a]), // 37
    plain([0x68a, 0x67c, 0x691, 0x68a]), // 38
    plain([0x68a, 0x683, 0x6a6, 0x69f]), // 39
    plain([0x698, 0x68a, 0x698, 0x652]), // 40
    plain([0x698, 0x698, 0x660, 0x667]), // 41
    plain([0x698, 0x67c, 0x6a6, 0x698]), // 42
    plain([0x698, 0x698, 0x698, 0x691]), // 43
    plain([0x6a6, 0x6a6, 0x67c, 0x660]), // 44
    plain([0x6a6, 0x69f, 0x6a6, 0x652]), // 45
    plain([0x6a6, 0x67c, 0x6a6, 0x691]), // 46
    plain([0x6a6, 0x691, 0x69f, 0x6a6]), // 47
    plain([0x6ad, 0x6ad, 0x6ad, 0x6ad]), // 48
    plain([0x6ad, 0x6ad, 0x6c2, 0x6d0]), // 49
    plain([0x6ad, 0x6d7, 0x6ad, 0x6ad]), // 50
    plain([0x6ad, 0x6d0, 0x6c9, 0x6ad]), // 51
    plain([0x6d0, 0x6d0, 0x6d0, 0x6ad]), // 52
    plain([0x6d0, 0x6ad, 0x6d7, 0x6c9]), // 53
    plain([0x6d0, 0x6d7, 0x6d0, 0x6c2]), // 54
    plain([0x6d0, 0x6d0, 0x6d0, 0x6ad]), // 55
    plain([0x6d7, 0x6d7, 0x6d7, 0x6d7]), // 56
    plain([0x6d7, 0x6d7, 0x6ad, 0x6ad]), // 57
    plain([0x6d7, 0x6d0, 0x6d7, 0x6ad]), // 58
    plain([0x6d7, 0x6d7, 0x6d0, 0x6ad]), // 59
    plain([0x6c2, 0x6d0, 0x6c9, 0x6c2]), // 60
    plain([0x6c2, 0x6c9, 0x6c2, 0x6ad]), // 61
    plain([0x6c2, 0x6c2, 0x6c2, 0x6ad]), // 62
    plain([0x6c2, 0x6c2, 0x6c2, 0x6c9]), // 63
    plain([0x6c9, 0x6d0, 0x6b4, 0x6c2]), // 64
    plain([0x6c9, 0x6bb, 0x6de, 0x6d7]), // 65
    plain([0x6c9, 0x6c2, 0x6bb, 0x6b4]), // 66
    plain([0x6c9, 0x6bb, 0x6c2, 0x6de]), // 67
    plain([0x6b4, 0x6b4, 0x6de, 0x6c9]), // 68
    plain([0x6b4, 0x6bb, 0x6bb, 0x6ad]), // 69
    plain([0x6b4, 0x6de, 0x6bb, 0x6b4]), // 70
    plain([0x6b4, 0x6ad, 0x6c2, 0x6de]), // 71
    plain([0x6bb, 0x6d0, 0x6de, 0x6c2]), // 72
    plain([0x6bb, 0x6b4, 0x6bb, 0x6d7]), // 73
    plain([0x6bb, 0x6de, 0x6bb, 0x6b4]), // 74
    plain([0x6bb, 0x6c9, 0x6c2, 0x6de]), // 75
    plain([0x6de, 0x6d7, 0x6de, 0x6c2]), // 76
    plain([0x6de, 0x6bb, 0x6de, 0x6d0]), // 77
    plain([0x6de, 0x6de, 0x6bb, 0x6b4]), // 78
    plain([0x6de, 0x6c9, 0x6c2, 0x6de]), // 79
    plain([0x72b, 0x732, 0x72b, 0x739]), // 80
    plain([0x72b, 0x747, 0x755, 0x72b]), // 81
    plain([0x72b, 0x72b, 0x76a, 0x786]), // 82
    plain([0x72b, 0x74e, 0x72b, 0x72b]), // 83
    plain([0x732, 0x732, 0x72b, 0x739]), // 84
    plain([0x732, 0x747, 0x732, 0x732]), // 85
    plain([0x732, 0x732, 0x755, 0x794]), // 86
    plain([0x732, 0x74e, 0x732, 0x78d]), // 87
    plain([0x747, 0x732, 0x747, 0x740]), // 88
    plain([0x747, 0x747, 0x732, 0x76a]), // 89
    plain([0x747, 0x72b, 0x755, 0x747]), // 90
    plain([0x747, 0x786, 0x732, 0x747]), // 91
    plain([0x74e, 0x74e, 0x72b, 0x794]), // 92
    plain([0x74e, 0x755, 0x732, 0x74e]), // 93
    plain([0x74e, 0x72b, 0x786, 0x747]), // 94
    plain([0x74e, 0x74e, 0x732, 0x794]), // 95
    plain([0x76a, 0x76a, 0x74e, 0x74e]), // 96
    plain([0x76a, 0x794, 0x732, 0x76a]), // 97
    plain([0x76a, 0x732, 0x786, 0x76a]), // 98
    plain([0x76a, 0x786, 0x732, 0x78d]), // 99
    plain([0x78d, 0x78d, 0x74e, 0x794]), // 100
    plain([0x78d, 0x732, 0x739, 0x747]), // 101
    plain([0x78d, 0x732, 0x786, 0x76a]), // 102
    plain([0x78d, 0x786, 0x78d, 0x794]), // 103
    plain([0x786, 0x786, 0x740, 0x732]), // 104
    plain([0x786, 0x786, 0x72b, 0x732]), // 105
    plain([0x786, 0x732, 0x786, 0x786]), // 106
    plain([0x786, 0x786, 0x78d, 0x794]), // 107
    plain([0x778, 0x778, 0x77f, 0x778]), // 108
    plain([0x778, 0x77f, 0x778, 0x77f]), // 109
    plain([0x778, 0x77f, 0x77f, 0x778]), // 110
    plain([0x778, 0x778, 0x778, 0x77f]), // 111
    plain([0x75c, 0x71d, 0x75c, 0x724]), // 112
    plain([0x75c, 0x72b, 0x75c, 0x763]), // 113
    plain([0x75c, 0x75c, 0x771, 0x71d]), // 114
    plain([0x75c, 0x771, 0x75c, 0x75c]), // 115
    plain([0x771, 0x771, 0x75c, 0x71d]), // 116
    plain([0x771, 0x747, 0x75c, 0x771]), // 117
    plain([0x771, 0x75c, 0x771, 0x724]), // 118
    plain([0x771, 0x771, 0x75c, 0x763]), // 119
    plain([0x71d, 0x71d, 0x771, 0x724]), // 120
    plain([0x71d, 0x74e, 0x763, 0x71d]), // 121
    plain([0x71d, 0x724, 0x794, 0x71d]), // 122
    plain([0x71d, 0x71d, 0x75c, 0x78d]), // 123
    plain([0x794, 0x724, 0x75c, 0x794]), // 124
    plain([0x794, 0x794, 0x75c, 0x71d]), // 125
    plain([0x794, 0x724, 0x794, 0x71d]), // 126
    plain([0x794, 0x794, 0x771, 0x78d]), // 127
    recoloured([
        (0x79b, PALETTE_TO_RED),
        (0x79b, PALETTE_TO_PALE_GREEN),
        (0x79b, PALETTE_TO_MAUVE),
        (0x79b, PALETTE_TO_PURPLE),
    ]), // 128
    recoloured([
        (0x79b, PAL_NONE),
        (0x79b, PALETTE_TO_GREY),
        (0x79b, PALETTE_TO_GREEN),
        (0x79b, PALETTE_TO_WHITE),
    ]), // 129
    recoloured([
        (0x79b, PALETTE_TO_GREEN),
        (0x79b, PALETTE_TO_ORANGE),
        (0x79b, PALETTE_TO_PINK),
        (0x79b, PAL_NONE),
    ]), // 130
    recoloured([
        (0x79b, PALETTE_TO_YELLOW),
        (0x79b, PALETTE_TO_RED),
        (0x79b, PALETTE_TO_CREAM),
        (0x79b, PALETTE_TO_RED),
    ]), // 131
    recoloured([
        (0x7a2, PAL_NONE),
        (0x7a2, PALETTE_TO_RED),
        (0x7a2, PALETTE_TO_PINK),
        (0x7a2, PALETTE_TO_PURPLE),
    ]), // 132
    recoloured([
        (0x7a2, PALETTE_TO_MAUVE),
        (0x7a2, PALETTE_TO_GREEN),
        (0x7a2, PALETTE_TO_PINK),
        (0x7a2, PALETTE_TO_GREY),
    ]), // 133
    recoloured([
        (0x7a2, PALETTE_TO_RED),
        (0x7a2, PALETTE_TO_PALE_GREEN),
        (0x7a2, PALETTE_TO_YELLOW),
        (0x7a2, PALETTE_TO_WHITE),
    ]), // 134
    recoloured([
        (0x7a2, PALETTE_TO_ORANGE),
        (0x7a2, PALETTE_TO_MAUVE),
        (0x7a2, PALETTE_TO_CREAM),
        (0x7a2, PALETTE_TO_BROWN),
    ]), // 135
    recoloured([
        (0x7a9, PALETTE_TO_RED),
        (0x7a9, PAL_NONE),
        (0x7a9, PALETTE_TO_ORANGE),
        (0x7a9, PALETTE_TO_GREY),
    ]), // 136
    recoloured([
        (0x7a9, PALETTE_TO_ORANGE),
        (0x7a9, PALETTE_TO_GREEN),
        (0x7a9, PALETTE_TO_PALE_GREEN),
        (0x7a9, PALETTE_TO_MAUVE),
    ]), // 137
    recoloured([
        (0x7a9, PALETTE_TO_PINK),
        (0x7a9, PALETTE_TO_RED),
        (0x7a9, PALETTE_TO_GREEN),
        (0x7a9, PALETTE_TO_BROWN),
    ]), // 138
    recoloured([
        (0x7a9, PALETTE_TO_GREEN),
        (0x7a9, PAL_NONE),
        (0x7a9, PALETTE_TO_RED),
        (0x7a9, PALETTE_TO_CREAM),
    ]), // 139
    plain([0x7b0, 0x7b0, 0x7b0, 0x7b0]), // 140
    plain([0x7b0, 0x7b0, 0x7b0, 0x7b0]), // 141
    plain([0x7b0, 0x7b0, 0x7b0, 0x7b0]), // 142
    plain([0x7b0, 0x7b0, 0x7b0, 0x7b0]), // 143
    recoloured([
        (0x7b7, PALETTE_TO_PINK),
        (0x7b7, PALETTE_TO_RED),
        (0x7b7, PALETTE_TO_ORANGE),
        (0x7b7, PALETTE_TO_MAUVE),
    ]), // 144
    recoloured([
        (0x7b7, PALETTE_TO_RED),
        (0x7b7, PAL_NONE),
        (0x7b7, PALETTE_TO_GREY),
        (0x7b7, PALETTE_TO_CREAM),
    ]), // 145
    recoloured([
        (0x7b7, PALETTE_TO_GREEN),
        (0x7b7, PALETTE_TO_BROWN),
        (0x7b7, PALETTE_TO_PINK),
        (0x7b7, PALETTE_TO_RED),
    ]), // 146
    recoloured([
        (0x7b7, PAL_NONE),
        (0x7b7, PALETTE_TO_PALE_GREEN),
        (0x7b7, PALETTE_TO_ORANGE),
        (0x7b7, PALETTE_TO_RED),
    ]), // 147
    recoloured([
        (0x7be, PALETTE_TO_RED),
        (0x7be, PALETTE_TO_PINK),
        (0x7be, PALETTE_TO_GREEN),
        (0x7be, PAL_NONE),
    ]), // 148
    recoloured([
        (0x7be, PALETTE_TO_GREEN),
        (0x7be, PALETTE_TO_BROWN),
        (0x7be, PALETTE_TO_PURPLE),
        (0x7be, PALETTE_TO_GREY),
    ]), // 149
    recoloured([
        (0x7be, PALETTE_TO_MAUVE),
        (0x7be, PALETTE_TO_CREAM),
        (0x7be, PALETTE_TO_ORANGE),
        (0x7be, PALETTE_TO_RED),
    ]), // 150
    recoloured([
        (0x7be, PAL_NONE),
        (0x7be, PALETTE_TO_RED),
        (0x7be, PALETTE_TO_PALE_GREEN),
        (0x7be, PALETTE_TO_PINK),
    ]), // 151
    recoloured([
        (0x7c5, PALETTE_TO_YELLOW),
        (0x7c5, PALETTE_TO_RED),
        (0x7c5, PALETTE_TO_WHITE),
        (0x7c5, PALETTE_TO_CREAM),
    ]), // 152
    recoloured([
        (0x7c5, PALETTE_TO_RED),
        (0x7c5, PALETTE_TO_PALE_GREEN),
        (0x7c5, PALETTE_TO_BROWN),
        (0x7c5, PALETTE_TO_YELLOW),
    ]), // 153
    recoloured([
        (0x7c5, PAL_NONE),
        (0x7c5, PALETTE_TO_PURPLE),
        (0x7c5, PALETTE_TO_GREEN),
        (0x7c5, PALETTE_TO_YELLOW),
    ]), // 154
    recoloured([
        (0x7c5, PALETTE_TO_PINK),
        (0x7c5, PALETTE_TO_CREAM),
        (0x7c5, PAL_NONE),
        (0x7c5, PALETTE_TO_GREY),
    ]), // 155
    recoloured([
        (0x7cc, PALETTE_TO_YELLOW),
        (0x7cc, PALETTE_TO_GREY),
        (0x7cc, PALETTE_TO_PURPLE),
        (0x7cc, PALETTE_TO_BROWN),
    ]), // 156
    recoloured([
        (0x7cc, PALETTE_TO_GREEN),
        (0x7cc, PAL_NONE),
        (0x7cc, PALETTE_TO_CREAM),
        (0x7cc, PALETTE_TO_WHITE),
    ]), // 157
    recoloured([
        (0x7cc, PALETTE_TO_RED),
        (0x7cc, PALETTE_TO_PALE_GREEN),
        (0x7cc, PALETTE_TO_MAUVE),
        (0x7cc, PALETTE_TO_RED),
    ]), // 158
    recoloured([
        (0x7cc, PALETTE_TO_PINK),
        (0x7cc, PALETTE_TO_ORANGE),
        (0x7cc, PALETTE_TO_GREEN),
        (0x7cc, PALETTE_TO_YELLOW),
    ]), // 159
    recoloured([
        (0x7d3, PALETTE_TO_RED),
        (0x7d3, PALETTE_TO_PINK),
        (0x7d3, PALETTE_TO_BROWN),
        (0x7d3, PALETTE_TO_WHITE),
    ]), // 160
    recoloured([
        (0x7d3, PALETTE_TO_GREEN),
        (0x7d3, PALETTE_TO_ORANGE),
        (0x7d3, PALETTE_TO_GREY),
        (0x7d3, PALETTE_TO_MAUVE),
    ]), // 161
    recoloured([
        (0x7d3, PALETTE_TO_YELLOW),
        (0x7d3, PALETTE_TO_PALE_GREEN),
        (0x7d3, PAL_NONE),
        (0x7d3, PALETTE_TO_CREAM),
    ]), // 162
    recoloured([
        (0x7d3, PALETTE_TO_GREY),
        (0x7d3, PALETTE_TO_RED),
        (0x7d3, PALETTE_TO_WHITE),
        (0x7d3, PAL_NONE),
    ]), // 163
    plain([0x6e5, 0x6e5, 0x6e5, 0x6e5]), // 0
    plain([0x6e5, 0x6e5, 0x6fa, 0x708]), // 1
    plain([0x6e5, 0x70f, 0x6e5, 0x6e5]), // 2
    plain([0x6e5, 0x708, 0x701, 0x6e5]), // 3
    plain([0x708, 0x708, 0x708, 0x6e5]), // 4
    plain([0x708, 0x6e5, 0x70f, 0x701]), // 5
    plain([0x708, 0x70f, 0x708, 0x6fa]), // 6
    plain([0x708, 0x708, 0x708, 0x6e5]), // 7
    plain([0x70f, 0x70f, 0x70f, 0x70f]), // 8
    plain([0x70f, 0x70f, 0x6e5, 0x6e5]), // 9
    plain([0x70f, 0x708, 0x70f, 0x6e5]), // 10
    plain([0x70f, 0x70f, 0x708, 0x6e5]), // 11
    plain([0x6fa, 0x708, 0x701, 0x6fa]), // 12
    plain([0x6fa, 0x701, 0x6fa, 0x6e5]), // 13
    plain([0x6fa, 0x6fa, 0x6fa, 0x6e5]), // 14
    plain([0x6fa, 0x6fa, 0x6fa, 0x701]), // 15
    plain([0x701, 0x708, 0x6ec, 0x6fa]), // 16
    plain([0x701, 0x6f3, 0x716, 0x70f]), // 17
    plain([0x701, 0x6fa, 0x6f3, 0x6ec]), // 18
    plain([0x701, 0x6f3, 0x6fa, 0x716]), // 19
    plain([0x6ec, 0x6ec, 0x716, 0x701]), // 20
    plain([0x6ec, 0x6f3, 0x6f3, 0x6e5]), // 21
    plain([0x6ec, 0x716, 0x6f3, 0x6ec]), // 22
    plain([0x6ec, 0x6e5, 0x6fa, 0x716]), // 23
    plain([0x6f3, 0x708, 0x716, 0x6fa]), // 24
    plain([0x6f3, 0x6ec, 0x6f3, 0x70f]), // 25
    plain([0x6f3, 0x716, 0x6f3, 0x6ec]), // 26
    plain([0x6f3, 0x701, 0x6fa, 0x716]), // 27
    plain([0x716, 0x70f, 0x716, 0x6fa]), // 28
    plain([0x716, 0x6f3, 0x716, 0x708]), // 29
    plain([0x716, 0x716, 0x6f3, 0x6ec]), // 30
    plain([0x716, 0x701, 0x6fa, 0x716]), // 31
];
