/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Laying out of texts (`gfx_layout.cpp`): the lines of a text as visual runs of glyphs, and the
//! cache of the paragraphs laid out last.
//!
//! A paragraph, the text up to a newline, is laid out by the first of the layouts that can: ICU
//! with `HarfBuzz` ([`crate::gfx_layout_icu`]), Uniscribe of Windows
//! (`string_uniscribe.rs`), and the fallback ([`crate::gfx_layout_fallback`]).
//!
//! C++ reads the lines in place. Contract: as the font caches', [`crate::fontcache`]. Laying out a
//! paragraph reads the fonts and calls the layout's library, and neither asks for a layout or
//! resets a font, so the one borrow of the line cache may last while it does. A line is shared
//! between the cache and the [`Layouter`]s that show it, and does not change once it is made.

#[cfg(test)]
pub(crate) mod testing;
#[cfg(test)]
mod tests;

use crate::control_codes::{
    SCC_BLACK, SCC_BLUE, SCC_FIRST_FONT, SCC_LAST_FONT, SCC_POP_COLOUR, SCC_PUSH_COLOUR,
};
use crate::fontcache::{GlyphID, get_height};
use crate::game_state::GameState;
use crate::gfx_layout_fallback::FallbackParagraphLayout;
#[cfg(feature = "harfbuzz")]
use crate::gfx_layout_icu::{self, ICUParagraphLayout};
use crate::gfx_type::{FontSize, TextColour};
use crate::industrytype::NativeVec;
use crate::language::current_text_dir;
use crate::lrucache::LRUCache;
use crate::math::is_inside_mm;
use crate::services::ByteSpan;
use crate::services_assert::{native_assert, not_reached};
use crate::string_func::{is_printable, is_text_direction_char, utf8_view};
#[cfg(windows)]
use crate::string_uniscribe::{self, UniscribeParagraphLayout};
use openttd_core::strings_type::TextDirection;
use openttd_core::utf8;
use std::borrow::Borrow;
use std::hash::{Hash, Hasher};
use std::rc::Rc;

crate::abi::shared_records! {
    fn abi_record;
    /// `Font`: container with information about a font.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "LayoutFont" ["gfx_layout"] => pub struct Font {
        /// The size of the font we are using.
        pub size: FontSize => "FontSize",
        /// The colour this font has to be.
        pub colour: TextColour => "TextColour",
    }
    /// `ParagraphLayouter::Position`: position of a glyph within a visual run.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    "GlyphPosition" ["gfx_layout"] => pub struct Position {
        /// Left-most position of glyph.
        pub left: i16,
        /// Right-most position of glyph.
        pub right: i16,
        /// Top-most position of glyph.
        pub top: i16,
    }
    /// `ParagraphLayouter::VisualRun`: visual run contains data about the bit of text with the
    /// same font.
    #[derive(Debug)]
    "LayoutRunRecord" ["gfx_layout"] => pub struct LayoutRun {
        /// The glyphs we're drawing.
        pub glyphs: NativeVec<GlyphID> => "RustVector<uint32_t>",
        /// The positions of the glyphs.
        pub positions: NativeVec<Position> => "RustVector<GlyphPosition>",
        /// The char index of the glyphs.
        pub glyph_to_char: NativeVec<i32> => "RustVector<int32_t>",
        /// The font used to layout these.
        pub font: Font,
    }
    /// `ParagraphLayouter::Line`: a single line worth of visual runs.
    #[derive(Debug)]
    "LayoutLineRecord" ["gfx_layout"] => pub struct LayoutLine {
        /// The runs, from left to right.
        pub runs: NativeVec<LayoutRun> => "RustVector<LayoutRun>",
        /// The width of the line.
        pub width: i32,
        /// The maximum height of the line.
        pub leading: i32,
        /// Whether the character indices count UTF-16 units, and not characters.
        pub is_utf16: bool,
    }
}

