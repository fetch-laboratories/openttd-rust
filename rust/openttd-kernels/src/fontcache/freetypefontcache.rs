/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The fonts that `FreeType` renders (`fontcache/freetypefontcache.cpp`).
//!
//! Contract: as the font caches', [`crate::fontcache`]. A [`FreeTypeFont`] is loaded until
//! [`FreeTypeFont::done`], after which nothing uses a copy of it.

use super::truetypefontcache::{GlyphEntry, TrueTypeFontCache};
use super::{FontMetrics, GlyphID};
use crate::freetype::Face;
use crate::gfx_type::FontSize;
use crate::strings::MissingGlyphSearcher;
use std::ffi::c_void;

/// Maximum font size.
const MAX_FONT_SIZE: i32 = 72;
/// The palette index of a glyph's face.
const FACE_COLOUR: u8 = 1;
/// The palette index of a glyph's shadow.
const SHADOW_COLOUR: u8 = 2;
/// Maximum glyph dimensions.
const MAX_GLYPH_DIM: u32 = 256;
/// Upper limit for the recommended font size in case a font file contains nonsensical values.
const MAX_FONT_MIN_REC_SIZE: i32 = 20;

/// `FreeTypeFontCache`: a font face and the size it was asked for in.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FreeTypeFont {
    /// The font face associated with this font.
    face: Face,
    /// Requested font size.
    req_size: i32,
}

impl FreeTypeFont {
    /// `SetFontSize(req_size)`: give the face its size, and store its measures, with the size
    /// used as `font_size`. When both ways to do so fail, the other measures stay as they are.
    pub(super) fn set_font_size(self, fs: FontSize, metrics: &mut FontMetrics) {
        todo!("{self:?} {fs:?} {metrics:?}")
    }

    /// `InternalGetGlyph`, for a font with this `ascender`.
    pub(super) fn internal_get_glyph(
        self,
        fs: FontSize,
        ascender: i32,
        key: GlyphID,
        aa: bool,
    ) -> GlyphEntry {
        todo!("{self:?} {fs:?} {ascender} {key} {aa}")
    }

    /// `MapCharToGlyph`; a sprite character that the face lacks is
    /// `spritefontcache::map_char_to_glyph`'s.
    pub(super) fn map_char_to_glyph(self, fs: FontSize, key: u32, allow_fallback: bool) -> GlyphID {
        todo!("{self:?} {fs:?} {key} {allow_fallback}")
    }

    /// `GetFontName`.
    pub(super) fn get_font_name(self) -> Vec<u8> {
        todo!("{self:?}")
    }

    /// `GetOSHandle`: the address of the face in this value.
    pub(super) const fn get_os_handle(&self) -> *const c_void {
        (&raw const self.face).cast()
    }

    /// `FT_Done_Face`.
    pub(super) fn done(self) {
        todo!("{self:?}")
    }
}

/// `FreeTypeFontCacheFactory::LoadFont`.
pub(super) fn load_font(fs: FontSize) -> Option<TrueTypeFontCache> {
    todo!("{fs:?}")
}

/// `FreeTypeFontCacheFactory::FindFallbackFont`.
pub(super) fn find_fallback_font(
    language_isocode: &[u8],
    searcher: &MissingGlyphSearcher<'_>,
) -> bool {
    todo!("{language_isocode:?} {searcher:?}")
}
