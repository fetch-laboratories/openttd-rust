/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! What no run of the games shows: lines that the cache has dropped, and the layout of a platform
//! other than the build machine's.

use super::*;
use crate::fontcache::SPRITE_GLYPH;
use crate::fontcache::spritefontcache::set_unicode_glyph;
use crate::gfx_layout_native::{Services, openttd_rust_layout_add_run};
use crate::gfxinit::testing::{install_default, record, take};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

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

/// Whether the platform's one paragraph has its line still to give.
static HAS_LINE: AtomicBool = AtomicBool::new(false);
static PARAGRAPH: u8 = 0;

/// Lays out each text that does not start with an `x`.
#[expect(unsafe_code, reason = "reads the caller's text and fonts")]
extern "C" fn layout_paragraph(
    buff: *mut u16,
    length: usize,
    fonts: *const FontRun,
    font_count: usize,
) -> *mut c_void {
    // SAFETY: The caller passes this many of each.
    let (text, fonts) = unsafe {
        (
            std::slice::from_raw_parts(buff, length),
            std::slice::from_raw_parts(fonts, font_count),
        )
    };
    let ends: Vec<_> = fonts
        .iter()
        .map(|run| (run.end, run.font.colour.to_underlying()))
        .collect();
    record(format!(
        "layout {} {ends:?}",
        String::from_utf16_lossy(text)
    ));
    if text[0] == u16::from(b'x') {
        return std::ptr::null_mut();
    }
    (&raw const PARAGRAPH).cast_mut().cast()
}
extern "C" fn reflow(_: *mut c_void) {
    HAS_LINE.store(true, Ordering::Relaxed);
}
#[expect(unsafe_code, reason = "fills the caller's line")]
extern "C" fn next_line(_: *mut c_void, _: i32, runs: *mut c_void, width: *mut i32) -> u8 {
    if !HAS_LINE.swap(false, Ordering::Relaxed) {
        return 0;
    }
    let mut glyphs = [7, 8];
    let mut positions = [Position::new(0, 3, 0), Position::new(4, 9, 0)];
    let mut glyph_to_char = [0, 2];
    let font = Font::new(FS, TextColour::TC_RED);
    // SAFETY: The caller's list and width; the arrays have two elements each.
    unsafe {
        openttd_rust_layout_add_run(
            runs,
            font,
            glyphs.as_ptr(),
            positions.as_ptr(),
            glyph_to_char.as_ptr(),
            2,
        );
        *width = 10;
    }
    // The platform's arrays end with its line.
    glyphs.fill(0);
    positions.fill(Position::at(0));
    glyph_to_char.fill(0);
    1
}
extern "C" fn free_paragraph(_: *mut c_void) {
    record("free");
}
extern "C" fn reset_script_cache(_: FontSize) {
    record("reset script cache");
}

#[test]
fn a_platform_layout_gives_its_lines_and_yields_to_the_fallback() {
    static TABLE: Services = Services {
        free_paragraph,
        layout_paragraph,
        next_line,
        reflow,
        reset_script_cache,
    };
    install_default();
    gfx_layout_native::SERVICES.exchange(&raw const TABLE);

    // U+E05? selects a colour, here blue, and U+1F682 is two UTF-16 units.
    let blue = char::from_u32(SCC_BLUE).unwrap();
    let text = "\u{1F682}b";
    let layout = Layouter::new(text.as_bytes(), 50, FS);
    assert_eq!(take(), ["layout \u{1F682}b [(3, 255)]"]);
    let failed = Layouter::new(format!("x{blue}y").as_bytes(), 50, FS);
    assert_eq!(take(), ["layout xy [(1, 255), (2, 0)]"]);
    // The fallback starts in the colour from before the platform's attempt.
    let colours = |layout: &Layouter| -> Vec<_> {
        let line = layout.lines().next().unwrap();
        line.runs.iter().map(|run| run.font.colour).collect()
    };
    assert_eq!(
        colours(&failed),
        [TextColour::TC_INVALID, TextColour::TC_BLUE]
    );

    // The paragraph goes before the cache of its scripts, and the line stays.
    reset_font_cache(FS);
    assert_eq!(take(), ["free", "reset script cache"]);
    assert_eq!(layout.lines().len(), 1);
    assert_eq!(glyphs(layout.lines().next().unwrap()), [7, 8]);
    assert_eq!(colours(&layout), [TextColour::TC_RED]);
    assert_eq!(layout.get_bounds(), (10, 0));
    assert_eq!(layout.get_char_at_position(text.as_bytes(), 9, 0), Some(4));
    assert_eq!(
        layout.get_char_position(text.as_bytes(), 4),
        Position::new(4, 9, 0)
    );
}
