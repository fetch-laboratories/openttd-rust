/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Pure-Rust fallback text-layout parity test against `OpenTTD` 15.3 (`text-layout-oracle.txt`),
//! running under default `cargo test --workspace` without ICU or `HarfBuzz` (#1777).

use super::{Layouter, get_char_at_position, get_char_pos_in_string};
use crate::control_codes::{
    SCC_BIGFONT, SCC_BLUE, SCC_MONOFONT, SCC_NORMALFONT, SCC_POP_COLOUR, SCC_PUSH_COLOUR, SCC_RED,
    SCC_TINYFONT, SCC_TRAIN, SCC_UP_ARROW, SCC_YELLOW,
};
use crate::fontcache::sprite_oracle_tests::{
    select_blitter, set_aa_and_clear, set_prefer_sprite_and_load, set_scale,
};
use crate::fontcache::{SPRITE_GLYPH, clear_font_caches, load_font_caches};
use crate::gfx_func::load_string_width_table;
use crate::gfx_type::{FontSize, FontSizes, font_size_to_name};
use crate::gfxinit::gfx_load_sprites;
use crate::oracle;
use crate::spritecache::test_fixtures::{
    digest_lines, install_full_loader, install_languages, install_test_baseset,
    read_language_by_isocode,
};
use crate::test_kit::TestDir;
use openttd_core::utf8;
use std::fmt::Write as _;

pub(super) const ORACLE: &str = include_str!("text-layout-oracle.txt");
pub(super) const HEBREW_MIXED: &str = "Train (\u{05E8}\u{05DB}\u{05D1}\u{05EA} 12) goes";

const UNLIMITED: &[i32] = &[i32::MAX];
const NARROW: &[i32] = &[i32::MAX, 90, 47, 20, 3, 90];
const WIDE: &[i32] = &[i32::MAX, 330, 260];

pub(super) struct SampleText {
    pub(super) name: &'static str,
    pub(super) text: Vec<u8>,
    pub(super) widths: &'static [i32],
}

fn encode_codes(codes: &[u32]) -> Vec<u8> {
    let mut out = Vec::new();
    for &c in codes {
        let encoded = utf8::encode(c);
        out.extend_from_slice(&encoded.bytes[..encoded.length]);
    }
    out
}

fn concat(parts: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for part in parts {
        out.extend_from_slice(part);
    }
    out
}

fn sample(name: &'static str, text: &[u8], widths: &'static [i32]) -> SampleText {
    SampleText {
        name,
        text: text.to_vec(),
        widths,
    }
}

fn formatted_sample_texts() -> [SampleText; 3] {
    let colours = concat(&[
        &encode_codes(&[SCC_RED]),
        b"red ",
        &encode_codes(&[SCC_PUSH_COLOUR, SCC_BLUE]),
        b"blue ",
        &encode_codes(&[SCC_POP_COLOUR]),
        b"red",
        &encode_codes(&[SCC_POP_COLOUR, SCC_YELLOW]),
        b"\nyellow",
    ]);
    let sizes = concat(&[
        b"ab",
        &encode_codes(&[SCC_TINYFONT]),
        b"small ",
        &encode_codes(&[SCC_BIGFONT]),
        b"big",
        &encode_codes(&[SCC_MONOFONT]),
        b" mono",
        &encode_codes(&[SCC_NORMALFONT]),
        b" x\ny",
    ]);
    let sprites = concat(&[
        b"x",
        &encode_codes(&[SCC_TRAIN]),
        b"y ",
        &encode_codes(&[SCC_UP_ARROW]),
        " \u{05E9}".as_bytes(),
        &encode_codes(&[SCC_TRAIN]),
        "\u{05DC}".as_bytes(),
    ]);
    [
        SampleText {
            name: "colours",
            text: colours,
            widths: NARROW,
        },
        SampleText {
            name: "sizes",
            text: sizes,
            widths: NARROW,
        },
        SampleText {
            name: "sprites",
            text: sprites,
            widths: NARROW,
        },
    ]
}

