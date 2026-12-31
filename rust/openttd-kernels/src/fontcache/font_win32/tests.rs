/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! A font of Windows from a file. The expected values are those of the C++ bodies on Windows Server
//! 2022 and 2025.

use super::*;
use crate::fontcache::testing::{load_file, set_global_aa};
use crate::fontcache::truetypefontcache::{get_glyph, get_glyph_width, map_char_to_glyph};
use crate::fontcache::{SPRITE_GLYPH, clear_font_caches, get_ascender, get_font_name, get_height};
use crate::gfx_layout::Layouter;
use crate::gfx_layout::testing::{cached_paragraphs, observe_resets};
use crate::gfx_type::{FontSizes, SpriteType};
use crate::gfxinit::testing::{bind_blitters, install_default, record, select, take};
use crate::language::testing::install_winlangid;
use crate::palette::gfx_init_palettes;
use crate::spritecache::get_sprite;
use crate::spritecache::testing::{live_data, set_sprite};
use crate::string_uniscribe::has_script_cache;

const FS: FontSize = FontSize::FS_NORMAL;
/// The glyph of `a` in the font.
const GLYPH: GlyphID = 68;

fn install() {
    install_default();
    bind_blitters(false, false);
    select("32bpp-simple");
    // The blitter stores the colours of the palette with each pixel.
    gfx_init_palettes();
    load_file(FS, "OpenTTD-Sans.ttf", 10);
}

/// The size and the place of a glyph's sprite, and FNV-1a over them and its pixels.
#[expect(unsafe_code, reason = "reads the encoded sprite")]
fn digest(key: GlyphID) -> ([i32; 4], u64) {
    let sprite = get_glyph(FS, key);
    // SAFETY: The font keeps the sprite, and 32bpp-simple stores six bytes for each pixel behind
    // the header.
    let (header, pixels) = unsafe {
        let header = &*sprite;
        let size = 6 * usize::from(header.width) * usize::from(header.height);
        (
            header,
            std::slice::from_raw_parts(sprite.add(1).cast::<u8>(), size),
        )
    };
    let place = [
        i32::from(header.width),
        i32::from(header.height),
        i32::from(header.x_offs),
        i32::from(header.y_offs),
    ];
    let bytes = place
        .iter()
        .flat_map(|number| number.to_le_bytes().into_iter().take(2));
    let value = bytes
        .chain(pixels.iter().copied())
        .fold(0xCBF2_9CE4_8422_2325_u64, |value, byte| {
            (value ^ u64::from(byte)).wrapping_mul(0x100_0000_01B3)
        });
    (place, value)
}

#[test]
fn a_font_from_a_file_has_its_measures_and_glyphs() {
    install();
    assert_eq!(get_font_name(FS), b"OpenTTD Sans");
    assert_eq!((get_height(FS), get_ascender(FS)), (10, 8));

    assert_eq!(map_char_to_glyph(FS, u32::from(b'a'), true), GLYPH);
    assert_eq!(map_char_to_glyph(FS, 0x4E2D, true), 0);
    assert_eq!(digest(GLYPH), ([6, 7, 0, 2], 0x06ba_14c9_277e_c9ae));
    assert_eq!(get_glyph_width(FS, GLYPH), 6);

    set_global_aa();
    clear_font_caches(FontSizes::from_element(FS));
    assert_eq!(digest(GLYPH), ([6, 7, 0, 2], 0x366a_20d1_64b6_e0da));
    assert_eq!(get_glyph_width(FS, GLYPH), 6);
}

#[test]
fn a_glyph_is_made_once_and_a_sprite_character_is_the_sprite_fonts() {
    /// A sprite character that the font lacks, and the sprite of it.
    const SPRITE_CHAR: u32 = 0xE2FF;
    const SPRITE: u32 = 5;
    install();
    let glyph = get_glyph(FS, GLYPH);
    assert_eq!(get_glyph(FS, GLYPH), glyph);

    set_sprite(SPRITE, SpriteType::Font, 1, &[0; 8]);
    spritefontcache::set_unicode_glyph(FS, SPRITE_CHAR, SPRITE);
    let key = map_char_to_glyph(FS, SPRITE_CHAR, true);
    assert_eq!(key, SPRITE_GLYPH | SPRITE);
    assert_eq!(map_char_to_glyph(FS, SPRITE_CHAR, false), 0);
    assert_eq!(
        get_glyph(FS, key),
        get_sprite(SPRITE, SpriteType::Font).cast_const()
    );
}

/// The name of the font that is loaded.
fn font_name() -> String {
    String::from_utf8(get_font_name(FS)).unwrap()
}

/// What is left of the font: glyphs, paragraphs, and whether Uniscribe has cached it.
fn left() -> (isize, usize, bool) {
    (live_data(), cached_paragraphs(), has_script_cache(FS))
}

/// A reset finds the glyphs freed, and frees the lines and what Uniscribe holds of the font. The
/// font goes only after that.
#[test]
fn the_glyphs_go_before_the_layout_and_both_go_with_the_font() {
    let use_font = || {
        get_glyph(FS, GLYPH);
        let _ = Layouter::new(b"abc", i32::MAX, FS);
        assert_eq!(left(), (1, 1, true));
    };
    observe_resets(|_| record(format!("{:?} {}", left(), font_name())));
    install();
    install_winlangid(0x0809);
    take();

    use_font();
    clear_font_caches(FontSizes::from_element(FS));
    assert_eq!(take(), ["(0, 0, false) OpenTTD Sans"]);

    use_font();
    load_file(FS, "OpenTTD-Serif.ttf", 0);
    // The first reset is `LoadFontCaches`' own, and the other two are those of the destructors.
    assert_eq!(
        take(),
        [
            "(1, 0, false) OpenTTD Sans",
            "(0, 0, false) sprite",
            "(0, 0, false) sprite"
        ]
    );
    // The automatic size of this font.
    assert_eq!((get_height(FS), get_ascender(FS)), (12, 9));
}

#[test]
fn a_missing_file_is_named_and_the_system_chooses_a_font() {
    install_default();
    load_file(FS, "nothere.ttf", 12);
    let calls = take();
    assert_eq!(calls.len(), 1);
    // No path in a failure.
    assert!(calls[0].starts_with("info Unable to load file '"));
    assert!(
        calls[0].ends_with(
            "nothere.ttf' for medium font, using default windows font selection instead"
        )
    );
    assert_ne!(get_font_name(FS), b"sprite");
}
