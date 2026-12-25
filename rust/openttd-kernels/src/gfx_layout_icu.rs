/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of laying out with ICU / `HarfBuzz` (`gfx_layout_icu.cpp`).
//!
//! Contract: as the text layout's, [`crate::gfx_layout`]. A paragraph keeps its text, and gives
//! the break iterator its address only while it breaks a line.

use crate::control_codes::{SCC_SPRITE_END, SCC_SPRITE_START};
use crate::debug::debug;
use crate::fontcache::truetypefontcache::{get_face, get_glyph_width, map_char_to_glyph};
use crate::fontcache::{
    GlyphID, get_default_font_height, get_font_aa_state, get_height, is_built_in_font,
};
use crate::freetype::load_target;
use crate::game_state::GameState;
use crate::gfx_layout::{Font, FontRun, LayoutLine, LayoutRun, Position};
use crate::harfbuzz::{self, Direction};
use crate::icu::{
    BreakIterator, BreakIteratorType, UBiDi, UBiDiLevel, get_script, get_short_name, reorder_visual,
};
use crate::industrytype::NativeVec;
use crate::language::{current_language, current_text_dir, isocode};
use crate::scriptrun::{ScriptRun, UScriptCode};
use crate::services_assert::native_assert;
use crate::zoom_func::scale_sprite_trad;
use openttd_core::strings_type::TextDirection;
use std::ffi::CStr;

/// `HarfBuzz` `FreeType` integration sets the font scaling, which is always in 1/64th of a pixel.
const FONT_SCALE: f32 = 64.0;

/// A run of one embedding level, from the end of the run before.
#[derive(Clone, Copy, Debug)]
struct BidiRun {
    /// End of the run in the buffer.
    end: usize,
    /// Embedding level of the run.
    level: UBiDiLevel,
}

/// A run of one embedding level and one script, from the end of the run before.
#[derive(Clone, Copy, Debug)]
struct ScriptedRun {
    /// End of the run in the buffer.
    end: usize,
    /// Embedding level of the run.
    level: UBiDiLevel,
    /// Script of the run.
    script: UScriptCode,
}

/// `ICURun` up to its shape: a run of one embedding level, script and font.
#[derive(Clone, Copy, Debug)]
struct ICURun {
    /// Start of the run in the buffer.
    start: usize,
    /// Length of the run in the buffer.
    length: usize,
    /// Embedding level of the run.
    level: UBiDiLevel,
    /// Script of the run.
    script: UScriptCode,
    /// Font of the run.
    font: Font,
}

/// What `ICURun::Shape` makes of a run.
#[derive(Debug)]
struct Shape {
    /// The glyphs of the run.
    glyphs: Vec<GlyphID>,
    /// The advance (width) of the glyphs.
    advance: Vec<i32>,
    /// The mapping from glyphs to characters.
    glyph_to_char: Vec<i32>,
    /// The positions of the glyphs.
    positions: Vec<Position>,
    /// The total advance of the run.
    total_advance: i32,
}

/// The conversion of a `float` to `int`.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original's conversion, which drops the fraction"
)]
const fn int(value: f32) -> i32 {
    value as i32
}

/// The conversion of an `int` to `float`.
#[expect(
    clippy::cast_precision_loss,
    reason = "the original's conversion, exact for up to 2^24"
)]
const fn float(value: i32) -> f32 {
    value as f32
}

/// The number of a character in the text, as the records hold it.
fn char_number(index: usize) -> i32 {
    i32::try_from(index).expect("the original counts characters in an int")
}

/// The index of the character that a record's number means.
fn char_index(number: i32) -> usize {
    usize::try_from(number).expect("a glyph belongs to a character of the buffer")
}