/// An entry of `FontMap`: the font of the text from the end of the entry before.
#[derive(Clone, Copy, Debug)]
pub(crate) struct FontRun {
    /// Where the font ends, as an index into the layout's buffer.
    pub(crate) end: usize,
    /// The font.
    pub(crate) font: Font,
}

/// `FontMap`: mapping from index to font.
pub(crate) type FontMap = Vec<FontRun>;

impl Font {
    /// `Font(size, colour)`: construct a new font.
    pub(crate) fn new(size: FontSize, colour: TextColour) -> Self {
        native_assert!(size < FontSize::FS_END);
        Self { size, colour }
    }
}

impl Position {
    /// `Position(left, right, top)`, each cut to 16 bits.
    #[expect(
        clippy::cast_possible_truncation,
        reason = "the original's conversions to int16_t"
    )]
    pub(crate) const fn new(left: i32, right: i32, top: i32) -> Self {
        Self {
            left: left as i16,
            right: right as i16,
            top: top as i16,
        }
    }

    /// `Position(Point{x, 0})`: conversion from a single point.
    const fn at(x: i32) -> Self {
        Self::new(x, x, 0)
    }
}

impl LayoutLine {
    /// A line of these runs. A run's leading is the height of its font, which stays the same
    /// until the font's size resets the layout.
    pub(crate) fn new(runs: Vec<LayoutRun>, width: i32, is_utf16: bool) -> Self {
        let leading = runs
            .iter()
            .fold(0, |leading, run| leading.max(get_height(run.font.size)));
        Self {
            runs: NativeVec::from_vec(runs),
            width,
            leading,
            is_utf16,
        }
    }

    /// `GetInternalCharLength`: the length of a character in the buffer of the layout.
    fn get_internal_char_length(&self, c: u32) -> usize {
        // ICU and Uniscribe use UTF-16 internally which means we need to account for surrogate
        // pairs.
        if self.is_utf16 && c >= 0x01_0000 {
            2
        } else {
            1
        }
    }
}

/// `FontState`: text drawing parameters, which can change while drawing a line, but are kept
/// between multiple parts of the same text, e.g. on line breaks.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
struct FontState {
    /// Current font size.
    fontsize: FontSize,
    /// Current text colour.
    cur_colour: TextColour,
    /// Stack of colours to assist with colour switching.
    colour_stack: Vec<TextColour>,
}

impl FontState {
    /// `SetColour`: switch to new colour `c`.
    fn set_colour(&mut self, c: TextColour) {
        const COLOUR_MASK: u16 = TextColour::TC_COLOUR_MASK.to_underlying();
        const COLOUR_AND_FLAGS: u16 = COLOUR_MASK | TextColour::TC_FLAGS_MASK.to_underlying();
        const BLUE: u16 = TextColour::TC_BLUE.to_underlying();
        const BLACK: u16 = TextColour::TC_BLACK.to_underlying();
        const INVALID: u16 = TextColour::TC_INVALID.to_underlying();
        native_assert!(matches!(
            c.to_underlying() & COLOUR_MASK,
            BLUE..=BLACK | INVALID
        ));
        native_assert!(c.to_underlying() & COLOUR_AND_FLAGS == c.to_underlying());
        if self.cur_colour.to_underlying() & TextColour::TC_FORCED.to_underlying() == 0 {
            self.cur_colour = c;
        }
    }

    /// `PopColour`: switch to and pop the last saved colour on the stack.
    fn pop_colour(&mut self) {
        if let Some(colour) = self.colour_stack.pop() {
            self.set_colour(colour);
        }
    }

    /// `PushColour`: push the current colour on to the stack.
    fn push_colour(&mut self) {
        self.colour_stack.push(self.cur_colour);
    }

    /// `Layouter::GetFont` of the state.
    fn font(&self) -> Font {
        Font::new(self.fontsize, self.cur_colour)
    }
}

