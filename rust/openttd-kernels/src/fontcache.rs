/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The font caches (`fontcache.cpp`): the font settings, the fonts of the four font sizes, and
//! their loading and clearing.
//!
//! A size has a sprite font and at most one other font above it. Clearing clears only the current
//! font, so the sprite font below keeps the height of the interface scale it was last cleared at.
//!
//! Contract: everything here runs at startup or under the game-state mutex. The fonts are loaded
//! ([`load_font_caches`]) before any other function asks for one. Resetting the layout, looking up
//! or encoding a sprite and an error box can each ask for a font, so no borrow of the fonts lasts
//! longer than one [`with_caches`], which makes no such call. A font above the sprite font stays
//! loaded until [`load_font_caches`] or [`uninitialize_font_caches`] unloads it.

#[cfg(windows)]
pub(crate) mod font_win32;
#[cfg(feature = "freetype")]
pub(crate) mod freetypefontcache;
pub(crate) mod spritefontcache;
#[cfg(test)]
pub(crate) mod testing;
pub(crate) mod truetypefontcache;

use crate::blitter::{blitter_of, get_current_blitter};
#[cfg(any(windows, feature = "freetype"))]
use crate::fileio_func::fio_find_full_path;
#[cfg(any(windows, feature = "freetype"))]
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::gfx_layout::reset_font_cache;
use crate::gfx_type::{FontSize, FontSizes};
use crate::industrytype::NativeVec;
use crate::news_func::Sink;
use crate::owned_bytes;
use crate::services::ByteSpan;
use crate::services_assert::not_reached;
use spritefontcache::SpriteFontCache;
use std::ffi::c_void;
use truetypefontcache::TrueTypeFontCache;

/// Glyphs are characters from a font.
pub(crate) type GlyphID = u32;
/// `SPRITE_GLYPH`: the glyph is a sprite of the sprite font.
pub(crate) const SPRITE_GLYPH: GlyphID = 1 << 30;

crate::abi::shared_records! {
    fn abi_record;
    /// Settings for a single font.
    #[derive(Clone, Debug)]
    "FontCacheSubSetting" ["fontcache"] => pub struct FontCacheSubSetting {
        /// The name of the font, or path to the font.
        pub font: NativeVec<u8> => "RustVector<uint8_t>",
        /// The (requested) size of the font.
        pub size: u32,
        /// Optional native OS font info. Only valid during font search.
        pub os_handle: *const c_void,
    }
    /// Settings for the four different fonts.
    #[derive(Clone, Debug)]
    "FontCacheSettings" ["fontcache"] => pub struct FontCacheSettings {
        /// The smallest font; mostly used for zoomed out view.
        pub small: FontCacheSubSetting,
        /// The normal font size.
        pub medium: FontCacheSubSetting,
        /// The largest font; mostly used for newspapers.
        pub large: FontCacheSubSetting,
        /// The mono space font used for license/readme viewers.
        pub mono: FontCacheSubSetting,
        /// Whether to prefer the built-in sprite font over resizable fonts.
        pub prefer_sprite: bool,
        /// Whether to anti alias all font sizes.
        pub global_aa: bool,
    }
    /// The measures of one font.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    "FontMetrics" ["fontcache"] => pub struct FontMetrics {
        /// The height of the font.
        pub height: i32,
        /// The ascender value of the font.
        pub ascender: i32,
        /// The descender value of the font.
        pub descender: i32,
        /// The nominal font size of the font.
        pub font_size: i32,
    }
    /// The current font of a size, which C++ reads in place.
    #[derive(Clone, Copy, Debug)]
    "CurrentFont" ["fontcache"] => pub struct CurrentFont {
        /// Its measures.
        pub metrics: FontMetrics,
        /// Whether there is a font.
        pub is_loaded: bool,
        /// Whether the font cache has a parent: the font is not the sprite font.
        pub has_parent: bool,
    }
}

impl FontCacheSubSetting {
    /// The settings of a font that is not configured.
    const NONE: Self = Self {
        font: NativeVec::new(),
        size: 0,
        os_handle: std::ptr::null(),
    };

    /// `IsDefaultFont`: true iff the font is not configured and no fallback font data is present.
    #[cfg(any(windows, feature = "freetype"))]
    fn is_default_font(&self) -> bool {
        self.font.is_empty() && self.os_handle.is_null()
    }
}