/// All 23 sample texts matching `Texts()` in `tools/simulation/text-layout-console.cpp`.
pub(super) fn sample_texts() -> Vec<SampleText> {
    let scripts = concat!(
        " \u{0946}\u{0939}\u{093F}\u{0928}\u{094D}\u{0926}\u{0940} ",
        "\u{0627}\u{0644}\u{0639}\u{0631}\u{0628}\u{064A}\u{0629} ",
        "\u{0420}\u{0443}\u{0441}\u{0441}\u{043A}\u{0438}\u{0439} English ",
        "\u{6F22}\u{5B75}\u{3068}\u{3072}\u{3089}\u{304C}\u{306A}\u{3068}",
        "\u{30AB}\u{30BF}\u{30AB}\u{30CA}",
        "\u{10400}\u{10401}\u{10402}\u{10403}",
    );
    let mut out = vec![
        sample("empty", b"", UNLIMITED),
        sample("blank-lines", b"\n\nab\n", NARROW),
        sample("latin", b"Office waffles fit, ab", NARROW),
        sample("spaces", b"a  b   ", NARROW),
        sample("one-word", b"Transportgesellschaft", NARROW),
        sample(
            "long",
            "Transportgesellschaften fahren \u{00FC}ber viele Br\u{00FC}cken und durch Tunnel (1950)"
                .as_bytes(),
            WIDE,
        ),
        sample(
            "hebrew",
            "\u{05E9}\u{05DC}\u{05D5}\u{05DD} \u{05E8}\u{05DB}\u{05D1}\u{05EA} \u{05EA}\u{05D7}\u{05E0}\u{05D4}"
                .as_bytes(),
            NARROW,
        ),
        sample("hebrew-mixed", HEBREW_MIXED.as_bytes(), NARROW),
        sample(
            "arabic",
            "\u{0642}\u{0637}\u{0627}\u{0631} \u{0645}\u{062D}\u{0637}\u{0629} \u{0645}\u{062F}\u{064A}\u{0646}\u{0629}"
                .as_bytes(),
            NARROW,
        ),
        sample(
            "arabic-joined",
            "\u{0633}\u{0645}\u{0633}\u{0645}".as_bytes(),
            UNLIMITED,
        ),
        sample(
            "arabic-ligature",
            "\u{0633}\u{0644}\u{0627}\u{0645} \u{0645}\u{062D}\u{0637}\u{0629}".as_bytes(),
            NARROW,
        ),
        sample(
            "arabic-marks",
            "\u{0645}\u{064F}\u{062F}\u{064E}\u{0631}\u{0651}\u{0650}\u{0633}\u{064E}\u{0629}"
                .as_bytes(),
            UNLIMITED,
        ),
        sample(
            "arabic-mixed",
            "Bus [\u{0645}\u{062D}\u{0637}\u{0629} 45] 7".as_bytes(),
            NARROW,
        ),
        sample(
            "thai",
            "\u{0E2A}\u{0E16}\u{0E32}\u{0E19}\u{0E35}\u{0E23}\u{0E16}\u{0E44}\u{0E1F} \u{0E19}\u{0E49}\u{0E33}"
                .as_bytes(),
            NARROW,
        ),
        sample(
            "thai-mixed",
            "Boat (\u{0E19}\u{0E49}\u{0E33}) 3 \u{0E40}\u{0E23}\u{0E37}\u{0E2D}".as_bytes(),
            NARROW,
        ),
        sample("scripts", scripts.as_bytes(), UNLIMITED),
        sample(
            "outside-first-plane",
            "A\u{1F682} b \u{10400}\u{10401} c".as_bytes(),
            NARROW,
        ),
    ];
    out.extend(formatted_sample_texts());
    out.extend([
        sample(
            "direction-marks",
            "a\u{200E}b \u{200F}\u{05E9}\u{05DC}\u{202B} c\u{202C} d".as_bytes(),
            NARROW,
        ),
        sample("malformed", b"a\x80\xC3 b\xE2\x82 c", NARROW),
        sample("surrogates", b"a\xED\xA0\x80b \xED\xB0\x80c", NARROW),
    ]);
    out
}

fn opt_offset(offset: Option<usize>) -> isize {
    offset.map_or(-1, usize::cast_signed)
}

