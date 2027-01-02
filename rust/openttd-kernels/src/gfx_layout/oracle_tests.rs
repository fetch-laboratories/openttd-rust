/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure-Rust ICU + `HarfBuzz` + `FreeType` text-layout parity test against `OpenTTD` 15.3
//! (`text-layout-oracle.txt`), replacing `tools/simulation/text-layout-console.cpp` (#1777).

use super::Layouter;
use super::fallback_oracle_tests::{
    HEBREW_MIXED, ORACLE, collect_extra, collect_texts_for_lang, sample_texts,
};
use crate::fontcache::sprite_oracle_tests::{
    select_blitter, set_prefer_sprite_and_load, set_scale,
};
use crate::fontcache::{SPRITE_GLYPH, clear_font_caches, load_font_caches, set_font};
use crate::gfx_func::load_string_width_table;
use crate::gfx_type::{FontSize, FontSizes};
use crate::gfxinit::gfx_load_sprites;
use crate::oracle;
use crate::spritecache::test_fixtures::{
    install_full_loader, install_languages, install_test_baseset, read_language_by_isocode,
    write_font_fixtures,
};
use crate::test_kit::TestDir;
use std::collections::HashSet;
use std::path::Path;

#[expect(
    unsafe_code,
    reason = "isolated single-threaded test process sets FONTCONFIG_FILE before Fontconfig init"
)]
fn set_fontconfig_env(conf: &Path, xdg_cache: &Path) {
    // SAFETY: Process-isolated test before any Fontconfig call or worker threads.
    unsafe {
        std::env::set_var("FONTCONFIG_FILE", conf);
        std::env::set_var("XDG_CACHE_HOME", xdg_cache);
    }
}

/// Anti-blindness checks from the retired `tools/simulation/fonts.py:check_layouts` (ICU path).
fn assert_icu_layout_invariants() {
    read_language_by_isocode(b"ar_EG");
    clear_font_caches(FontSizes::ALL);
    let joined_layout = Layouter::new(
        "\u{0633}\u{0645}\u{0633}\u{0645}".as_bytes(),
        i32::MAX,
        FontSize::FS_MONO,
    );
    let joined_run = &joined_layout.lines().next().expect("joined line").runs[0];
    let distinct_glyphs: HashSet<u32> = joined_run.glyphs.iter().copied().collect();
    assert_eq!(
        distinct_glyphs.len(),
        4,
        "two Arabic letters in four contextual forms"
    );
    assert!(
        joined_run.glyph_to_char[0] > *joined_run.glyph_to_char.last().expect("non-empty"),
        "Arabic run must be right-to-left"
    );

    let ligature_text = "\u{0633}\u{0644}\u{0627}\u{0645} \u{0645}\u{062D}\u{0637}\u{0629}";
    let ligature_layout = Layouter::new(ligature_text.as_bytes(), i32::MAX, FontSize::FS_MONO);
    assert_eq!(
        ligature_layout.lines().next().expect("ligature line").runs[0]
            .glyphs
            .len(),
        ligature_text.chars().count() - 1,
        "lam-alef ligature must fold two codepoints into one glyph"
    );

    read_language_by_isocode(b"en_GB");
    clear_font_caches(FontSizes::ALL);
    let broken = Layouter::new(b"Transportgesellschaft", 47, FontSize::FS_MONO);
    assert!(
        broken.num_lines() > 1 && broken.lines().all(|l| l.runs.len() == 1),
        "narrow word must break inside a single run"
    );
    let ltr_runs: Vec<i32> = Layouter::new(HEBREW_MIXED.as_bytes(), i32::MAX, FontSize::FS_MONO)
        .lines()
        .next()
        .expect("ltr line")
        .runs
        .iter()
        .map(|r| r.glyph_to_char[0])
        .collect();
    let mut ltr_sorted = ltr_runs.clone();
    ltr_sorted.sort_unstable();
    assert_ne!(ltr_runs, ltr_sorted, "runs must appear in visual order");

    read_language_by_isocode(b"he_IL");
    clear_font_caches(FontSizes::ALL);
    let rtl_runs: Vec<i32> = Layouter::new(HEBREW_MIXED.as_bytes(), i32::MAX, FontSize::FS_MONO)
        .lines()
        .next()
        .expect("rtl line")
        .runs
        .iter()
        .map(|r| r.glyph_to_char[0])
        .collect();
    assert_ne!(
        ltr_runs, rtl_runs,
        "RTL paragraph must differ from LTR paragraph"
    );
    clear_font_caches(FontSizes::ALL);
    assert_eq!(
        Layouter::new(b"seen here first", 0, FontSize::FS_NORMAL).num_lines(),
        0,
        "zero-width ICU layout must produce no lines"
    );
}

