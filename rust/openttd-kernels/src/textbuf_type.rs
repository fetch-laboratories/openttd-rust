/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `Textbuf` (`textbuf_type.h`, `textbuf.cpp`): the text of an edit box or of the console, with its
//! caret and the text that an input method marks.
//!
//! C++ reads the members in place, and calls the exports below for the windows that are still C++.
//! Nothing here enters a window, so a caller may hold the text for the length of a call. It ends
//! that borrow before it reads the clipboard or tells the window of the change.
//!
//! Positions are in bytes of the text and widths in pixels, both as 16 bits, as the original's are.

use crate::error_func::terminate;
use crate::gfx_func::text::get_string_bounding_box;
use crate::gfx_layout::get_char_pos_in_string;
use crate::gfx_type::{FontSize, WindowKeyCodes};
use crate::industrytype::NativeVec;
use crate::language::current_text_dir;
use crate::os::get_clipboard_contents;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::string_base::{END, IterType, StringIterator};
use crate::string_func::{is_valid_char, utf8_view};
use crate::string_type::{CharSetFilter, StringValidationSettings};
use crate::string_validation::make_valid;
use crate::utf8;
use crate::window::update::caret_timer;
use openttd_core::strings_type::TextDirection;

/// `HandleKeyPressResult`: return values for [`Textbuf::handle_key_press`].
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HandleKeyPressResult(u32);
impl HandleKeyPressResult {
    /// Textbuf content changed.
    pub const HKPR_EDITING: Self = Self(0);
    /// Non-text change, e.g. cursor position.
    pub const HKPR_CURSOR: Self = Self(1);
    /// Return or enter key pressed.
    pub const HKPR_CONFIRM: Self = Self(2);
    /// Escape key pressed.
    pub const HKPR_CANCEL: Self = Self(3);
    /// Key does not affect editboxes.
    pub const HKPR_NOT_HANDLED: Self = Self(4);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `Textbuf`: helper/buffer for input fields.
    #[derive(Debug)]
    "OpenTTDTextbuf" ["textbuf"] => pub struct Textbuf {
        /// Allowed characters
        pub afilter: CharSetFilter => "CharSetFilter",
        /// is the caret ("_") visible or not
        pub caret: bool,
        /// the maximum size of the buffer in bytes (including terminating '\0')
        pub max_bytes: u16,
        /// the maximum size of the buffer in characters (including terminating '\0')
        pub max_chars: u16,
        /// the current size of the string in characters (including terminating '\0')
        pub chars: u16,
        /// the current size of the string in pixels
        pub pixels: u16,
        /// the current position of the caret in the buffer, in bytes
        pub caretpos: u16,
        /// the current position of the caret in pixels
        pub caretxoffs: u16,
        /// the start position of the marked area in the buffer, in bytes
        pub markpos: u16,
        /// the end position of the marked area in the buffer, in bytes
        pub markend: u16,
        /// the start position of the marked area in pixels
        pub markxoffs: u16,
        /// the length of the marked area in pixels
        pub marklength: u16,
        /// In place of padding.
        pub unused: u16,
        /// buffer in which text is saved
        pub buf: NativeVec<u8> => "RustText",
        /// The cursor over the characters and words of the text.
        pub char_iter: Box<StringIterator> => "void *",
    }
}

/// The key that pastes, beside Shift+Insert.
const CTRL_V: WindowKeyCodes = WindowKeyCodes::WKC_CTRL.with_character(b'V');
/// The key that deletes the whole text.
const CTRL_U: WindowKeyCodes = WindowKeyCodes::WKC_CTRL.with_character(b'U');
const SHIFT_INSERT: WindowKeyCodes = WindowKeyCodes::WKC_SHIFT.with(WindowKeyCodes::WKC_INSERT);
const CTRL_BACKSPACE: WindowKeyCodes = WindowKeyCodes::WKC_CTRL.with(WindowKeyCodes::WKC_BACKSPACE);
const CTRL_DELETE: WindowKeyCodes = WindowKeyCodes::WKC_CTRL.with(WindowKeyCodes::WKC_DELETE);
const CTRL_LEFT: WindowKeyCodes = WindowKeyCodes::WKC_CTRL.with(WindowKeyCodes::WKC_LEFT);
const CTRL_RIGHT: WindowKeyCodes = WindowKeyCodes::WKC_CTRL.with(WindowKeyCodes::WKC_RIGHT);

/// A position or a width as the original's members hold it.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's casts to uint16_t"
)]
const fn short(value: usize) -> u16 {
    value as u16
}

