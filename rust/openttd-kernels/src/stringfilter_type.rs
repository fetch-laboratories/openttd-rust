/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `stringfilter_type.h`, `stringfilter.cpp`: searching and filtering using a stringterm.
//!
//! A C++ `StringFilter` starts with [`StringFilter`], reads it in place and frees its words. The
//! windows and settings lists that own one use it on the main thread alone, so no two calls on it
//! overlap.

use crate::byte_strings::native_str_contains_ignore_case;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::services::ByteSpan;
use crate::string_func::{
    contains, is_whitespace, str_natural_contains, str_natural_contains_ignore_case, utf8_view,
};
use crate::utf8;

const STATE_WHITESPACE: u32 = b' ' as u32;
const STATE_WORD: u32 = b'w' as u32;
const STATE_QUOTE1: u32 = b'\'' as u32;
const STATE_QUOTE2: u32 = b'"' as u32;

crate::abi::shared_records! {
    fn abi_record;
    /// `StringFilter::WordState`: state of a single filter word
    #[derive(Debug)]
    "OpenTTDStringFilterWord" ["stringfilter"] => pub struct WordState {
        /// Word to filter for.
        pub word: NativeVec<u8> => "RustVector<uint8_t>",
        /// Already matched?
        pub r#match: bool,
    }
    /// String filter and state.
    ///
    /// The filter takes a stringterm and parses it into words separated by whitespace.
    /// The whitespace-separation can be avoided by quoting words in the searchterm using " or '.
    /// The quotation characters can be nested or concatenated in a unix-shell style.
    ///
    /// When filtering an item, all words are checked for matches, and the filter matches if every
    /// word matched. So, effectively this is a AND search for all entered words.
    ///
    /// Once the filter is set up using `SetFilterTerm`, multiple items can be filtered
    /// consecutively.
    ///  1. For every item first call `ResetState()` which resets the matching-state.
    ///  2. Pass all lines of the item via `AddLine()` to the filter.
    ///  3. Check the matching-result for the item via `GetState()`.
    #[derive(Debug)]
    "OpenTTDStringFilter" ["stringfilter"] => pub struct StringFilter {
        /// Word index and filter state.
        pub word_index: NativeVec<WordState> => "RustVector<OpenTTDStringFilterWord>",
        /// Summary of filter state: Number of words matched.
        pub word_matches: u32,
        /// Match case-sensitively (usually a static variable).
        pub case_sensitive: *const bool,
        /// Match words using the current locale.
        pub locale_aware: bool,
    }
}

impl StringFilter {
    /// Constructor for filter. `case_sensitive` is a static that controls the case-sensitivity;
    /// none means always case-insensitive. `locale_aware` is true by default in the original.
    pub(crate) const fn new(
        case_sensitive: Option<&'static GameState<bool>>,
        locale_aware: bool,
    ) -> Self {
        Self {
            word_index: NativeVec::new(),
            word_matches: 0,
            case_sensitive: match case_sensitive {
                Some(flag) => flag.get(),
                None => std::ptr::null(),
            },
            locale_aware,
        }
    }

    /// `IsEmpty`: check whether any filter words were entered. Returns true if none were.
    pub(crate) fn is_empty(&self) -> bool {
        self.word_index.is_empty()
    }

    /// `GetState`: get the matching state of the current item. Returns true if matched.
    pub(crate) fn get_state(&self) -> bool {
        self.word_matches as usize == self.word_index.len()
    }

    /// `SetFilterTerm`: set the term to filter on.
    pub(crate) fn set_filter_term(&mut self, str: &[u8]) {
        let mut words = Vec::new();
        self.word_matches = 0;

        let mut state = STATE_WHITESPACE;
        let mut word = Vec::new();
        let mut add_word = |word: &mut Vec<u8>| {
            if !word.is_empty() {
                words.push(WordState {
                    word: NativeVec::from_vec(std::mem::take(word)),
                    r#match: false,
                });
            }
        };

        for (_, c) in utf8_view(str) {
            if state == STATE_WORD && is_whitespace(c) {
                /* Finish word */
                add_word(&mut word);
                state = STATE_WHITESPACE;
                continue;
            }

            if state == STATE_WHITESPACE {
                /* Skip whitespace */
                if is_whitespace(c) {
                    continue;
                }
                state = STATE_WORD;
            }

            if c == STATE_QUOTE1 || c == STATE_QUOTE2 {
                if state == c {
                    /* Stop quoting */
                    state = STATE_WORD;
                    continue;
                } else if state == STATE_WORD {
                    /* Start quoting */
                    state = c;
                    continue;
                }
            }

            /* Add to word */
            let encoded = utf8::encode(c);
            word.extend_from_slice(&encoded.bytes[..encoded.length]);
        }

        /* Add the last word of the string. */
        add_word(&mut word);
        self.word_index = NativeVec::from_vec(words);
    }

    /// `ResetState`: reset the matching state to process a new item.
    pub(crate) fn reset_state(&mut self) {
        self.word_matches = 0;
        for ws in &mut self.word_index {
            ws.r#match = false;
        }
    }

    /// `AddLine`: pass another text line from the current item to the filter.
    ///
    /// You can call this multiple times for a single item, if the filter shall apply to multiple
    /// things. Before processing the next item you have to call `ResetState()`.
    #[expect(unsafe_code, reason = "one load of the caller's flag")]
    pub(crate) fn add_line(&mut self, str: &[u8]) {
        // SAFETY: The C++ constructor's contract: null, or a flag that outlives the filter.
        let match_case = !self.case_sensitive.is_null() && unsafe { self.case_sensitive.read() };
        let matches = match (self.locale_aware, match_case) {
            (true, true) => str_natural_contains,
            (true, false) => str_natural_contains_ignore_case,
            (false, true) => contains,
            (false, false) => native_str_contains_ignore_case,
        };
        for ws in &mut self.word_index {
            if !ws.r#match && matches(str, &ws.word) {
                ws.r#match = true;
                self.word_matches += 1;
            }
        }
    }
}

/* Exports for the C++ facade of stringfilter_type.h. */

/// `~StringFilter`: free the words.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_string_filter_destroy(filter: &mut StringFilter) {
    filter.word_index = NativeVec::new();
}

/// `StringFilter::SetFilterTerm`.
///
/// # Safety
/// `str` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_string_filter_set_filter_term(
    filter: &mut StringFilter,
    str: ByteSpan,
) {
    // SAFETY: This function's contract.
    filter.set_filter_term(unsafe { str.bytes() });
}

/// `StringFilter::ResetState`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_string_filter_reset_state(filter: &mut StringFilter) {
    filter.reset_state();
}

/// `StringFilter::AddLine`.
///
/// # Safety
/// `str` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_string_filter_add_line(
    filter: &mut StringFilter,
    str: ByteSpan,
) {
    // SAFETY: This function's contract.
    filter.add_line(unsafe { str.bytes() });
}

#[cfg(test)]
mod tests {
    use super::StringFilter;

    /// The C++ constructor gives Rust a list of words with a null pointer. Windows reset and use
    /// such a filter before anyone enters a term, and it then matches every item.
    #[test]
    #[expect(unsafe_code, reason = "the record as C++ zero-initializes it")]
    fn a_filter_without_a_term_matches_every_item() {
        // SAFETY: Null pointers, zeros and `false` are what the C++ constructor stores.
        let mut filter: StringFilter = unsafe { std::mem::zeroed() };
        filter.reset_state();
        filter.add_line(b"any line");
        assert!(filter.get_state());
    }
}
