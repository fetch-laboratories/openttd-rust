/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The fonts above the sprite font (`fontcache/truetypefontcache.cpp`): their loading, and the
//! glyph cache that the fonts of `FreeType` and of Windows share. A build with neither has no such
//! font, and [`UpperFont`] no value.
//!
//! Contract: as the font caches', [`crate::fontcache`]. A font is unloaded once, and nothing uses
//! a copy of its handle afterwards.

#[cfg(windows)]
use super::font_win32::{self, Win32Font};
#[cfg(feature = "freetype")]
use super::freetypefontcache::{self, FreeTypeFont};
use super::{
    FontMetrics, GlyphID, SPRITE_GLYPH, get_font_aa_state, publish, spritefontcache, with_upper,
};
use crate::gfx_layout::reset_font_cache;
use crate::gfx_type::FontSize;
use crate::node_hash::NodeMap;
use crate::spritecache::SpriteData;
use crate::spritecache_type::Sprite;
use crate::strings::MissingGlyphSearcher;

/// Whether this game can load fonts other than the sprite fonts.
pub(crate) const fn is_supported() -> bool {
    cfg!(any(windows, feature = "freetype"))
}

/// Whether the text layout is the platform's own, `WITH_UNISCRIBE`.
pub(crate) const fn has_native_layout() -> bool {
    cfg!(windows)
}

/// `FontProviderManager::FindFallbackFont`: we would like to have a fallback font as the current
/// one doesn't contain all characters we need. This sets all fonts of the settings. Returns
/// whether a font has been set.
pub(crate) fn find_fallback_font(
    language_isocode: &[u8],
    searcher: MissingGlyphSearcher<'_>,
) -> bool {
    #[cfg(feature = "freetype")]
    if freetypefontcache::find_fallback_font(language_isocode, searcher) {
        return true;
    }
    #[cfg(windows)]
    if font_win32::find_fallback_font(language_isocode, searcher) {
        return true;
    }
    #[cfg(not(any(windows, feature = "freetype")))]
    let _ = (language_isocode, searcher);
    false
}

/// `TrueTypeFontCache::GlyphEntry`: container for information about a glyph.
#[derive(Debug)]
pub(crate) struct GlyphEntry {
    /// The loaded sprite.
    data: SpriteData,
    /// The width of the glyph.
    width: u8,
}

impl GlyphEntry {
    /// `GetSprite`.
    const fn get_sprite(&self) -> *const Sprite {
        self.data.sprite()
    }
}

/// What the fonts of `FreeType` and of Windows do in the same way.
#[cfg(any(windows, feature = "freetype"))]
mod render {
    use super::{FontSize, GlyphEntry};
    use crate::bitmath_func::has_bit;
    use crate::error_func::user_error;
    use crate::fontcache::get_default_font_height;
    use crate::gfx_type::SpriteType;
    use crate::spritecache::encode_sprite;
    use crate::spriteloader::{SpriteCollection, SpriteComponent, SpriteComponents};
    use crate::zoom_func::scale_gui_trad;
    use crate::zoom_type::ZoomLevel;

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

    /// The part of `SetFontSize` for a font without a requested size: try to determine a good
    /// height based on the minimal height recommended by the font, if it can tell one.
    pub(in crate::fontcache) fn determine_font_size(fs: FontSize, minimum: Option<i32>) -> i32 {
        let scaled_height = scale_gui_trad(get_default_font_height(fs));
        minimum.map_or(scaled_height, |minimum| {
            // Font height is minimum height plus the difference between the default
            // height for this font size and the small size.
            let small_height = scale_gui_trad(get_default_font_height(FontSize::FS_SMALL));
            let diff = scaled_height - small_height;
            // `clamp` is not used as `scaled_height` could be greater than `MAX_FONT_SIZE`, which
            // is not permitted in `clamp`.
            (minimum.min(MAX_FONT_MIN_REC_SIZE) + diff)
                .max(scaled_height)
                .min(MAX_FONT_SIZE)
        })
    }

    /// The size of the sprite of a glyph.
    pub(in crate::fontcache) struct GlyphSize {
        /// The offset of the shadow; 0 for a font without one.
        shadow: u32,
        /// The sprite's width.
        width: u32,
        /// The sprite's height.
        height: u32,
    }

