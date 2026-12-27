/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Lines and cursors of Uniscribe in the game's own fonts. The expected values are those of the C++
//! bodies on Windows Server 2022 and 2025, with English as the language.

use super::*;
use crate::control_codes::{SCC_BLUE, SCC_FIRST_FONT};
use crate::fontcache::SPRITE_GLYPH;
use crate::fontcache::spritefontcache::set_unicode_glyph;
use crate::fontcache::testing::load_file;
use crate::gfx_layout::Layouter;
use crate::gfx_type::{SpriteType, TextColour};
use crate::gfxinit::testing::{bind_blitters, install_default, select};
use crate::language::testing::install_winlangid;
use crate::spritecache::testing::set_sprite;

const FS: FontSize = FontSize::FS_NORMAL;

fn install() {
    install_default();
    // The width of a sprite font's glyph depends on whether the blitter can smooth.
    bind_blitters(false, false);
    select("8bpp-simple");
    install_winlangid(0x0809);
    for (fs, file, pixels) in [
        (FontSize::FS_NORMAL, "OpenTTD-Sans.ttf", 10),
        (FontSize::FS_SMALL, "OpenTTD-Small.ttf", 6),
        (FontSize::FS_LARGE, "OpenTTD-Serif.ttf", 18),
    ] {
        load_file(fs, file, pixels);
    }
}

/// The code that selects a font.
fn font_code(fs: FontSize) -> char {
    char::from_u32(SCC_FIRST_FONT + u32::try_from(fs.index()).unwrap()).unwrap()
}

/// Each line as its width, its height, and for each run its font and the characters of its glyphs.
fn lines(text: &str, width: i32) -> Vec<String> {
    let layout = Layouter::new(text.as_bytes(), width, FS);
    let lines = layout.lines().map(|line| {
        let runs = line.runs.iter().map(|run| {
            let characters: Vec<String> = run.glyph_to_char.iter().map(i32::to_string).collect();
            format!(" | {}: {}", run.font.size.index(), characters.join(" "))
        });
        format!(
            "{} {}{}",
            line.width,
            line.leading,
            runs.collect::<String>()
        )
    });
    lines.collect()
}

#[test]
fn a_line_breaks_at_a_space_or_inside_a_long_word() {
    install();
    // The space that a line breaks at is on neither line.
    assert_eq!(
        lines("The quick brown fox jumps over the lazy dog", 60),
        [
            "48 10 | 0: 0 1 2 3 4 5 6 7 8",
            "53 10 | 0: 10 11 12 13 14 15 16 17 18",
            "57 10 | 0: 20 21 22 23 24 25 26 27 28 29",
            "60 10 | 0: 31 32 33 34 35 36 37 38 39 40 41 42",
        ]
    );
    assert_eq!(
        lines("one   two   three", 20),
        [
            "18 10 | 0: 0 1 2",
            "14 10 | 0: 6 7",
            "6 10 | 0: 8",
            "15 10 | 0: 12 13 14",
            "12 10 | 0: 15 16",
        ]
    );
    let long: Vec<String> = lines("Supercalifragilisticexpialidocious", 40)
        .iter()
        .map(|line| line.split(' ').take(5).collect::<Vec<_>>().join(" "))
        .collect();
    assert_eq!(
        long,
        [
            "36 10 | 0: 0",
            "37 10 | 0: 6",
            "38 10 | 0: 14",
            "39 10 | 0: 22",
            "21 10 | 0: 30",
        ]
    );
}

#[test]
fn a_line_has_runs_for_fonts_directions_and_wide_characters() {
    install();
    let (small, large) = (font_code(FontSize::FS_SMALL), font_code(FontSize::FS_LARGE));
    assert_eq!(
        lines(&format!("size {small}small {large}large"), 60),
        [
            "43 10 | 0: 0 1 2 3 4 | 1: 5 6 7 8 9",
            "51 18 | 2: 11 12 13 14",
            "14 18 | 2: 15",
        ]
    );
    // Hebrew runs from right to left, also where the line breaks after it.
    assert_eq!(
        lines("abc \u{5e9}\u{5dc}\u{5d5}\u{5dd} def", 40),
        [
            "18 10 | 0: 0 1 2",
            "28 10 | 0: 7 6 5 4",
            "20 10 | 0: 8 9 10 11"
        ]
    );
    // U+1F682 is two UTF-16 units and one glyph.
    assert_eq!(lines("a\u{1F682}b", 60), ["16 10 | 0: 0 | 0: 1 | 0: 3"]);
}

#[test]
fn a_sprite_character_in_the_font_has_a_run_of_its_own() {
    install();
    let glyphs = |text: &str| -> Vec<Vec<GlyphID>> {
        let layout = Layouter::new(text.as_bytes(), i32::MAX, FS);
        let line = layout.lines().next().unwrap();
        line.runs.iter().map(|run| run.glyphs.to_vec()).collect()
    };
    assert_eq!(glyphs("a\u{E2A0}b"), [[68], [678], [69]]);
}

