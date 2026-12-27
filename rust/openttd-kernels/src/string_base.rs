/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `string_base.h`: the text cursor of `string.cpp`, over characters and words.
//!
//! A C++ class of the same name forwards to [`StringIterator`]. A C++ caller holds its iterator
//! alone, so no two calls on it overlap.

use crate::services::ByteSpan;
use crate::services_assert::not_reached;
#[cfg(feature = "icu-i18n")]
use crate::string_func::utf8_view;
use crate::string_func::{char_at, is_whitespace};
use crate::utf8;

/// `StringIterator::IterType`: type of the iterator.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IterType(u8);
impl IterType {
    /// Iterate over characters (or more exactly grapheme clusters).
    pub const ITER_CHARACTER: Self = Self(0);
    /// Iterate over words.
    pub const ITER_WORD: Self = Self(1);
}

/// `StringIterator::END`: sentinel to indicate end-of-iteration.
pub(crate) const END: usize = usize::MAX;

/// The virtual functions of `StringIterator`. Positions are in bytes.
pub(crate) trait Iterate {
    /// `SetString`: set a new iteration string. Must also be called if the string contents
    /// changed. The cursor is reset to the start of the string.
    fn set_string(&mut self, s: &[u8]);
    /// `SetCurPosition`: change the current string cursor. `pos` has to be inside the current
    /// string. Returns the actual new cursor position at the next valid character boundary.
    fn set_cur_position(&mut self, pos: usize) -> usize;
    /// `Next`: advance the cursor by one iteration unit. Returns the new cursor position or
    /// [`END`] if the cursor is already at the end of the string.
    fn next(&mut self, what: IterType) -> usize;
    /// `Prev`: move the cursor back by one iteration unit. Returns the new cursor position or
    /// [`END`] if the cursor is already at the start of the string.
    fn prev(&mut self, what: IterType) -> usize;
}

/// `IcuStringIterator`: string iterator using ICU as a backend.
#[cfg(feature = "icu-i18n")]
struct IcuStringIterator {
    /// ICU iterator for characters.
    char_itr: crate::icu::BreakIterator,
    /// ICU iterator for words.
    word_itr: crate::icu::BreakIterator,

    /// UTF-16 copy of the string. Both iterators keep its address, so only `set_string`, which
    /// gives them the new one, changes it.
    utf16_str: Vec<u16>,
    /// Mapping from UTF-16 code point position to index in the UTF-8 source string.
    utf16_to_utf8: Vec<usize>,
}

#[cfg(feature = "icu-i18n")]
impl IcuStringIterator {
    fn new() -> Self {
        use crate::icu::{BreakIterator, BreakIteratorType};
        let locale = crate::language::current_language()
            .map_or(c"en", |language| crate::language::isocode(&language.header));
        Self {
            char_itr: BreakIterator::open(BreakIteratorType::UBRK_CHARACTER, locale),
            word_itr: BreakIterator::open(BreakIteratorType::UBRK_WORD, locale),
            utf16_str: vec![0],
            utf16_to_utf8: vec![0],
        }
    }

    /// `Utf16DecodeChar` of the UTF-16 copy at `pos`: decode an UTF-16 character.
    fn utf16_decode_char(&self, pos: i32) -> u32 {
        let c = &self.utf16_str[index(pos)..];
        let lead = u32::from(c[0]);
        if (0xD800..=0xDBFF).contains(&lead) {
            let trail = u32::from(c[1]);
            0x10000_u32.wrapping_add(((lead - 0xD800) << 10) | trail.wrapping_sub(0xDC00))
        } else {
            lead
        }
    }

    /// The UTF-8 index of a position of ICU, or [`END`].
    fn position(&self, pos: i32) -> usize {
        if pos == crate::icu::BreakIterator::DONE {
            END
        } else {
            self.utf16_to_utf8[index(pos)]
        }
    }
}

