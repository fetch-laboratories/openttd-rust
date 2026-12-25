/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The sprite font (`fontcache/spritefontcache.cpp`): the glyph map of each font size, and the
//! font whose glyphs are the base set's sprites.
//!
//! Contract: as the font caches', [`crate::fontcache`]. A glyph map is filled before a character
//! is mapped, and no borrow of a map lasts longer than one [`with_char_map`].

use super::{FontMetrics, GlyphID, SPRITE_GLYPH, get_default_font_height};
use crate::control_codes::SCC_SPRITE_START;
use crate::game_state::GameState;
use crate::gfx_type::{FontSize, FontSizes, SpriteID, SpriteType};
use crate::gfxinit;
use crate::node_hash::NodeMap;
use crate::services_assert::{native_assert, not_reached};
use crate::spritecache::{get_sprite, sprite_exists};
use crate::spritecache_type::Sprite;
use crate::sprites::{SPR_ASCII_SPACE, SPR_ASCII_SPACE_BIG, SPR_ASCII_SPACE_SMALL};
use crate::string_func::is_printable;
use crate::table::unicode::{CLRA, DEFAULT_UNICODE_MAP};
use crate::zoom_func::{scale_gui_trad, un_scale_by_zoom};
use crate::zoom_type::ZOOM_BASE;
use std::hash::BuildHasherDefault;

/// First printable ASCII letter.
const ASCII_LETTERSTART: u32 = 32;

/// `ScaleFontTrad`: scale traditional pixel dimensions to font zoom level, for drawing sprite
/// fonts. `value` is the pixel amount at `ZOOM_BASE` (traditional "normal" interface size);
/// returns the pixel amount at `_font_zoom` (current interface size).
#[expect(unsafe_code, reason = "one load of the native `_font_zoom`")]
fn scale_font_trad(value: i32) -> i32 {
    // SAFETY: The table names the process-wide variable, which changes under the game-state mutex.
    un_scale_by_zoom(value * ZOOM_BASE, unsafe {
        gfxinit::services().font_zoom.read()
    })
}

/// `_char_maps`: glyph map for each font size.
static CHAR_MAPS: GameState<[NodeMap<u32, SpriteID>; FontSize::FS_END.index()]> =
    GameState::new([const { NodeMap::with_hasher(BuildHasherDefault::new()) }; _]);

/// Use the glyph map of a font size. `access` makes no call that leaves this module.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_char_map<R>(fs: FontSize, access: impl FnOnce(&mut NodeMap<u32, SpriteID>) -> R) -> R {
    // SAFETY: The module's contract.
    access(unsafe { &mut (*CHAR_MAPS.get())[fs.index()] })
}

/// `GetUnicodeGlyph`: get `SpriteID` associated with a character, or 0 if not present.
pub(crate) fn get_unicode_glyph(fs: FontSize, key: u32) -> SpriteID {
    with_char_map(fs, |map| map.get(&key).copied().unwrap_or(0))
}

/// `SetUnicodeGlyph`: set the `SpriteID` for a unicode character.
pub(crate) fn set_unicode_glyph(fs: FontSize, key: u32, sprite: SpriteID) {
    with_char_map(fs, |map| map.insert(key, sprite));
}

