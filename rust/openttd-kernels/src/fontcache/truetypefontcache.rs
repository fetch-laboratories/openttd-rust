/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The fonts above the sprite font (`fontcache/truetypefontcache.cpp`): their loading, and the
//! glyph cache that `FreeType` and the platform's fonts share.
//!
//! On Windows and macOS a font is a C++ object (`fontcache/native_fontcache.cpp`), which this
//! module calls through [`Services`]. Nothing binds that table on other systems.
//!
//! Contract: as the font caches', [`crate::fontcache`]. A font is unloaded once, and nothing uses
//! a copy of its handle afterwards.

#[cfg(feature = "freetype")]
use super::freetypefontcache::{self, FreeTypeFont};
use super::{
    FontMetrics, GlyphID, SPRITE_GLYPH, get_font_aa_state, publish, spritefontcache, with_upper,
};
use crate::game_state::ServiceSlot;
use crate::gfx_layout::reset_font_cache;
use crate::gfx_type::FontSize;
use crate::node_hash::NodeMap;
use crate::services::ByteSpan;
#[cfg(feature = "freetype")]
use crate::spritecache::SpriteData;
use crate::spritecache_type::Sprite;
use crate::strings::MissingGlyphSearcher;
use crate::strings_func::sink_into;
use std::ffi::c_void;

crate::abi::service_table! {
    fn abi_service_table;
    /// The platform's fonts, which stay native: the GDI and `CoreText` classes over
    /// `TrueTypeFontCache` and their factory. `font` is one that `load_font` returned.
    "OpenTTDFontServices" ["fontcache"] => pub struct Services {
        /// `ClearFontCache` of the font, which can change its measures.
        pub clear_font: extern "C" fn(font: *mut c_void, metrics: *mut FontMetrics),
        /// Delete the font.
        pub delete_font: extern "C" fn(font: *mut c_void),
        /// `FontProviderManager::FindFallbackFont` for the language; the searcher is passed back to
        /// `openttd_rust_missing_glyphs_*`.
        pub find_fallback_font:
            extern "C" fn(language_isocode: ByteSpan, searcher: *const c_void) -> u8,
        /// Free the data of a glyph that `render_glyph` returned.
        pub free_glyph: extern "C" fn(data: *mut c_void),
        /// `GetFontName` of the font.
        pub get_font_name: extern "C" fn(
            font: *mut c_void,
            sink: extern "C" fn(*mut c_void, *const u8, usize),
            target: *mut c_void,
        ),
        /// `GetOSHandle` of the font.
        pub get_os_handle: extern "C" fn(font: *mut c_void) -> *const c_void,
        /// `FontProviderManager::LoadFont(fs, FontType::TrueType)`: the font and its measures, or
        /// null.
        pub load_font: extern "C" fn(fs: FontSize, metrics: *mut FontMetrics) -> *mut c_void,
        /// `MapCharToGlyph` of the font.
        pub map_char_to_glyph:
            extern "C" fn(font: *mut c_void, key: u32, allow_fallback: bool) -> GlyphID,
        /// `InternalGetGlyph` of the font: the data of the glyph's sprite, and its width.
        pub render_glyph:
            extern "C" fn(font: *mut c_void, key: GlyphID, aa: bool, width: *mut u8) -> *mut c_void,
    }
}

/// The platform's table, or null where its fonts are not native.
static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The platform's table, if its fonts are native.
#[expect(unsafe_code, reason = "reads the process-wide slot")]
fn native_services() -> Option<&'static Services> {
    // SAFETY: The slot holds null or a table that lives for the process, bound before `main`.
    unsafe { (*SERVICES.get()).as_ref() }
}

/// The table a native font came from.
fn native() -> &'static Services {
    native_services().expect("a native font comes from the bound table")
}

/// Whether this game can load fonts other than the sprite fonts.
pub(crate) fn is_supported() -> bool {
    cfg!(feature = "freetype") || native_services().is_some()
}

/// Whether the text layout is the platform's own, `WITH_UNISCRIBE` or `WITH_COCOA`.
pub(crate) fn has_native_layout() -> bool {
    native_services().is_some()
}

/// `FontProviderManager::FindFallbackFont`: we would like to have a fallback font as the current
/// one doesn't contain all characters we need. This sets all fonts of the settings. Returns
/// whether a font has been set.
pub(crate) fn find_fallback_font(
    language_isocode: &[u8],
    searcher: &MissingGlyphSearcher<'_>,
) -> bool {
    #[cfg(feature = "freetype")]
    if freetypefontcache::find_fallback_font(language_isocode, searcher) {
        return true;
    }
    native_services().is_some_and(|services| {
        let searcher = std::ptr::from_ref(searcher).cast();
        (services.find_fallback_font)(ByteSpan::of(language_isocode), searcher) != 0
    })
}

/// The sprite of a glyph, in memory of the side that made it.
#[derive(Debug)]
enum GlyphData {
    /// A sprite that an encoder made here.
    #[cfg(feature = "freetype")]
    Owned(SpriteData),
    /// A sprite of a native font.
    Native(*mut c_void),
}

