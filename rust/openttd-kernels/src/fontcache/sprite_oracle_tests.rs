/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure-Rust sprite-font and width-table parity test against `OpenTTD` 15.3 (`fonts-oracle.txt`),
//! running under default `cargo test --workspace` without `FreeType` or Fontconfig (#1777).

use super::truetypefontcache::{
    get_draw_glyph_shadow, get_glyph, get_glyph_width, map_char_to_glyph,
};
use super::{
    clear_font_caches, current_font, get_font_name, load_font_caches, set_global_aa,
    set_prefer_sprite,
};
use crate::blitter::{BuildFeatures, blitter_of, get_current_blitter, select_blitter_with};
use crate::gfx_func::screen::{adjust_gui_zoom, set_gui_scale_cfg};
use crate::gfx_func::{get_character_width, get_digit_width, load_string_width_table};
use crate::gfx_type::{FontSizes, font_size_to_name};
use crate::gfxinit::gfx_load_sprites;
use crate::oracle;
use crate::spritecache::gfx_clear_sprite_cache;
use crate::spritecache::test_fixtures::{
    FNV_OFFSET, FNV_PRIME, digest_lines, install_full_loader, install_languages,
    install_test_baseset,
};
use crate::spritecache_type::Sprite;
use crate::strings::{get_param_max_digits, get_param_max_value};
use crate::test_kit::TestDir;
use std::fmt::Write as _;

pub(super) const ORACLE: &str = include_str!("fonts-oracle.txt");

/// Plain blitter build features covering `null`, `8bpp-simple`, and `32bpp-simple`.
const PLAIN: BuildFeatures = BuildFeatures {
    with_dedicated: false,
    with_opengl: false,
    with_sse: false,
};

/// Codepoint ranges matching `EVERY` in `tools/simulation/fonts-console.cpp`.
pub(super) const EVERY: &[(u32, u32, u32)] = &[
    (0x20, 0x7E, 1),
    (0xA0, 0xFF, 1),
    (0x10D, 0x10D, 1),
    (0x178, 0x178, 1),
    (0x300, 0x30F, 1),
    (0x391, 0x3C9, 1),
    (0x410, 0x44F, 1),
    (0x5D0, 0x5EA, 1),
    (0x627, 0x627, 1),
    (0x200E, 0x200F, 1),
    (0x2026, 0x2026, 1),
    (0x4E2D, 0x4E2D, 1),
    (0xE200, 0xE2FF, 5),
    (0xE2FF, 0xE300, 1),
    (0xF8FF, 0xF8FF, 1),
    (0x1F682, 0x1F682, 1),
];

/// Select blitter `name` and clear sprite/font caches, matching `SelectBlitter` in `fonts-console.cpp`.
pub(crate) fn select_blitter(name: &str) {
    assert!(
        select_blitter_with(PLAIN, name.as_bytes()).is_some(),
        "select blitter {name}"
    );
    gfx_clear_sprite_cache();
    clear_font_caches(FontSizes::ALL);
}

/// Set `_gui_scale_cfg` and call `adjust_gui_zoom(false)`, matching `SetScale`.
pub(crate) fn set_scale(scale: i32) {
    set_gui_scale_cfg(scale);
    let _ = adjust_gui_zoom(false);
}

/// Set `_fcsettings.prefer_sprite` and reload all font caches, matching `SetPreferSprite`.
pub(crate) fn set_prefer_sprite_and_load(prefer: bool) {
    set_prefer_sprite(prefer);
    load_font_caches(FontSizes::ALL);
}

/// Set `_fcsettings.global_aa` and clear all font caches, matching `SetAntiAliasing`.
pub(crate) fn set_aa_and_clear(aa: bool) {
    set_global_aa(aa);
    clear_font_caches(FontSizes::ALL);
}

/// FNV-1a over the `Sprite` header and simple-blitter pixels, matching `Digest` in `fonts-console.cpp`.
#[expect(
    unsafe_code,
    reason = "reads the encoded Sprite header and simple-blitter pixel payload"
)]
fn digest_sprite(sprite: *const Sprite) -> u64 {
    let mut value = FNV_OFFSET;
    let mut add = |byte: u8| {
        value = (value ^ u64::from(byte)).wrapping_mul(FNV_PRIME);
    };
    let pixel_size =
        if blitter_of(get_current_blitter().expect("blitter selected")).screen_depth() == 32 {
            6_usize
        } else {
            1_usize
        };
    // SAFETY: `get_glyph` returns a live `Sprite` followed by its simple-blitter pixel array.
    unsafe {
        let s = &*sprite;
        for number in [
            i32::from(s.width),
            i32::from(s.height),
            i32::from(s.x_offs),
            i32::from(s.y_offs),
        ] {
            let [lo, hi, _, _] = number.to_le_bytes();
            add(lo);
            add(hi);
        }
        let len = pixel_size * usize::from(s.width) * usize::from(s.height);
        let data = sprite.add(1).cast::<u8>();
        for i in 0..len {
            add(*data.add(i));
        }
    }
    value
}