impl ICURun {
    /// `Shape`: shape a single run. `buff` is the buffer of which a partial (depending on
    /// start/length of the run) will be shaped.
    fn shape(&self, buff: &[u16]) -> Shape {
        let fs = self.font.size;
        let face = get_face(fs).expect("FreeType renders every font but the sprite font");
        /* Match the flags with how we render the glyphs. */
        let hbfont = harfbuzz::Font::new(face, load_target(get_font_aa_state()));

        /* ICU buffer is in UTF-16. */
        let mut hbbuf = harfbuzz::Buffer::new(buff, self.start, self.length);

        /* Set all the properties of this segment. */
        let direction = if self.level.is_rtl() {
            Direction::HB_DIRECTION_RTL
        } else {
            Direction::HB_DIRECTION_LTR
        };
        let language = current_language().expect("a language is loaded before any text");
        hbbuf.set_properties(
            direction,
            get_short_name(self.script),
            isocode(&language.header),
        );

        /* Shape the segment. */
        hbbuf.shape(&hbfont);

        let (glyph_info, glyph_pos) = hbbuf.glyphs();

        /* Reserve space, as we already know the size. */
        let glyph_count = glyph_info.len();
        let mut shape = Shape {
            glyphs: Vec::with_capacity(glyph_count),
            advance: Vec::with_capacity(glyph_count),
            glyph_to_char: Vec::with_capacity(glyph_count),
            positions: Vec::with_capacity(glyph_count),
            total_advance: 0,
        };

        /* Prepare the glyphs/position. The visual run will give the position an offset if
         * needed. */
        let mut advance = 0;
        for (info, pos) in glyph_info.iter().zip(glyph_pos) {
            let cluster = info.cluster as usize;
            let c = u32::from(buff[cluster]);
            let x_advance;
            if (SCC_SPRITE_START..=SCC_SPRITE_END).contains(&c) && info.codepoint == 0 {
                let glyph = map_char_to_glyph(fs, c, true);
                x_advance = get_glyph_width(fs, glyph).cast_signed();
                shape.glyphs.push(glyph);
                // Align sprite font to centre
                let top = (get_height(fs) - scale_sprite_trad(get_default_font_height(fs))) / 2;
                shape
                    .positions
                    .push(Position::new(advance, advance + x_advance - 1, top));
            } else {
                x_advance = int(float(pos.x_advance) / FONT_SCALE);
                shape.glyphs.push(info.codepoint);
                // Each sum is one of floats, in this order.
                let left = float(pos.x_offset) / FONT_SCALE + float(advance);
                shape.positions.push(Position::new(
                    int(left),
                    int(left + float(x_advance) - 1.0),
                    int(float(pos.y_offset) / FONT_SCALE),
                ));
            }

            shape.glyph_to_char.push(char_number(cluster));
            shape.advance.push(x_advance);
            advance += x_advance;
        }

        /* Track the total advancement we made. */
        shape.total_advance = advance;
        shape
    }

    /// The run without its first `count` characters.
    fn without_first(self, count: usize) -> Self {
        native_assert!(self.length > count);
        Self {
            start: self.start + count,
            length: self.length - count,
            ..self
        }
    }
}

impl Shape {
    /// `ICUVisualRun`: the shape as a visual run at the offset `x` on the line.
    fn visual_run(&self, font: Font, x: i32) -> LayoutRun {
        /* If there are no positions, the run was not shaped; that should never happen. */
        native_assert!(!self.positions.is_empty());

        /* Copy positions, moving x coordinate by x offset. */
        let positions = self.positions.iter().map(|pos| {
            Position::new(
                i32::from(pos.left) + x,
                i32::from(pos.right) + x,
                i32::from(pos.top),
            )
        });
        LayoutRun {
            glyphs: NativeVec::from_vec(self.glyphs.clone()),
            positions: NativeVec::from_vec(positions.collect()),
            glyph_to_char: NativeVec::from_vec(self.glyph_to_char.clone()),
            font,
        }
    }
}

/// `ItemizeBidi`: itemize the string into runs per embedding level.
///
/// Later on, based on the levels, we can deduce the order of a subset of runs.
fn itemize_bidi(buff: &[u16]) -> Vec<BidiRun> {
    let par_level = if current_text_dir() == TextDirection::TD_RTL {
        UBiDiLevel::UBIDI_RTL
    } else {
        UBiDiLevel::UBIDI_LTR
    };

    let mut ubidi = match UBiDi::new(buff, par_level) {
        Ok(ubidi) => ubidi,
        Err(err) => {
            debug!(fontcache, 0, "Failed to set paragraph: {err}");
            return Vec::new();
        }
    };

    let count = match ubidi.count_runs() {
        Ok(count) => count,
        Err(err) => {
            debug!(fontcache, 0, "Failed to count runs: {err}");
            return Vec::new();
        }
    };

    let mut runs = Vec::with_capacity(count);

    /* Find the breakpoints for the logical runs. So we get runs that say "from START to END". */
    let mut logical_pos = 0;
    while logical_pos < buff.len() {
        /* Fetch the embedding level, so we can order bidi correctly later on. */
        let (end, level) = ubidi.get_logical_run(logical_pos);
        runs.push(BidiRun { end, level });
        logical_pos = end;
    }

    native_assert!(count == runs.len());
    runs
}

/// `ItemizeScript`: itemize the string into runs per script, based on the previous created runs.
///
/// Basically, this always returns the same or more runs than given.
fn itemize_script(buff: &[u16], runs_current: &[BidiRun]) -> Vec<ScriptedRun> {
    let mut runs = Vec::new();
    let mut cur_pos = 0;
    let mut cur_run = runs_current.iter().peekable();
    for (script_end, script) in ScriptRun::new(buff, get_script) {
        while cur_pos < script_end
            && let Some(&&BidiRun { end, level }) = cur_run.peek()
        {
            let stop_pos = script_end.min(end);
            native_assert!(stop_pos > cur_pos);

            runs.push(ScriptedRun {
                end: stop_pos,
                level,
                script,
            });

            if stop_pos == end {
                cur_run.next();
            }
            cur_pos = stop_pos;
        }
    }
    runs
}