/// A character that the font lacks and the sprite font has is a sprite: its width is the
/// sprite's, and it stands in the middle of a line that is higher than the sprite font.
#[test]
fn a_sprite_character_the_font_lacks_is_drawn_by_the_sprite_font() {
    const SPRITE: u32 = 5;
    install();
    load_file(FS, "OpenTTD-Sans.ttf", 20);
    // A height and a width of 9.
    set_sprite(SPRITE, SpriteType::Font, 1, &[9, 0, 9, 0, 0, 0, 0, 0]);
    set_unicode_glyph(FS, 0xE2FF, SPRITE);
    assert_eq!(get_height(FS), 20);

    let layout = Layouter::new("a\u{E2FF}b".as_bytes(), i32::MAX, FS);
    let line = layout.lines().next().unwrap();
    let glyphs: Vec<_> = line.runs.iter().map(|run| run.glyphs.to_vec()).collect();
    assert_eq!(glyphs, [[68], [SPRITE_GLYPH | SPRITE], [69]]);
    let [before, sprite, after] = [0, 1, 2].map(|run| line.runs[run].positions[0]);
    assert_eq!(
        sprite,
        Position::new(sprite.left.into(), i32::from(sprite.left) + 8, 5)
    );
    assert_eq!((before.top, after.top), (0, 0));
    assert_eq!(
        (sprite.left, after.left),
        (before.right + 1, sprite.right + 1)
    );
    assert_eq!(line.width, i32::from(after.right) + 1);
}

/// Uniscribe refuses a text in a sprite font. The fallback then starts in the colour from before
/// that attempt.
#[test]
fn a_text_that_uniscribe_refuses_goes_to_the_fallback() {
    install();
    let blue = char::from_u32(SCC_BLUE).unwrap();
    let mono = font_code(FontSize::FS_MONO);
    let layout = Layouter::new(format!("x{blue}y{mono}z").as_bytes(), i32::MAX, FS);
    let line = layout.lines().next().unwrap();
    assert!(!line.is_utf16);
    let colours: Vec<_> = line.runs.iter().map(|run| run.font.colour).collect();
    let (first, second) = (TextColour::TC_INVALID, TextColour::TC_BLUE);
    assert_eq!(colours, [first, second, second]);
}

/// The stops after the start and before the end, by character and by word.
fn stops(text: &str) -> [Vec<usize>; 4] {
    let mut iterator = UniscribeStringIterator::default();
    iterator.set_string(text.as_bytes());
    let mut walk = |start: usize, what, is_forward: bool| {
        iterator.set_cur_position(start);
        let step = || {
            let pos = if is_forward {
                iterator.next(what)
            } else {
                iterator.prev(what)
            };
            (pos != END).then_some(pos)
        };
        std::iter::from_fn(step).collect::<Vec<_>>()
    };
    let (character, word) = (IterType::ITER_CHARACTER, IterType::ITER_WORD);
    [
        walk(0, character, true),
        walk(text.len(), character, false),
        walk(0, word, true),
        walk(text.len(), word, false),
    ]
}

#[test]
fn a_cursor_stops_at_characters_and_words() {
    install_winlangid(0x0809);
    for (text, characters, words) in [
        (
            "one   two   three",
            (0..=17).collect::<Vec<_>>(),
            vec![0, 6, 12, 17],
        ),
        (
            "abc \u{5e9}\u{5dc}\u{5d5}\u{5dd} def",
            vec![0, 1, 2, 3, 4, 6, 8, 10, 12, 13, 14, 15, 16],
            vec![0, 4, 12, 13, 16],
        ),
        ("a\u{1F682}b", vec![0, 1, 5, 6], vec![0, 1, 5, 6]),
        // An accent of its own belongs to the letter before it.
        (
            "e\u{301}a \u{e9} \u{1ec7}",
            vec![0, 3, 4, 5, 7, 8, 11],
            vec![0, 3, 5, 8, 11],
        ),
        ("", vec![0], vec![0]),
    ] {
        let backward = |stops: &[usize]| stops.iter().rev().skip(1).copied().collect::<Vec<_>>();
        assert_eq!(
            stops(text),
            [
                characters[1..].to_vec(),
                backward(&characters),
                words[1..].to_vec(),
                backward(&words),
            ],
            "{text:?}"
        );
    }
}

#[test]
fn a_position_inside_a_cluster_moves_to_its_start() {
    install_winlangid(0x0809);
    let mut iterator = UniscribeStringIterator::default();
    // Thai, whose vowels and marks belong to the consonant before them.
    let text = "\u{e2a}\u{e27}\u{e31}\u{e2a}";
    iterator.set_string(text.as_bytes());
    let positions: Vec<_> = (0..=text.len())
        .map(|pos| iterator.set_cur_position(pos))
        .collect();
    // A position inside a character is none, and gives the start.
    assert_eq!(positions, [0, 0, 0, 3, 0, 0, 3, 0, 0, 9, 0, 0, 12]);
}
