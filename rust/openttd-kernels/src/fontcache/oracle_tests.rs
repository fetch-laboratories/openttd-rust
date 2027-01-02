/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure-Rust `FreeType` + Fontconfig font-cache parity tests against `OpenTTD` 15.3
//! (`fonts-oracle.txt`), replacing `tools/simulation/fonts-console.cpp` and `fonts.py` (#1777).

use super::sprite_oracle_tests::{
    EVERY, ORACLE, collect_widths, print_font_rows, select_blitter, set_aa_and_clear,
    set_prefer_sprite_and_load, set_scale,
};
use super::{clear_font_caches, get_font_name, load_font_caches, set_font};
use crate::blitter::{blitter_of, get_current_blitter};
use crate::console_cmds::{parse_font_args, reload_fallback_font};
use crate::debug::tests::{set_fontcache_level, take as take_debug};
use crate::font_unix::font_config_find_fallback_font;
use crate::fontconfig::{self, FC_FILE, FC_INDEX, FC_SLANT, FC_SPACING, FC_WEIGHT, Pattern};
use crate::freetype::c_str;
use crate::gfx_type::{FontSize, FontSizes};
use crate::gfxinit::gfx_load_sprites;
use crate::news_func::testing::{Effect, take as take_news};
use crate::oracle;
use crate::spritecache::test_fixtures::{
    digest_lines, install_full_loader, install_languages, install_test_baseset,
    read_language_by_isocode, repo_root, write_font_fixtures, write_probe_font_fixtures,
};
use crate::strings::{MissingGlyphSearcher, SearchedLines, check_for_missing_glyphs};
use crate::test_kit::TestDir;
use std::path::Path;

/// Codepoint ranges matching `FEW` in `tools/simulation/fonts-console.cpp`.
const FEW: &[(u32, u32, u32)] = &[
    (b'?' as u32, b'C' as u32, 1),
    (b'g' as u32, b'g' as u32, 1),
    (0xE9, 0xE9, 1),
    (0x5D0, 0x5D0, 1),
    (0x627, 0x627, 1),
    (0xE2A0, 0xE2A0, 1),
    (0xF8FF, 0xF8FF, 1),
];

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

/// Drive `console_cmds`'s shared `ConFont` argument parsing and fallback reload helpers.
fn run_font_cmd(target: FontSize, new_font: Option<&[u8]>, new_size: Option<u32>) {
    let size_text = new_size.map(|s| s.to_string());
    let mut args: Vec<&[u8]> = Vec::with_capacity(2);
    if let Some(font) = new_font {
        args.push(font);
    }
    if let Some(ref size) = size_text {
        args.push(size.as_bytes());
    }
    let (font, size) = parse_font_args(target, &args);
    set_font(target, &font, size);
    for fs in FontSizes::ALL.iter() {
        reload_fallback_font(fs);
    }
}

/// Drain `[fontcache:*]` debug lines and `FreeType` info lines, replacing `root/` with `<root>/`.
fn drain_debug(root_prefix: &str) -> Vec<String> {
    let mut out = Vec::new();
    for (cat, level, msg) in take_debug() {
        if cat == "fontcache" {
            let line = format!("[fontcache:{level}] {}", String::from_utf8_lossy(&msg));
            out.push(line.replace(root_prefix, "<root>/"));
        }
    }
    for call in crate::gfxinit::testing::take() {
        if let Some(info) = call.strip_prefix("info ")
            && info.contains("FreeType")
        {
            out.push(info.replace(root_prefix, "<root>/"));
        }
    }
    out
}

/// If `lines[start]` begins an `FcFontList` fallback probe block, return `(filename, end)`.
fn probe_block_at(lines: &[String], start: usize) -> Option<(&str, usize)> {
    let line = &lines[start];
    for folder in ["installed", "probe"] {
        let prefix = format!("[fontcache:2] Requested '<root>/{folder}/");
        if let Some(rest) = line.strip_prefix(&prefix)
            && let Some(end) = rest.find('\'')
        {
            let fname = &rest[..end];
            let font_path = format!("<root>/{folder}/{fname}");
            let req_prefix = format!("[fontcache:2] Requested '{font_path}'");
            let miss_prefix = format!("[fontcache:1] Font \"{font_path}\" misses");
            let mut j = start;
            while j < lines.len() && lines[j].starts_with(&req_prefix) {
                j += 1;
            }
            if j < lines.len() && lines[j].starts_with("[fontcache:0] Font is missing glyphs") {
                j += 1;
            }
            if j < lines.len() && lines[j].starts_with(&miss_prefix) {
                return Some((fname, j + 1));
            }
        }
    }
    None
}