/// Render all `FONTS <name> size ...` and `FONTS <name> char ...` lines matching `Print`.
pub(super) fn print_font_rows(name: &str, ranges: &[(u32, u32, u32)]) -> Vec<String> {
    let mut lines = Vec::new();
    for fs in FontSizes::ALL.iter() {
        let cf = current_font(fs);
        let raw_name = get_font_name(fs);
        let font_name = String::from_utf8_lossy(&raw_name);
        lines.push(format!(
            "FONTS {name} size {} \"{font_name}\" {} {} {} {} shadow {} parent {}",
            font_size_to_name(fs),
            cf.metrics.font_size,
            cf.metrics.height,
            cf.metrics.ascender,
            cf.metrics.descender,
            get_draw_glyph_shadow(fs),
            cf.has_parent,
        ));
    }
    for &(first, last, step) in ranges {
        let mut c = first;
        while c <= last {
            let mut line = format!("FONTS {name} char {c:X}");
            for fs in FontSizes::ALL.iter() {
                let glyph = map_char_to_glyph(fs, c, true);
                let width = if c.is_multiple_of(2) {
                    get_glyph_width(fs, glyph)
                } else {
                    0
                };
                let digest = digest_sprite(get_glyph(fs, glyph));
                let _ = write!(
                    line,
                    " | {glyph} {} {width} {} {digest:016x}",
                    map_char_to_glyph(fs, c, false),
                    get_glyph_width(fs, glyph),
                );
            }
            lines.push(line);
            c += step;
        }
    }
    lines
}

/// Run `Widths(name)` and return `(input_label, oracle_row)` pairs for scales 100 and 300.
pub(super) fn collect_widths(name: &str, include_name_prefix: bool) -> Vec<(String, String)> {
    let mut rows = Vec::with_capacity(8);
    for scale in [100, 300] {
        set_scale(scale);
        load_string_width_table(FontSizes::ALL);
        for fs in FontSizes::ALL.iter() {
            let fs_name = font_size_to_name(fs);
            let mut line = format!("FONTS widths {name} {scale} {fs_name}");
            for c in 0x20_u32..0x120 {
                let _ = write!(line, " {}", get_character_width(fs, c));
            }
            let _ = write!(line, " digit {} digits", get_digit_width(fs));
            for count in [0_u32, 1, 2, 3, 10, 19, 20, 21] {
                let _ = write!(line, " {}", get_param_max_digits(count, fs));
            }
            line.push_str(" values");
            for value in [0_u64, 9, 10, 12345, u64::MAX] {
                let _ = write!(
                    line,
                    " {} {}",
                    get_param_max_value(value, 0, fs),
                    get_param_max_value(value, 4, fs),
                );
            }
            let digest = digest_lines(&[line]);
            let row = if include_name_prefix {
                format!("{name} {scale} {fs_name} {digest}")
            } else {
                format!("{scale} {fs_name} {digest}")
            };
            rows.push((format!("{name} {scale} {fs_name}"), row));
        }
    }
    set_scale(100);
    rows
}

#[test]
fn sprite_fonts_and_widths_match_pinned_original() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    install_languages(&dir, &["english"]);

    select_blitter("null");
    gfx_load_sprites();
    load_font_caches(FontSizes::ALL);
    load_string_width_table(FontSizes::ALL);
    select_blitter("32bpp-simple");
    set_scale(100);
    set_prefer_sprite_and_load(true);

    let sections = oracle::parse(ORACLE);

    let sprite_widths = collect_widths("sprite", false);
    oracle::check(&sections, "sprite-widths", sprite_widths);

    let mut sprite_fonts = Vec::new();
    for blitter in ["8bpp-simple", "32bpp-simple"] {
        select_blitter(blitter);
        for global_aa in [false, true] {
            set_aa_and_clear(global_aa);
            for scale in [100, 125, 200, 300, 500] {
                if global_aa && scale != 125 {
                    continue;
                }
                set_scale(scale);
                let key = format!("sprite {blitter} aa-{global_aa} {scale}");
                let rows = print_font_rows(&key, EVERY);
                sprite_fonts.push((key.clone(), format!("{key} {}", digest_lines(&rows))));
            }
        }
    }
    oracle::check(&sections, "sprite-fonts", sprite_fonts);

    select_blitter("null");
    set_scale(-1);
}