/// `GetLayouter` up to the layout itself: convert a text to the characters of a layout, which
/// `append` adds to the buffer, and map its fonts whenever the font changes. `state` is the state
/// of the font and colour, which this moves on to the end of the text. `supports_rtl` tells
/// whether the layout handles right-to-left text.
fn map_fonts<Char>(
    str: &[u8],
    state: &mut FontState,
    supports_rtl: bool,
    append: impl Fn(&mut Vec<Char>, u32),
) -> (Vec<Char>, FontMap) {
    // No character has more UTF-16 units than bytes.
    let mut buff = Vec::with_capacity(str.len() + 1);
    let mut font_mapping = FontMap::new();
    let mut font = state.font();
    let end_font = |font_mapping: &mut FontMap, end: usize, font: Font| {
        if font_mapping.last().is_none_or(|run| run.end != end) {
            font_mapping.push(FontRun { end, font });
        }
    };

    // Go through the whole string while adding fonts to the font map whenever the font changes,
    // and convert the characters into a format usable by the layout.
    for (_, c) in utf8_view(str) {
        match c {
            // Caller should already have filtered out these characters.
            0 | 0x0A => not_reached(),
            SCC_BLUE..=SCC_BLACK => state.set_colour(text_colour(c)),
            SCC_PUSH_COLOUR => state.push_colour(),
            SCC_POP_COLOUR => state.pop_colour(),
            SCC_FIRST_FONT..=SCC_LAST_FONT => state.fontsize = font_size(c),
            _ => {
                // Filter out non printable characters
                if !is_printable(c) {
                    continue;
                }
                // Filter out text direction characters that shouldn't be drawn, and
                // will not be handled in the fallback case because they are mostly
                // needed for RTL languages which need more proper shaping support.
                if !supports_rtl && is_text_direction_char(c) {
                    continue;
                }
                append(&mut buff, c);
                continue;
            }
        }

        end_font(&mut font_mapping, buff.len(), font);
        font = state.font();
    }

    end_font(&mut font_mapping, buff.len(), font);
    (buff, font_mapping)
}

/// The colour that a control code from `SCC_BLUE` to `SCC_BLACK` selects.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the offset of one of 17 control codes"
)]
const fn text_colour(c: u32) -> TextColour {
    TextColour::from_underlying((c - SCC_BLUE) as u16)
}

/// The font size that a control code from `SCC_FIRST_FONT` to `SCC_LAST_FONT` selects.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the offset of one of four control codes"
)]
const fn font_size(c: u32) -> FontSize {
    FontSize::from_underlying((c - SCC_FIRST_FONT) as u8)
}

/// `ParagraphLayouter`: a paragraph in one of the layouts, with the position its next line starts
/// at.
#[derive(Debug)]
enum Paragraph {
    /// The layout of last resort.
    Fallback(FallbackParagraphLayout),
    /// ICU's and `HarfBuzz`'s.
    #[cfg(feature = "harfbuzz")]
    Icu(ICUParagraphLayout),
    /// Uniscribe's.
    #[cfg(windows)]
    Uniscribe(UniscribeParagraphLayout),
}

impl Paragraph {
    /// Lay out `str`, whose font state at the start is `state_before`. Returns the state after it
    /// too.
    fn new(str: &[u8], state_before: &FontState) -> (Self, FontState) {
        #[cfg(feature = "harfbuzz")]
        {
            let mut state = state_before.clone();
            let (buff, fonts) = map_fonts(str, &mut state, true, gfx_layout_icu::append_to_buffer);
            if let Some(layout) = gfx_layout_icu::get_paragraph_layout(buff, &fonts) {
                return (Self::Icu(layout), state);
            }
        }

        #[cfg(windows)]
        {
            let mut state = state_before.clone();
            let (buff, fonts) =
                map_fonts(str, &mut state, true, string_uniscribe::append_to_buffer);
            if let Some(layout) = string_uniscribe::get_paragraph_layout(buff, &fonts) {
                return (Self::Uniscribe(layout), state);
            }
        }

        let mut state = state_before.clone();
        let (buff, fonts) = map_fonts(str, &mut state, false, Vec::push);
        let layout = FallbackParagraphLayout::new(buff, fonts);
        (Self::Fallback(layout), state)
    }

