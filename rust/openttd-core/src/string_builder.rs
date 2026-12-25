/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `StringBuilder`'s appends to a growing string (`core/string_builder.hpp`).

use crate::utf8;

/// `StringBuilder::PutUtf8`: append UTF-8 char.
pub fn put_utf8(builder: &mut Vec<u8>, c: u32) {
    let encoded = utf8::encode(c);
    builder.extend_from_slice(&encoded.bytes[..encoded.length]);
}
