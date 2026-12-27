/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/windows/string_uniscribe.cpp`: functions related to laying out text on Win32.
//!
//! Contract: as the text layout's, [`crate::gfx_layout`]. A paragraph keeps its text. Each call of
//! Uniscribe reads and writes only local buffers of the lengths it is given, and the cache of the
//! font size, which no borrow covers.

use crate::control_codes::{SCC_SPRITE_END, SCC_SPRITE_START};
use crate::fontcache::truetypefontcache::{get_glyph_width, get_os_handle, map_char_to_glyph};
use crate::fontcache::{GlyphID, get_default_font_height, get_height, is_built_in_font};
use crate::game_state::GameState;
use crate::gfx_layout::{Font, FontRun, LayoutLine, LayoutRun, Position};
use crate::gfx_type::FontSize;
use crate::industrytype::NativeVec;
use crate::language::{current_language, current_text_dir};
use crate::services_assert::native_assert;
use crate::string_base::{END, IterType, Iterate};
use crate::string_func::utf8_view;
use crate::zoom_func::scale_sprite_trad;
use openttd_core::strings_type::TextDirection;
use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::E_OUTOFMEMORY;
use windows_sys::Win32::Globalization::{
    GOFFSET, SCRIPT_ANALYSIS, SCRIPT_CONTROL, SCRIPT_ITEM, SCRIPT_LOGATTR, SCRIPT_STATE,
    SCRIPT_UNDEFINED, SCRIPT_VISATTR, ScriptBreak, ScriptFreeCache, ScriptGetLogicalWidths,
    ScriptItemize, ScriptLayout, ScriptPlace, ScriptShape, USP_E_SCRIPT_NOT_IN_FONT,
};
use windows_sys::Win32::Graphics::Gdi::{
    ABC, CreateCompatibleDC, CreateFontIndirectW, DeleteObject, MM_TEXT, ReleaseDC, SelectObject,
    SetMapMode,
};
use windows_sys::core::HRESULT;

/// `E_PENDING`, which `windows-sys` has among the functions of COM.
const E_PENDING: HRESULT = 0x8000_000A_u32.cast_signed();

/// `SUCCEEDED(hr)`.
const fn succeeded(hr: HRESULT) -> bool {
    hr >= 0
}

/// `SCRIPT_ANALYSIS::eScript`, which has the lowest 10 bits.
const E_SCRIPT: u16 = 0x3FF;

/// `sa.eScript`.
fn e_script(sa: SCRIPT_ANALYSIS) -> u32 {
    (sa._bitfield & E_SCRIPT).into()
}

/// `sa.eScript = SCRIPT_UNDEFINED`, which is 0.
fn set_script_undefined(sa: &mut SCRIPT_ANALYSIS) {
    sa._bitfield &= !E_SCRIPT;
}

/// `sa.s.uBidiLevel`, which has the lowest 5 bits.
fn u_bidi_level(sa: SCRIPT_ANALYSIS) -> u8 {
    sa.s._bitfield.to_le_bytes()[0] & 0x1F
}

/// A `SCRIPT_STATE` of zeros but for `uBidiLevel`, which has the lowest 5 bits.
fn with_bidi_level(level: u8) -> SCRIPT_STATE {
    SCRIPT_STATE {
        _bitfield: (level & 0x1F).into(),
    }
}

/// A `SCRIPT_CONTROL` of zeros but for `uDefaultLanguage`, which has the lowest 16 bits.
fn with_default_language(language: u16) -> SCRIPT_CONTROL {
    SCRIPT_CONTROL {
        _bitfield: language.into(),
    }
}

/// `SCRIPT_LOGATTR::fSoftBreak`.
const fn f_soft_break(attr: SCRIPT_LOGATTR) -> bool {
    attr._bitfield & 1 != 0
}

/// `SCRIPT_LOGATTR::fWhiteSpace`.
const fn f_white_space(attr: SCRIPT_LOGATTR) -> bool {
    attr._bitfield & 1 << 1 != 0
}

/// `SCRIPT_LOGATTR::fCharStop`.
const fn f_char_stop(attr: SCRIPT_LOGATTR) -> bool {
    attr._bitfield & 1 << 2 != 0
}

/// `SCRIPT_LOGATTR::fWordStop`.
const fn f_word_stop(attr: SCRIPT_LOGATTR) -> bool {
    attr._bitfield & 1 << 3 != 0
}

/// A count or an index, which Uniscribe takes as an `int`.
fn int(count: usize) -> i32 {
    i32::try_from(count).expect("the original counts characters in an int")
}

/// The index that an `int` of Uniscribe means.
fn index(number: i32) -> usize {
    usize::try_from(number).expect("Uniscribe counts from 0")
}

/// `_script_cache`: Uniscribe cache for internal font information, cleared when `OpenTTD` changes
/// fonts.
static SCRIPT_CACHE: GameState<[*mut c_void; FontSize::FS_END.index()]> =
    GameState::new([null_mut(); _]);

/// `_script_cache[size]`.
#[expect(
    unsafe_code,
    reason = "the address of an element of the module's static"
)]
fn script_cache(size: FontSize) -> *mut *mut c_void {
    // SAFETY: The size has an element; no reference is made.
    unsafe { &raw mut (*SCRIPT_CACHE.get())[size.index()] }
}

/// `UniscribeResetScriptCache`.
#[expect(unsafe_code, reason = "gives the cache back to Uniscribe")]
pub(crate) fn uniscribe_reset_script_cache(size: FontSize) {
    let cache = script_cache(size);
    // SAFETY: The module's contract.
    unsafe {
        if !(*cache).is_null() {
            ScriptFreeCache(cache);
            *cache = null_mut();
        }
    }
}

/// Whether Uniscribe has cached the font of the size, for a test.
#[cfg(test)]
#[expect(unsafe_code, reason = "a load of the module's static")]
pub(crate) fn has_script_cache(size: FontSize) -> bool {
    // SAFETY: The module's contract.
    unsafe { !(*script_cache(size)).is_null() }
}

/// `UniscribeRun`: contains all information about a run of characters. A run are consecutive
/// characters that share a single font and language.
#[derive(Clone)]
struct UniscribeRun {
    pos: usize,
    len: usize,
    font: Font,

    ft_glyphs: Vec<GlyphID>,

    sa: SCRIPT_ANALYSIS,
    char_to_glyph: Vec<u16>,

    vis_attribs: Vec<SCRIPT_VISATTR>,
    glyphs: Vec<u16>,
    advances: Vec<i32>,
    offsets: Vec<GOFFSET>,
    total_advance: i32,
}

impl std::fmt::Debug for UniscribeRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UniscribeRun")
            .field("pos", &self.pos)
            .field("len", &self.len)
            .field("font", &self.font)
            .field("ft_glyphs", &self.ft_glyphs)
            .finish_non_exhaustive()
    }
}

/// The device context with the font of a run, for Uniscribe to look up what its cache lacks.
struct FontContext {
    temp_dc: *mut c_void,
    old_font: *mut c_void,
    cur_font: *mut c_void,
}

impl FontContext {
    /// Load native font. `None` without one.
    #[expect(unsafe_code, reason = "GDI calls on objects this makes")]
    fn new(font: Font) -> Option<Self> {
        // `HFontFromFont`: load the matching native Windows font. Every font but the sprite
        // font has a handle.
        let logfont = get_os_handle(font.size)?;
        // SAFETY: The description lives for the call, and the objects are new.
        unsafe {
            let cur_font = CreateFontIndirectW(&raw const logfont);
            if cur_font.is_null() {
                return None;
            }

            let temp_dc = CreateCompatibleDC(null_mut());
            SetMapMode(temp_dc, MM_TEXT);
            let old_font = SelectObject(temp_dc, cur_font);
            Some(Self {
                temp_dc,
                old_font,
                cur_font,
            })
        }
    }
}

impl Drop for FontContext {
    #[expect(unsafe_code, reason = "gives the objects back to GDI")]
    fn drop(&mut self) {
        // SAFETY: `new` made the objects, and nothing uses them afterwards.
        unsafe {
            SelectObject(self.temp_dc, self.old_font);
            DeleteObject(self.cur_font);
            ReleaseDC(null_mut(), self.temp_dc);
        }
    }
}

impl UniscribeRun {
    /// `UniscribeRun(pos, len, font, sa)`.
    const fn new(pos: usize, len: usize, font: Font, sa: SCRIPT_ANALYSIS) -> Self {
        Self {
            pos,
            len,
            font,
            ft_glyphs: Vec::new(),
            sa,
            char_to_glyph: Vec::new(),
            vis_attribs: Vec::new(),
            glyphs: Vec::new(),
            advances: Vec::new(),
            offsets: Vec::new(),
            total_advance: 0,
        }
    }

    /// `UniscribeShapeRun`: generate and place glyphs for a run of characters of `buff`. Returns
    /// whether that worked.
    #[expect(unsafe_code, reason = "Uniscribe calls over the run's buffers")]
    fn shape(&mut self, buff: &[u16]) -> bool {
        let text = &buff[self.pos..][..self.len];
        let cache = script_cache(self.font.size);

        /* Initial size guess for the number of glyphs recommended by Uniscribe. */
        self.glyphs.resize(self.len * 3 / 2 + 16, 0);
        self.vis_attribs
            .resize(self.glyphs.len(), SCRIPT_VISATTR::default());

        /* The char-to-glyph array is the same size as the input. */
        self.char_to_glyph.resize(self.len, 0);

        let mut context: Option<FontContext> = None;

        loop {
            let temp_dc = context
                .as_ref()
                .map_or(null_mut(), |context| context.temp_dc);
            /* Shape the text run by determining the glyphs needed for display. */
            let mut glyphs_used = 0;
            // SAFETY: The module's contract; the arrays have the lengths given.
            let mut hr = unsafe {
                ScriptShape(
                    temp_dc,
                    cache,
                    text.as_ptr(),
                    int(self.len),
                    int(self.glyphs.len()),
                    &raw mut self.sa,
                    self.glyphs.as_mut_ptr(),
                    self.char_to_glyph.as_mut_ptr(),
                    self.vis_attribs.as_mut_ptr(),
                    &raw mut glyphs_used,
                )
            };

            if succeeded(hr) {
                let glyphs_used = index(glyphs_used);
                self.glyphs.resize(glyphs_used, 0);
                self.vis_attribs
                    .resize(glyphs_used, SCRIPT_VISATTR::default());

                /* Calculate the glyph positions. */
                let mut abc = ABC::default();
                self.advances.resize(glyphs_used, 0);
                self.offsets.resize(glyphs_used, GOFFSET::default());
                // SAFETY: As above.
                hr = unsafe {
                    ScriptPlace(
                        temp_dc,
                        cache,
                        self.glyphs.as_ptr(),
                        int(glyphs_used),
                        self.vis_attribs.as_ptr(),
                        &raw mut self.sa,
                        self.advances.as_mut_ptr(),
                        self.offsets.as_mut_ptr(),
                        &raw mut abc,
                    )
                };
                if succeeded(hr) {
                    self.map_special_glyphs(text);
                    self.total_advance = self.advances.iter().sum();
                    return true;
                }
            }

            if hr == E_OUTOFMEMORY {
                /* The glyph buffer needs to be larger. Just double it every time. */
                self.glyphs.resize(self.glyphs.len() * 2, 0);
                self.vis_attribs
                    .resize(self.vis_attribs.len() * 2, SCRIPT_VISATTR::default());
            } else if hr == E_PENDING {
                /* Glyph data is not in cache, load native font. */
                context = FontContext::new(self.font);
                if context.is_none() {
                    return false; // Sorry, no dice.
                }
            } else if hr == USP_E_SCRIPT_NOT_IN_FONT && e_script(self.sa) != SCRIPT_UNDEFINED {
                /* Try again with the generic shaping engine. */
                set_script_undefined(&mut self.sa);
            } else {
                /* Some unknown other error. */
                return false;
            }
        }
    }

    /// The end of `UniscribeShapeRun`: the glyphs of `text` as the font caches know them.
    fn map_special_glyphs(&mut self, text: &[u16]) {
        let size = self.font.size;
        /* We map our special sprite chars to values that don't fit into a WORD. Copy the glyphs
         * into a new vector and query the real glyph to use for these special chars. */
        self.ft_glyphs.clear();
        self.ft_glyphs
            .extend(self.glyphs.iter().map(|&glyph| GlyphID::from(glyph)));
        for (&c, &pos) in text.iter().zip(&self.char_to_glyph) {
            let c = u32::from(c);
            if !(SCC_SPRITE_START..=SCC_SPRITE_END).contains(&c) {
                continue;
            }
            let pos = usize::from(pos);
            if self.ft_glyphs[pos] == 0 {
                // Font doesn't have our special glyph, so remap.
                self.ft_glyphs[pos] = map_char_to_glyph(size, c, true);
                // Align sprite font to centre
                self.offsets[pos].dv =
                    (get_height(size) - scale_sprite_trad(get_default_font_height(size))) / 2;
                self.advances[pos] = get_glyph_width(size, self.ft_glyphs[pos]).cast_signed();
            }
        }
    }

    /// `ScriptGetLogicalWidths`: the width of each character.
    #[expect(unsafe_code, reason = "a Uniscribe call over the run's buffers")]
    fn logical_widths(&self) -> Vec<i32> {
        let mut dx = vec![0; self.len];
        // SAFETY: The module's contract; the arrays have the lengths given, and the last one is
        // the result.
        unsafe {
            ScriptGetLogicalWidths(
                &raw const self.sa,
                int(self.len),
                int(self.glyphs.len()),
                self.advances.as_ptr(),
                self.char_to_glyph.as_ptr(),
                self.vis_attribs.as_ptr(),
                dx.as_mut_ptr().cast_const(),
            )
        };
        dx
    }

    /// `UniscribeVisualRun(range, x)`: the run at the offset `x` of its line.
    fn visual_run(&self, x: i32) -> LayoutRun {
        let mut advance = x;
        let positions = self.advances.iter().zip(&self.offsets);
        let positions = positions.map(|(&x_advance, offset)| {
            let left = offset.du + advance;
            advance += x_advance;
            Position::new(left, left + x_advance - 1, offset.dv)
        });
        LayoutRun {
            positions: NativeVec::from_vec(positions.collect()),
            glyphs: NativeVec::from_vec(self.ft_glyphs.clone()),
            glyph_to_char: NativeVec::from_vec(self.glyph_to_char_map()),
            font: self.font,
        }
    }

    /// `GetGlyphToCharMap`.
    fn glyph_to_char_map(&self) -> Vec<i32> {
        let mut glyph_to_char = vec![0; self.glyphs.len()];
        // The original reads the first entry of a run without glyphs, which has none.
        if glyph_to_char.is_empty() {
            return glyph_to_char;
        }

        /* The char to glyph array contains the first glyph index of the cluster that is associated
         * with each character. It is possible for a cluster to be formed of several chars. */
        for (c, &glyph) in self.char_to_glyph.iter().enumerate() {
            /* If multiple chars map to one glyph, only refer back to the first character. */
            let glyph = &mut glyph_to_char[usize::from(glyph)];
            if *glyph == 0 {
                *glyph = int(c + self.pos);
            }
        }

        /* We only marked the first glyph of each cluster in the loop above. Fill the gaps. */
        let mut last_char = 0;
        for glyph in &mut glyph_to_char {
            if *glyph != 0 {
                last_char = *glyph;
            }
            *glyph = last_char;
        }
        glyph_to_char
    }
}

/// `UniscribeItemizeString`: break a string into language formatting ranges. The last item is an
/// end sentinel; without any the call failed.
#[expect(unsafe_code, reason = "a Uniscribe call over local buffers")]
fn uniscribe_itemize_string(buff: &[u16]) -> Vec<SCRIPT_ITEM> {
    /* Itemize text. */
    let language = current_language().expect("a language is loaded before any text");
    let control = with_default_language(language.header.winlangid);

    let state = with_bidi_level(u8::from(current_text_dir() == TextDirection::TD_RTL));

    let mut items = vec![SCRIPT_ITEM::default(); 16];
    loop {
        /* We subtract one from max_items to work around a buffer overflow on some older versions of Windows. */
        let mut generated = 0;
        // SAFETY: The module's contract; the arrays have the lengths given.
        let hr = unsafe {
            ScriptItemize(
                buff.as_ptr(),
                int(buff.len()),
                int(items.len()) - 1,
                &raw const control,
                &raw const state,
                items.as_mut_ptr(),
                &raw mut generated,
            )
        };

        if succeeded(hr) {
            /* Resize the item buffer. Note that Uniscribe will always add an additional end sentinel item. */
            items.resize(index(generated) + 1, SCRIPT_ITEM::default());
            return items;
        }
        /* Some kind of error except item buffer too small. */
        if hr != E_OUTOFMEMORY {
            return Vec::new();
        }

        items.resize(items.len() * 2, SCRIPT_ITEM::default());
    }
}

/// `UniscribeParagraphLayoutFactory::AppendToBuffer`: append a wide character to the internal
/// buffer.
#[expect(
    clippy::cast_possible_truncation,
    reason = "each unit has 16 bits; the original cuts a character to a wide one"
)]
pub(crate) fn append_to_buffer(buff: &mut Vec<u16>, c: u32) {
    if c >= 0x01_0000 {
        /* Character is encoded using surrogates in UTF-16. */
        buff.push((((c - 0x01_0000) >> 10) + 0xD800) as u16);
        buff.push((((c - 0x01_0000) & 0x3FF) + 0xDC00) as u16);
    } else {
        buff.push(c as u16);
    }
}

/// `UniscribeParagraphLayout`: wrapper for doing layouts with Uniscribe.
#[derive(Debug)]
pub(crate) struct UniscribeParagraphLayout {
    /// The text.
    text_buffer: Vec<u16>,
    /// All runs of the text.
    ranges: Vec<UniscribeRun>,
    /// The next run to be output.
    cur_range: usize,
    /// Offset from the start of the current run from where to output.
    cur_range_offset: usize,
}

/// `UniscribeParagraphLayoutFactory::GetParagraphLayout`: get the actual paragraph layout for the
/// given buffer, or `None` when Uniscribe cannot lay it out. `font_mapping` is the mapping of the
/// fonts.
pub(crate) fn get_paragraph_layout(
    mut buff: Vec<u16>,
    font_mapping: &[FontRun],
) -> Option<UniscribeParagraphLayout> {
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

    /* Itemize text. */
    let items = uniscribe_itemize_string(&buff);
    if items.is_empty() {
        return None;
    }

    /* Build ranges from the items and the font map. A range is a run of text
     * that is part of a single item and formatted using a single font style. */
    let mut ranges = Vec::new();

    let mut cur_pos = 0;
    let mut cur_item = 0;
    for &FontRun { end, font } in font_mapping {
        while cur_pos < end && cur_item != items.len() - 1 {
            /* Add a range that spans the intersection of the remaining item and font run. */
            let item_end = index(items[cur_item + 1].iCharPos);
            let stop_pos = end.min(item_end);
            native_assert!(stop_pos > cur_pos);
            let mut run = UniscribeRun::new(cur_pos, stop_pos - cur_pos, font, items[cur_item].a);

            /* Shape the range. */
            if !run.shape(&buff) {
                return None;
            }
            ranges.push(run);

            /* If we are at the end of the current item, advance to the next item. */
            if stop_pos == item_end {
                cur_item += 1;
            }
            cur_pos = stop_pos;
        }
    }

    /* Better safe than sorry. */
    buff.push(0);
    Some(UniscribeParagraphLayout {
        text_buffer: buff,
        ranges,
        cur_range: 0,
        cur_range_offset: 0,
    })
}

/// Where a line that is too wide ends.
struct BreakPoint {
    /// The run after the line's last one.
    last_run: usize,
    /// One more than the number of characters that the line shows of its last run.
    remaining_offset: usize,
    /// The white space after the line, which no line shows.
    whitespace_count: usize,
}

impl UniscribeParagraphLayout {
    /// `Reflow`: reset the position to the start of the paragraph.
    pub(crate) const fn reflow(&mut self) {
        self.cur_range = 0;
        self.cur_range_offset = 0;
    }

    /// `NextLine`: construct a new line with a maximum width, or `None` when at the end of the
    /// paragraph.
    pub(crate) fn next_line(&mut self, max_width: i32) -> Option<LayoutLine> {
        let start_run = self.cur_range;
        let mut last_run = self.cur_range;

        if start_run == self.ranges.len() {
            return None;
        }

        /* Add remaining width of the first run if it is a broken run. */
        let mut cur_width = 0;
        if self.cur_range_offset != 0 {
            let dx = self.ranges[start_run].logical_widths();
            cur_width = dx[self.cur_range_offset..].iter().sum();
            last_run += 1;
        }

        /* Gather runs until the line is full. */
        while last_run != self.ranges.len() && cur_width <= max_width {
            cur_width += self.ranges[last_run].total_advance;
            last_run += 1;
        }

        /* If the text does not fit into the available width, find a suitable breaking point. */
        let BreakPoint {
            last_run,
            remaining_offset,
            whitespace_count,
        } = if cur_width > max_width {
            self.find_break(start_run, last_run, max_width)?
        } else {
            BreakPoint {
                last_run,
                remaining_offset: self.ranges[last_run - 1].len + 1,
                whitespace_count: 0,
            }
        };

        let vis_to_log = self.display_order(start_run, last_run)?;

        /* Create line. */
        let mut line = Vec::with_capacity(vis_to_log.len());

        let mut cur_pos = 0;
        for l in vis_to_log {
            let i_run = start_run + index(l);
            let is_cut = i_run == last_run - 1 && remaining_offset <= self.ranges[i_run].len;
            let is_rest = i_run == start_run && self.cur_range_offset > 0;

            /* Partial run after line break (either start or end)? Reshape run to get the first/last glyphs right. */
            let mut reshaped;
            let run = if is_cut || is_rest {
                let whole = &self.ranges[i_run];
                reshaped = UniscribeRun::new(whole.pos, whole.len, whole.font, whole.sa);
                if is_cut {
                    reshaped.len = remaining_offset - 1;

                    if !reshaped.shape(&self.text_buffer) {
                        return None;
                    }
                }
                if is_rest {
                    native_assert!(reshaped.len > self.cur_range_offset);
                    reshaped.pos += self.cur_range_offset;
                    reshaped.len -= self.cur_range_offset;

                    if !reshaped.shape(&self.text_buffer) {
                        return None;
                    }
                }
                &reshaped
            } else {
                &self.ranges[i_run]
            };

            line.push(run.visual_run(cur_pos));
            cur_pos += run.total_advance;
        }

        if remaining_offset + whitespace_count - 1 < self.ranges[last_run - 1].len {
            /* We didn't use up all of the last run, store remainder for the next line. */
            self.cur_range_offset = remaining_offset + whitespace_count - 1;
            self.cur_range = last_run - 1;
            native_assert!(self.ranges[self.cur_range].len > self.cur_range_offset);
        } else {
            self.cur_range_offset = 0;
            self.cur_range = last_run;
        }

        // `GetWidth` is the sum of the runs' advances.
        Some(LayoutLine::new(line, cur_pos, true))
    }

    /// The part of `NextLine` that finds a suitable breaking point in the runs from `start_run` to
    /// `last_run`, which together are wider than `max_width`. `None` when Uniscribe fails.
    #[expect(unsafe_code, reason = "a Uniscribe call over the paragraph's buffers")]
    fn find_break(&self, start_run: usize, last_run: usize, max_width: i32) -> Option<BreakPoint> {
        let start_pos = self.ranges[start_run].pos;
        let mut log_attribs: Vec<SCRIPT_LOGATTR> = Vec::new();

        /* Get word break information. */
        let mut width_avail = max_width;
        let mut num_chars = self.cur_range_offset;
        let mut start_offs = self.cur_range_offset;
        let mut last_cluster = self.cur_range_offset + 1;
        for r in &self.ranges[start_run..last_run] {
            let attribs = r.pos - start_pos;
            log_attribs.resize(attribs + r.len, SCRIPT_LOGATTR::default());
            let text = &self.text_buffer[r.pos..][start_offs..r.len];
            let attribs = &mut log_attribs[attribs + start_offs..];
            // SAFETY: The module's contract; both arrays have the length given.
            let hr = unsafe {
                ScriptBreak(
                    text.as_ptr(),
                    int(text.len()),
                    &raw const r.sa,
                    attribs.as_mut_ptr(),
                )
            };
            if !succeeded(hr) {
                return None;
            }

            let dx = r.logical_widths();

            /* Count absolute max character count on the line. */
            let mut c = start_offs;
            while c < r.len && width_avail > 0 {
                if c > start_offs && f_char_stop(log_attribs[num_chars]) {
                    last_cluster = num_chars;
                }
                width_avail -= dx[c];
                c += 1;
                num_chars += 1;
            }

            start_offs = 0;
        }

        /* Walk backwards to find the last suitable breaking point. */
        // A width that is not positive counts no character; the original asserts below then, and
        // without assertions it crashes, as this subtraction does.
        let cur_range_offset = self.cur_range_offset;
        num_chars -= 1;
        while num_chars > cur_range_offset
            && !f_soft_break(log_attribs[num_chars])
            && !f_white_space(log_attribs[num_chars])
        {
            num_chars -= 1;
        }

        if num_chars == cur_range_offset {
            /* Didn't find any suitable word break point, just break on the last cluster boundary. */
            num_chars = last_cluster;
        }

        /* Eat any whitespace characters before the breaking point. */
        while num_chars > cur_range_offset + 1 && f_white_space(log_attribs[num_chars - 1]) {
            num_chars -= 1;
        }
        /* Count whitespace after the breaking point. */
        let whitespace_count = log_attribs[num_chars..]
            .iter()
            .take_while(|&&attr| f_white_space(attr))
            .count();

        /* Get last run that corresponds to the number of characters to show. */
        for (run, range) in self.ranges[..last_run].iter().enumerate().skip(start_run) {
            if num_chars <= range.len {
                native_assert!(num_chars > 0);
                return Some(BreakPoint {
                    last_run: run + 1,
                    remaining_offset: num_chars + 1,
                    whitespace_count,
                });
            }
            num_chars -= range.len;
        }
        Some(BreakPoint {
            last_run,
            remaining_offset: self.ranges[last_run - 1].len + 1,
            whitespace_count,
        })
    }

    /// The part of `NextLine` that builds the display order from the runs: for each place on the
    /// line its run, counted from `start_run`. `None` when Uniscribe fails.
    #[expect(unsafe_code, reason = "a Uniscribe call over local buffers")]
    fn display_order(&self, start_run: usize, last_run: usize) -> Option<Vec<i32>> {
        let bidi_level: Vec<u8> = self.ranges[start_run..last_run]
            .iter()
            .map(|r| u_bidi_level(r.sa))
            .collect();
        let mut vis_to_log = vec![0; bidi_level.len()];
        // SAFETY: The module's contract; both arrays have the length given.
        let hr = unsafe {
            ScriptLayout(
                int(bidi_level.len()),
                bidi_level.as_ptr(),
                vis_to_log.as_mut_ptr(),
                null_mut(),
            )
        };
        succeeded(hr).then_some(vis_to_log)
    }
}

/// `UniscribeStringIterator::CharInfo`.
#[derive(Clone, Copy, Debug, Default)]
struct CharInfo {
    /// Code point is suitable as a word break.
    word_stop: bool,
    /// Code point is the start of a grapheme cluster, i.e. a "character".
    char_stop: bool,
}

/// `UniscribeStringIterator`: string iterator using Uniscribe as a backend.
#[derive(Debug, Default)]
pub(crate) struct UniscribeStringIterator {
    /// Break information for each code point.
    str_info: Vec<CharInfo>,
    /// Mapping from UTF-16 code point position to index in the UTF-8 source string.
    utf16_to_utf8: Vec<usize>,

    /// Current iteration position.
    cur_pos: usize,
}

impl UniscribeStringIterator {
    /// Whether the cursor stops at its position.
    fn is_stop(&self, what: IterType) -> bool {
        let info = self.str_info[self.cur_pos];
        if what == IterType::ITER_WORD {
            info.word_stop
        } else {
            info.char_stop
        }
    }
}

impl Iterate for UniscribeStringIterator {
    #[expect(unsafe_code, reason = "a Uniscribe call over local buffers")]
    fn set_string(&mut self, s: &[u8]) {
        self.utf16_to_utf8.clear();
        self.str_info.clear();
        self.cur_pos = 0;

        /* Uniscribe operates on UTF-16, thus we have to convert the input string.
         * To be able to return proper offsets, we have to create a mapping at the same time. */
        let mut utf16_str = Vec::new(); // UTF-16 copy of the string.
        for (idx, c) in utf8_view(s) {
            append_to_buffer(&mut utf16_str, c);
            self.utf16_to_utf8.resize(utf16_str.len(), idx);
        }
        self.utf16_to_utf8.push(s.len());

        /* Query Uniscribe for word and cluster break information. */
        self.str_info
            .resize(self.utf16_to_utf8.len(), CharInfo::default());

        if !utf16_str.is_empty() {
            /* Itemize string into language runs. */
            let runs = uniscribe_itemize_string(&utf16_str);

            for run in runs.windows(2) {
                /* Get information on valid word and character break.s */
                let start = index(run[0].iCharPos);
                let text = &utf16_str[start..index(run[1].iCharPos)];
                let mut attr = vec![SCRIPT_LOGATTR::default(); text.len()];
                // SAFETY: The module's contract; both arrays have the length given.
                unsafe {
                    ScriptBreak(
                        text.as_ptr(),
                        int(text.len()),
                        &raw const run[0].a,
                        attr.as_mut_ptr(),
                    )
                };

                /* Extract the information we're interested in. */
                for (c, (&attr, info)) in attr.iter().zip(&mut self.str_info[start..]).enumerate() {
                    /* First character of a run is always a valid word break. */
                    info.word_stop = f_word_stop(attr) || c == 0;
                    info.char_stop = f_char_stop(attr);
                }
            }
        }

        /* End-of-string is always a valid stopping point. */
        let end = self.str_info.last_mut().expect("the end of the string");
        end.char_stop = true;
        end.word_stop = true;
    }

    fn set_cur_position(&mut self, pos: usize) -> usize {
        /* Convert incoming position to an UTF-16 string index. */
        let found = self.utf16_to_utf8.iter().position(|&utf8| utf8 == pos);
        self.cur_pos = found.unwrap_or(0);

        /* Sanitize in case we get a position inside a grapheme cluster. */
        while self.cur_pos > 0 && !self.is_stop(IterType::ITER_CHARACTER) {
            self.cur_pos -= 1;
        }

        self.utf16_to_utf8[self.cur_pos]
    }

    fn next(&mut self, what: IterType) -> usize {
        native_assert!(self.cur_pos <= self.utf16_to_utf8.len());
        native_assert!(what == IterType::ITER_CHARACTER || what == IterType::ITER_WORD);

        if self.cur_pos == self.utf16_to_utf8.len() {
            return END;
        }

        loop {
            self.cur_pos += 1;
            if self.cur_pos == self.utf16_to_utf8.len() {
                return END;
            }
            if self.is_stop(what) {
                return self.utf16_to_utf8[self.cur_pos];
            }
        }
    }

    fn prev(&mut self, what: IterType) -> usize {
        native_assert!(self.cur_pos <= self.utf16_to_utf8.len());
        native_assert!(what == IterType::ITER_CHARACTER || what == IterType::ITER_WORD);

        if self.cur_pos == 0 {
            return END;
        }

        loop {
            self.cur_pos -= 1;
            if self.cur_pos == 0 || self.is_stop(what) {
                return self.utf16_to_utf8[self.cur_pos];
            }
        }
    }
}

#[cfg(test)]
mod tests;
