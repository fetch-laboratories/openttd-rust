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

use super::truetypefontcache::{GlyphEntry, TrueTypeFontCache, UpperFont};
use super::{
    FontMetrics, GlyphID, get_default_font_height, get_font_cache_font_name,
    get_font_cache_font_size, get_font_cache_sub_setting, spritefontcache,
};
use crate::bitmath_func::has_bit;
use crate::control_codes::{SCC_SPRITE_END, SCC_SPRITE_START};
use crate::debug::{Bytes, debug, format};
use crate::fileio_func::fio_find_full_path;
use crate::fileio_type::Subdirectory;
use crate::freetype::{self, Error, Face, c_str};
use crate::gfx_type::{FontSize, SpriteType, font_size_to_name};
use crate::gfxinit::{show_info, user_error};
use crate::services_assert::native_assert;
use crate::spritecache::encode_sprite;
use crate::spriteloader::{SpriteCollection, SpriteComponent, SpriteComponents};
use crate::string_func::is_printable;
use crate::zoom_func::scale_gui_trad;
use crate::zoom_type::ZoomLevel;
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
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original stores `FT_Pos` measures in an `int`"
    )]
    pub(super) fn set_font_size(self, fs: FontSize, metrics: &mut FontMetrics) {
        let pixels = if self.req_size == 0 {
            // Try to determine a good height based on the minimal height recommended by the font.
            let scaled_height = scale_gui_trad(get_default_font_height(fs));
            self.face
                .lowest_rec_ppem()
                .map_or(scaled_height, |lowest_rec_ppem| {
                    // Font height is minimum height plus the difference between the default
                    // height for this font size and the small size.
                    let small_height = scale_gui_trad(get_default_font_height(FontSize::FS_SMALL));
                    let diff = scaled_height - small_height;
                    // `clamp` is not used as `scaled_height` could be greater than
                    // `MAX_FONT_SIZE`, which is not permitted in `clamp`.
                    (i32::from(lowest_rec_ppem).min(MAX_FONT_MIN_REC_SIZE) + diff)
                        .max(scaled_height)
                        .min(MAX_FONT_SIZE)
                })
        } else {
            scale_gui_trad(self.req_size)
        };
        metrics.font_size = pixels;

        let selected = self
            .face
            .set_pixel_sizes(pixels.cast_unsigned())
            .or_else(|err| {
                // Find nearest size to that requested
                let heights = self.face.fixed_heights();
                // In pathetic cases one might get no fixed sizes at all.
                let Some((&(mut n), _)) = heights.split_first() else {
                    return Err(err);
                };
                let distance = |height: i32| pixels.wrapping_sub(height).wrapping_abs();
                let mut chosen = 0;
                // The original looks at every size but the last, and chooses the size after the one
                // it finds nearer.
                for (&height, next) in heights[..heights.len() - 1].iter().zip(1..) {
                    if distance(height) >= distance(n) {
                        continue;
                    }
                    n = height;
                    chosen = next;
                }

                // Don't use `FT_Set_Pixel_Sizes` here - it might give us another
                // error, even though the size is available (FS#5885).
                self.face.select_size(chosen)
            });

        if selected.is_ok() {
            let (ascender, descender) = self.face.size_metrics();
            metrics.ascender = (ascender >> 6) as i32;
            metrics.descender = (descender >> 6) as i32;
            metrics.height = metrics.ascender - metrics.descender;
        } else {
            // Both `FT_Set_Pixel_Sizes` and `FT_Select_Size` failed.
            debug!(
                fontcache,
                0, "Font size selection failed. Using FontCache defaults."
            );
        }
    }

    /// `InternalGetGlyph`, for a font with this `ascender`.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original's conversions to the fields of a sprite, whose size is checked, and to an 8-bit width"
    )]
    pub(super) fn internal_get_glyph(
        self,
        fs: FontSize,
        ascender: i32,
        key: GlyphID,
        aa: bool,
    ) -> GlyphEntry {
        let glyph = self.face.render_glyph(key, aa);

        // Despite requesting a normal glyph, `FreeType` may have returned a bitmap
        let aa = glyph.is_gray;

        // Add 1 scaled pixel for the shadow on the medium font. Our sprite must be at least 1x1 pixel
        let shadow = if fs == FontSize::FS_NORMAL {
            scale_gui_trad(1).cast_unsigned()
        } else {
            0
        };
        let width = glyph.width.wrapping_add(shadow).max(1);
        let height = glyph.rows.wrapping_add(shadow).max(1);

        // Limit glyph size to prevent overflows later on.
        if width > MAX_GLYPH_DIM || height > MAX_GLYPH_DIM {
            user_error(b"Font glyph is too large");
        }

        // `FreeType` has rendered the glyph, now we allocate a sprite and copy the image into it
        let mut spritecollection = SpriteCollection::default();
        let sprite = &mut spritecollection[ZoomLevel::Min];
        sprite.width = width as u16;
        sprite.height = height as u16;
        sprite.allocate_data(ZoomLevel::Min);
        sprite.colours = SpriteComponents::PALETTE;
        if aa {
            sprite.colours = sprite.colours.set(SpriteComponent::Alpha);
        }
        sprite.x_offs = glyph.left as i16;
        sprite.y_offs = ascender.wrapping_sub(glyph.top) as i16;

        let width = width as usize;
        let data = sprite.pixels_mut();
        // Whether the bit of a pixel is set in a row of a one-bit bitmap.
        let is_set = |row: &[u8], x: usize| has_bit(row[x / 8], (7 - x % 8) as u8);

        // Draw shadow for medium size
        if fs == FontSize::FS_NORMAL && !aa {
            let shadow = shadow as usize;
            for (y, row) in glyph.bitmap_rows().enumerate() {
                for x in 0..glyph.width as usize {
                    if is_set(row, x) {
                        let pixel = &mut data[shadow + x + (shadow + y) * width];
                        pixel.m = SHADOW_COLOUR;
                        pixel.a = 0xFF;
                    }
                }
            }
        }

        for (y, row) in glyph.bitmap_rows().enumerate() {
            for x in 0..glyph.width as usize {
                if if aa { row[x] > 0 } else { is_set(row, x) } {
                    let pixel = &mut data[x + y * width];
                    pixel.m = FACE_COLOUR;
                    pixel.a = if aa { row[x] } else { 0xFF };
                }
            }
        }

        GlyphEntry::new(
            encode_sprite(SpriteType::Font, &spritecollection),
            (glyph.advance >> 6) as u8,
        )
    }

    /// `MapCharToGlyph`; a sprite character that the face lacks is
    /// `spritefontcache::map_char_to_glyph`'s.
    pub(super) fn map_char_to_glyph(self, fs: FontSize, key: u32, allow_fallback: bool) -> GlyphID {
        native_assert!(is_printable(key));

        let glyph = self.face.get_char_index(key);

        if glyph == 0 && allow_fallback && (SCC_SPRITE_START..=SCC_SPRITE_END).contains(&key) {
            return spritefontcache::map_char_to_glyph(fs, key);
        }

        glyph
    }

    /// `GetFontName`.
    pub(super) fn get_font_name(self) -> Vec<u8> {
        [self.face.family_name().as_slice(), &self.face.style_name()].join(b", ".as_slice())
    }

    /// `GetOSHandle`: the address of the face in this value.
    pub(super) const fn get_os_handle(&self) -> *const c_void {
        (&raw const self.face).cast()
    }

    /// The font face associated with this font.
    #[cfg(feature = "harfbuzz")]
    pub(super) const fn face(self) -> Face {
        self.face
    }

    /// `FT_Done_Face`.
    pub(super) fn done(self) {
        self.face.done();
    }
}