    /// `Reflow`: reset the position to the start of the paragraph.
    fn reflow(&mut self) {
        match self {
            Self::Fallback(layout) => layout.reflow(),
            #[cfg(feature = "harfbuzz")]
            Self::Icu(layout) => layout.reflow(),
            #[cfg(windows)]
            Self::Uniscribe(layout) => layout.reflow(),
        }
    }

    /// `NextLine`: construct a new line with a maximum width, or `None` when at the end of the
    /// paragraph.
    fn next_line(&mut self, max_width: i32) -> Option<LayoutLine> {
        match self {
            Self::Fallback(layout) => layout.next_line(max_width),
            #[cfg(feature = "harfbuzz")]
            Self::Icu(layout) => layout.next_line(max_width),
            #[cfg(windows)]
            Self::Uniscribe(layout) => layout.next_line(max_width),
        }
    }
}

/// `Layouter::LineCacheKey`: key into the line cache.
#[derive(Clone, Debug)]
struct LineCacheKey {
    /// Font state at the beginning of the line.
    state_before: FontState,
    /// Source string of the line (including colour and font size codes).
    str: Box<[u8]>,
}

/// `Layouter::LineCacheQuery`: a key, or the parts of one that a lookup borrows.
trait LineCacheQuery {
    /// The two parts of the key.
    fn parts(&self) -> (&FontState, &[u8]);
}

impl LineCacheQuery for LineCacheKey {
    fn parts(&self) -> (&FontState, &[u8]) {
        (&self.state_before, &self.str)
    }
}

impl LineCacheQuery for (&FontState, &[u8]) {
    fn parts(&self) -> (&FontState, &[u8]) {
        *self
    }
}

impl Hash for dyn LineCacheQuery + '_ {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts().hash(state);
    }
}

impl PartialEq for dyn LineCacheQuery + '_ {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl Eq for dyn LineCacheQuery + '_ {}

impl Hash for LineCacheKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.parts().hash(state);
    }
}

impl PartialEq for LineCacheKey {
    fn eq(&self, other: &Self) -> bool {
        self.parts() == other.parts()
    }
}

impl Eq for LineCacheKey {}

impl<'a> Borrow<dyn LineCacheQuery + 'a> for LineCacheKey {
    fn borrow(&self) -> &(dyn LineCacheQuery + 'a) {
        self
    }
}

/// `Layouter::LineCacheItem`: item in the line cache.
#[derive(Debug)]
struct LineCacheItem {
    /// Layout of the line.
    layout: Paragraph,
    /// Font state after the line.
    state_after: FontState,
    /// Cached results of line layouting.
    cached_layout: Vec<Rc<LayoutLine>>,
    /// Width used for the cached layout.
    cached_width: i32,
}

/// `Layouter::linecache`: cache of `ParagraphLayout` lines, made on first use.
static LINECACHE: GameState<Option<LRUCache<LineCacheKey, LineCacheItem>>> = GameState::new(None);

/// `Layouter::ResetLineCache`: clear line cache.
#[expect(unsafe_code, reason = "a borrow of the module's static")]
fn reset_line_cache() {
    // SAFETY: The module's contract; dropping a paragraph calls nothing.
    if let Some(linecache) = unsafe { &mut *LINECACHE.get() } {
        linecache.clear();
    }
}

/// `Layouter::ResetFontCache`: reset cached font information of a font size.
pub(crate) fn reset_font_cache(size: FontSize) {
    // We must reset the linecache since it references the fonts.
    reset_line_cache();

    #[cfg(windows)]
    string_uniscribe::uniscribe_reset_script_cache(size);
    #[cfg(test)]
    testing::observe_reset(size);
    #[cfg(not(any(windows, test)))]
    let _ = size;
}

