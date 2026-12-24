/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `table/company_face.h`: all definitions for default company faces.
//!
//! Faces are drawn in the listed order, so sprite layers must be ordered according to how the
//! face should be rendered.

use crate::company_manager_face::{FaceSpec, FaceVar, FaceVarData, FaceVarToggle, FaceVarType};
use crate::gfx_type::SpriteID;
use crate::strings_type::StringID;
use crate::table::strings::{
    STR_FACE_CHIN, STR_FACE_COLLAR, STR_FACE_EARRING, STR_FACE_EYEBROWS, STR_FACE_EYECOLOUR,
    STR_FACE_GLASSES, STR_FACE_HAIR, STR_FACE_JACKET, STR_FACE_LIPS, STR_FACE_MOUSTACHE,
    STR_FACE_NOSE, STR_FACE_TIE, STR_NULL,
};

/// The bits of a variable: its offset and length in the face, and the number of valid values.
type Bits = (u8, u8, u8);

/// No alternative of [`FaceVarData`] in use.
const NO_DATA: FaceVarData = FaceVarData {
    first_sprite: 0,
    affected_vars: 0,
    toggle: FaceVarToggle { off: 0, on: 0 },
};

/// A variable of `type` at `position` in the UI.
const fn var(
    r#type: FaceVarType,
    position: u8,
    (offset, length, valid_values): Bits,
    data: FaceVarData,
    name: StringID,
) -> FaceVar {
    FaceVar {
        r#type,
        position,
        offset,
        length,
        valid_values,
        data,
        name,
    }
}

/// A toggle, whose cleared bit makes the variables `off` inactive and whose set bit `on`.
const fn toggle(position: u8, bits: Bits, off: u64, on: u64, name: StringID) -> FaceVar {
    let data = FaceVarData {
        toggle: FaceVarToggle { off, on },
        ..NO_DATA
    };
    var(FaceVarType::Toggle, position, bits, data, name)
}

/// A palette choice for the variables `affected_vars`.
const fn palette(position: u8, bits: Bits, affected_vars: u64, name: StringID) -> FaceVar {
    let data = FaceVarData {
        affected_vars,
        ..NO_DATA
    };
    var(FaceVarType::Palette, position, bits, data, name)
}

/// A choice of sprite from `first_sprite` on.
const fn sprite(position: u8, bits: Bits, first_sprite: SpriteID, name: StringID) -> FaceVar {
    let data = FaceVarData {
        first_sprite,
        ..NO_DATA
    };
    var(FaceVarType::Sprite, position, bits, data, name)
}

/// Variables of first masculine face.
static FACE_STYLE_1: [FaceVar; 14] = [
    toggle(3, (3, 1, 2), 1 << 6, 1 << 7 | 1 << 8, STR_FACE_MOUSTACHE),
    toggle(11, (4, 1, 2), 1 << 13, 0, STR_FACE_GLASSES),
    palette(2, (5, 2, 3), 1 << 5, STR_FACE_EYECOLOUR),
    sprite(0, (0, 0, 1), 0x325, STR_NULL),
    sprite(7, (7, 2, 4), 0x327, STR_FACE_CHIN),
    sprite(1, (9, 4, 12), 0x32B, STR_FACE_EYEBROWS),
    sprite(4, (13, 2, 3), 0x367, STR_FACE_MOUSTACHE),
    sprite(6, (13, 4, 12), 0x35B, STR_FACE_LIPS),
    sprite(5, (17, 3, 8), 0x349, STR_FACE_NOSE),
    sprite(0, (20, 4, 9), 0x382, STR_FACE_HAIR),
    sprite(9, (26, 2, 4), 0x36E, STR_FACE_COLLAR),
    sprite(8, (24, 2, 3), 0x36B, STR_FACE_JACKET),
    sprite(10, (28, 3, 6), 0x372, STR_FACE_TIE),
    sprite(12, (31, 1, 2), 0x347, STR_FACE_GLASSES),
];