/// The index within its file of the font that a search has found, which it leaves in the settings.
#[expect(unsafe_code, reason = "reads the index a font search points to")]
fn searched_index(fs: FontSize) -> i32 {
    // SAFETY: The settings are a static of the font caches' contract. Their handle is null, or
    // during a search the address of the index of `font_unix.rs`.
    unsafe {
        let os_handle = (*get_font_cache_sub_setting(fs)).os_handle;
        os_handle.cast::<i32>().as_ref().copied().unwrap_or(0)
    }
}

/// The face of the configured name, from the first of the places to look for it that has one.
fn open_face(fs: FontSize, font: &[u8]) -> Result<Face, Error> {
    // If font is an absolute path to a ttf, try loading that first.
    let face = Face::new(c_str(&[font, b"\0"].concat()), searched_index(fs)).or_else(|error| {
        // Check if font is a relative filename in one of our search-paths.
        let mut full_font = fio_find_full_path(Subdirectory::BASE_DIR, font);
        if full_font.is_empty() {
            return Err(error);
        }
        full_font.push(0);
        Face::new(c_str(&full_font), 0)
    });

    // Try loading based on font face name (OS-wide fonts).
    #[cfg(feature = "fontconfig")]
    let face = face.or_else(|_| crate::font_unix::get_font_by_face_name(font));

    face
}