    impl GlyphSize {
        /// The size for a bitmap of `width` by `rows` pixels.
        pub(in crate::fontcache) fn new(fs: FontSize, width: u32, rows: u32) -> Self {
            // Add 1 scaled pixel for the shadow on the medium font. Our sprite must be at least
            // 1x1 pixel.
            let shadow = if fs == FontSize::FS_NORMAL {
                scale_gui_trad(1).cast_unsigned()
            } else {
                0
            };
            let width = width.wrapping_add(shadow).max(1);
            let height = rows.wrapping_add(shadow).max(1);

            // Limit glyph size to prevent overflows later on.
            if width > MAX_GLYPH_DIM || height > MAX_GLYPH_DIM {
                user_error(b"Font glyph is too large");
            }
            Self {
                shadow,
                width,
                height,
            }
        }
    }

    /// A glyph as its renderer returns it.
    pub(in crate::fontcache) struct GlyphBitmap<Rows> {
        /// The number of pixels of a row.
        pub(in crate::fontcache) width: u32,
        /// The rows: a byte for each pixel if `aa`, else a bit, the highest one first.
        pub(in crate::fontcache) rows: Rows,
        /// The offset of the bitmap from the pen.
        pub(in crate::fontcache) left: i32,
        /// The offset of the bitmap from the top of the line.
        pub(in crate::fontcache) top: i32,
        /// Whether the glyph is anti-aliased.
        pub(in crate::fontcache) aa: bool,
        /// The alpha value of a pixel of an anti-aliased glyph that is not 0.
        pub(in crate::fontcache) alpha: fn(u8) -> u8,
    }

    impl GlyphEntry {
        /// The end of `InternalGetGlyph`: allocate a sprite of the size and copy the image into it.
        /// `width` is the width of the glyph.
        #[expect(
            clippy::cast_possible_truncation,
            reason = "the original's conversions to the fields of a sprite, whose size is checked"
        )]
        pub(in crate::fontcache) fn render<'a>(
            size: &GlyphSize,
            bitmap: GlyphBitmap<impl Iterator<Item = &'a [u8]> + Clone>,
            width: u8,
        ) -> Self {
            let aa = bitmap.aa;
            let mut spritecollection = SpriteCollection::default();
            let sprite = &mut spritecollection[ZoomLevel::Min];
            sprite.width = size.width as u16;
            sprite.height = size.height as u16;
            sprite.allocate_data(ZoomLevel::Min);
            sprite.colours = SpriteComponents::PALETTE;
            if aa {
                sprite.colours = sprite.colours.set(SpriteComponent::Alpha);
            }
            sprite.x_offs = bitmap.left as i16;
            sprite.y_offs = bitmap.top as i16;

            let pitch = size.width as usize;
            let data = sprite.pixels_mut();
            // Whether the bit of a pixel is set in a row of a one-bit bitmap.
            let is_set = |row: &[u8], x: usize| has_bit(row[x / 8], (7 - x % 8) as u8);

            // Draw shadow for medium size
            if size.shadow != 0 && !aa {
                let shadow = size.shadow as usize;
                for (y, row) in bitmap.rows.clone().enumerate() {
                    for x in 0..bitmap.width as usize {
                        if is_set(row, x) {
                            let pixel = &mut data[shadow + x + (shadow + y) * pitch];
                            pixel.m = SHADOW_COLOUR;
                            pixel.a = 0xFF;
                        }
                    }
                }
            }

            for (y, row) in bitmap.rows.enumerate() {
                for x in 0..bitmap.width as usize {
                    if if aa { row[x] > 0 } else { is_set(row, x) } {
                        let pixel = &mut data[x + y * pitch];
                        pixel.m = FACE_COLOUR;
                        pixel.a = if aa { (bitmap.alpha)(row[x]) } else { 0xFF };
                    }
                }
            }

            Self {
                data: encode_sprite(SpriteType::Font, &spritecollection),
                width,
            }
        }
    }
}
#[cfg(any(windows, feature = "freetype"))]
pub(super) use render::{GlyphBitmap, GlyphSize, determine_font_size};

/// The font itself.
#[derive(Clone, Copy, Debug)]
pub(crate) enum UpperFont {
    /// A font that `FreeType` renders.
    #[cfg(feature = "freetype")]
    FreeType(FreeTypeFont),
    /// A font of Windows.
    #[cfg(windows)]
    Win32(Win32Font),
}