/// Variables of first feminine face.
static FACE_STYLE_2: [FaceVar; 13] = [
    toggle(9, (3, 1, 2), 1 << 11, 0, STR_FACE_EARRING),
    toggle(7, (4, 1, 2), 1 << 12, 0, STR_FACE_GLASSES),
    palette(2, (5, 2, 3), 1 << 5, STR_FACE_EYECOLOUR),
    sprite(0, (0, 0, 1), 0x326, STR_NULL),
    sprite(0, (0, 0, 1), 0x327, STR_NULL),
    sprite(1, (9, 4, 16), 0x337, STR_FACE_EYEBROWS),
    sprite(4, (13, 4, 10), 0x351, STR_FACE_LIPS),
    sprite(3, (17, 3, 4), 0x34C, STR_FACE_NOSE),
    sprite(0, (20, 4, 5), 0x38B, STR_FACE_HAIR),
    sprite(6, (26, 2, 4), 0x37B, STR_FACE_COLLAR),
    sprite(5, (24, 2, 3), 0x378, STR_FACE_JACKET),
    sprite(10, (28, 3, 3), 0x37F, STR_FACE_EARRING),
    sprite(8, (31, 1, 2), 0x347, STR_FACE_GLASSES),
];

/// Variables of second masculine face.
static FACE_STYLE_3: [FaceVar; 13] = [
    toggle(2, (3, 1, 2), 1 << 5, 1 << 6 | 1 << 7, STR_FACE_MOUSTACHE),
    toggle(10, (4, 1, 2), 1 << 12, 0, STR_FACE_GLASSES),
    sprite(0, (0, 0, 1), 0x390, STR_NULL),
    sprite(6, (7, 2, 2), 0x391, STR_FACE_CHIN),
    sprite(1, (9, 4, 11), 0x39A, STR_FACE_EYEBROWS),
    sprite(3, (13, 2, 3), 0x397, STR_FACE_MOUSTACHE),
    sprite(5, (13, 4, 9), 0x3A5, STR_FACE_LIPS),
    sprite(4, (17, 3, 4), 0x393, STR_FACE_NOSE),
    sprite(0, (20, 4, 5), 0x3D4, STR_FACE_HAIR),
    sprite(8, (26, 2, 4), 0x36E, STR_FACE_COLLAR),
    sprite(7, (24, 2, 3), 0x36B, STR_FACE_JACKET),
    sprite(9, (28, 3, 6), 0x372, STR_FACE_TIE),
    sprite(11, (31, 1, 2), 0x3AE, STR_FACE_GLASSES),
];

/// Variables of second feminine face.
static FACE_STYLE_4: [FaceVar; 12] = [
    toggle(9, (3, 1, 2), 1 << 10, 0, STR_FACE_EARRING),
    toggle(7, (4, 1, 2), 1 << 11, 0, STR_FACE_GLASSES),
    sprite(0, (0, 0, 1), 0x3B0, STR_NULL),
    sprite(4, (7, 2, 2), 0x3B1, STR_FACE_CHIN),
    sprite(1, (9, 4, 16), 0x3B8, STR_FACE_EYEBROWS),
    sprite(3, (13, 4, 9), 0x3C8, STR_FACE_LIPS),
    sprite(2, (17, 3, 5), 0x3B3, STR_FACE_NOSE),
    sprite(0, (20, 4, 5), 0x3D9, STR_FACE_HAIR),
    sprite(6, (26, 2, 4), 0x37B, STR_FACE_COLLAR),
    sprite(5, (24, 2, 3), 0x378, STR_FACE_JACKET),
    sprite(10, (28, 3, 3), 0x3D1, STR_FACE_EARRING),
    sprite(8, (31, 1, 2), 0x3AE, STR_FACE_GLASSES),
];

/// Original face styles.
pub(crate) static ORIGINAL_FACES: [FaceSpec; 4] = [
    FaceSpec {
        label: b"default/face1",
        face_vars: &FACE_STYLE_1,
    },
    FaceSpec {
        label: b"default/face2",
        face_vars: &FACE_STYLE_2,
    },
    FaceSpec {
        label: b"default/face3",
        face_vars: &FACE_STYLE_3,
    },
    FaceSpec {
        label: b"default/face4",
        face_vars: &FACE_STYLE_4,
    },
];