/// `ItemizeStyle`: itemize the string into runs per style, based on the previous created runs.
///
/// Basically, this always returns the same or more runs than given.
fn itemize_style(runs_current: &[ScriptedRun], font_mapping: &[FontRun]) -> Vec<ICURun> {
    let mut runs = Vec::new();
    let mut cur_pos = 0;
    let mut cur_run = runs_current.iter().peekable();
    for &FontRun {
        end: position,
        font,
    } in font_mapping
    {
        while cur_pos < position
            && let Some(&&ScriptedRun { end, level, script }) = cur_run.peek()
        {
            let stop_pos = position.min(end);
            native_assert!(stop_pos > cur_pos);

            runs.push(ICURun {
                start: cur_pos,
                length: stop_pos - cur_pos,
                level,
                script,
                font,
            });

            if stop_pos == end {
                cur_run.next();
            }
            cur_pos = stop_pos;
        }
    }
    runs
}

/// `ICUParagraphLayout`: wrapper for doing layouts with ICU.
#[derive(Debug)]
pub(crate) struct ICUParagraphLayout {
    /// The runs of the paragraph in logical order, each with its shape.
    runs: Vec<(ICURun, Shape)>,
    /// The text in UTF-16.
    buff: Vec<u16>,
    /// The run that the next line starts in; the number of runs after the last line.
    current_run: usize,
    /// How many characters of that run the lines before have.
    partial_offset: usize,
}

/// `ICUParagraphLayoutFactory::break_iterator`: finds the places to break lines at, in the
/// language in use.
static BREAK_ITERATOR: GameState<Option<BreakIterator>> = GameState::new(None);

/// `InitializeLayouter`: initialize data needed for the ICU layouter.
#[expect(unsafe_code, reason = "a store to the module's static")]
pub(crate) fn initialize_layouter(isocode: &CStr) {
    let break_iterator = BreakIterator::open(BreakIteratorType::UBRK_LINE, isocode);
    // SAFETY: The game-state mutex serialises the static, and no borrow of it is live.
    unsafe { *BREAK_ITERATOR.get() = Some(break_iterator) };
}

/// The last line break of `text` before `offset`: `preceding` of the original's own copy of the
/// break iterator, which there reads a text that is already freed.
#[expect(
    unsafe_code,
    reason = "a borrow of the module's static, and a text that outlives its use"
)]
fn line_break_preceding(text: &[u16], offset: i32) -> i32 {
    // SAFETY: The game-state mutex serialises the static, and ICU calls nothing of the game.
    let break_iterator = unsafe { &mut *BREAK_ITERATOR.get() }
        .as_mut()
        .expect("reading the language made the iterator");
    // SAFETY: The next use of the iterator is here again, with another text.
    unsafe { break_iterator.set_text(text) };
    break_iterator.preceding(offset)
}

/// `AppendToBuffer`: append a wide character to the internal buffer, in UTF-16.
pub(crate) fn append_to_buffer(buff: &mut Vec<u16>, c: u32) {
    // `u_strFromUTF32` appends nothing for a surrogate.
    if let Some(c) = char::from_u32(c) {
        buff.extend_from_slice(c.encode_utf16(&mut [0; 2]));
    }
}

/// `GetParagraphLayout`: get the layout of the text in `buff`, whose fonts `font_mapping` gives;
/// `None` when ICU cannot lay it out.
pub(crate) fn get_paragraph_layout(
    buff: Vec<u16>,
    font_mapping: &[FontRun],
) -> Option<ICUParagraphLayout> {
    /* Can't layout an empty string. */
    if buff.is_empty() {
        return None;
    }

    /* Can't layout our in-built sprite fonts. */
    if font_mapping
        .iter()
        .any(|run| is_built_in_font(run.font.size))
    {
        return None;
    }

    let runs = itemize_bidi(&buff);
    let runs = itemize_script(&buff, &runs);
    let runs = itemize_style(&runs, font_mapping);

    if runs.is_empty() {
        return None;
    }

    let runs = runs
        .into_iter()
        .map(|run| (run, run.shape(&buff)))
        .collect();
    Some(ICUParagraphLayout {
        runs,
        buff,
        current_run: 0,
        partial_offset: 0,
    })
}

impl ICUParagraphLayout {
    /// `Reflow`: reset the position to the start of the paragraph.
    pub(crate) const fn reflow(&mut self) {
        self.current_run = 0;
        self.partial_offset = 0;
    }