impl Drop for GlyphData {
    fn drop(&mut self) {
        match self {
            #[cfg(feature = "freetype")]
            Self::Owned(_) => {}
            Self::Native(data) => (native().free_glyph)(*data),
        }
    }
}

/// `TrueTypeFontCache::GlyphEntry`: container for information about a glyph.
#[derive(Debug)]
pub(crate) struct GlyphEntry {
    /// The loaded sprite.
    data: GlyphData,
    /// The width of the glyph.
    width: u8,
}

impl GlyphEntry {
    /// A glyph with a sprite that an encoder made here.
    #[cfg(feature = "freetype")]
    pub(crate) const fn new(data: SpriteData, width: u8) -> Self {
        Self {
            data: GlyphData::Owned(data),
            width,
        }
    }

    /// `GetSprite`.
    const fn get_sprite(&self) -> *const Sprite {
        match &self.data {
            #[cfg(feature = "freetype")]
            GlyphData::Owned(data) => data.sprite(),
            GlyphData::Native(data) => data.cast_const().cast(),
        }
    }
}

/// The font itself: `FreeType`'s, or a C++ object.
#[derive(Clone, Copy, Debug)]
pub(crate) enum UpperFont {
    /// A font that `FreeType` renders.
    #[cfg(feature = "freetype")]
    FreeType(FreeTypeFont),
    /// A platform font, from the table's `load_font`.
    Native(*mut c_void),
}

impl UpperFont {
    /// What `ClearFontCache` does besides the glyphs: font scaling might have changed, determine
    /// font size anew if it was automatically selected.
    fn clear(self, fs: FontSize, metrics: &mut FontMetrics) {
        match self {
            #[cfg(feature = "freetype")]
            Self::FreeType(font) => font.set_font_size(fs, metrics),
            Self::Native(font) => {
                // A native font knows its own size.
                let _ = fs;
                (native().clear_font)(font, metrics);
            }
        }
    }

    /// `InternalGetGlyph`, with the font's `ascender`.
    fn internal_get_glyph(self, fs: FontSize, ascender: i32, key: GlyphID, aa: bool) -> GlyphEntry {
        match self {
            #[cfg(feature = "freetype")]
            Self::FreeType(font) => font.internal_get_glyph(fs, ascender, key, aa),
            Self::Native(font) => {
                // A native font knows its own size and ascender.
                let _ = (fs, ascender);
                let mut width = 0;
                let data = (native().render_glyph)(font, key, aa, &raw mut width);
                GlyphEntry {
                    data: GlyphData::Native(data),
                    width,
                }
            }
        }
    }

    /// `MapCharToGlyph`.
    fn map_char_to_glyph(self, fs: FontSize, key: u32, allow_fallback: bool) -> GlyphID {
        match self {
            #[cfg(feature = "freetype")]
            Self::FreeType(font) => font.map_char_to_glyph(fs, key, allow_fallback),
            Self::Native(font) => {
                // A native font knows its own size.
                let _ = fs;
                (native().map_char_to_glyph)(font, key, allow_fallback)
            }
        }
    }

    /// `GetFontName`.
    pub(crate) fn get_font_name(self) -> Vec<u8> {
        match self {
            #[cfg(feature = "freetype")]
            Self::FreeType(font) => font.get_font_name(),
            Self::Native(font) => {
                let mut name = Vec::new();
                let (sink, target) = sink_into(&mut name);
                (native().get_font_name)(font, sink, target);
                name
            }
        }
    }

    /// `GetOSHandle`, which only the platforms' own layouts ask for.
    #[cfg(any(windows, target_os = "macos"))]
    fn get_os_handle(self) -> *const c_void {
        match self {
            #[cfg(feature = "freetype")]
            Self::FreeType(_) => std::ptr::null(),
            Self::Native(font) => (native().get_os_handle)(font),
        }
    }

    /// Free what the font holds; no copy of it is used again.
    fn delete(self) {
        match self {
            #[cfg(feature = "freetype")]
            Self::FreeType(font) => font.done(),
            Self::Native(font) => (native().delete_font)(font),
        }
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
    pub(crate) fn new(font: UpperFont, metrics: FontMetrics) -> Self {
        Self {
            font,
            metrics,
            glyph_to_sprite_map: NodeMap::default(),
        }
    }

    /// `~TrueTypeFontCache`: free everything that was allocated for this font cache.
    pub(super) fn unload(self, fs: FontSize) {
        drop(self.glyph_to_sprite_map);
        reset_font_cache(fs);
        self.font.delete();
    }
}

/// `FontProviderManager::LoadFont(fs, FontType::TrueType)`: try loading a font.
pub(super) fn load_font(fs: FontSize) -> Option<TrueTypeFontCache> {
    #[cfg(feature = "freetype")]
    if let Some(font) = freetypefontcache::load_font(fs) {
        return Some(font);
    }
    let services = native_services()?;
    let mut metrics = FontMetrics::default();
    let font = (services.load_font)(fs, &raw mut metrics);
    (!font.is_null()).then(|| TrueTypeFontCache::new(UpperFont::Native(font), metrics))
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
        UpperFont::Native(_) => None,
    })?
}