/// Keep all non-pruned fallback probe blocks intact, sorting consecutive probe blocks
/// lexicographically to remove Fontconfig's path-hashed `FcFontList` iteration order
/// (matches `fonts_capture.py:_canonicalize_probe_blocks`).
fn canonicalize_probe_blocks(lines: &[String], pruned: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut pending: Vec<Vec<String>> = Vec::new();
    let flush = |out: &mut Vec<String>, pending: &mut Vec<Vec<String>>| {
        if !pending.is_empty() {
            pending.sort();
            for block in pending.drain(..) {
                out.extend(block);
            }
        }
    };
    let mut i = 0;
    while i < lines.len() {
        if let Some((fname, end)) = probe_block_at(lines, i) {
            if !pruned.contains(&fname) {
                pending.push(lines[i..end].to_vec());
            }
            i = end;
            continue;
        }
        flush(&mut out, &mut pending);
        out.push(lines[i].clone());
        i += 1;
    }
    flush(&mut out, &mut pending);
    out
}

fn canonicalize_debug_stage(stage: &str, lines: &[String]) -> Vec<String> {
    match stage {
        "arabic" | "text-arabic" | "probe-lang-en" | "probe-text-hebrew" | "probe-text-arabic" => {
            canonicalize_probe_blocks(lines, &[])
        }
        "hebrew" => canonicalize_probe_blocks(
            lines,
            &["OpenTTD-Small.ttf", "OpenTTD-Sans.ttf", "Copy-Dual.ttf"],
        ),
        "english" => canonicalize_probe_blocks(
            lines,
            &[
                "OpenTTD-Mono.ttf",
                "OpenTTD-Small.ttf",
                "OpenTTD-Sans.ttf",
                "Copy-Dual.ttf",
            ],
        ),
        "text-hebrew" => canonicalize_probe_blocks(
            lines,
            &[
                "Copy-Bold.ttf",
                "Copy-Regular.ttf",
                "Copy-Dual.ttf",
                "Copy-No-Weight.ttf",
            ],
        ),
        _ => lines.to_vec(),
    }
}

/// `SearchedLines` over a slice of UTF-8 text lines, matching `LineSearcher` in `fonts-console.cpp`.
#[derive(Debug)]
struct SliceLines<'a>(&'a [&'a [u8]]);

impl SearchedLines for SliceLines<'_> {
    fn any_line(&self, test: &mut dyn FnMut(&[u8]) -> bool) -> bool {
        self.0.iter().any(|line| test(line))
    }
}

type OracleRows = Vec<(String, String)>;

fn push_print(rows_out: &mut OracleRows, name: &str) {
    let idx = rows_out.len();
    let rows = print_font_rows(name, FEW);
    rows_out.push((
        format!("{idx} {name}"),
        format!("{idx} {name} {}", digest_lines(&rows)),
    ));
}

fn font_and_print(
    rows_out: &mut Vec<(String, String)>,
    fs: FontSize,
    name: &str,
    font: Option<&[u8]>,
    size: Option<u32>,
) {
    run_font_cmd(fs, font, size);
    push_print(rows_out, name);
}

fn run_default_fonts(rows_out: &mut Vec<(String, String)>) {
    for (fs, label) in [
        (FontSize::FS_NORMAL, "medium"),
        (FontSize::FS_SMALL, "small"),
        (FontSize::FS_LARGE, "large"),
        (FontSize::FS_MONO, "mono"),
    ] {
        font_and_print(rows_out, fs, label, Some(b""), Some(0));
    }
}

fn run_bitmaps(rows_out: &mut Vec<(String, String)>, fs: FontSize, label: &str, dir: &TestDir) {
    let specs: [(&str, &[u32]); 3] = [
        ("files/unicode.bdf", &[12, 0, 40]),
        ("files/own-encoding.bdf", &[12, 5]),
        ("files/strikes.ttf", &[1, 10, 12, 14, 16, 21, 24, 40, 60, 0]),
    ];
    for (file, sizes) in specs {
        let path = dir.name(file);
        for &requested in sizes {
            font_and_print(rows_out, fs, label, Some(&path), Some(requested));
        }
    }
}