/// `Utf8StringLength`: the number of characters, cut as the original's casts cut it.
fn utf8_string_length(str: &[u8]) -> u16 {
    short(utf8_view(str).count())
}

/// The text of a key that pastes, for [`Textbuf::handle_key_press`]: `GetClipboardContents()`, and
/// none for every other key.
#[must_use]
pub fn clipboard_for(keycode: WindowKeyCodes) -> Option<Vec<u8>> {
    matches!(keycode, CTRL_V | SHIFT_INSERT)
        .then(get_clipboard_contents)
        .flatten()
}

impl Textbuf {
    /// `Textbuf(max_bytes, max_chars)`: initialize the textbuffer by supplying it the maximum
    /// length of this buffer: in bytes and in characters, both including terminating '\0'. The
    /// default of `max_chars` is `u16::MAX` in the original, which stands for `max_bytes`.
    #[must_use]
    pub fn new(max_bytes: u16, max_chars: u16) -> Self {
        native_assert!(max_bytes != 0);
        native_assert!(max_chars != 0);

        let mut textbuf = Self {
            afilter: CharSetFilter::CS_ALPHANUMERAL,
            caret: true,
            max_bytes,
            max_chars: if max_chars == u16::MAX {
                max_bytes
            } else {
                max_chars
            },
            chars: 0,
            pixels: 0,
            caretpos: 0,
            caretxoffs: 0,
            markpos: 0,
            markend: 0,
            markxoffs: 0,
            marklength: 0,
            unused: 0,
            buf: NativeVec::new(),
            char_iter: Box::new(StringIterator::create()),
        };
        textbuf.delete_all();
        textbuf
    }

    /// `GetText`: get the current text.
    #[must_use]
    pub fn text(&self) -> &[u8] {
        &self.buf
    }

    /// `CanDelChar`: checks if it is possible to delete a character: with `backspace` the one
    /// before the caret, otherwise the one after it.
    fn can_del_char(&self, backspace: bool) -> bool {
        if backspace {
            self.caretpos != 0
        } else {
            usize::from(self.caretpos) < self.buf.len()
        }
    }

    /// `buf.erase(start, len)`: delete at most `len` bytes from `start` on. Behind the end of the
    /// text it throws, which nothing catches.
    fn erase(&mut self, start: usize, len: usize) {
        let size = self.buf.len();
        if start > size {
            if cfg!(windows) {
                terminate("invalid string position");
            }
            terminate(&format!(
                "basic_string::erase: __pos (which is {start}) > this->size() (which is {size})"
            ));
        }
        let end = start + len.min(size - start);
        self.buf.edit(|buf| drop(buf.drain(start..end)));
    }

    /// `buf.insert(position, str)`.
    fn insert(&mut self, position: usize, str: &[u8]) {
        self.buf
            .edit(|buf| drop(buf.splice(position..position, str.iter().copied())));
    }

    /// `DeleteChar`: delete a character from a textbuffer, either with 'Delete' or 'Backspace', or
    /// a word with Ctrl as well. The character is deleted from the position the caret is at.
    /// Returns whether the text changed.
    pub fn delete_char(&mut self, keycode: WindowKeyCodes) -> bool {
        let word = keycode.contains(WindowKeyCodes::WKC_CTRL);

        let keycode = keycode.without(WindowKeyCodes::WKC_SPECIAL_KEYS);
        if keycode != WindowKeyCodes::WKC_BACKSPACE && keycode != WindowKeyCodes::WKC_DELETE {
            return false;
        }

        let backspace = keycode == WindowKeyCodes::WKC_BACKSPACE;

        if !self.can_del_char(backspace) {
            return false;
        }

        let caretpos = usize::from(self.caretpos);
        let (start, end) = if word {
            /* Delete a complete word. */
            if backspace {
                /* Delete whitespace and word in front of the caret. */
                (self.char_iter.0.prev(IterType::ITER_WORD), caretpos)
            } else {
                /* Delete word and following whitespace following the caret. */
                (caretpos, self.char_iter.0.next(IterType::ITER_WORD))
            }
        } else {
            /* Delete a single character. */
            if backspace {
                /* Delete the last code point in front of the caret. */
                let caret = utf8::at_byte(&self.buf, caretpos);
                (utf8::previous(&self.buf, caret), caretpos)
            } else {
                /* Delete the complete character following the caret. */
                (caretpos, self.char_iter.0.next(IterType::ITER_CHARACTER))
            }
        };
        let len = end.wrapping_sub(start);
        /* Update character count. */
        let deleted = if backspace && !word {
            1
        } else {
            utf8_string_length(&self.buf[start..end.min(self.buf.len())])
        };
        self.chars = self.chars.wrapping_sub(deleted);

        /* Move the remaining characters over the marker */
        self.erase(start, len);

        if backspace {
            self.caretpos = self.caretpos.wrapping_sub(short(len));
        }

        self.update_after_change();

        true
    }

