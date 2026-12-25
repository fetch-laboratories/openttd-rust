/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Handling of laying out with ICU / `HarfBuzz` (`gfx_layout_icu.cpp`).
//!
//! Contract: as the text layout's, [`crate::gfx_layout`].

use crate::gfx_layout::{FontRun, LayoutLine};
use std::ffi::CStr;

/// `ICUParagraphLayout`: a paragraph that ICU and `HarfBuzz` lay out.
#[derive(Debug)]
pub(crate) struct ICUParagraphLayout {
    /// The text in UTF-16.
    buff: Vec<u16>,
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
    let _ = (ICUParagraphLayout { buff }, font_mapping);
    None
}

/// `InitializeLayouter`: initialize data needed for the ICU layouter.
pub(crate) fn initialize_layouter(isocode: &CStr) {
    let _ = isocode;
}

impl ICUParagraphLayout {
    /// `Reflow`: reset the position to the start of the paragraph.
    pub(crate) fn reflow(&mut self) {
        self.buff.clear();
    }

    /// `NextLine`: construct a new line with a maximum width, or `None` when at the end of the
    /// paragraph.
    pub(crate) fn next_line(&mut self, max_width: i32) -> Option<LayoutLine> {
        let _ = max_width;
        None
    }
}