fn record_debug_stage(debug_rows: &mut Vec<(String, String)>, stage: &str, root_prefix: &str) {
    let lines = drain_debug(root_prefix);
    // Every fallback search must skip slanted and no-slant ineligible copies.
    for line in &lines {
        assert!(
            !line.contains("Copy-Slanted.ttf") && !line.contains("Copy-No-Slant.ttf"),
            "ineligible font probed in stage {stage}: {line}"
        );
    }
    let canon = canonicalize_debug_stage(stage, &lines);
    debug_rows.push((
        stage.to_owned(),
        format!("{stage} {}", digest_lines(&canon)),
    ));
}

fn collect_font_sweeps() -> (OracleRows, OracleRows) {
    let mut sprite_fonts = Vec::new();
    let mut default_fonts = Vec::new();
    for prefer_sprite in [true, false] {
        set_prefer_sprite_and_load(prefer_sprite);
        for blitter in ["8bpp-simple", "32bpp-simple"] {
            select_blitter(blitter);
            for global_aa in [false, true] {
                set_aa_and_clear(global_aa);
                let is_brief = global_aa
                    && (prefer_sprite
                        || blitter_of(get_current_blitter().expect("blitter")).screen_depth()
                            != 32);
                for scale in [100, 125, 200, 300, 500] {
                    if is_brief && scale != 125 {
                        continue;
                    }
                    set_scale(scale);
                    let kind = if prefer_sprite { "sprite" } else { "default" };
                    let key = format!("{kind} {blitter} aa-{global_aa} {scale}");
                    let rows = print_font_rows(&key, EVERY);
                    let entry = (key.clone(), format!("{key} {}", digest_lines(&rows)));
                    if prefer_sprite {
                        sprite_fonts.push(entry);
                    } else {
                        default_fonts.push(entry);
                    }
                }
            }
        }
        set_scale(100);
    }
    (sprite_fonts, default_fonts)
}

fn collect_clearing_rows() -> Vec<(String, String)> {
    let mut clearing_rows = Vec::new();
    let mut push_clearing = |name: &str| {
        let rows = print_font_rows(name, FEW);
        clearing_rows.push((name.to_owned(), format!("{name} {}", digest_lines(&rows))));
    };
    set_prefer_sprite_and_load(true);
    set_scale(200);
    set_prefer_sprite_and_load(false);
    push_clearing("clearing loaded");
    set_scale(300);
    push_clearing("clearing scaled");
    set_prefer_sprite_and_load(true);
    push_clearing("clearing unloaded");
    clear_font_caches(FontSizes::REQUIRED);
    push_clearing("clearing cleared");
    set_prefer_sprite_and_load(false);
    set_scale(100);
    clear_font_caches(FontSizes::ALL);
    clearing_rows
}

struct FontCase<'a>(FontSize, &'static str, Option<&'a [u8]>, Option<u32>);