/// Anti-blindness checks from the retired `tools/simulation/fonts.py:check_layouts` (fallback path).
fn assert_fallback_layout_invariants() {
    read_language_by_isocode(b"he_IL");
    clear_font_caches(FontSizes::ALL);
    let fallback = Layouter::new(HEBREW_MIXED.as_bytes(), i32::MAX, FontSize::FS_MONO);
    let fb_pairs: Vec<(i32, u32)> = fallback
        .lines()
        .next()
        .expect("fallback line")
        .runs
        .iter()
        .flat_map(|r| {
            r.glyph_to_char
                .iter()
                .copied()
                .zip(r.glyphs.iter().copied())
        })
        .collect();
    assert_eq!(
        fb_pairs
            .iter()
            .map(|&(_, g)| g & SPRITE_GLYPH != 0)
            .collect::<Vec<_>>(),
        HEBREW_MIXED
            .chars()
            .map(|c| !('\u{0590}'..='\u{05FF}').contains(&c))
            .collect::<Vec<_>>(),
    );
    assert_eq!(
        fb_pairs.iter().map(|&(c, _)| c).collect::<Vec<_>>(),
        (0..i32::try_from(HEBREW_MIXED.chars().count()).expect("len")).collect::<Vec<_>>(),
    );
    clear_font_caches(FontSizes::ALL);
    assert_eq!(
        Layouter::new(b"seen here first", 0, FontSize::FS_NORMAL).num_lines(),
        0,
        "zero-width sprite layout must produce no lines"
    );
}

#[test]
fn icu_harfbuzz_and_fallback_text_layout_match_pinned_original() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    let conf = write_font_fixtures(&dir);
    set_fontconfig_env(&conf, &dir.path().join("xdg-cache"));
    install_languages(&dir, &["english", "hebrew", "arabic_egypt", "thai"]);

    select_blitter("null");
    gfx_load_sprites();
    load_font_caches(FontSizes::ALL);
    load_string_width_table(FontSizes::ALL);

    select_blitter("32bpp-simple");
    set_scale(100);
    set_prefer_sprite_and_load(false);
    let bitmap = dir.name("files/layout.bdf");
    set_font(FontSize::FS_MONO, &bitmap, 12);

    let texts = sample_texts();

    // ICU + HarfBuzz across all four languages.
    let mut icu_rows = Vec::new();
    for lang in ["he_IL", "ar_EG", "th_TH", "en_GB"] {
        read_language_by_isocode(lang.as_bytes());
        clear_font_caches(FontSizes::ALL);
        icu_rows.extend(collect_texts_for_lang(lang, &texts));
    }
    let icu_extra = collect_extra();
    assert_icu_layout_invariants();

    // Mixed mode: sprite fonts for small/medium/large + bitmap mono font.
    set_prefer_sprite_and_load(true);
    read_language_by_isocode(b"en_GB");
    clear_font_caches(FontSizes::ALL);
    let mixed_rows = collect_texts_for_lang("en_GB", &texts);

    // Pure sprite mode: preserve the retired mixed-to-sprite transition without refreshing
    // `_stringwidth_table` before clearing mono to sprite.
    set_font(FontSize::FS_MONO, b"", 0);
    let mut sprite_rows = Vec::new();
    for lang in ["he_IL", "en_GB"] {
        read_language_by_isocode(lang.as_bytes());
        clear_font_caches(FontSizes::ALL);
        sprite_rows.extend(collect_texts_for_lang(lang, &texts));
    }
    let sprite_extra = collect_extra();
    assert_fallback_layout_invariants();

    let sections = oracle::parse(ORACLE);
    oracle::check(&sections, "icu-texts", icu_rows);
    oracle::check(&sections, "icu-extra", icu_extra);
    oracle::check(&sections, "mixed-texts", mixed_rows);
    oracle::check(&sections, "sprite-texts", sprite_rows);
    oracle::check(&sections, "sprite-extra", sprite_extra);

    set_prefer_sprite_and_load(false);
    select_blitter("null");
    set_scale(-1);
}