/// `Layouter`: the layouter performs all the layout work. It holds the lines of the text, each a
/// share of the line that [`Rc::into_raw`] gave, which C++ reads in place.
#[repr(transparent)]
#[derive(Debug)]
pub struct Layouter(NativeVec<*const LayoutLine>);

impl Layouter {
    /// Create a new layouter for `str` with the maximum width `maxw`, which starts in the size
    /// `fontsize`.
    #[expect(unsafe_code, reason = "a borrow of the module's static")]
    #[must_use]
    pub fn new(str: &[u8], maxw: i32, fontsize: FontSize) -> Self {
        let mut state = FontState {
            fontsize,
            cur_colour: TextColour::TC_INVALID,
            colour_stack: Vec::new(),
        };
        // SAFETY: The module's contract; the borrow ends with this function.
        let linecache = unsafe { &mut *LINECACHE.get() }.get_or_insert_with(|| LRUCache::new(4096));

        let mut lines = Vec::new();
        for str_line in str.split(|&c| c == b'\n') {
            let query: &dyn LineCacheQuery = &(&state, str_line);
            let line = linecache.get_or_insert_with(query, || {
                // Line is new, layout it
                let (layout, state_after) = Paragraph::new(str_line, &state);
                let key = LineCacheKey {
                    state_before: state.clone(),
                    str: str_line.into(),
                };
                let item = LineCacheItem {
                    layout,
                    state_after,
                    cached_layout: Vec::new(),
                    cached_width: 0,
                };
                (key, item)
            });

            if line.cached_width != maxw {
                // First run or width has changed, so we need to go through the layouter. Lines
                // are kept to be reused if the width is not changed. A paragraph first asked for
                // at a width of 0 has none.
                line.layout.reflow();
                line.cached_layout.clear();
                line.cached_width = maxw;
                while let Some(l) = line.layout.next_line(maxw) {
                    line.cached_layout.push(Rc::new(l));
                }
            }

            // Retrieve layout from the cache.
            lines.extend(line.cached_layout.iter().cloned().map(Rc::into_raw));
            state = line.state_after.clone();
        }
        Self(NativeVec::from_vec(lines))
    }

    /// `size`: the number of lines.
    #[must_use]
    pub fn num_lines(&self) -> usize {
        self.0.len()
    }

    /// The lines.
    #[expect(unsafe_code, reason = "views of the lines this owns a share of")]
    pub(crate) fn lines(&self) -> impl ExactSizeIterator<Item = &LayoutLine> {
        // SAFETY: Each pointer is a share of its line until `self` drops.
        self.0.iter().map(|&line| unsafe { &*line })
    }

    /// `GetBounds`: get the boundaries of this paragraph, its width and its height.
    pub(crate) fn get_bounds(&self) -> (u32, u32) {
        self.lines().fold((0, 0), |(width, height), l| {
            // A negative width counts as a large one, as in the original.
            (
                width.max(l.width.cast_unsigned()),
                height.wrapping_add(l.leading.cast_unsigned()),
            )
        })
    }

