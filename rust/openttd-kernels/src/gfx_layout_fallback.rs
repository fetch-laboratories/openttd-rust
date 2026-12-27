/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The fallback layout (`gfx_layout_fallback.cpp`), which needs no library: a glyph for each
//! character, from left to right.
//!
//! Note: This variant does not handle right-to-left properly.

use crate::control_codes::{SCC_SPRITE_END, SCC_SPRITE_START};
use crate::fontcache::truetypefontcache::{get_glyph_width, map_char_to_glyph};
use crate::fontcache::{get_ascender, get_default_font_height, get_height, is_built_in_font};
use crate::gfx_func::get_character_width;
use crate::gfx_layout::{Font, FontMap, LayoutLine, LayoutRun, Position};
use crate::industrytype::NativeVec;
use crate::services_assert::native_assert;
use crate::string_func::{is_printable, is_text_direction_char, is_whitespace};
use crate::zoom_func::scale_sprite_trad;

/// `FallbackParagraphLayout`: the splitting of a paragraph of text into lines and visual runs.
///
/// One constructs this with the text that needs to be split into lines. Then
/// [`Self::next_line`] is called with the maximum width until `None` is returned. Each call
/// creates visual runs which contain the length of text that are to be drawn with the same font.
/// In other words, the result is a list of sub strings with their font. The sub strings are then
/// already fully laid out, and only need actual drawing.
#[derive(Debug)]
pub(crate) struct FallbackParagraphLayout {
    /// The characters of the paragraph.
    buffer: Vec<u32>,
    /// The current location in the buffer; `None` after the last line.
    position: Option<usize>,
    /// The fonts we have to use for this paragraph.
    runs: FontMap,
}

/// `FallbackVisualRun`: create the visual run of `chars` in a font. `char_offset` is this run's
/// offset from the start of the layout input string, and `x` the initial x position.
fn visual_run(font: Font, chars: &[u32], char_offset: usize, x: i32) -> LayoutRun {
    let fs = font.size;
    let top_of = |c: u32| {
        if is_built_in_font(fs) {
            get_ascender(fs) // Apply sprite font's ascender.
        } else if (SCC_SPRITE_START..=SCC_SPRITE_END).contains(&c) {
            // Align sprite font to centre
            (get_height(fs) - scale_sprite_trad(get_default_font_height(fs))) / 2
        } else {
            0 // No ascender adjustment.
        }
    };

    let mut glyphs = Vec::with_capacity(chars.len());
    let mut positions = Vec::with_capacity(chars.len());
    let mut advance = x;
    for &c in chars {
        let glyph_id = map_char_to_glyph(fs, c, true);
        let x_advance = get_glyph_width(fs, glyph_id).cast_signed();
        glyphs.push(glyph_id);
        positions.push(Position::new(advance, advance + x_advance - 1, top_of(c)));
        advance += x_advance;
    }
    let glyph_to_char = (char_offset..char_offset + chars.len())
        .map(|index| i32::try_from(index).expect("the original counts characters in an int"));
    LayoutRun {
        glyphs: NativeVec::from_vec(glyphs),
        positions: NativeVec::from_vec(positions),
        glyph_to_char: NativeVec::from_vec(glyph_to_char.collect()),
        font,
    }
}

/// `FallbackLine::GetWidth`: get the width of a line of these runs.
fn get_width(runs: &[LayoutRun]) -> i32 {
    // The last X position of a run contains is the end of that run. Since there is no
    // left-to-right support, taking this value of the last run gives us the end of the line and
    // thus the width.
    runs.last()
        .and_then(|run| run.positions.last())
        .map_or(0, |position| i32::from(position.right) + 1)
}

/// The line of these runs.
fn line(runs: Vec<LayoutRun>) -> LayoutLine {
    let width = get_width(&runs);
    LayoutLine::new(runs, width, false)
}

impl FallbackParagraphLayout {
    /// Create a new paragraph layouter of the characters of the paragraph and its font mapping.
    pub(crate) fn new(buffer: Vec<u32>, runs: FontMap) -> Self {
        native_assert!(runs.last().is_some_and(|run| run.end == buffer.len()));
        Self {
            buffer,
            position: Some(0),
            runs,
        }
    }

    /// `Reflow`: reset the position to the start of the paragraph.
    pub(crate) const fn reflow(&mut self) {
        self.position = Some(0);
    }

    /// `NextLine`: construct a new line with a maximum width, or `None` when at the end of the
    /// paragraph.
    pub(crate) fn next_line(&mut self, max_width: i32) -> Option<LayoutLine> {
        // Simple idea:
        //  - split a line at a newline character, or at a space where we can break a line.
        //  - split for a visual run whenever a new line happens, or the font changes.
        let mut begin = self.position?;
        let mut l = Vec::new();

        if begin == self.buffer.len() {
            // Only a newline.
            self.position = None;
            l.push(visual_run(self.runs[0].font, &[], 0, 0));
            return Some(line(l));
        }

        let mut iter = 0;
        while self.runs[iter].end <= begin {
            iter += 1;
            native_assert!(iter != self.runs.len());
        }

        // The widths of the whole line are those of the font it starts with.
        let fs = self.runs[iter].font.size;
        let mut next_run = self.runs[iter].end;

        let mut last_space = None;
        let mut width = 0;
        let mut buffer = begin;
        let last_char = loop {
            let Some(&c) = self.buffer.get(buffer) else {
                self.position = None;
                break buffer;
            };

            if buffer == next_run {
                let w = get_width(&l);
                let chars = &self.buffer[begin..buffer];
                l.push(visual_run(self.runs[iter].font, chars, begin, w));
                iter += 1;
                native_assert!(iter != self.runs.len());

                next_run = self.runs[iter].end;
                begin = buffer;
                // Since a next run is started, there is already some text that will be shown for
                // this line. However, we do not want to break this line at the previous space, so
                // pretend we passed a space just before this next run.
                last_space = Some(begin - 1);
            }

            if is_whitespace(c) {
                last_space = Some(buffer);
            }

            if is_printable(c) && !is_text_direction_char(c) {
                let char_width = i32::from(get_character_width(fs, c));
                width += char_width;
                if width > max_width {
                    // The string is longer than maximum width so we need to decide what to do
                    // with it.
                    if width == char_width {
                        // The character is wider than allowed width; don't know what to do with
                        // this case... bail out!
                        self.position = None;
                        return Some(line(l));
                    }

                    let Some(last_space) = last_space else {
                        // No space has been found. Just terminate at our current location. This
                        // usually happens for languages that do not require spaces in strings,
                        // like Chinese, Japanese and Korean. For other languages terminating
                        // mid-word might not be the best, but terminating the whole string
                        // instead of continuing the word at the next line is worse.
                        self.position = Some(buffer);
                        break buffer;
                    };
                    // A space is found; perfect place to terminate
                    self.position = Some(last_space + 1);
                    break last_space;
                }
            }

            buffer += 1;
        };

        if l.is_empty() || last_char > begin {
            let w = get_width(&l);
            let chars = &self.buffer[begin..last_char];
            l.push(visual_run(self.runs[iter].font, chars, begin, w));
        }
        Some(line(l))
    }
}