/// Call the method on the font of either kind. Without any kind there is no font, and nothing
/// but this uses the arguments.
macro_rules! each_font {
    ($self:ident.$method:ident($($argument:ident),*)) => {{
        let _ = ($(&$argument,)*);
        match $self {
            #[cfg(feature = "freetype")]
            Self::FreeType(font) => font.$method($($argument),*),
            #[cfg(windows)]
            Self::Win32(font) => font.$method($($argument),*),
        }
    }};
}

impl UpperFont {
    /// What `ClearFontCache` does besides the glyphs: font scaling might have changed, determine
    /// font size anew if it was automatically selected.
    fn clear(self, fs: FontSize, metrics: &mut FontMetrics) {
        each_font!(self.clear(fs, metrics));
    }

    /// `InternalGetGlyph`, with the font's `ascender`.
    fn internal_get_glyph(self, fs: FontSize, ascender: i32, key: GlyphID, aa: bool) -> GlyphEntry {
        each_font!(self.internal_get_glyph(fs, ascender, key, aa))
    }

    /// `MapCharToGlyph`.
    fn map_char_to_glyph(self, fs: FontSize, key: u32, allow_fallback: bool) -> GlyphID {
        each_font!(self.map_char_to_glyph(fs, key, allow_fallback))
    }

    /// `GetFontName`.
    pub(crate) fn get_font_name(self) -> Vec<u8> {
        each_font!(self.get_font_name())
    }
}

/// `TrueTypeFontCache`: font cache for fonts that are based on a `TrueType` font.
#[derive(Debug)]
pub(crate) struct TrueTypeFontCache {
    /// The font.
    pub(super) font: UpperFont,
    /// Its measures.
    pub(super) metrics: FontMetrics,
    /// The glyphs made since the last clear.
    glyph_to_sprite_map: NodeMap<GlyphID, GlyphEntry>,
}

impl TrueTypeFontCache {
    /// A font without glyphs yet.
    #[cfg(any(windows, feature = "freetype"))]
    pub(crate) fn new(font: UpperFont, metrics: FontMetrics) -> Self {
        Self {
            font,
            metrics,
            glyph_to_sprite_map: NodeMap::default(),
        }
    }

    /// `~TrueTypeFontCache`: free everything that was allocated for this font cache.
    pub(super) fn unload(self, fs: FontSize) {
        #[cfg(not(any(windows, feature = "freetype")))]
        let _ = fs;
        match self.font {
            #[cfg(feature = "freetype")]
            UpperFont::FreeType(font) => {
                drop(self.glyph_to_sprite_map);
                reset_font_cache(fs);
                font.done();
            }
            // `~Win32FontCache` clears the font as a change of the scale does, and frees it before
            // the base class resets the layout once more.
            #[cfg(windows)]
            UpperFont::Win32(font) => {
                let mut metrics = self.metrics;
                font.clear(fs, &mut metrics);
                drop(self.glyph_to_sprite_map);
                reset_font_cache(fs);
                font.done();
                reset_font_cache(fs);
            }
        }
    }
}

/// `FontProviderManager::LoadFont(fs, FontType::TrueType)`: try loading a font.
pub(super) fn load_font(fs: FontSize) -> Option<TrueTypeFontCache> {
    #[cfg(feature = "freetype")]
    if let Some(font) = freetypefontcache::load_font(fs) {
        return Some(font);
    }
    #[cfg(windows)]
    if let Some(font) = font_win32::load_font(fs) {
        return Some(font);
    }
    #[cfg(not(any(windows, feature = "freetype")))]
    let _ = fs;
    None
}

/// `ClearFontCache` of the font above the sprite font: reset cached glyphs. Returns false when
/// there is no such font.
pub(super) fn clear_font_cache(fs: FontSize) -> bool {
    let Some((font, mut metrics)) = with_upper(fs, |cache| (cache.font, cache.metrics)) else {
        return false;
    };
    font.clear(fs, &mut metrics);
    let glyphs = with_upper(fs, |cache| {
        cache.metrics = metrics;
        std::mem::take(&mut cache.glyph_to_sprite_map)
    });
    publish(fs);
    drop(glyphs);
    reset_font_cache(fs);
    true
}