    /// Where the line that starts at the current position ends, for a maximum width: the run
    /// after its last one, and how many characters it has of that last run, or 0 for all.
    fn end_of_line(&self, max_width: i32) -> (usize, usize) {
        let start_run = self.current_run;
        let mut last_run = start_run;
        let mut cur_width = 0;

        /* Add remaining width of the first run if it is a broken run. */
        if self.partial_offset > 0 {
            // The offset counts characters, and here it counts glyphs. With fewer glyphs than
            // characters the original reads past the advances.
            let (run, shape) = &self.runs[start_run];
            cur_width += if run.level.is_rtl() {
                shape.advance.iter().take(self.partial_offset).sum::<i32>()
            } else {
                shape.advance.iter().skip(self.partial_offset).sum::<i32>()
            };
            last_run += 1;
        }

        /* Gather runs until the line is full. */
        while last_run != self.runs.len() && cur_width < max_width {
            cur_width += self.runs[last_run].1.total_advance;
            last_run += 1;
        }

        /* If the text does not fit into the available width, find a suitable breaking point. */
        if cur_width <= max_width {
            return (last_run, 0);
        }

        let overflow_run = last_run
            .checked_sub(1)
            .expect("no text is laid out in a negative width");
        let (run, shape) = &self.runs[overflow_run];

        /* Find the last glyph that fits. */
        let mut fits = |&index: &usize| {
            cur_width -= shape.advance[index];
            cur_width <= max_width
        };
        let mut indices = 0..shape.glyphs.len();
        let index = if run.level.is_rtl() {
            indices.find(&mut fits)
        } else {
            // The first glyph when none does.
            Some(indices.rfind(&mut fits).unwrap_or(0))
        };
        let index = index.expect("the runs before this one fit");

        /* Find the character that matches; this is the start of the cluster. */
        let char_pos = shape.glyph_to_char[index];

        /* See if there is a good breakpoint inside this run. */
        let break_pos = line_break_preceding(&self.buff, char_pos + 1);
        let mut overflow_run_start = run.start;
        if overflow_run == start_run {
            overflow_run_start += self.partial_offset;
        }
        if break_pos != BreakIterator::DONE && char_index(break_pos) > overflow_run_start {
            /* There is a line-break inside this run that is suitable. */
            (last_run, char_index(break_pos) - overflow_run_start)
        } else if overflow_run != start_run {
            /* There is no suitable line-break in this run, but it is also not
             * the only run on this line. So we remove the run. */
            (last_run - 1, 0)
        } else {
            /* There is no suitable line-break and this is the only run on the
             * line. So we break at the cluster. This is not pretty, but the
             * best we can do. */
            // A cluster before the start gives the original a negative length, which it treats
            // as 0.
            (
                last_run,
                char_index(char_pos).saturating_sub(overflow_run_start),
            )
        }
    }

    /// `NextLine`: construct a new line with a maximum width, or `None` when at the end of the
    /// paragraph.
    pub(crate) fn next_line(&mut self, max_width: i32) -> Option<LayoutLine> {
        let start_run = self.current_run;
        if start_run == self.runs.len() {
            return None;
        }

        let (last_run, new_partial_length) = self.end_of_line(max_width);

        /* Reorder the runs on this line for display. */
        let line_runs = &self.runs[start_run..last_run];
        let bidi_level: Vec<_> = line_runs.iter().map(|(run, _)| run.level).collect();
        let vis_to_log = reorder_visual(&bidi_level);

        /* Create line. */
        let mut line = Vec::with_capacity(line_runs.len());
        let mut cur_pos = 0;
        for i in vis_to_log {
            let (i_run, shape) = &line_runs[i];
            let mut run = *i_run;
            let is_partial = i == line_runs.len() - 1 && new_partial_length > 0;
            let is_rest = i == 0 && self.partial_offset > 0;
            if is_rest {
                run = run.without_first(self.partial_offset);
            }
            if is_partial {
                native_assert!(run.length > new_partial_length);
                run.length = new_partial_length;
            }

            // Only a part of a run needs a shape of its own.
            let partial_shape = (is_partial || is_rest).then(|| run.shape(&self.buff));
            let shape = partial_shape.as_ref().unwrap_or(shape);
            line.push(shape.visual_run(run.font, cur_pos));
            cur_pos += shape.total_advance;
        }

        if new_partial_length > 0 {
            self.current_run = last_run - 1;
            if self.current_run != start_run {
                self.partial_offset = 0;
            }
            self.partial_offset += new_partial_length;
        } else {
            self.current_run = last_run;
            self.partial_offset = 0;
        }

        Some(LayoutLine::new(line, cur_pos, true))
    }
}