/// A UTF-16 index of ICU, which is not [`crate::icu::BreakIterator::DONE`].
#[cfg(feature = "icu-i18n")]
#[expect(
    clippy::cast_sign_loss,
    reason = "the original indexes by ICU's int32_t"
)]
const fn index(pos: i32) -> usize {
    pos as usize
}

#[cfg(feature = "icu-i18n")]
impl Iterate for IcuStringIterator {
    #[expect(
        unsafe_code,
        reason = "ICU keeps the address of the iterator's own text"
    )]
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's casts to UChar of values below 0x10000"
    )]
    fn set_string(&mut self, s: &[u8]) {
        /* Unfortunately current ICU versions only provide rudimentary support
         * for word break iterators (especially for CJK languages) in combination
         * with UTF-8 input. As a work around we have to convert the input to
         * UTF-16 and create a mapping back to UTF-8 character indices. */
        self.utf16_str.clear();
        self.utf16_to_utf8.clear();

        for (idx, c) in utf8_view(s) {
            if c < 0x10000 {
                self.utf16_str.push(c as u16);
            } else {
                /* Make a surrogate pair. */
                self.utf16_str.push((0xD800 + ((c - 0x10000) >> 10)) as u16);
                self.utf16_str
                    .push((0xDC00 + ((c - 0x10000) & 0x3FF)) as u16);
                self.utf16_to_utf8.push(idx);
            }
            self.utf16_to_utf8.push(idx);
        }
        self.utf16_str.push(0);
        self.utf16_to_utf8.push(s.len());

        let text = &self.utf16_str[..self.utf16_str.len() - 1];
        // SAFETY: The field's contract: the text changes only here, where both iterators get
        // its new address before any other use.
        unsafe {
            self.char_itr.set_text(text);
            self.word_itr.set_text(text);
        }
    }

    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_possible_wrap,
        reason = "the original passes its uint index as ICU's int32_t"
    )]
    fn set_cur_position(&mut self, pos: usize) -> usize {
        /* Convert incoming position to an UTF-16 string index. */
        let utf16_pos = self
            .utf16_to_utf8
            .iter()
            .position(|&utf8_pos| utf8_pos == pos)
            .unwrap_or(0);

        /* isBoundary has the documented side-effect of setting the current
         * position to the first valid boundary equal to or greater than
         * the passed value. */
        self.char_itr.move_to_boundary(utf16_pos as i32);
        self.utf16_to_utf8[index(self.char_itr.current())]
    }

    fn next(&mut self, what: IterType) -> usize {
        use crate::icu::BreakIterator;
        let pos = match what {
            IterType::ITER_CHARACTER => self.char_itr.next(),
            IterType::ITER_WORD => {
                let mut pos = self.word_itr.following(self.char_itr.current());
                /* The ICU word iterator considers both the start and the end of a word a valid
                 * break point, but we only want word starts. Move to the next location in
                 * case the new position points to whitespace. */
                while pos != BreakIterator::DONE && is_whitespace(self.utf16_decode_char(pos)) {
                    let new_pos = self.word_itr.next();
                    /* Don't set it to DONE if it was valid before. Otherwise we'll return END
                     * even though the iterator wasn't at the end of the string before. */
                    if new_pos == BreakIterator::DONE {
                        break;
                    }
                    pos = new_pos;
                }

                self.char_itr.move_to_boundary(pos);
                pos
            }
            _ => not_reached(),
        };

        self.position(pos)
    }

    fn prev(&mut self, what: IterType) -> usize {
        use crate::icu::BreakIterator;
        let pos = match what {
            IterType::ITER_CHARACTER => self.char_itr.previous(),
            IterType::ITER_WORD => {
                let mut pos = self.word_itr.preceding(self.char_itr.current());
                /* The ICU word iterator considers both the start and the end of a word a valid
                 * break point, but we only want word starts. Move to the previous location in
                 * case the new position points to whitespace. */
                while pos != BreakIterator::DONE && is_whitespace(self.utf16_decode_char(pos)) {
                    let new_pos = self.word_itr.previous();
                    /* Don't set it to DONE if it was valid before. Otherwise we'll return END
                     * even though the iterator wasn't at the start of the string before. */
                    if new_pos == BreakIterator::DONE {
                        break;
                    }
                    pos = new_pos;
                }

                self.char_itr.move_to_boundary(pos);
                pos
            }
            _ => not_reached(),
        };

        self.position(pos)
    }
}

