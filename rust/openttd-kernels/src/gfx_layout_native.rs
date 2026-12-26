/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The platform's own text layout, Uniscribe on Windows and `CoreText` on macOS, which stays
//! native (`gfx_layout_native.cpp`). Nothing binds its table on other systems.
//!
//! Contract: as the text layout's, [`crate::gfx_layout`]. A platform's paragraph views the buffer
//! it was made of, and is freed before it.

use crate::fontcache::GlyphID;
use crate::game_state::{ServiceSlot, ffi_slice};
use crate::gfx_layout::{Font, FontRun, LayoutLine, LayoutRun, Position};
use crate::gfx_type::FontSize;
use crate::industrytype::NativeVec;
use std::ffi::c_void;
use std::ptr::NonNull;

crate::abi::service_table! {
    fn abi_service_table;
    /// The platform's paragraph layout. `paragraph` is one that `layout_paragraph` returned.
    "OpenTTDLayoutServices" ["gfx_layout"] => pub struct Services {
        /// Delete the paragraph.
        pub free_paragraph: extern "C" fn(paragraph: *mut c_void),
        /// `GetParagraphLayout` of `length` UTF-16 units, which outlive the paragraph, in the
        /// fonts of `font_count` runs; null when the platform cannot lay them out.
        pub layout_paragraph: extern "C" fn(
            buff: *mut u16,
            length: usize,
            fonts: *const FontRun,
            font_count: usize,
        ) -> *mut c_void,
        /// `NextLine`: pass each run of the line with `runs` to
        /// `openttd_rust_layout_add_run`, and store the line's width. Returns 0 without a line.
        pub next_line: extern "C" fn(
            paragraph: *mut c_void,
            max_width: i32,
            runs: *mut c_void,
            width: *mut i32,
        ) -> u8,
        /// `Reflow`.
        pub reflow: extern "C" fn(paragraph: *mut c_void),
        /// `UniscribeResetScriptCache` or `MacOSResetScriptCache`.
        pub reset_script_cache: extern "C" fn(size: FontSize),
    }
}

/// The platform's table, or null where the platform has no layout of its own.
pub(crate) static SERVICES: ServiceSlot<Services> = ServiceSlot::null();

/// The platform's table, if it has a layout of its own.
#[expect(unsafe_code, reason = "reads the process-wide slot")]
pub(crate) fn services() -> Option<&'static Services> {
    // SAFETY: The slot holds null or a table that lives for the process, bound before `main`.
    unsafe { (*SERVICES.get()).as_ref() }
}

/// `AppendToBuffer`: append a wide character to the internal buffer.
#[expect(
    clippy::cast_possible_truncation,
    reason = "each unit has 16 bits; the original cuts a character to the platform's wide one"
)]
pub(crate) fn append_to_buffer(buff: &mut Vec<u16>, c: u32) {
    if c >= 0x01_0000 {
        // Character is encoded using surrogates in UTF-16.
        buff.push((((c - 0x01_0000) >> 10) + 0xD800) as u16);
        buff.push((((c - 0x01_0000) & 0x3FF) + 0xDC00) as u16);
    } else {
        buff.push(c as u16);
    }
}

/// A paragraph that the platform laid out.
#[derive(Debug)]
pub(crate) struct NativeParagraphLayout {
    services: &'static Services,
    paragraph: NonNull<c_void>,
    /// The text, which the paragraph views.
    _buff: Vec<u16>,
}

impl NativeParagraphLayout {
    /// `GetParagraphLayout`; `None` when the platform cannot lay the text out.
    pub(crate) fn new(
        services: &'static Services,
        mut buff: Vec<u16>,
        font_mapping: &[FontRun],
    ) -> Option<Self> {
        let length = buff.len();
        // Better safe than sorry.
        buff.push(0);
        let paragraph = (services.layout_paragraph)(
            buff.as_mut_ptr(),
            length,
            font_mapping.as_ptr(),
            font_mapping.len(),
        );
        Some(Self {
            services,
            paragraph: NonNull::new(paragraph)?,
            _buff: buff,
        })
    }

    /// `Reflow`.
    pub(crate) fn reflow(&mut self) {
        (self.services.reflow)(self.paragraph.as_ptr());
    }

    /// `NextLine`.
    pub(crate) fn next_line(&mut self, max_width: i32) -> Option<LayoutLine> {
        let mut runs: Vec<LayoutRun> = Vec::new();
        let mut width = 0;
        let has_line = (self.services.next_line)(
            self.paragraph.as_ptr(),
            max_width,
            (&raw mut runs).cast(),
            &raw mut width,
        );
        (has_line != 0).then(|| LayoutLine::new(runs, width, true))
    }
}

impl Drop for NativeParagraphLayout {
    fn drop(&mut self) {
        (self.services.free_paragraph)(self.paragraph.as_ptr());
    }
}

/// Bind the platform's table during static initialization.
///
/// # Safety
/// `services` lives for the process.
#[expect(
    unsafe_code,
    reason = "the binding export and its process-lifetime pointer contract"
)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_layout_bind(services: *const Services) {
    // The caller's contract: the table lives for the process.
    SERVICES.exchange(services);
}

/// Add a copy of a run of the platform's line to `runs`.
///
/// # Safety
/// `runs` is what `next_line` was called with, and `glyphs`, `positions` and `glyph_to_char` are
/// readable for `count` elements each.
#[expect(unsafe_code, reason = "a C ABI export over the platform's arrays")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_layout_add_run(
    runs: *mut c_void,
    font: Font,
    glyphs: *const GlyphID,
    positions: *const Position,
    glyph_to_char: *const i32,
    count: usize,
) {
    // SAFETY: This function's contract.
    unsafe {
        (*runs.cast::<Vec<LayoutRun>>()).push(LayoutRun {
            glyphs: NativeVec::from_vec(ffi_slice(glyphs, count).to_vec()),
            positions: NativeVec::from_vec(ffi_slice(positions, count).to_vec()),
            glyph_to_char: NativeVec::from_vec(ffi_slice(glyph_to_char, count).to_vec()),
            font,
        });
    }
}