/// `_fcsettings`.
#[unsafe(export_name = "_fcsettings")]
#[expect(unsafe_code, reason = "a static C++ reaches by its symbol")]
pub(crate) static FCSETTINGS: GameState<FontCacheSettings> = GameState::new(FontCacheSettings {
    small: FontCacheSubSetting::NONE,
    medium: FontCacheSubSetting::NONE,
    large: FontCacheSubSetting::NONE,
    mono: FontCacheSubSetting::NONE,
    prefer_sprite: false,
    global_aa: false,
});

/// `_current_fonts`: the current font of each size.
#[unsafe(export_name = "_current_fonts")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static CURRENT_FONTS: GameState<[CurrentFont; FontSize::FS_END.index()]> = GameState::new(
    [CurrentFont {
        metrics: FontMetrics {
            height: 0,
            ascender: 0,
            descender: 0,
            font_size: 0,
        },
        is_loaded: false,
        has_parent: false,
    }; _],
);

/// The fonts of one size: `FontCache::caches` with the chain of its parents.
struct SizeCaches {
    /// The sprite font.
    sprite: Option<SpriteFontCache>,
    /// The font above it, if there is one.
    upper: Option<TrueTypeFontCache>,
}

/// `FontCache::caches`: all the font caches.
static CACHES: GameState<[SizeCaches; FontSize::FS_END.index()]> = GameState::new(
    [const {
        SizeCaches {
            sprite: None,
            upper: None,
        }
    }; _],
);

/// Use the fonts of a size. `access` calls nothing that can ask for a font.
#[expect(unsafe_code, reason = "the one borrow of the module's static")]
fn with_caches<R>(fs: FontSize, access: impl FnOnce(&mut SizeCaches) -> R) -> R {
    // SAFETY: The module's contract; the borrow ends with `access`, which makes no such call.
    access(unsafe { &mut (*CACHES.get())[fs.index()] })
}

/// Use the font above the sprite font, if there is one, as [`with_caches`] does.
fn with_upper<R>(fs: FontSize, access: impl FnOnce(&mut TrueTypeFontCache) -> R) -> Option<R> {
    with_caches(fs, |caches| caches.upper.as_mut().map(access))
}

/// Show C++ the current font of a size.
#[expect(unsafe_code, reason = "a store to the static C++ reads")]
fn publish(fs: FontSize) {
    let font = with_caches(fs, |caches| {
        let metrics = caches
            .upper
            .as_ref()
            .map(|font| font.metrics)
            .or_else(|| caches.sprite.map(SpriteFontCache::metrics));
        CurrentFont {
            metrics: metrics.unwrap_or_default(),
            is_loaded: metrics.is_some(),
            has_parent: caches.upper.is_some(),
        }
    });
    // SAFETY: The module's contract; one store.
    unsafe { (*CURRENT_FONTS.get())[fs.index()] = font };
}

/// `FontCache::Get(fs)`: the measures of the current font of a size and which font it is.
#[expect(unsafe_code, reason = "a load of the module's static")]
fn current_font(fs: FontSize) -> CurrentFont {
    // SAFETY: The module's contract.
    unsafe { (*CURRENT_FONTS.get())[fs.index()] }
}

/// `FontCache::Get(fs)->GetHeight()`: get the height of the font.
#[must_use]
pub fn get_height(fs: FontSize) -> i32 {
    current_font(fs).metrics.height
}

/// `FontCache::Get(fs)->GetAscender()`: get the ascender value of the font.
pub(crate) fn get_ascender(fs: FontSize) -> i32 {
    current_font(fs).metrics.ascender
}

/// `FontCache::Get(fs)->GetFontSize()`: get the nominal font size of the font.
pub(crate) fn get_font_size(fs: FontSize) -> i32 {
    current_font(fs).metrics.font_size
}

/// `FontCache::Get(fs)->IsBuiltInFont()`: is this a built-in sprite font?
pub(crate) fn is_built_in_font(fs: FontSize) -> bool {
    !current_font(fs).has_parent
}

/// `FontCache::GetDefaultFontHeight`: default unscaled heights for the different sizes of fonts.
pub(crate) const fn get_default_font_height(fs: FontSize) -> i32 {
    const DEFAULT_FONT_HEIGHT: [i32; FontSize::FS_END.index()] = [10, 6, 18, 10];
    DEFAULT_FONT_HEIGHT[fs.index()]
}

/// `_fcsettings`, which a font search changes and restores.
pub(crate) const fn fcsettings() -> *mut FontCacheSettings {
    FCSETTINGS.get()
}

