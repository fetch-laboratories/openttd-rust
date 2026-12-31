/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The installed `HarfBuzz` library, through its C functions.
//!
//! The feature `harfbuzz` builds this module, and `CMake` sets it where it finds the library,
//! `FreeType` and ICU.
//!
//! Safety contract: a handle a type of this module holds is a reference that the type releases
//! once, when it drops. The library never returns null for one: without memory it gives an inert
//! object. A font holds a reference to its `FreeType` face.

use crate::freetype::Face;
use crate::services::ffi_slice;
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::mem::offset_of;
use std::ptr;

/// `hb_direction_t`: the direction of a text segment.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Direction(c_uint);
impl Direction {
    /// `HB_DIRECTION_LTR`.
    pub(crate) const HB_DIRECTION_LTR: Self = Self(4);
    /// `HB_DIRECTION_RTL`.
    pub(crate) const HB_DIRECTION_RTL: Self = Self(5);
}

/// `HB_BUFFER_CLUSTER_LEVEL_MONOTONE_GRAPHEMES`.
const HB_BUFFER_CLUSTER_LEVEL_MONOTONE_GRAPHEMES: c_uint = 0;

/// `hb_glyph_info_t`: a glyph, and its relation to the text.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct GlyphInfo {
    /// The glyph of the font.
    pub(crate) codepoint: u32,
    _mask: u32,
    /// The index of the character in the text that the glyph comes from.
    pub(crate) cluster: u32,
    _vars: [u32; 2],
}

/// `hb_glyph_position_t`: where a glyph goes, in the scale of the font.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct GlyphPosition {
    /// How far the line advances after the glyph.
    pub(crate) x_advance: i32,
    _y_advance: i32,
    /// How far the glyph moves to the right before it is drawn.
    pub(crate) x_offset: i32,
    /// How far the glyph moves upwards before it is drawn.
    pub(crate) y_offset: i32,
    _var: u32,
}

// `services_constants.cpp` checks the same numbers against the library's headers.
const _: [(); 1] = [(); (size_of::<GlyphInfo>() == 20
    && offset_of!(GlyphInfo, codepoint) == 0
    && offset_of!(GlyphInfo, cluster) == 8
    && size_of::<GlyphPosition>() == 20
    && offset_of!(GlyphPosition, x_advance) == 0
    && offset_of!(GlyphPosition, x_offset) == 8
    && offset_of!(GlyphPosition, y_offset) == 12) as usize];

/// The library's functions.
macro_rules! harfbuzz_functions {
    ($($functions:tt)*) => {
        #[expect(unsafe_code, reason = "the HarfBuzz library's C functions")]
        unsafe extern "C" {
            $($functions)*
        }
    };
}

harfbuzz_functions! {
    fn hb_buffer_add_utf16(
        buffer: *mut c_void,
        text: *const u16,
        text_length: c_int,
        item_offset: c_uint,
        item_length: c_int,
    );
    fn hb_buffer_create() -> *mut c_void;
    fn hb_buffer_destroy(buffer: *mut c_void);
    fn hb_buffer_get_glyph_infos(buffer: *mut c_void, length: *mut c_uint) -> *const GlyphInfo;
    fn hb_buffer_get_glyph_positions(
        buffer: *mut c_void,
        length: *mut c_uint,
    ) -> *const GlyphPosition;
    fn hb_buffer_set_cluster_level(buffer: *mut c_void, cluster_level: c_uint);
    fn hb_buffer_set_direction(buffer: *mut c_void, direction: Direction);
    fn hb_buffer_set_language(buffer: *mut c_void, language: *const c_void);
    fn hb_buffer_set_script(buffer: *mut c_void, script: u32);
    fn hb_font_destroy(font: *mut c_void);
    fn hb_ft_font_create_referenced(ft_face: *mut c_void) -> *mut c_void;
    fn hb_ft_font_set_load_flags(font: *mut c_void, load_flags: c_int);
    fn hb_language_from_string(str: *const c_char, len: c_int) -> *const c_void;
    fn hb_script_from_string(str: *const c_char, len: c_int) -> u32;
    fn hb_shape(
        font: *mut c_void,
        buffer: *mut c_void,
        features: *const c_void,
        num_features: c_uint,
    );
}

/// `hb_font_t`, over a `FreeType` face.
#[derive(Debug)]
pub(crate) struct Font(*mut c_void);