/// Emit `LAYOUT text/line/run/clicks` lines matching `PrintLayout` in `text-layout-console.cpp`.
pub(super) fn print_layout(
    name: &str,
    text: &[u8],
    width: i32,
    fs: FontSize,
    out: &mut Vec<String>,
) {
    let layout = Layouter::new(text, width, fs);
    let (bw, bh) = layout.get_bounds();
    out.push(format!(
        "LAYOUT text {name} from {} within {width}: {} lines {bw}x{bh}",
        font_size_to_name(fs),
        layout.num_lines(),
    ));
    for line in layout.lines() {
        out.push(format!(
            "LAYOUT line width {} leading {} runs {}",
            line.width,
            line.leading,
            line.runs.len(),
        ));
        for run in &line.runs {
            let mut glyphs = String::new();
            for ((&ch, &glyph), &pos) in run
                .glyph_to_char
                .iter()
                .zip(&run.glyphs)
                .zip(&run.positions)
            {
                let _ = write!(
                    glyphs,
                    " {ch}:{glyph}@{},{},{}",
                    pos.left, pos.right, pos.top
                );
            }
            out.push(format!(
                "LAYOUT run {} colour {:X}{glyphs}",
                font_size_to_name(run.font.size),
                run.font.colour.to_underlying(),
            ));
        }
    }
    if layout.num_lines() < 2 {
        return;
    }
    let mut clicks = String::from("LAYOUT clicks");
    let limit = bw.cast_signed() + 4;
    for line_idx in 0..=layout.num_lines() {
        let mut x = -1_i32;
        while x <= limit {
            let _ = write!(
                clicks,
                " {}",
                opt_offset(layout.get_char_at_position(text, x, line_idx))
            );
            x += 5;
        }
    }
    out.push(clicks);
}

/// Emit `LAYOUT characters ...` matching `PrintCharacters` in `text-layout-console.cpp`.
fn print_characters(name: &str, text: &[u8], fs: FontSize, out: &mut Vec<String>) {
    let mut line = format!("LAYOUT characters {name} from {}", font_size_to_name(fs));
    for pos in 0..=text.len() {
        let p = get_char_pos_in_string(text, pos, fs);
        let _ = write!(line, " {},{},{}", p.left, p.right, p.top);
    }
    line.push_str(" at");
    let width = Layouter::new(text, i32::MAX, fs)
        .get_bounds()
        .0
        .cast_signed();
    for x in -1..=(width + 1) {
        let _ = write!(line, " {}", opt_offset(get_char_at_position(text, x, fs)));
    }
    out.push(line);
}

/// Run all 23 texts for `FS_NORMAL` and `FS_MONO` under `lang`, returning `(label, oracle_row)` pairs.
pub(super) fn collect_texts_for_lang(lang: &str, texts: &[SampleText]) -> Vec<(String, String)> {
    let mut rows = Vec::with_capacity(texts.len() * 2);
    for fs in [FontSize::FS_NORMAL, FontSize::FS_MONO] {
        let fs_name = font_size_to_name(fs);
        for sample in texts {
            let mut lines = Vec::new();
            for &width in sample.widths {
                print_layout(sample.name, &sample.text, width, fs, &mut lines);
            }
            let first_line = match sample.text.iter().position(|&b| b == b'\n') {
                Some(idx) => &sample.text[..idx],
                None => &*sample.text,
            };
            print_characters(sample.name, first_line, fs, &mut lines);
            let label = format!("{lang} {fs_name} {}", sample.name);
            rows.push((label.clone(), format!("{label} {}", digest_lines(&lines))));
        }
    }
    rows
}