fn run_named_fonts(dir: &TestDir, print_rows: &mut OracleRows) {
    let mono = dir.name("installed/OpenTTD-Mono.ttf");
    let serif = dir.name("installed/OpenTTD-Serif.ttf");
    let sans = dir.name("installed/OpenTTD-Sans.ttf");
    let small = dir.name("installed/OpenTTD-Small.ttf");
    let trunc = dir.name("files/truncated.ttf");
    let text_ttf = dir.name("files/text.ttf");
    let missing_ttf = dir.name("files/no-such-file.ttf");

    let cases = [
        FontCase(FontSize::FS_NORMAL, "medium", Some(&serif), Some(14)),
        FontCase(FontSize::FS_NORMAL, "medium", None, Some(0)),
        FontCase(FontSize::FS_SMALL, "small", Some(&sans), Some(0)),
        FontCase(FontSize::FS_LARGE, "large", Some(&small), Some(0)),
        FontCase(
            FontSize::FS_LARGE,
            "large",
            Some(b"personal-font.ttf"),
            Some(20),
        ),
        FontCase(FontSize::FS_SMALL, "small", Some(b"OpenTTD Serif"), None),
        FontCase(
            FontSize::FS_SMALL,
            "small",
            Some(b"openttd SERIF,   regular"),
            Some(9),
        ),
        FontCase(
            FontSize::FS_NORMAL,
            "medium",
            Some(b"OpenTTD Serif,"),
            Some(11),
        ),
        FontCase(FontSize::FS_MONO, "mono", Some(&mono), None),
        FontCase(
            FontSize::FS_MONO,
            "mono",
            Some(b"Copy Dual, bold"),
            Some(12),
        ),
        FontCase(
            FontSize::FS_MONO,
            "mono",
            Some(b"OpenTTD Serif, Oblique"),
            None,
        ),
        FontCase(FontSize::FS_MONO, "mono", Some(b"No Such Font"), Some(0)),
        FontCase(FontSize::FS_MONO, "mono", Some(b", Bold"), None),
        FontCase(FontSize::FS_MONO, "mono", Some(&trunc), None),
        FontCase(FontSize::FS_MONO, "mono", Some(&text_ttf), None),
        FontCase(FontSize::FS_MONO, "mono", Some(&missing_ttf), None),
    ];
    for FontCase(fs, label, font, size) in cases {
        font_and_print(print_rows, fs, label, font, size);
    }
}

fn run_language_and_bitmap_stages(
    dir: &TestDir,
    root_prefix: &str,
    print_rows: &mut Vec<(String, String)>,
    widths_rows: &mut Vec<(String, String)>,
    debug_rows: &mut Vec<(String, String)>,
) {
    let mono = dir.name("installed/OpenTTD-Mono.ttf");

    // hebrew
    take_news();
    read_language_by_isocode(b"he_IL");
    check_for_missing_glyphs(None);
    push_print(print_rows, "hebrew-default");
    font_and_print(
        print_rows,
        FontSize::FS_NORMAL,
        "medium",
        Some(&mono),
        Some(10),
    );
    font_and_print(
        print_rows,
        FontSize::FS_SMALL,
        "small",
        Some(&mono),
        Some(10),
    );
    record_debug_stage(debug_rows, "hebrew", root_prefix);
    let hebrew_news = take_news();
    assert!(
        hebrew_news.iter().any(|e| matches!(
            e,
            Effect::ShowErrorMessage { summary_msg, .. }
            if summary_msg
                .windows(b"Using system fallback font instead.".len())
                .any(|w| w == b"Using system fallback font instead.")
        )),
        "expected fallback-used warning during hebrew search, got {hebrew_news:?}"
    );

    // arabic
    read_language_by_isocode(b"ar_EG");
    check_for_missing_glyphs(None);
    push_print(print_rows, "arabic");
    record_debug_stage(debug_rows, "arabic", root_prefix);
    let arabic_news = take_news();
    assert!(
        arabic_news.iter().any(|e| matches!(
            e,
            Effect::ShowErrorMessage { summary_msg, .. }
            if summary_msg
                .windows(b"to see how to solve this.".len())
                .any(|w| w == b"to see how to solve this.")
        )),
        "expected missing-glyph warning during arabic search, got {arabic_news:?}"
    );

    // bitmaps("medium") with AA on, then AA off, then widths bitmap
    run_bitmaps(print_rows, FontSize::FS_NORMAL, "medium", dir);
    record_debug_stage(debug_rows, "bitmaps-medium-aa-on", root_prefix);

    set_aa_and_clear(false);
    run_bitmaps(print_rows, FontSize::FS_NORMAL, "medium", dir);
    record_debug_stage(debug_rows, "bitmaps-medium-aa-off", root_prefix);

    set_aa_and_clear(true);
    widths_rows.extend(collect_widths("bitmap", true));
    record_debug_stage(debug_rows, "widths-bitmap", root_prefix);

    // english + default + mono
    read_language_by_isocode(b"en_GB");
    check_for_missing_glyphs(None);
    run_default_fonts(print_rows);
    font_and_print(print_rows, FontSize::FS_MONO, "mono", Some(&mono), Some(10));
    record_debug_stage(debug_rows, "english", root_prefix);
}