impl Font {
    /// `hb_ft_font_create_referenced`, whose glyphs are loaded with these `FT_LOAD_TARGET_*` flags.
    #[expect(unsafe_code, reason = "HarfBuzz calls on an open face and a new font")]
    pub(crate) fn new(face: Face, load_target: i32) -> Self {
        // SAFETY: The module's contract; the face is open, as `freetype.rs` requires.
        unsafe {
            let font = hb_ft_font_create_referenced(face.as_ptr());
            hb_ft_font_set_load_flags(font, load_target);
            Self(font)
        }
    }
}

impl Drop for Font {
    #[expect(unsafe_code, reason = "releases the reference the font holds")]
    fn drop(&mut self) {
        // SAFETY: The module's contract.
        unsafe { hb_font_destroy(self.0) };
    }
}

/// `hb_buffer_t`: a segment of text, and after [`Self::shape`] its glyphs.
#[derive(Debug)]
pub(crate) struct Buffer(*mut c_void);

impl Buffer {
    /// `hb_buffer_create` and `hb_buffer_add_utf16`: the segment of `text` from `start` on that
    /// is `length` long. The text around it is its context.
    #[expect(unsafe_code, reason = "HarfBuzz calls on a new buffer and a live text")]
    pub(crate) fn new(text: &[u16], start: usize, length: usize) -> Self {
        // SAFETY: The module's contract; the library copies what it needs of the text.
        unsafe {
            let buffer = hb_buffer_create();
            hb_buffer_add_utf16(
                buffer,
                text.as_ptr(),
                int(text.len()),
                int(start).cast_unsigned(),
                int(length),
            );
            Self(buffer)
        }
    }

    /// Set all the properties of this segment: `hb_buffer_set_direction`, `_script` with the
    /// ISO 15924 name, `_language` with the ISO code, and `_cluster_level` to the one that merges
    /// graphemes.
    #[expect(
        unsafe_code,
        reason = "HarfBuzz calls on a live buffer and terminated names"
    )]
    pub(crate) fn set_properties(
        &mut self,
        direction: Direction,
        script: Option<&CStr>,
        language: &CStr,
    ) {
        // SAFETY: The module's contract; the names are terminated, and the library takes a null
        // name of a script for an invalid one.
        unsafe {
            hb_buffer_set_direction(self.0, direction);
            let script = script.map_or(ptr::null(), CStr::as_ptr);
            hb_buffer_set_script(self.0, hb_script_from_string(script, -1));
            hb_buffer_set_language(self.0, hb_language_from_string(language.as_ptr(), -1));
            hb_buffer_set_cluster_level(self.0, HB_BUFFER_CLUSTER_LEVEL_MONOTONE_GRAPHEMES);
        }
    }

    /// `hb_shape` without features: turn the text into glyphs of the font.
    #[expect(unsafe_code, reason = "a HarfBuzz call on a live font and buffer")]
    pub(crate) fn shape(&mut self, font: &Font) {
        // SAFETY: The module's contract.
        unsafe { hb_shape(font.0, self.0, ptr::null(), 0) };
    }

    /// `hb_buffer_get_glyph_infos` and `hb_buffer_get_glyph_positions`: the glyphs in visual
    /// order.
    #[expect(unsafe_code, reason = "views of the arrays of a live buffer")]
    pub(crate) fn glyphs(&mut self) -> (&[GlyphInfo], &[GlyphPosition]) {
        let mut glyph_count = 0;
        // SAFETY: The module's contract; both arrays have this many entries, and stay while the
        // borrow keeps the buffer as it is.
        unsafe {
            let infos = hb_buffer_get_glyph_infos(self.0, &raw mut glyph_count);
            let positions = hb_buffer_get_glyph_positions(self.0, &raw mut glyph_count);
            let count = glyph_count as usize;
            (ffi_slice(infos, count), ffi_slice(positions, count))
        }
    }
}

impl Drop for Buffer {
    #[expect(unsafe_code, reason = "releases the reference the buffer holds")]
    fn drop(&mut self) {
        // SAFETY: The module's contract.
        unsafe { hb_buffer_destroy(self.0) };
    }
}

/// A length or an index of a text as the library takes it.
#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    reason = "the original's conversions of size_t lengths to int"
)]
const fn int(size: usize) -> c_int {
    size as c_int
}