    /// `DeleteAll`: delete every character in the textbuffer.
    pub fn delete_all(&mut self) {
        self.buf.clear();
        self.chars = 1;
        self.pixels = 0;
        self.caretpos = 0;
        self.caretxoffs = 0;
        self.markpos = 0;
        self.markend = 0;
        self.markxoffs = 0;
        self.marklength = 0;
        self.update_string_iter();
    }

    /// `InsertChar`: insert a character to a textbuffer, if there is room for it. Returns whether
    /// the text changed.
    pub fn insert_char(&mut self, key: u32) -> bool {
        let encoded = utf8::encode(key);
        let src = &encoded.bytes[..encoded.length];
        if self.buf.len() + src.len() < usize::from(self.max_bytes)
            && u32::from(self.chars) + 1 <= u32::from(self.max_chars)
        {
            /* Make space in the string, then overwrite it with the Utf8 encoded character. */
            self.insert(self.caretpos.into(), src);
            self.chars += 1;
            self.caretpos += short(src.len());

            self.update_after_change();
            return true;
        }
        false
    }

    /// `InsertString`: insert a string into the text buffer, as much of it as is allowed and fits.
    /// With `marked` it replaces the currently marked text and is marked itself. `caret` moves the
    /// caret to this point in the insertion string. Returns whether the text changed, but not when
    /// an empty string deleted the marked text.
    pub fn insert_string(&mut self, str: &[u8], marked: bool, caret: Option<usize>) -> bool {
        let insertpos = if marked && self.marklength != 0 {
            self.markpos
        } else {
            self.caretpos
        };
        if marked {
            self.discard_marked_text(str.is_empty());
        }

        if str.is_empty() {
            return false;
        }

        let (max_bytes, max_chars) = (usize::from(self.max_bytes), u32::from(self.max_chars));
        let mut chars: u16 = 0;
        let mut cur = 0;
        for (position, c) in utf8_view(str) {
            if !is_valid_char(c, self.afilter) {
                break;
            }

            let next = utf8::next(str, position);
            if self.buf.len() + next >= max_bytes {
                break;
            }
            if u32::from(self.chars) + u32::from(chars) + 1 > max_chars {
                break;
            }

            cur = next;
            chars += 1;
        }
        let bytes = short(cur);
        if bytes == 0 {
            return false;
        }

        /* Move caret if needed. */
        if let Some(caret) = caret {
            self.caretpos = insertpos.wrapping_add(short(caret));
        }

        if marked {
            self.markpos = insertpos;
            self.markend = insertpos.wrapping_add(bytes);
        }

        self.insert(insertpos.into(), &str[..bytes.into()]);

        self.chars = self.chars.wrapping_add(chars);
        if !marked && caret.is_none() {
            self.caretpos = self.caretpos.wrapping_add(bytes);
        }
        native_assert!(self.buf.len() < usize::from(self.max_bytes));
        native_assert!(self.chars <= self.max_chars);

        self.update_after_change();

        true
    }

    /// `DeleteText`: delete a part of the text. `update` is set if the internal state should be
    /// updated.
    fn delete_text(&mut self, from: u16, to: u16, update: bool) {
        native_assert!(from <= to);

        /* Strip marked characters from buffer. */
        let (start, end) = (usize::from(from), usize::from(to));
        let deleted = utf8_string_length(&self.buf[start..end.min(self.buf.len())]);
        self.chars = self.chars.wrapping_sub(deleted);
        self.erase(start, end - start);

        let fixup = |pos: &mut u16| {
            if *pos <= from {
                return;
            }
            if *pos <= to {
                *pos = from;
            } else {
                *pos -= to - from;
            }
        };

        /* Fixup caret if needed. */
        fixup(&mut self.caretpos);

        /* Fixup marked text if needed. */
        fixup(&mut self.markpos);
        fixup(&mut self.markend);

        if update {
            self.update_string_iter();
            self.update_caret_position();
            self.update_marked_text();
        }
    }

    /// `DiscardMarkedText`: discard any marked text. `update` is set if the internal state should
    /// be updated.
    fn discard_marked_text(&mut self, update: bool) {
        if self.markend == 0 {
            return;
        }

        self.delete_text(self.markpos, self.markend, update);
        self.markpos = 0;
        self.markend = 0;
        self.markxoffs = 0;
        self.marklength = 0;
    }

