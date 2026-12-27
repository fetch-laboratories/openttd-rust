/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What no scenario reaches of a text box: marked text, which only the driver of Windows sends, and
//! the end of the game. The expected numbers are worked out from the original's `textbuf.cpp`, with
//! characters of 10 pixels. Each test has a process of its own.

use super::Textbuf;
use crate::fontcache::spritefontcache::set_unicode_glyph;
use crate::gfx_func::load_string_width_table;
use crate::gfx_type::{FontSize, FontSizes, SpriteType, WindowKeyCodes};
use crate::gfxinit::testing::install_default;
use crate::services_assert::isolate_test;
use crate::spritecache::testing::set_sprite;

/// Install a font in which each of these characters is 10 pixels wide.
pub(crate) fn install_font(characters: &str) {
    install_default();
    // Uniscribe asks for the language of a text.
    #[cfg(windows)]
    crate::language::testing::install_winlangid(0x0809);
    // A font sprite's height, width and offsets, and no pixels.
    let sprite: Vec<u8> = [1u16, 10, 0, 0]
        .into_iter()
        .flat_map(u16::to_ne_bytes)
        .collect();
    for (id, character) in (50..).zip(characters.chars()) {
        set_sprite(id, SpriteType::Font, 1, &sprite);
        set_unicode_glyph(FontSize::FS_NORMAL, character.into(), id);
    }
    load_string_width_table(FontSizes::from_element(FontSize::FS_NORMAL));
}

/// The text, its characters and pixels, the caret in bytes and pixels, and the mark: where it
/// begins and ends in bytes, and where it begins and how long it is in pixels.
type Seen = (Vec<u8>, [u16; 4], [u16; 4]);

fn seen(textbuf: &Textbuf) -> Seen {
    (
        textbuf.text().to_vec(),
        [
            textbuf.chars,
            textbuf.pixels,
            textbuf.caretpos,
            textbuf.caretxoffs,
        ],
        [
            textbuf.markpos,
            textbuf.markend,
            textbuf.markxoffs,
            textbuf.marklength,
        ],
    )
}

/// An input method marks what it composes, replaces it, and deletes it by an empty text.
#[test]
fn marked_text_is_replaced_where_it_stands() {
    install_font("abc?");
    let mut textbuf = Textbuf::new(20, u16::MAX);
    assert!(textbuf.insert_string(b"ab", false, None));
    textbuf.move_pos(WindowKeyCodes::WKC_LEFT);
    let expected = |text: &[u8], caret, mark| (text.to_vec(), caret, mark);
    assert_eq!(
        seen(&textbuf),
        expected(b"ab", [3, 20, 1, 10], [0, 0, 0, 0])
    );

    // The caret goes to the given place in the marked text.
    assert!(textbuf.insert_string(b"cc", true, Some(1)));
    let composed = expected(b"accb", [5, 40, 2, 20], [1, 3, 10, 29]);
    assert_eq!(seen(&textbuf), composed);

    // Without a place it stays before the marked text, where the deletion of the old one put it.
    assert!(textbuf.insert_string(b"a", true, None));
    let replaced = expected(b"aab", [4, 30, 1, 10], [1, 2, 10, 19]);
    assert_eq!(seen(&textbuf), replaced);

    // An empty text deletes the marked one, reports no change, and measures nothing anew.
    assert!(!textbuf.insert_string(b"", true, None));
    let deleted = expected(b"ab", [3, 30, 1, 10], [0, 0, 0, 0]);
    assert_eq!(seen(&textbuf), deleted);

    // What is composed in the end is inserted at the caret, which moves behind it.
    assert!(textbuf.insert_string(b"c", false, None));
    let inserted = expected(b"acb", [4, 30, 2, 20], [0, 0, 0, 0]);
    assert_eq!(seen(&textbuf), inserted);
}

/// A player's name with a tab, to which the original adds a typed letter: it saved `A?BZ`.
#[test]
fn a_control_character_becomes_a_question_mark() {
    install_font("ABZ?");
    let mut textbuf = Textbuf::new(20, u16::MAX);
    textbuf.assign(b"A\tB");
    assert_eq!(textbuf.text(), b"A?B");
    assert!(textbuf.insert_char('Z'.into()));
    assert_eq!(textbuf.text(), b"A?BZ");
}

/// The original cuts a text that is too long at an offset of the uncut text. That may be the end of
/// what it kept, but behind it nothing catches the exception.
#[test]
fn a_cut_behind_the_end_ends_the_game() {
    const WHAT: &str = if cfg!(windows) {
        "invalid string position"
    } else {
        "basic_string::erase: __pos (which is 4) > this->size() (which is 3)"
    };
    isolate_test!(isolate_test_terminates, WHAT);
    install_font("a\u{e9}?");
    let mut textbuf = Textbuf::new(4, u16::MAX);
    textbuf.assign("\u{e9}aa".as_bytes());
    assert_eq!(textbuf.text(), "\u{e9}a".as_bytes());
    textbuf.assign("\u{e9}aaa".as_bytes());
}