/// `InitializeUnicodeGlyphMap(fs)`: initialize the glyph map for a font size. This populates the
/// glyph map with the baseset font sprites.
fn initialize_glyph_map(fs: FontSize) {
    // Clear out existing glyph map if it exists
    with_char_map(fs, NodeMap::clear);

    let base = match fs {
        // Use normal as default for mono spaced font
        FontSize::FS_MONO | FontSize::FS_NORMAL => SPR_ASCII_SPACE,
        FontSize::FS_SMALL => SPR_ASCII_SPACE_SMALL,
        FontSize::FS_LARGE => SPR_ASCII_SPACE_BIG,
        _ => not_reached(),
    };

    for i in ASCII_LETTERSTART..256 {
        let sprite = base + i - ASCII_LETTERSTART;
        if !sprite_exists(sprite) {
            continue;
        }
        set_unicode_glyph(fs, i, sprite);
        set_unicode_glyph(fs, i + SCC_SPRITE_START, sprite);
    }

    // Modify map to move non-standard glyphs to a better unicode codepoint.
    for &(code, key) in &DEFAULT_UNICODE_MAP {
        if key == CLRA {
            // Clear the glyph. This happens if the glyph at this code point
            // is non-standard and should be accessed by an SCC_xxx enum
            // entry only.
            set_unicode_glyph(fs, code, 0);
        } else {
            let sprite = base + u32::from(key) - ASCII_LETTERSTART;
            if !sprite_exists(sprite) {
                continue;
            }
            set_unicode_glyph(fs, code, sprite);
        }
    }
}

/// `InitializeUnicodeGlyphMap()`: initialize the glyph map.
pub(crate) fn initialize_unicode_glyph_map() {
    for fs in FontSizes::ALL.iter() {
        initialize_glyph_map(fs);
    }
}

/// `SpriteFontCache`: the measures of a sprite font, which it takes when it is made or cleared.
#[derive(Clone, Copy, Debug)]
pub(super) struct SpriteFontCache {
    height: i32,
    ascender: i32,
}

impl SpriteFontCache {
    /// The sprite font of a size at the current interface scale.
    pub(super) fn new(fs: FontSize) -> Self {
        let height = scale_gui_trad(get_default_font_height(fs));
        Self {
            height,
            ascender: (height - scale_font_trad(get_default_font_height(fs))) / 2,
        }
    }

    /// Its measures.
    pub(super) const fn metrics(self) -> FontMetrics {
        FontMetrics {
            height: self.height,
            ascender: self.ascender,
            descender: 0,
            font_size: self.height,
        }
    }
}

/// The sprite of a glyph, or the question mark's for a character that has none.
fn sprite_of(fs: FontSize, key: GlyphID) -> SpriteID {
    let sprite = key & !SPRITE_GLYPH;
    if sprite == 0 {
        get_unicode_glyph(fs, u32::from(b'?'))
    } else {
        sprite
    }
}

/// `SpriteFontCache::GetGlyph`.
pub(super) fn get_glyph(fs: FontSize, key: GlyphID) -> *const Sprite {
    get_sprite(sprite_of(fs, key), SpriteType::Font).cast_const()
}

/// `SpriteFontCache::GetGlyphWidth`.
#[expect(unsafe_code, reason = "reads the width of a loaded sprite")]
pub(super) fn get_glyph_width(fs: FontSize, key: GlyphID) -> u32 {
    let sprite = sprite_of(fs, key);
    if !sprite_exists(sprite) {
        return 0;
    }
    // SAFETY: The sprite cache returned the sprite just now.
    let width = unsafe { (*get_sprite(sprite, SpriteType::Font)).width };
    let space = scale_font_trad(i32::from(fs != FontSize::FS_NORMAL));
    u32::from(width).wrapping_add(space.cast_unsigned())
}

/// `SpriteFontCache::MapCharToGlyph`.
pub(super) fn map_char_to_glyph(fs: FontSize, key: u32) -> GlyphID {
    native_assert!(is_printable(key));
    let sprite = get_unicode_glyph(fs, key);
    if sprite == 0 {
        return 0;
    }
    SPRITE_GLYPH | sprite
}

/// `InitializeUnicodeGlyphMap`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_initialize_unicode_glyph_map() {
    initialize_unicode_glyph_map();
}

/// `SpriteFontCache::MapCharToGlyph`, for the platform fonts and the console fixture, which ask
/// the sprite font itself.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_sprite_font_map_char_to_glyph(fs: FontSize, key: u32) -> GlyphID {
    map_char_to_glyph(fs, key)
}
