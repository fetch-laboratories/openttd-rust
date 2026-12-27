/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What no run of the games shows: lines that the cache has dropped.

use super::*;
use crate::fontcache::SPRITE_GLYPH;
use crate::fontcache::spritefontcache::set_unicode_glyph;
use crate::gfxinit::testing::install_default;

const FS: FontSize = FontSize::FS_NORMAL;

/// The glyphs of a line's runs.
fn glyphs(line: &LayoutLine) -> Vec<GlyphID> {
    line.runs
        .iter()
        .flat_map(|run| run.glyphs.to_vec())
        .collect()
}

#[test]
fn a_layouter_keeps_the_lines_that_the_cache_has_dropped() {
    install_default();
    for digit in b'0'..=b'9' {
        set_unicode_glyph(FS, digit.into(), digit.into());
    }
    let texts: Vec<String> = (0..5000).map(|line| line.to_string()).collect();
    let layout = Layouter::new(texts.join("\n").as_bytes(), i32::MAX, FS);
    assert_eq!(layout.lines().len(), texts.len());
    for (line, text) in layout.lines().zip(&texts) {
        let expected: Vec<_> = text.bytes().map(|c| SPRITE_GLYPH | u32::from(c)).collect();
        assert_eq!(glyphs(line), expected);
    }
}