    /// `GetCharPosition`: get the position of a character in the layout of `string`, the text
    /// given to [`Self::new`]. `ch` is the character's offset. Returns the upper left corner of
    /// the character relative to the start of the string.
    ///
    /// Note: Will only work right for single-line strings.
    fn get_char_position(&self, string: &[u8], ch: usize) -> Position {
        let line = self
            .lines()
            .next()
            .expect("a text of unlimited width has a line");
        let is_ltr = current_text_dir() == TextDirection::TD_LTR;

        // Pointer to the end-of-string marker? Return total line width.
        if ch == string.len() {
            return Position::at(if is_ltr { line.width } else { 0 });
        }

        // Initial position, returned if character not found.
        let initial_position = Position::at(if is_ltr { 0 } else { line.width });

        // We couldn't find the code point index.
        if utf8::at_byte(string, ch) != ch {
            return initial_position;
        }

        // Find the code point index which corresponds to the char offset into our UTF-8 source
        // string.
        let index: usize = utf8_view(string)
            .take_while(|&(offset, _)| offset < ch)
            .filter(|&(_, c)| !is_consumed_formatting_code(c))
            .map(|(_, c)| line.get_internal_char_length(c))
            .sum();

        // Scan all runs until we've found our code point index.
        let mut position = initial_position;
        let mut best_index = None;
        for run in &line.runs {
            for (&cur_index, &cur_position) in run.glyph_to_char.iter().zip(&run.positions) {
                let cur_index = char_index(cur_index);
                // Found exact character match?
                if cur_index == index {
                    return cur_position;
                }

                // If the character we are looking for has been combined with other characters to
                // form a ligature then we may not be able to find an exact match. We don't
                // actually know if our character is part of a ligature. In this case we will aim
                // to select the first character of the ligature instead, so the best index is the
                // index nearest to but lower than the desired index.
                if cur_index < index && best_index.is_none_or(|best| best < cur_index) {
                    best_index = Some(cur_index);
                    position = cur_position;
                }
            }
        }

        // At the end of the run but still didn't find our character so probably a trailing
        // ligature, use the last found position.
        position
    }

    /// `GetCharAtPosition`: get the character that is at a pixel position in a line of the layout
    /// of `string`, the text given to [`Self::new`]. `x` is the position in the string and
    /// `line_index` which line of the layout to search. Returns the string offset of the position
    /// (bytes) or `None` if no character is at the position.
    #[must_use]
    pub fn get_char_at_position(&self, string: &[u8], x: i32, line_index: usize) -> Option<usize> {
        let line = self.lines().nth(line_index)?;

        for run in &line.runs {
            let glyphs = run.glyphs.iter().zip(&run.positions);
            for ((&glyph, position), &index) in glyphs.zip(&run.glyph_to_char) {
                // Not a valid glyph (empty).
                if glyph == 0xFFFF {
                    continue;
                }

                let begin_x = i32::from(position.left);
                let end_x = i32::from(position.right) + 1;

                if is_inside_mm(to_size(x), to_size(begin_x), to_size(end_x)) {
                    // Found our glyph, now convert to UTF-8 string index.
                    let index = char_index(index);

                    let mut cur_idx = 0;
                    for (offset, c) in utf8_view(string) {
                        if cur_idx == index {
                            return Some(offset);
                        }

                        if !is_consumed_formatting_code(c) {
                            cur_idx += line.get_internal_char_length(c);
                        }
                    }
                }
            }
        }

        None
    }
}

impl Drop for Layouter {
    #[expect(unsafe_code, reason = "gives back the shares of the lines")]
    fn drop(&mut self) {
        for &line in &self.0 {
            // SAFETY: `Rc::into_raw` gave each pointer, and it is given back only here.
            drop(unsafe { Rc::from_raw(line) });
        }
    }
}

/// The conversion of an `int` to the `size_t` of `IsInsideMM`.
#[expect(
    clippy::cast_sign_loss,
    reason = "IsInsideMM compares the differences of its arguments as size_t"
)]
const fn to_size(x: i32) -> usize {
    x as usize
}

/// A run's index of a character, which is never negative.
fn char_index(index: i32) -> usize {
    usize::try_from(index).expect("a glyph belongs to a character of the buffer")
}

/// `IsConsumedFormattingCode`: test whether a character is a non-printable formatting code.
const fn is_consumed_formatting_code(ch: u32) -> bool {
    // All other characters defined in Unicode standard are assumed to be non-consumed.
    matches!(
        ch,
        SCC_BLUE..=SCC_BLACK
            | SCC_PUSH_COLOUR
            | SCC_POP_COLOUR
            | SCC_FIRST_FONT..=SCC_LAST_FONT
    )
}