/// Run `Cache`, `Long`, and `NoWidth`, returning the 3 `(label, oracle_row)` pairs.
pub(super) fn collect_extra() -> Vec<(String, String)> {
    let mut cache_lines = Vec::new();
    let cache_text = "Train (\u{05E8}\u{05DB}\u{05D1}\u{05EA} 9)".as_bytes();
    let mut print_cache = |when: &str| {
        for width in [i32::MAX, 60, i32::MAX] {
            print_layout(
                when,
                cache_text,
                width,
                FontSize::FS_NORMAL,
                &mut cache_lines,
            );
        }
    };
    print_cache("cache-before");
    read_language_by_isocode(b"he_IL");
    print_cache("cache-other-language");
    clear_font_caches(FontSizes::ALL);
    print_cache("cache-cleared");
    read_language_by_isocode(b"en_GB");
    set_aa_and_clear(false);
    print_cache("cache-without-anti-aliasing");
    set_scale(200);
    print_cache("cache-scaled");
    set_aa_and_clear(true);
    set_scale(100);
    print_cache("cache-after");

    let mut long_lines = Vec::new();
    set_scale(500);
    let mut overlong = vec![b'W'; 1100];
    overlong.extend_from_slice(&encode_codes(&[SCC_RED]));
    overlong.extend_from_slice(b"end");
    print_layout(
        "overlong",
        &overlong,
        i32::MAX,
        FontSize::FS_NORMAL,
        &mut long_lines,
    );
    for pos in [0, 900, 1099, overlong.len() - 1, overlong.len()] {
        let p = get_char_pos_in_string(&overlong, pos, FontSize::FS_NORMAL);
        long_lines.push(format!(
            "LAYOUT overlong character {pos} {},{},{}",
            p.left, p.right, p.top
        ));
    }
    for x in [0, 100, 32000, 32767, 32768, 40000] {
        long_lines.push(format!(
            "LAYOUT overlong at {x} {}",
            opt_offset(get_char_at_position(&overlong, x, FontSize::FS_NORMAL))
        ));
    }
    set_scale(100);

    let mut no_width_lines = Vec::new();
    clear_font_caches(FontSizes::ALL);
    print_layout(
        "no-width",
        b"seen here first",
        0,
        FontSize::FS_NORMAL,
        &mut no_width_lines,
    );

    vec![
        (
            "cache".to_owned(),
            format!("cache {}", digest_lines(&cache_lines)),
        ),
        (
            "long".to_owned(),
            format!("long {}", digest_lines(&long_lines)),
        ),
        (
            "no-width".to_owned(),
            format!("no-width {}", digest_lines(&no_width_lines)),
        ),
    ]
}

#[test]
fn fallback_text_layout_matches_pinned_original() {
    crate::services_assert::isolate_test!(isolate_test_record);
    let _loader = install_full_loader();
    let dir = TestDir::new();
    let _paths = install_test_baseset(&dir);
    install_languages(&dir, &["english", "hebrew"]);

    select_blitter("null");
    gfx_load_sprites();
    load_font_caches(FontSizes::ALL);
    select_blitter("32bpp-simple");
    set_scale(100);
    set_prefer_sprite_and_load(true);
    load_string_width_table(FontSizes::ALL);

    let texts = sample_texts();
    let mut sprite_rows = Vec::new();
    for lang in ["he_IL", "en_GB"] {
        read_language_by_isocode(lang.as_bytes());
        clear_font_caches(FontSizes::ALL);
        sprite_rows.extend(collect_texts_for_lang(lang, &texts));
    }
    let sprite_extra = collect_extra();

    // Anti-blindness checks for the fallback layouter: Hebrew letters map to glyph 0 in logical
    // order while ASCII characters map to sprite glyphs, and zero-width produces no lines.
    read_language_by_isocode(b"he_IL");
    clear_font_caches(FontSizes::ALL);
    let fallback_layout = Layouter::new(HEBREW_MIXED.as_bytes(), i32::MAX, FontSize::FS_MONO);
    let line = fallback_layout.lines().next().expect("fallback line");
    let pairs: Vec<(i32, u32)> = line
        .runs
        .iter()
        .flat_map(|r| {
            r.glyph_to_char
                .iter()
                .copied()
                .zip(r.glyphs.iter().copied())
        })
        .collect();
    let expected_sprite: Vec<bool> = HEBREW_MIXED
        .chars()
        .map(|c| !('\u{0590}'..='\u{05FF}').contains(&c))
        .collect();
    assert_eq!(
        pairs
            .iter()
            .map(|&(_, g)| g & SPRITE_GLYPH != 0)
            .collect::<Vec<_>>(),
        expected_sprite
    );
    let expected_chars: Vec<i32> =
        (0..i32::try_from(HEBREW_MIXED.chars().count()).expect("len")).collect();
    assert_eq!(
        pairs.iter().map(|&(c, _)| c).collect::<Vec<_>>(),
        expected_chars
    );
    clear_font_caches(FontSizes::ALL);
    assert_eq!(
        Layouter::new(b"seen here first", 0, FontSize::FS_NORMAL).num_lines(),
        0
    );

    let sections = oracle::parse(ORACLE);
    oracle::check(&sections, "fallback-texts", sprite_rows);
    oracle::check(&sections, "fallback-extra", sprite_extra);

    select_blitter("null");
    set_scale(-1);
}