    /// What follows each change of the text by a key or an input method.
    fn update_after_change(&mut self) {
        self.update_string_iter();
        self.update_width();
        self.update_caret_position();
        self.update_marked_text();
    }

    /// `UpdateStringIter`: update the character iter after the text has changed.
    fn update_string_iter(&mut self) {
        self.char_iter.0.set_string(&self.buf);
        let pos = self.char_iter.0.set_cur_position(self.caretpos.into());
        self.caretpos = if pos == END { 0 } else { short(pos) };
    }

    /// `UpdateWidth`: update pixel width of the text.
    fn update_width(&mut self) {
        let size = get_string_bounding_box(&self.buf, FontSize::FS_NORMAL);
        self.pixels = short(size.width as usize);
    }

    /// The left and the right edge of the character at a position, in pixels.
    fn edges_at(&self, pos: u16) -> (i32, i32) {
        let pos = get_char_pos_in_string(&self.buf, pos.into(), FontSize::FS_NORMAL);
        (pos.left.into(), pos.right.into())
    }

    /// `UpdateCaretPosition`: update pixel position of the caret.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original stores the int in a uint16_t"
    )]
    fn update_caret_position(&mut self) {
        let (left, right) = self.edges_at(self.caretpos);
        let ltr = current_text_dir() == TextDirection::TD_LTR;
        self.caretxoffs = if ltr { left } else { right } as u16;
    }

    /// `UpdateMarkedText`: update pixel positions of the marked text area.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "the original stores each int in a uint16_t"
    )]
    fn update_marked_text(&mut self) {
        if self.markend != 0 {
            let pos = self.edges_at(self.markpos);
            let end = self.edges_at(self.markend);
            self.markxoffs = pos.0.min(end.0) as u16;
            self.marklength = pos.1.max(end.1).wrapping_sub(self.markxoffs.into()) as u16;
        } else {
            self.markxoffs = 0;
            self.marklength = 0;
        }
    }

    /// `MovePrev`: move to previous character or word position. Returns true iff able to move.
    fn move_prev(&mut self, what: IterType) -> bool {
        if self.caretpos == 0 {
            return false;
        }

        let pos = self.char_iter.0.prev(what);
        self.move_to(pos);
        true
    }

    /// `MoveNext`: move to next character or word position. Returns true iff able to move.
    fn move_next(&mut self, what: IterType) -> bool {
        if usize::from(self.caretpos) >= self.buf.len() {
            return false;
        }

        let pos = self.char_iter.0.next(what);
        self.move_to(pos);
        true
    }

    /// Put the caret where the iterator went, unless it was at its end.
    fn move_to(&mut self, pos: usize) {
        if pos == END {
            return;
        }

        self.caretpos = short(pos);
        self.update_caret_position();
    }

    /// `MovePos`: handle text navigation with arrow keys left/right, Home and End. This defines
    /// where the caret will blink and the next character interaction will occur. Returns whether
    /// it moved.
    pub fn move_pos(&mut self, keycode: WindowKeyCodes) -> bool {
        let what = if keycode.contains(WindowKeyCodes::WKC_CTRL) {
            IterType::ITER_WORD
        } else {
            IterType::ITER_CHARACTER
        };
        let ltr = current_text_dir() == TextDirection::TD_LTR;
        match keycode {
            WindowKeyCodes::WKC_LEFT | CTRL_LEFT => {
                if ltr {
                    self.move_prev(what)
                } else {
                    self.move_next(what)
                }
            }

            WindowKeyCodes::WKC_RIGHT | CTRL_RIGHT => {
                if ltr {
                    self.move_next(what)
                } else {
                    self.move_prev(what)
                }
            }

            WindowKeyCodes::WKC_HOME => {
                self.caretpos = 0;
                self.char_iter.0.set_cur_position(self.caretpos.into());
                self.update_caret_position();
                true
            }

            WindowKeyCodes::WKC_END => {
                self.caretpos = short(self.buf.len());
                self.char_iter.0.set_cur_position(self.caretpos.into());
                self.update_caret_position();
                true
            }

            _ => false,
        }
    }

    /// `Assign`: copy a string into the textbuffer.
    ///
    /// The original counts the characters in `text`, which may be longer than what it took of it.
    /// With characters of several bytes in a text that is too long, the place where it cuts can
    /// lie behind the end, and the game ends as it does there.
    pub fn assign(&mut self, text: &[u8]) {
        let bytes = usize::from(self.max_bytes - 1).min(text.len());
        self.buf = NativeVec::from_vec(make_valid(&text[..bytes], StringValidationSettings::EMPTY));

        /* Make sure the name isn't too long for the text buffer in the number of
         * characters (not bytes). max_chars also counts the '\0' characters. */
        let cut = utf8_view(text).nth(usize::from(self.max_chars - 1));

        if let Some((position, _)) = cut {
            self.erase(position, usize::MAX);
        }

        self.update_size();
    }

    /// `UpdateSize`: update Textbuf type with its actual physical character and screenlength. Get
    /// the count of characters in the string as well as the width in pixels. Useful when copying
    /// in a larger amount of text at once.
    pub(crate) fn update_size(&mut self) {
        self.chars = utf8_string_length(&self.buf).wrapping_add(1); // terminating zero
        native_assert!(self.buf.len() < usize::from(self.max_bytes));
        native_assert!(self.chars <= self.max_chars);

        self.caretpos = short(self.buf.len());
        self.update_string_iter();
        self.update_width();
        self.update_marked_text();

        self.update_caret_position();
    }

    /// `HandleCaret`: handle the flashing of the caret. Returns whether the caret state changes.
    pub fn handle_caret(&mut self) -> bool {
        /* caret changed? */
        let b = caret_timer() & 0x20 != 0;

        if b != self.caret {
            self.caret = b;
            return true;
        }
        false
    }

    /// `HandleKeyPress`: handle a key. `key` is the Unicode value of the key, `keycode` the
    /// untranslated key code including shift state, and `clipboard` what [`clipboard_for`] gave
    /// for it.
    pub fn handle_key_press(
        &mut self,
        key: u32,
        keycode: WindowKeyCodes,
        clipboard: Option<&[u8]>,
    ) -> HandleKeyPressResult {
        let edited = match keycode {
            WindowKeyCodes::WKC_ESC => return HandleKeyPressResult::HKPR_CANCEL,

            WindowKeyCodes::WKC_RETURN | WindowKeyCodes::WKC_NUM_ENTER => {
                return HandleKeyPressResult::HKPR_CONFIRM;
            }

            // `InsertClipboard`: insert a chunk of text from the clipboard onto the textbuffer.
            CTRL_V | SHIFT_INSERT => {
                clipboard.is_some_and(|contents| self.insert_string(contents, false, None))
            }

            CTRL_U => {
                self.delete_all();
                true
            }

            WindowKeyCodes::WKC_BACKSPACE
            | WindowKeyCodes::WKC_DELETE
            | CTRL_BACKSPACE
            | CTRL_DELETE => self.delete_char(keycode),

            WindowKeyCodes::WKC_LEFT
            | WindowKeyCodes::WKC_RIGHT
            | WindowKeyCodes::WKC_END
            | WindowKeyCodes::WKC_HOME
            | CTRL_LEFT
            | CTRL_RIGHT => {
                self.move_pos(keycode);
                false
            }

            _ => {
                if !is_valid_char(key, self.afilter) {
                    return HandleKeyPressResult::HKPR_NOT_HANDLED;
                }
                self.insert_char(key)
            }
        };

        if edited {
            HandleKeyPressResult::HKPR_EDITING
        } else {
            HandleKeyPressResult::HKPR_CURSOR
        }
    }
}

/* Exports for the C++ face of textbuf_type.h. Each takes a text that is live and that nothing else
 * uses during the call. */

/// `Textbuf::Assign`.
///
/// # Safety
/// `text` views live bytes, which are not those of the text itself.
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_textbuf_assign(textbuf: &mut Textbuf, text: ByteSpan) {
    // SAFETY: This function's contract.
    textbuf.assign(unsafe { text.bytes() });
}

/// `Textbuf::DeleteAll`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_textbuf_delete_all(textbuf: &mut Textbuf) {
    textbuf.delete_all();
}

/// `Textbuf::DeleteChar`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_textbuf_delete_char(
    textbuf: &mut Textbuf,
    keycode: WindowKeyCodes,
) -> u8 {
    textbuf.delete_char(keycode).into()
}

/// `Textbuf::InsertChar`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_textbuf_insert_char(textbuf: &mut Textbuf, key: u32) -> u8 {
    textbuf.insert_char(key).into()
}

/// `Textbuf::MovePos`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_textbuf_move_pos(
    textbuf: &mut Textbuf,
    keycode: WindowKeyCodes,
) -> u8 {
    textbuf.move_pos(keycode).into()
}

#[cfg(test)]
pub(crate) mod tests;