/// Give a face its character map: the unicode one, or another if it has none.
fn select_charmap(face: Face) -> Result<(), Error> {
    // Attempt to select the unicode character map
    face.select_unicode_charmap().or_else(|error| {
        if error != Error::INVALID_CHAR_MAP_HANDLE {
            return Err(error);
        }
        // Try to pick a different character map instead. We default to
        // the first map, but platform_id 0 encoding_id 0 should also
        // be unicode (strange system...)
        let charmaps = face.charmaps();
        let found = charmaps
            .iter()
            .rfind(|&&(_, platform_id, encoding_id)| platform_id == 0 && encoding_id == 0)
            .unwrap_or_else(|| {
                charmaps
                    .first()
                    .expect("the original reads the first map of a face without any and crashes")
            });
        face.set_charmap(found.0)
    })
}

/// `FreeTypeFontCacheFactory::LoadFont`: loads the `FreeType` font.
///
/// First try to load the fontname as if it were a path. If that fails, try to resolve the filename
/// of the font using fontconfig, where the format is 'font family name' or 'font family name, font
/// style'.
pub(super) fn load_font(fs: FontSize) -> Option<TrueTypeFontCache> {
    let font_name = get_font_cache_font_name(fs);
    if font_name.is_empty() {
        return None;
    }

    if !freetype::is_initialized() {
        if freetype::init().is_err() {
            show_info(b"Unable to initialize FreeType, using sprite fonts instead");
            return None;
        }

        debug!(fontcache, 2, "Initialized");
    }

    let face = open_face(fs, &font_name).ok()?;
    let size = get_font_cache_font_size(fs);

    debug!(
        fontcache,
        2,
        "Requested '{}', using '{} {}'",
        Bytes(&font_name),
        Bytes(&face.family_name()),
        Bytes(&face.style_name())
    );

    if let Err(Error(error)) = select_charmap(face) {
        face.done();

        show_info(&format(format_args!(
            "Unable to use '{}' for {} font, FreeType reported error 0x{error:X}, using sprite font instead",
            Bytes(&font_name),
            font_size_to_name(fs)
        )));
        return None;
    }

    let font = FreeTypeFont {
        face,
        req_size: size.cast_signed(),
    };
    let mut metrics = FontMetrics::default();
    font.set_font_size(fs, &mut metrics);
    Some(TrueTypeFontCache::new(UpperFont::FreeType(font), metrics))
}

/// `FreeTypeFontCacheFactory::FindFallbackFont`: only Fontconfig knows the installed fonts.
#[cfg(feature = "fontconfig")]
pub(super) use crate::font_unix::font_config_find_fallback_font as find_fallback_font;

/// `FreeTypeFontCacheFactory::FindFallbackFont` without Fontconfig.
#[cfg(not(feature = "fontconfig"))]
pub(super) const fn find_fallback_font(
    _language_isocode: &[u8],
    _searcher: &crate::strings::MissingGlyphSearcher<'_>,
) -> bool {
    false
}
