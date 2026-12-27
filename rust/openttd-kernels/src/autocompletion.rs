/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Generic auto-completion engine (`autocompletion.h`), for the console and later the chat.

use crate::textbuf_type::Textbuf;

/// The virtual functions of `AutoCompletion`: what a text box suggests.
pub trait Suggestions {
    /// `GetSuggestions`: the texts that may stand in place of `query`, the last word, behind
    /// `prefix`, the text before it.
    fn get_suggestions(&self, prefix: &[u8], query: &[u8]) -> Vec<Vec<u8>>;
    /// `ApplySuggestion`: change the text to one of them.
    fn apply_suggestion(&self, textbuf: &mut Textbuf, prefix: &[u8], suggestion: &[u8]);
}

/// `AutoCompletion`: the suggestions for a text box, which each Tab goes through.
#[derive(Debug, Default)]
pub struct AutoCompletion {
    /// Value of text buffer when we started current suggestion session.
    initial_buf: Vec<u8>,
    /// Where in it the last token begins, on which the suggestions are based. The prefix of the
    /// text, up to the last space, ends there.
    query: usize,
    suggestions: Vec<Vec<u8>>,
    current_suggestion_index: usize,
}

impl AutoCompletion {
    /// `AutoComplete`: change the text to the first or the next suggestion, or behind the last one
    /// back to the text that was typed. Returns whether there was one.
    pub fn auto_complete(&mut self, textbuf: &mut Textbuf, source: &impl Suggestions) -> bool {
        // We are pressing TAB for the first time after reset.
        if self.suggestions.is_empty() {
            self.init_suggestions(textbuf.text(), source);
            if self.suggestions.is_empty() {
                return false;
            }
        } else if self.current_suggestion_index + 1 < self.suggestions.len() {
            // We are pressing TAB again on the same text.
            self.current_suggestion_index += 1;
        } else {
            // We are out of options, restore original text.
            textbuf.assign(&self.initial_buf);
            self.reset();
            return true;
        }
        let suggestion = &self.suggestions[self.current_suggestion_index];
        source.apply_suggestion(textbuf, &self.initial_buf[..self.query], suggestion);
        true
    }

    /// `Reset`: forget the suggestions, as the text has changed.
    pub fn reset(&mut self) {
        self.initial_buf.clear();
        self.query = 0;
        self.suggestions.clear();
        self.current_suggestion_index = 0;
    }

    /// `InitSuggestions`.
    fn init_suggestions(&mut self, text: &[u8], source: &impl Suggestions) {
        self.initial_buf.clear();
        self.initial_buf.extend_from_slice(text);
        let space_pos = text.iter().rposition(|&c| c == b' ');
        self.query = space_pos.map_or(0, |space_pos| space_pos + 1);

        let (prefix, query) = text.split_at(self.query);
        self.suggestions = source.get_suggestions(prefix, query);
        self.current_suggestion_index = 0;
    }
}