/// `DefaultStringIterator`: fallback simple string iterator.
#[derive(Default)]
struct DefaultStringIterator {
    /// Current string.
    string: Vec<u8>,
    /// Current iteration position.
    cur_pos: usize,
}

impl DefaultStringIterator {
    /// Whether the character at the current position is whitespace.
    fn at_whitespace(&self) -> bool {
        is_whitespace(char_at(&self.string, self.cur_pos))
    }

    /// `++this->cur_pos`.
    fn advance(&mut self) {
        self.cur_pos = utf8::next(&self.string, self.cur_pos);
    }

    /// `--this->cur_pos`.
    fn retreat(&mut self) {
        self.cur_pos = utf8::previous(&self.string, self.cur_pos);
    }
}

impl Iterate for DefaultStringIterator {
    fn set_string(&mut self, s: &[u8]) {
        s.clone_into(&mut self.string);
        self.cur_pos = 0;
    }

    fn set_cur_position(&mut self, pos: usize) -> usize {
        self.cur_pos = utf8::at_byte(&self.string, pos);
        self.cur_pos
    }

    fn next(&mut self, what: IterType) -> usize {
        let end = self.string.len();
        /* Already at the end? */
        if self.cur_pos >= end {
            return END;
        }

        match what {
            IterType::ITER_CHARACTER => self.advance(),
            IterType::ITER_WORD => {
                /* Consume current word. */
                while self.cur_pos != end && !self.at_whitespace() {
                    self.advance();
                }
                /* Consume whitespace to the next word. */
                while self.cur_pos != end && self.at_whitespace() {
                    self.advance();
                }
            }
            _ => not_reached(),
        }
        self.cur_pos
    }

    fn prev(&mut self, what: IterType) -> usize {
        /* Already at the beginning? */
        if self.cur_pos == 0 {
            return END;
        }

        match what {
            IterType::ITER_CHARACTER => self.retreat(),
            IterType::ITER_WORD => {
                /* Consume preceding whitespace. */
                loop {
                    self.retreat();
                    if self.cur_pos == 0 || !self.at_whitespace() {
                        break;
                    }
                }
                /* Consume preceding word. */
                while self.cur_pos != 0 && !self.at_whitespace() {
                    self.retreat();
                }
                /* Move caret back to the beginning of the word. */
                if self.at_whitespace() {
                    self.advance();
                }
            }
            _ => not_reached(),
        }
        self.cur_pos
    }
}

/// `StringIterator`: class for iterating over different kind of parts of a string.
pub struct StringIterator(pub(crate) Box<dyn Iterate>);

impl std::fmt::Debug for StringIterator {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("StringIterator").finish_non_exhaustive()
    }
}

impl StringIterator {
    /// `StringIterator::Create`: create a new iterator instance.
    pub(crate) fn create() -> Self {
        #[cfg(feature = "icu-i18n")]
        if cfg!(feature = "icu-i18n") {
            return Self(Box::new(IcuStringIterator::new()));
        }
        #[cfg(windows)]
        if cfg!(windows) {
            return Self(Box::new(
                crate::string_uniscribe::UniscribeStringIterator::default(),
            ));
        }
        Self(Box::new(DefaultStringIterator::default()))
    }
}

/* Exports for the C++ facade of string_base.h. */

/// `StringIterator::Create`: the caller frees it with [`openttd_rust_string_iterator_destroy`].
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_string_iterator_create() -> *mut StringIterator {
    Box::into_raw(Box::new(StringIterator::create()))
}