/// Use a glyph of the font above the sprite font, which `read` makes no call with. Renders the
/// glyph unless it is in the cache. `None` when the sprite font has the glyph.
fn with_glyph<R>(fs: FontSize, key: GlyphID, read: impl Fn(&GlyphEntry) -> R) -> Option<R> {
    if key & SPRITE_GLYPH != 0 {
        return None;
    }

    // Check for the glyph in our cache
    let cached = with_upper(fs, |cache| {
        let glyph = cache.glyph_to_sprite_map.get(&key).map(&read);
        glyph.ok_or((cache.font, cache.metrics.ascender))
    })?;
    Some(cached.unwrap_or_else(|(font, ascender)| {
        let glyph = font.internal_get_glyph(fs, ascender, key, get_font_aa_state());
        let result = read(&glyph);
        with_upper(fs, |cache| cache.glyph_to_sprite_map.insert(key, glyph));
        result
    }))
}

/// `FontCache::Get(fs)->GetGlyph(key)`: get the glyph (sprite) of the given key.
pub(crate) fn get_glyph(fs: FontSize, key: GlyphID) -> *const Sprite {
    with_glyph(fs, key, GlyphEntry::get_sprite)
        .unwrap_or_else(|| spritefontcache::get_glyph(fs, key))
}

/// `FontCache::Get(fs)->GetGlyphWidth(key)`: get the width of the glyph with the given key.
pub(crate) fn get_glyph_width(fs: FontSize, key: GlyphID) -> u32 {
    with_glyph(fs, key, |glyph| u32::from(glyph.width))
        .unwrap_or_else(|| spritefontcache::get_glyph_width(fs, key))
}

/// `FontCache::Get(fs)->MapCharToGlyph(key, allow_fallback)`: map a character into a glyph.
/// `allow_fallback` allows fallback to the parent font. Returns the glyph ID used to draw the
/// character.
pub(crate) fn map_char_to_glyph(fs: FontSize, key: u32, allow_fallback: bool) -> GlyphID {
    match with_upper(fs, |cache| cache.font) {
        Some(font) => font.map_char_to_glyph(fs, key, allow_fallback),
        None => spritefontcache::map_char_to_glyph(fs, key),
    }
}

/// `FontCache::Get(fs)->GetOSHandle()` of a font that `FreeType` renders: its face.
#[cfg(feature = "harfbuzz")]
pub(crate) fn get_face(fs: FontSize) -> Option<crate::freetype::Face> {
    with_upper(fs, |cache| match cache.font {
        UpperFont::FreeType(font) => Some(font.face()),
        #[cfg(windows)]
        UpperFont::Win32(_) => None,
    })?
}

/// `FontCache::Get(fs)->GetOSHandle()` of a font of Windows: its description.
#[cfg(windows)]
pub(crate) fn get_os_handle(fs: FontSize) -> Option<windows_sys::Win32::Graphics::Gdi::LOGFONTW> {
    with_upper(fs, |cache| match cache.font {
        #[cfg(feature = "freetype")]
        UpperFont::FreeType(_) => None,
        UpperFont::Win32(font) => Some(font.get_os_handle()),
    })?
}

/// `FontCache::Get(fs)->GetDrawGlyphShadow()`: do we need to draw a glyph shadow?
pub(crate) fn get_draw_glyph_shadow(fs: FontSize) -> bool {
    with_upper(fs, |_| ()).is_some() && fs == FontSize::FS_NORMAL && get_font_aa_state()
}

/// `FontCache::GetGlyph`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_glyph(fs: FontSize, key: GlyphID) -> *const Sprite {
    get_glyph(fs, key)
}

/// `FontCache::GetGlyphWidth`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_glyph_width(fs: FontSize, key: GlyphID) -> u32 {
    get_glyph_width(fs, key)
}

/// `FontCache::MapCharToGlyph`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_map_char_to_glyph(
    fs: FontSize,
    key: u32,
    allow_fallback: bool,
) -> GlyphID {
    map_char_to_glyph(fs, key, allow_fallback)
}

/// `FontCache::GetDrawGlyphShadow`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_draw_glyph_shadow(fs: FontSize) -> u8 {
    get_draw_glyph_shadow(fs).into()
}