/// `FontCache::Get(fs)->GetDrawGlyphShadow()`: do we need to draw a glyph shadow?
pub(crate) fn get_draw_glyph_shadow(fs: FontSize) -> bool {
    with_upper(fs, |_| ()).is_some() && fs == FontSize::FS_NORMAL && get_font_aa_state()
}

/// Bind the platform's table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_fontcache_bind(services: *const Services) {
    // The caller's contract: the table lives for the process.
    SERVICES.exchange(services);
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

/// `FontCache::GetOSHandle`: get the native OS font handle, if there is one, for the platform's
/// own layout.
#[cfg(any(windows, target_os = "macos"))]
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_font_os_handle(fs: FontSize) -> *const c_void {
    with_upper(fs, |cache| cache.font.get_os_handle()).unwrap_or(std::ptr::null())
}

#[cfg(test)]
mod tests {
    //! No other build machine than Windows runs a platform's font, and no original Windows build
    //! exists to compare with.
    use super::*;
    use crate::fontcache::spritefontcache::set_unicode_glyph;
    use crate::fontcache::{clear_font_caches, load_font_caches};
    use crate::gfx_type::{FontSizes, SpriteType};
    use crate::gfxinit::testing::{
        bind_blitters, install_default, record, record_layout_resets, select, take,
    };
    use crate::spritecache::{get_sprite, testing::set_sprite};

    /// A sprite character, and the sprite of it.
    const SPRITE_CHAR: u32 = 0xE280;
    const SPRITE: u32 = 5;

    extern "C" fn load_font(_: FontSize, metrics: *mut FontMetrics) -> *mut c_void {
        record("load");
        measure(metrics);
        std::ptr::without_provenance_mut(1)
    }
    extern "C" fn clear_font(_: *mut c_void, metrics: *mut FontMetrics) {
        record("clear");
        measure(metrics);
    }
    #[expect(unsafe_code, reason = "fills the caller's measures")]
    fn measure(metrics: *mut FontMetrics) {
        // SAFETY: The caller lends its measures for the call.
        unsafe { (*metrics).height = 12 };
    }
    extern "C" fn delete_font(_: *mut c_void) {
        record("delete");
    }
    extern "C" fn free_glyph(data: *mut c_void) {
        record(format!("free {}", data.addr()));
    }
    extern "C" fn map_char(_: *mut c_void, key: u32, allow_fallback: bool) -> GlyphID {
        if key == SPRITE_CHAR && allow_fallback {
            return spritefontcache::map_char_to_glyph(FontSize::FS_NORMAL, key);
        }
        key
    }
    #[expect(unsafe_code, reason = "fills the caller's width")]
    extern "C" fn render(_: *mut c_void, key: GlyphID, _: bool, width: *mut u8) -> *mut c_void {
        record(format!("render {key}"));
        // SAFETY: The caller lends its width for the call.
        unsafe { *width = 9 };
        std::ptr::without_provenance_mut(key as usize)
    }

    #[test]
    fn a_native_font_renders_once_and_frees_before_the_layout_is_reset() {
        const FS: FontSize = FontSize::FS_NORMAL;
        static TABLE: Services = Services {
            clear_font,
            delete_font,
            free_glyph,
            load_font,
            map_char_to_glyph: map_char,
            render_glyph: render,
            ..Services::TEST_TABLE
        };
        install_default();
        record_layout_resets();
        bind_blitters(false, false);
        select("8bpp-simple");
        SERVICES.exchange(&raw const TABLE);
        set_sprite(SPRITE, SpriteType::Font, 1, &[0; 8]);
        set_unicode_glyph(FS, SPRITE_CHAR, SPRITE);

        load_font_caches(FontSizes::from_element(FS));
        assert_eq!(take(), ["reset layout medium", "load"]);

        assert_eq!(get_glyph(FS, 7).addr(), 7);
        assert_eq!(get_glyph(FS, 7).addr(), 7);
        assert_eq!(get_glyph_width(FS, 7), 9);
        assert_eq!(take(), ["render 7"]);

        // The sprite font below draws a sprite character.
        let glyph = map_char_to_glyph(FS, SPRITE_CHAR, true);
        assert_eq!(glyph, SPRITE_GLYPH | SPRITE);
        assert_eq!(
            get_glyph(FS, glyph),
            get_sprite(SPRITE, SpriteType::Font).cast_const()
        );
        assert_eq!(take(), [""; 0]);

        clear_font_caches(FontSizes::from_element(FS));
        assert_eq!(take(), ["clear", "free 7", "reset layout medium"]);
        get_glyph(FS, 7);
        load_font_caches(FontSizes::from_element(FS));
        assert_eq!(
            take(),
            [
                "render 7",
                "reset layout medium",
                "free 7",
                "reset layout medium",
                "delete",
                "load"
            ]
        );
    }
}