/// `~StringIterator`.
///
/// # Safety
/// `iterator` is from [`openttd_rust_string_iterator_create`] and not used afterwards.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "frees the caller's iterator")]
pub unsafe extern "C" fn openttd_rust_string_iterator_destroy(iterator: *mut StringIterator) {
    // SAFETY: This function's contract.
    drop(unsafe { Box::from_raw(iterator) });
}

/// `StringIterator::SetString`.
///
/// # Safety
/// `s` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_string_iterator_set_string(
    iterator: &mut StringIterator,
    s: ByteSpan,
) {
    // SAFETY: This function's contract.
    iterator.0.set_string(unsafe { s.bytes() });
}

/// `StringIterator::SetCurPosition`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_string_iterator_set_cur_position(
    iterator: &mut StringIterator,
    pos: usize,
) -> usize {
    iterator.0.set_cur_position(pos)
}

/// `StringIterator::Next`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_string_iterator_next(
    iterator: &mut StringIterator,
    what: IterType,
) -> usize {
    iterator.0.next(what)
}

/// `StringIterator::Prev`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_string_iterator_prev(
    iterator: &mut StringIterator,
    what: IterType,
) -> usize {
    iterator.0.prev(what)
}

#[cfg(test)]
mod tests {
    use super::{DefaultStringIterator, END, IterType, Iterate};

    /// The positions a cursor stops at, from `start` until the end of the iteration.
    fn stops(
        cursor: &mut DefaultStringIterator,
        start: usize,
        step: fn(&mut DefaultStringIterator, IterType) -> usize,
        what: IterType,
    ) -> Vec<usize> {
        cursor.set_cur_position(start);
        std::iter::from_fn(|| Some(step(cursor, what)).filter(|&pos| pos != END)).collect()
    }

    /// `DefaultStringIterator` steps by code point and by white space. The two games of the
    /// harness have ICU, so no scenario reaches it.
    #[test]
    fn cursor_without_icu_steps_by_code_point_and_white_space() {
        // "é" is 2 bytes from 0, "b" is at 2, the ideographic space 3 bytes from 4, "c" at 7 and
        // the malformed byte with its continuation at 9.
        let text = "\u{e9}b \u{3000}c ".as_bytes();
        let text = [text, b"\xFF\x80"].concat();
        let mut cursor = DefaultStringIterator::default();
        assert_eq!(cursor.next(IterType::ITER_CHARACTER), END);
        cursor.set_string(&text);

        let characters = stops(&mut cursor, 0, Iterate::next, IterType::ITER_CHARACTER);
        assert_eq!(characters, [2, 3, 4, 7, 8, 9, 11]);
        let characters = stops(&mut cursor, 11, Iterate::prev, IterType::ITER_CHARACTER);
        assert_eq!(characters, [9, 8, 7, 4, 3, 2, 0]);
        let words = stops(&mut cursor, 0, Iterate::next, IterType::ITER_WORD);
        assert_eq!(words, [7, 9, 11]);
        let words = stops(&mut cursor, 11, Iterate::prev, IterType::ITER_WORD);
        assert_eq!(words, [9, 7, 0]);
        // A position inside a character moves to its start, and one past the end to the end.
        assert_eq!(
            [1, 5, 10, 11].map(|pos| cursor.set_cur_position(pos)),
            [0, 4, 9, 11]
        );
    }

    /// The way back over leading white space stops behind its first code point, however often it is asked.
    #[test]
    fn cursor_without_icu_stays_behind_leading_white_space() {
        let mut cursor = DefaultStringIterator::default();
        cursor.set_string(b"  ab");
        cursor.set_cur_position(4);
        let words = [(); 3].map(|()| cursor.prev(IterType::ITER_WORD));
        assert_eq!(words, [2, 1, 1]);
    }
}