/// `_fcsettings.prefer_sprite`.
#[cfg(any(windows, feature = "freetype"))]
#[expect(unsafe_code, reason = "one load of a setting")]
#[must_use]
pub fn prefer_sprite() -> bool {
    // SAFETY: The module's contract.
    unsafe { (*fcsettings()).prefer_sprite }
}

/// `_fcsettings.prefer_sprite = value`.
#[cfg(any(windows, feature = "freetype"))]
#[expect(unsafe_code, reason = "one store of a setting")]
pub fn set_prefer_sprite(value: bool) {
    // SAFETY: The module's contract.
    unsafe { (*fcsettings()).prefer_sprite = value };
}

/// `_fcsettings.global_aa`.
#[cfg(any(windows, feature = "freetype"))]
#[expect(unsafe_code, reason = "one load of a setting")]
#[must_use]
pub fn global_aa() -> bool {
    // SAFETY: The module's contract.
    unsafe { (*fcsettings()).global_aa }
}

/// `_fcsettings.global_aa = value`.
#[cfg(any(windows, feature = "freetype"))]
#[expect(unsafe_code, reason = "one store of a setting")]
pub fn set_global_aa(value: bool) {
    // SAFETY: The module's contract.
    unsafe { (*fcsettings()).global_aa = value };
}

/// `GetFontCacheSubSetting`: get the settings of a given font size.
#[expect(unsafe_code, reason = "the address of a field of the module's static")]
pub(crate) fn get_font_cache_sub_setting(fs: FontSize) -> *mut FontCacheSubSetting {
    let settings = fcsettings();
    // SAFETY: The static lives for the process; no reference is made.
    unsafe {
        match fs {
            FontSize::FS_SMALL => &raw mut (*settings).small,
            FontSize::FS_NORMAL => &raw mut (*settings).medium,
            FontSize::FS_LARGE => &raw mut (*settings).large,
            FontSize::FS_MONO => &raw mut (*settings).mono,
            _ => not_reached(),
        }
    }
}

/// `GetFontAAState`: check if a glyph should be rendered with anti-aliasing.
#[expect(unsafe_code, reason = "one load of a setting")]
pub(crate) fn get_font_aa_state() -> bool {
    // AA is only supported for 32 bpp
    let kind = get_current_blitter().expect("a blitter is selected before a font is used");
    if blitter_of(kind).screen_depth() != 32 {
        return false;
    }

    // SAFETY: The module's contract.
    unsafe { (*fcsettings()).global_aa }
}

/// `GetFontCacheFontSize`: get the scalable font size to use for a `FontSize`.
#[cfg(any(windows, feature = "freetype"))]
#[expect(unsafe_code, reason = "reads the settings of a size")]
pub(crate) fn get_font_cache_font_size(fs: FontSize) -> u32 {
    // SAFETY: The module's contract; the borrow makes no call.
    let setting = unsafe { &*get_font_cache_sub_setting(fs) };
    if setting.is_default_font() {
        get_default_font_height(fs).cast_unsigned()
    } else {
        setting.size
    }
}

/// `GetDefaultTruetypeFont`: get name of default font file for a given font size.
#[cfg(any(windows, feature = "freetype"))]
fn get_default_truetype_font(fs: FontSize) -> &'static str {
    match fs {
        FontSize::FS_NORMAL => "OpenTTD-Sans.ttf",
        FontSize::FS_SMALL => "OpenTTD-Small.ttf",
        FontSize::FS_LARGE => "OpenTTD-Serif.ttf",
        FontSize::FS_MONO => "OpenTTD-Mono.ttf",
        _ => not_reached(),
    }
}

/// `GetDefaultTruetypeFontFile`: get path of default font file for a given font size.
#[cfg(any(windows, feature = "freetype"))]
fn get_default_truetype_font_file(fs: FontSize) -> Vec<u8> {
    // Find font file.
    fio_find_full_path(
        Subdirectory::BASESET_DIR,
        get_default_truetype_font(fs).as_bytes(),
    )
}

/// `GetFontCacheFontName`: get font to use for a given font size. If configured, the font name to
/// use, or the path of the default `TrueType` font if sprites are not preferred.
#[cfg(any(windows, feature = "freetype"))]
#[expect(unsafe_code, reason = "reads the settings")]
pub(crate) fn get_font_cache_font_name(fs: FontSize) -> Vec<u8> {
    // SAFETY: The module's contract; the borrows end before the file search.
    let (font, prefer_sprite) = unsafe {
        (
            (*get_font_cache_sub_setting(fs)).font.to_vec(),
            (*fcsettings()).prefer_sprite,
        )
    };
    if !font.is_empty() {
        return font;
    }
    if prefer_sprite {
        return Vec::new();
    }
    get_default_truetype_font_file(fs)
}