fn run_textfile_stages(
    root_prefix: &str,
    print_rows: &mut Vec<(String, String)>,
    debug_rows: &mut Vec<(String, String)>,
) {
    let text_cases: [(&str, Option<&[u8]>); 4] = [
        ("text-plain", None),
        ("text-code", Some("\u{E004}\u{05E9}".as_bytes())),
        (
            "text-hebrew",
            Some("\u{05E9}\u{05DC}\u{05D5}\u{05DD}".as_bytes()),
        ),
        (
            "text-arabic",
            Some("\u{0633}\u{0644}\u{0627}\u{0645}".as_bytes()),
        ),
    ];
    for (stage, extra) in text_cases {
        let mut lines: Vec<&[u8]> = vec![
            b"",
            b"plain text",
            "\u{200E}\u{E2A0} marks that no font needs".as_bytes(),
        ];
        if let Some(extra_line) = extra {
            lines.push(extra_line);
        }
        let searcher = SliceLines(&lines);
        check_for_missing_glyphs(Some(&searcher));
        push_print(print_rows, "text");
        if stage == "text-arabic" {
            run_default_fonts(print_rows);
        }
        record_debug_stage(debug_rows, stage, root_prefix);
    }
}

#[test]
fn freetype_fontconfig_and_fallbacks_match_pinned_original() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    let conf = write_font_fixtures(&dir);
    let xdg_cache = dir.path().join("xdg-cache");
    set_fontconfig_env(&conf, &xdg_cache);
    install_languages(&dir, &["english", "hebrew", "arabic_egypt"]);

    take_debug();
    crate::gfxinit::testing::take();
    set_fontcache_level(2);

    let root_prefix = format!("{}/", dir.path().to_string_lossy());
    let sections = oracle::parse(ORACLE);

    // Match OpenTTD startup before `fonts_scenario begin`: load sprites and initialize default fonts.
    select_blitter("null");
    gfx_load_sprites();
    load_font_caches(FontSizes::ALL);
    let startup_debug = drain_debug(&root_prefix);
    assert!(
        startup_debug
            .iter()
            .any(|l| l == "[fontcache:2] Initialized"),
        "FreeType initialization marker missing: {startup_debug:?}"
    );
    take_news();

    let mut debug_rows = Vec::new();
    select_blitter("32bpp-simple");
    set_scale(100);
    record_debug_stage(&mut debug_rows, "begin", &root_prefix);

    let (sprite_fonts, default_fonts) = collect_font_sweeps();
    record_debug_stage(&mut debug_rows, "fonts", &root_prefix);

    let clearing_rows = collect_clearing_rows();
    record_debug_stage(&mut debug_rows, "clearing", &root_prefix);

    let mut widths_rows = collect_widths("default", true);
    let mut print_rows = Vec::new();
    run_named_fonts(&dir, &mut print_rows);
    record_debug_stage(&mut debug_rows, "names", &root_prefix);

    widths_rows.extend(collect_widths("named", true));

    run_bitmaps(&mut print_rows, FontSize::FS_MONO, "mono", &dir);
    run_default_fonts(&mut print_rows);
    record_debug_stage(&mut debug_rows, "bitmaps-mono", &root_prefix);

    run_language_and_bitmap_stages(
        &dir,
        &root_prefix,
        &mut print_rows,
        &mut widths_rows,
        &mut debug_rows,
    );
    run_textfile_stages(&root_prefix, &mut print_rows, &mut debug_rows);

    select_blitter("null");
    set_scale(-1);
    record_debug_stage(&mut debug_rows, "end", &root_prefix);

    oracle::check(&sections, "sprite-fonts", sprite_fonts);
    oracle::check(&sections, "default-fonts", default_fonts);
    oracle::check(&sections, "clearing", clearing_rows);
    oracle::check(&sections, "widths", widths_rows);
    oracle::check(&sections, "print", print_rows);
    oracle::check(&sections, "debug", debug_rows);
}

fn check_probe_stage(
    rows: &mut OracleRows,
    stage: &str,
    root_prefix: &str,
    must_probe: &[&str],
    must_skip: &[&str],
) {
    let lines = drain_debug(root_prefix);
    for fname in must_probe {
        assert!(
            lines.iter().any(|l| l.contains(fname)),
            "expected {fname} to be probed in {stage}, got: {lines:?}"
        );
    }
    for fname in must_skip {
        assert!(
            lines.iter().all(|l| !l.contains(fname)),
            "ineligible {fname} was probed in {stage}, got: {lines:?}"
        );
    }
    let canon = canonicalize_debug_stage(stage, &lines);
    rows.push((
        stage.to_owned(),
        format!("{stage} {}", digest_lines(&canon)),
    ));
}