/// `GetCharPosInString`: get the leading corner of a character in a single-line string relative
/// to the start of the string. `pos` is the index to the character in the string, and
/// `start_fontsize` the font size to start the text with. Returns the upper left corner of the
/// glyph associated with the character.
pub(crate) fn get_char_pos_in_string(str: &[u8], pos: usize, start_fontsize: FontSize) -> Position {
    native_assert!(pos <= str.len());
    Layouter::new(str, i32::MAX, start_fontsize).get_char_position(str, pos)
}

/// `GetCharAtPosition`: get the character from a string that is drawn at a specific position. `x`
/// is the position relative to the start of the string, and `start_fontsize` the font size to
/// start the text with. Returns the index of the character position or `None` if there is no
/// character at the position.
fn get_char_at_position(str: &[u8], x: i32, start_fontsize: FontSize) -> Option<usize> {
    if x < 0 {
        return None;
    }

    Layouter::new(str, i32::MAX, start_fontsize).get_char_at_position(str, x, 0)
}

/// The offset that C++ expects: -1 for none.
fn offset_or_none(offset: Option<usize>) -> isize {
    offset.map_or(-1, usize::cast_signed)
}

/// `Layouter(str, maxw, fontsize)`.
///
/// # Safety
/// `layouter` is writable, and `str` views live bytes.
#[expect(unsafe_code, reason = "a C ABI export that fills the caller's object")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_layouter_new(
    layouter: *mut Layouter,
    str: ByteSpan,
    maxw: i32,
    fontsize: FontSize,
) {
    // SAFETY: This function's contract.
    unsafe { layouter.write(Layouter::new(str.bytes(), maxw, fontsize)) };
}

/// `~Layouter()`.
///
/// # Safety
/// `layouter` is live, and nothing uses it afterwards.
#[expect(unsafe_code, reason = "a C ABI export that drops the caller's object")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_layouter_free(layouter: *mut Layouter) {
    // SAFETY: This function's contract.
    unsafe { layouter.drop_in_place() };
}

/// `Layouter::GetBounds`.
///
/// # Safety
/// `layouter` is live, and `width` and `height` are writable.
#[expect(unsafe_code, reason = "a C ABI export over the caller's objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_layouter_get_bounds(
    layouter: *const Layouter,
    width: *mut u32,
    height: *mut u32,
) {
    // SAFETY: This function's contract.
    unsafe { (*width, *height) = (*layouter).get_bounds() };
}

/// `Layouter::GetCharAtPosition`, with the text given to the constructor.
///
/// # Safety
/// `layouter` is live, and `string` views live bytes.
#[expect(unsafe_code, reason = "a C ABI export over the caller's objects")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_layouter_get_char_at_position(
    layouter: *const Layouter,
    string: ByteSpan,
    x: i32,
    line_index: usize,
) -> isize {
    // SAFETY: This function's contract.
    let (layouter, string) = unsafe { (&*layouter, string.bytes()) };
    offset_or_none(layouter.get_char_at_position(string, x, line_index))
}

/// `GetCharPosInString`.
///
/// # Safety
/// `str` views live bytes.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_char_pos_in_string(
    str: ByteSpan,
    pos: usize,
    start_fontsize: FontSize,
) -> Position {
    // SAFETY: This function's contract.
    get_char_pos_in_string(unsafe { str.bytes() }, pos, start_fontsize)
}

/// `GetCharAtPosition`.
///
/// # Safety
/// `str` views live bytes.
#[expect(unsafe_code, reason = "a C ABI export over the caller's live bytes")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_get_char_at_position(
    str: ByteSpan,
    x: i32,
    start_fontsize: FontSize,
) -> isize {
    // SAFETY: This function's contract.
    offset_or_none(get_char_at_position(
        unsafe { str.bytes() },
        x,
        start_fontsize,
    ))
}