/// `FontCache::InitializeFontCaches`: initialise font caches with the base sprite font cache for
/// all sizes.
fn initialize_font_caches() {
    for fs in FontSizes::ALL.iter() {
        if with_caches(fs, |caches| caches.sprite.is_some()) {
            continue;
        }
        let font = SpriteFontCache::new(fs);
        with_caches(fs, |caches| caches.sprite = Some(font));
        publish(fs);
    }
}

/// Unload the font above the sprite font, if there is one.
fn unload_upper(fs: FontSize) {
    if let Some(font) = with_caches(fs, |caches| caches.upper.take()) {
        publish(fs);
        font.unload(fs);
    }
}

/// `FontCache::LoadFontCaches`: (re)initialize the font cache related things, i.e. load the
/// non-sprite fonts.
pub fn load_font_caches(fontsizes: FontSizes) {
    initialize_font_caches();

    for fs in fontsizes.iter() {
        reset_font_cache(fs);

        // Unload everything except the sprite font cache.
        unload_upper(fs);

        if let Some(font) = truetypefontcache::load_font(fs) {
            with_caches(fs, |caches| caches.upper = Some(font));
            publish(fs);
        }
    }
}

/// `FontCache::ClearFontCaches`: clear cached information for the specified font caches.
pub fn clear_font_caches(fontsizes: FontSizes) {
    for fs in fontsizes.iter() {
        if !truetypefontcache::clear_font_cache(fs) {
            reset_font_cache(fs);
            let font = SpriteFontCache::new(fs);
            with_caches(fs, |caches| caches.sprite = Some(font));
            publish(fs);
        }
    }
}

/// `FontCache::UninitializeFontCaches`: free everything allocated w.r.t. fonts.
pub(crate) fn uninitialize_font_caches() {
    for fs in FontSizes::ALL.iter() {
        unload_upper(fs);
        with_caches(fs, |caches| caches.sprite = None);
        publish(fs);
    }
}

/// The name of the current font of a size.
pub(crate) fn get_font_name(fs: FontSize) -> Vec<u8> {
    match with_upper(fs, |font| font.font) {
        Some(font) => font.get_font_name(),
        None => b"sprite".to_vec(),
    }
}

/// `SetFont` up to what the console's `font` then does with the windows: change the font of a size, and
/// return whether that changed anything.
#[expect(unsafe_code, reason = "reads and stores the settings")]
pub(crate) fn set_font(fontsize: FontSize, font: &[u8], size: u32) -> bool {
    let setting = get_font_cache_sub_setting(fontsize);
    // SAFETY: The module's contract; `font` is not the setting's own text, and the borrows make no
    // call.
    unsafe {
        let mut changed = false;

        if (*setting).font.as_slice() != font {
            owned_bytes::assign(&raw mut (*setting).font, ByteSpan::of(font));
            changed = true;
        }

        if (*setting).size != size {
            (*setting).size = size;
            changed = true;
        }

        if !changed {
            return false;
        }
    }

    if fontsize == FontSize::FS_MONO {
        load_font_caches(FontSizes::from_element(fontsize));
    } else {
        // Try to reload only the modified font.
        // SAFETY: As above.
        let backup = unsafe { (*fcsettings()).clone() };
        for fs in FontSizes::ALL.iter() {
            if fs == fontsize {
                continue;
            }
            let name = with_upper(fs, |font| font.font)
                .map_or_else(Vec::new, truetypefontcache::UpperFont::get_font_name);
            // SAFETY: As above.
            unsafe { (*get_font_cache_sub_setting(fs)).font = NativeVec::from_vec(name) };
        }
        crate::strings::check_for_missing_glyphs(None);
        // SAFETY: As above.
        unsafe { *fcsettings() = backup };
    }

    crate::gfx_func::load_string_width_table(FontSizes::from_element(fontsize));
    true
}

/// `FontCache::LoadFontCaches`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_load_font_caches(fontsizes: FontSizes) {
    load_font_caches(fontsizes);
}

/// `FontCache::ClearFontCaches`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_clear_font_caches(fontsizes: FontSizes) {
    clear_font_caches(fontsizes);
}

/// `FontCache::Get(fs)->GetFontName()`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_font_name(fs: FontSize, sink: Sink, target: *mut c_void) {
    let name = get_font_name(fs);
    sink(target, name.as_ptr(), name.len());
}