/// Verify 100%-exact Fontconfig fallback probe diagnostics (zero lines dropped) against pinned
/// `OpenTTD` 15.3 (`fonts-oracle.txt` `@@ probe-debug`). Every eligible missing-glyph font has
/// weight distance 0 while the unique winning font has weight distance 50, so every eligible font
/// is mathematically guaranteed to be probed regardless of `FcFontList` iteration order.
#[test]
fn fontconfig_fallback_probe_diagnostics_match_pinned_original() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    let conf = write_probe_font_fixtures(&dir);
    let xdg_cache = dir.path().join("xdg-cache");
    set_fontconfig_env(&conf, &xdg_cache);
    install_languages(&dir, &["english"]);

    take_debug();
    crate::gfxinit::testing::take();
    set_fontcache_level(2);

    select_blitter("null");
    gfx_load_sprites();
    load_font_caches(FontSizes::ALL);
    select_blitter("32bpp-simple");
    set_scale(100);
    let root_prefix = format!("{}/", dir.path().to_string_lossy());

    let mut rows = Vec::new();
    let prop_bdf = dir.name("probe/Probe-Missing-Prop.bdf");
    run_font_cmd(FontSize::FS_NORMAL, Some(&prop_bdf), Some(12));
    let _ = drain_debug(&root_prefix);
    read_language_by_isocode(b"en_GB");
    check_for_missing_glyphs(None);
    check_probe_stage(
        &mut rows,
        "probe-lang-en",
        &root_prefix,
        &[
            "Probe-Missing-Prop.bdf",
            "Probe-Missing-Dual.bdf",
            "Probe-Win.ttf",
        ],
        &[
            "Probe-Missing-Mono.bdf",
            "Probe-Slanted.ttf",
            "Probe-No-Slant.ttf",
        ],
    );

    let mono_bdf = dir.name("probe/Probe-Missing-Mono.bdf");
    run_font_cmd(FontSize::FS_MONO, Some(&mono_bdf), Some(12));
    let _ = drain_debug(&root_prefix);
    let text_stages: [(&str, &[u8]); 2] = [
        (
            "probe-text-hebrew",
            "\u{05E9}\u{05DC}\u{05D5}\u{05DD}".as_bytes(),
        ),
        (
            "probe-text-arabic",
            "\u{0633}\u{0644}\u{0627}\u{0645}".as_bytes(),
        ),
    ];
    for (stage, extra) in text_stages {
        let text_lines: [&[u8]; 4] = [
            b"",
            b"plain text",
            "\u{200E}\u{E2A0} marks that no font needs".as_bytes(),
            extra,
        ];
        let searcher = SliceLines(&text_lines);
        check_for_missing_glyphs(Some(&searcher));
        check_probe_stage(
            &mut rows,
            stage,
            &root_prefix,
            &[
                "Probe-Missing-Mono.bdf",
                "Probe-Missing-Dual.bdf",
                "Probe-Win.ttf",
            ],
            &[
                "Probe-Missing-Prop.bdf",
                "Probe-Slanted.ttf",
                "Probe-No-Slant.ttf",
            ],
        );
    }

    let sections = oracle::parse(ORACLE);
    oracle::check(&sections, "probe-debug", rows);
}

/// Verify the tie-breaking rule in `font_config_find_fallback_font`: when two fonts tie at
/// weight distance 0 (`FC_WEIGHT_NORMAL` = 80 and `FC_WEIGHT_MEDIUM` = 100), the later font
/// in `FcFontList` wins (`weight > best_weight` skips only strictly worse weights).
#[test]
fn font_config_tie_breaks_equal_weight_distance_toward_later_font() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    install_languages(&dir, &["english"]);

    let media = repo_root().join("media/baseset");
    let sans = std::fs::read(media.join("OpenTTD-Sans.ttf")).expect("OpenTTD-Sans.ttf");
    let serif = std::fs::read(media.join("OpenTTD-Serif.ttf")).expect("OpenTTD-Serif.ttf");
    dir.write("tie/Tie-Normal.ttf", &sans);
    dir.write("tie/Tie-Medium.ttf", &serif);

    let tie_dir = dir.path().join("tie");
    let f_normal = tie_dir.join("Tie-Normal.ttf");
    let f_medium = tie_dir.join("Tie-Medium.ttf");
    let conf = format!(
        "<?xml version=\"1.0\"?>\n\
         <fontconfig>\n\
         <dir>{}</dir>\n\
         <cachedir prefix=\"xdg\">fontconfig</cachedir>\n\
         <match target=\"scan\"><test name=\"file\"><string>{}</string></test>\
           <edit name=\"family\"><string>Tie Normal</string></edit>\
           <edit name=\"spacing\" mode=\"assign\"><int>100</int></edit>\
           <edit name=\"weight\" mode=\"assign\"><int>80</int></edit></match>\n\
         <match target=\"scan\"><test name=\"file\"><string>{}</string></test>\
           <edit name=\"family\"><string>Tie Medium</string></edit>\
           <edit name=\"spacing\" mode=\"assign\"><int>100</int></edit>\
           <edit name=\"weight\" mode=\"assign\"><int>100</int></edit></match>\n\
         </fontconfig>\n",
        tie_dir.to_string_lossy(),
        f_normal.to_string_lossy(),
        f_medium.to_string_lossy(),
    );
    dir.write("tie.conf", conf.as_bytes());
    set_fontconfig_env(&dir.path().join("tie.conf"), &dir.path().join("xdg-cache"));

    select_blitter("null");
    gfx_load_sprites();
    select_blitter("32bpp-simple");
    set_scale(100);
    load_font_caches(FontSizes::ALL);

    assert!(fontconfig::init(), "fontconfig init");
    let pat = Pattern::parse(c_str(b":lang=he\0"));
    let objects = [FC_FILE, FC_INDEX, FC_SPACING, FC_SLANT, FC_WEIGHT];
    let list = pat.font_list(&objects).expect("FcFontList");
    let files: Vec<Vec<u8>> = list
        .fonts()
        .filter_map(|font| font.get_string(FC_FILE).map(|s| s.to_bytes().to_vec()))
        .collect();
    assert_eq!(files.len(), 2, "expected both tie fonts in FcFontList");
    let expected_winner = files.last().expect("second font in FcFontList");
    let expected_name: &[u8] = if expected_winner.ends_with(b"Tie-Normal.ttf") {
        b"OpenTTD Sans, Bold"
    } else {
        b"OpenTTD Serif, Regular"
    };

    let lines: [&[u8]; 1] = ["\u{05E9}\u{05DC}\u{05D5}\u{05DD}".as_bytes()];
    let searcher = SliceLines(&lines);
    assert!(
        font_config_find_fallback_font(b"he_IL", MissingGlyphSearcher::Textfile(&searcher)),
        "expected fallback font for Hebrew"
    );
    assert_eq!(get_font_name(FontSize::FS_MONO), expected_name);
}

#[test]
fn oversized_glyph_ends_game_with_user_error() {
    crate::services_assert::isolate_test!(isolate_test_ends, 1, "Font glyph is too large");
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    install_languages(&dir, &["english"]);
    let conf = write_font_fixtures(&dir);
    set_fontconfig_env(&conf, &dir.path().join("xdg-cache"));

    select_blitter("null");
    gfx_load_sprites();
    select_blitter("32bpp-simple");
    set_scale(100);
    set_font(FontSize::FS_MONO, b"OpenTTD Serif", 600);
}

#[test]
fn nameless_font_terminates_with_null_string_pointer() {
    crate::services_assert::isolate_test!(isolate_test_terminates, "string pointer is null");
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    install_languages(&dir, &["english"]);
    let conf = write_font_fixtures(&dir);
    set_fontconfig_env(&conf, &dir.path().join("xdg-cache"));

    select_blitter("null");
    gfx_load_sprites();
    select_blitter("32bpp-simple");
    set_scale(100);
    let nameless = dir.name("files/nameless.ttf");
    set_font(FontSize::FS_MONO, &nameless, 10);
    let _ = get_font_name(FontSize::FS_MONO);
}
