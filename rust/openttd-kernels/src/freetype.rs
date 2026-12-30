/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The installed `FreeType` library, through its C functions.
//!
//! The feature `freetype` builds this module, and `CMake` sets it where it finds the library.
//!
//! Safety contract: a [`Face`] is open from [`Face::new`] to [`Face::done`], and no copy of it is
//! used afterwards. The library and its faces are used at startup or under the game-state mutex.
//! The records below end at the last field used here, so they are only read behind a pointer that
//! `FreeType` gave. A [`Glyph`]'s bitmap lasts until its face renders the next glyph.

use crate::error_func::terminate;
use crate::game_state::GameState;
use crate::services::ffi_slice;
use std::ffi::{CStr, c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::ptr;

/// `FT_Error`, of a call that failed.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Error(pub(crate) c_int);
impl Error {
    /// `FT_Err_Cannot_Open_Resource`.
    #[cfg(feature = "fontconfig")]
    pub(crate) const CANNOT_OPEN_RESOURCE: Self = Self(0x01);
    /// `FT_Err_Invalid_CharMap_Handle`.
    pub(crate) const INVALID_CHAR_MAP_HANDLE: Self = Self(0x26);
}

/// The result of a function that returns an `FT_Error`, where zero is `FT_Err_Ok`.
const fn check(error: c_int) -> Result<(), Error> {
    if error == 0 {
        Ok(())
    } else {
        Err(Error(error))
    }
}

/// `ft_encoding_unicode`.
const FT_ENCODING_UNICODE: c_uint = u32::from_be_bytes(*b"unic");
/// `ft_sfnt_head`.
const FT_SFNT_HEAD: c_uint = 0;
/// `FT_RENDER_MODE_NORMAL`.
const FT_RENDER_MODE_NORMAL: c_uint = 0;
/// `FT_RENDER_MODE_MONO`.
const FT_RENDER_MODE_MONO: c_uint = 2;
/// `FT_LOAD_TARGET_NORMAL`.
const FT_LOAD_TARGET_NORMAL: i32 = 0;
/// `FT_LOAD_TARGET_MONO`.
const FT_LOAD_TARGET_MONO: i32 = 2 << 16;
/// `FT_PIXEL_MODE_GRAY`.
const FT_PIXEL_MODE_GRAY: u8 = 2;

/// `FT_Generic`: the application's data and its finalizer.
type Generic = [*mut c_void; 2];

/// `FT_Bitmap_Size`, whole because a face has an array of them.
#[repr(C)]
struct BitmapSize {
    height: i16,
    _width: i16,
    _size_and_ppem: [c_long; 3],
}

/// `FT_CharMapRec`.
#[repr(C)]
pub(crate) struct CharMapRec {
    _face: *mut c_void,
    _encoding: c_uint,
    platform_id: u16,
    encoding_id: u16,
}

/// `FT_Bitmap`, whole because it is within a glyph slot.
#[repr(C)]
struct Bitmap {
    rows: c_uint,
    width: c_uint,
    pitch: c_int,
    buffer: *const u8,
    _num_grays: u16,
    pixel_mode: u8,
    _palette_mode: u8,
    _palette: *mut c_void,
}

/// `FT_GlyphSlotRec`, up to `bitmap_top`.
#[repr(C)]
struct GlyphSlotRec {
    _owners: [*mut c_void; 3],
    _glyph_index: c_uint,
    _generic: Generic,
    _metrics: [c_long; 8],
    _linear_advances: [c_long; 2],
    /// The `x` and `y` of `advance`.
    advance: [c_long; 2],
    _format: c_uint,
    bitmap: Bitmap,
    bitmap_left: c_int,
    bitmap_top: c_int,
}

/// `FT_SizeRec`, with `metrics` up to its `descender`.
#[repr(C)]
struct SizeRec {
    _face: *mut c_void,
    _generic: Generic,
    _ppem: [u16; 2],
    _scales: [c_long; 2],
    ascender: c_long,
    descender: c_long,
}

/// `FT_FaceRec`, up to `size`.
#[repr(C)]
struct FaceRec {
    _counts_and_flags: [c_long; 5],
    family_name: *const c_char,
    style_name: *const c_char,
    num_fixed_sizes: c_int,
    available_sizes: *const BitmapSize,
    num_charmaps: c_int,
    charmaps: *const *mut CharMapRec,
    _generic: Generic,
    _bbox: [c_long; 4],
    _units_and_extents: [u16; 8],
    glyph: *mut GlyphSlotRec,
    size: *const SizeRec,
}

/// `TT_Header`, up to `Lowest_Rec_PPEM`.
#[repr(C)]
struct TtHeader {
    _versions_and_checks: [c_long; 4],
    _flags_and_units: [u16; 2],
    _dates: [c_ulong; 4],
    _bounds_and_style: [u16; 5],
    lowest_rec_ppem: u16,
}

// `services_constants.cpp` checks the same numbers against the library's headers.
#[cfg(all(target_os = "linux", target_pointer_width = "64"))]
const _: [(); 1] = [(); (size_of::<BitmapSize>() == 32
    && std::mem::offset_of!(BitmapSize, height) == 0
    && std::mem::offset_of!(CharMapRec, platform_id) == 12
    && std::mem::offset_of!(CharMapRec, encoding_id) == 14
    && std::mem::offset_of!(Bitmap, rows) == 0
    && std::mem::offset_of!(Bitmap, width) == 4
    && std::mem::offset_of!(Bitmap, pitch) == 8
    && std::mem::offset_of!(Bitmap, buffer) == 16
    && std::mem::offset_of!(Bitmap, pixel_mode) == 26
    && std::mem::offset_of!(GlyphSlotRec, advance) == 128
    && std::mem::offset_of!(GlyphSlotRec, bitmap) == 152
    && std::mem::offset_of!(GlyphSlotRec, bitmap_left) == 192
    && std::mem::offset_of!(GlyphSlotRec, bitmap_top) == 196
    && std::mem::offset_of!(SizeRec, ascender) == 48
    && std::mem::offset_of!(SizeRec, descender) == 56
    && std::mem::offset_of!(FaceRec, family_name) == 40
    && std::mem::offset_of!(FaceRec, style_name) == 48
    && std::mem::offset_of!(FaceRec, num_fixed_sizes) == 56
    && std::mem::offset_of!(FaceRec, available_sizes) == 64
    && std::mem::offset_of!(FaceRec, num_charmaps) == 72
    && std::mem::offset_of!(FaceRec, charmaps) == 80
    && std::mem::offset_of!(FaceRec, glyph) == 152
    && std::mem::offset_of!(FaceRec, size) == 160
    && std::mem::offset_of!(TtHeader, lowest_rec_ppem) == 82) as usize];

/// The library's functions.
macro_rules! freetype_functions {
    ($($functions:tt)*) => {
        #[expect(unsafe_code, reason = "the FreeType library's C functions")]
        unsafe extern "C" {
            $($functions)*
        }
    };
}

freetype_functions! {
    fn FT_Done_Face(face: *mut FaceRec) -> c_int;
    fn FT_Get_Char_Index(face: *mut FaceRec, charcode: c_ulong) -> c_uint;
    fn FT_Get_Sfnt_Table(face: *mut FaceRec, tag: c_uint) -> *const c_void;
    fn FT_Done_FreeType(library: *mut c_void) -> c_int;
    fn FT_Init_FreeType(library: *mut *mut c_void) -> c_int;
    fn FT_Library_Version(
        library: *mut c_void,
        major: *mut c_int,
        minor: *mut c_int,
        patch: *mut c_int,
    );
    fn FT_Load_Glyph(face: *mut FaceRec, glyph_index: c_uint, flags: i32) -> c_int;
    fn FT_New_Face(
        library: *mut c_void,
        filepathname: *const c_char,
        face_index: c_long,
        face: *mut *mut FaceRec,
    ) -> c_int;
    fn FT_Render_Glyph(slot: *mut GlyphSlotRec, render_mode: c_uint) -> c_int;
    fn FT_Select_Charmap(face: *mut FaceRec, encoding: c_uint) -> c_int;
    fn FT_Select_Size(face: *mut FaceRec, strike_index: c_int) -> c_int;
    fn FT_Set_Charmap(face: *mut FaceRec, charmap: *mut CharMapRec) -> c_int;
    fn FT_Set_Pixel_Sizes(face: *mut FaceRec, width: c_uint, height: c_uint) -> c_int;
}

/// `_ft_library`: null until [`init`]. It stays open until the process ends.
static FT_LIBRARY: GameState<*mut c_void> = GameState::new(ptr::null_mut());

/// Whether the library is initialized.
#[expect(unsafe_code, reason = "one load of the module's static")]
pub(crate) fn is_initialized() -> bool {
    // SAFETY: The module's contract.
    !unsafe { *FT_LIBRARY.get() }.is_null()
}

/// `FT_Init_FreeType(&_ft_library)`.
#[expect(
    unsafe_code,
    reason = "FreeType stores its handle in the module's static"
)]
pub(crate) fn init() -> Result<(), Error> {
    // SAFETY: The module's contract; the static is writable for the handle.
    check(unsafe { FT_Init_FreeType(FT_LIBRARY.get()) })
}

/// `FT_Library_Version`: the version of the installed library, of a handle made for it.
#[expect(unsafe_code, reason = "FreeType calls over local variables")]
pub(crate) fn version() -> [c_int; 3] {
    let mut library = ptr::null_mut();
    let [mut major, mut minor, mut patch] = [0; 3];
    // SAFETY: The handle is this function's own, and FreeType takes a null one in either call.
    unsafe {
        FT_Init_FreeType(&raw mut library);
        FT_Library_Version(library, &raw mut major, &raw mut minor, &raw mut patch);
        FT_Done_FreeType(library);
    }
    [major, minor, patch]
}

/// `c_str()` of the text with a NUL behind it: it ends at the first NUL.
pub(crate) fn c_str(terminated: &[u8]) -> &CStr {
    CStr::from_bytes_until_nul(terminated).expect("the text ends in a NUL")
}

/// The text that `fmt::format` writes for a `const char *`, which throws for a null one.
#[expect(unsafe_code, reason = "a view of a name of an open face")]
fn text(name: *const c_char) -> Vec<u8> {
    if name.is_null() {
        terminate("string pointer is null");
    }
    // SAFETY: A face's names are terminated and live as long as the face.
    unsafe { CStr::from_ptr(name) }.to_bytes().to_vec()
}

/// A length that a record gives.
fn length(count: c_int) -> usize {
    usize::try_from(count).unwrap_or(0)
}

/// `value >> 6` of an `FT_Pos` in 1/64 pixels, which the original stores in an `int`. An `FT_Pos`
/// is a `long`, of 32 or 64 bits.
#[expect(
    clippy::cast_possible_truncation,
    reason = "the original stores `FT_Pos` measures in an `int`"
)]
fn pixels(value: impl Into<i64>) -> i32 {
    (value.into() >> 6) as i32
}

/// `FT_Face`: a font face that the library opened.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Face(*mut FaceRec);

/// What a face's glyph slot holds of a rendered glyph.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Glyph {
    /// `bitmap.width`.
    pub(crate) width: u32,
    /// `bitmap.rows`.
    pub(crate) rows: u32,
    /// `bitmap.pitch`.
    pitch: c_int,
    /// `bitmap.buffer`.
    buffer: *const u8,
    /// `bitmap.pixel_mode == FT_PIXEL_MODE_GRAY`.
    pub(crate) is_gray: bool,
    /// `bitmap_left`.
    pub(crate) left: i32,
    /// `bitmap_top`.
    pub(crate) top: i32,
    /// `advance.x`, in 1/64 pixels.
    pub(crate) advance: c_long,
}

impl Glyph {
    /// The rows of the bitmap from the top, `bitmap.pitch` bytes each.
    #[expect(unsafe_code, reason = "a view of the bitmap in the glyph slot")]
    pub(crate) fn bitmap_rows(&self) -> impl Iterator<Item = &[u8]> + Clone {
        // The renderers and the bitmap fonts store the rows downwards.
        let pitch = length(self.pitch);
        // SAFETY: The module's contract: the buffer has this many bytes for each row.
        let bytes = unsafe { ffi_slice(self.buffer, pitch * self.rows as usize) };
        bytes.chunks_exact(pitch.max(1))
    }
}

/// The `FT_LOAD_TARGET_*` flags a glyph is loaded with, with 256 levels of gray if `aa`.
pub(crate) const fn load_target(aa: bool) -> i32 {
    if aa {
        FT_LOAD_TARGET_NORMAL
    } else {
        FT_LOAD_TARGET_MONO
    }
}

impl Face {
    /// The `FT_Face` itself, for `HarfBuzz`.
    #[cfg(feature = "harfbuzz")]
    pub(crate) const fn as_ptr(self) -> *mut c_void {
        self.0.cast()
    }

    /// `FT_New_Face`, of the initialized library.
    #[expect(unsafe_code, reason = "a FreeType call on a terminated name")]
    pub(crate) fn new(filepathname: &CStr, face_index: i32) -> Result<Self, Error> {
        let mut face = ptr::null_mut();
        // SAFETY: The name is terminated and lives for the call; the library is initialized.
        check(unsafe {
            FT_New_Face(
                *FT_LIBRARY.get(),
                filepathname.as_ptr(),
                c_long::from(face_index),
                &raw mut face,
            )
        })?;
        Ok(Self(face))
    }

    /// `FT_Done_Face`; no copy of the face is used again.
    #[expect(unsafe_code, reason = "a FreeType call on an open face")]
    pub(crate) fn done(self) {
        // SAFETY: The module's contract.
        unsafe { FT_Done_Face(self.0) };
    }

    /// `family_name`.
    #[expect(unsafe_code, reason = "reads the record of an open face")]
    pub(crate) fn family_name(self) -> Vec<u8> {
        // SAFETY: The module's contract.
        text(unsafe { (*self.0).family_name })
    }

    /// `style_name`.
    #[expect(unsafe_code, reason = "reads the record of an open face")]
    pub(crate) fn style_name(self) -> Vec<u8> {
        // SAFETY: The module's contract.
        text(unsafe { (*self.0).style_name })
    }

    /// `Lowest_Rec_PPEM` of the face's `ft_sfnt_head` table, if it has one.
    #[expect(unsafe_code, reason = "reads a table of an open face")]
    pub(crate) fn lowest_rec_ppem(self) -> Option<u16> {
        // SAFETY: The module's contract; the table is null or a `TT_Header` of the face.
        unsafe {
            let head: *const TtHeader = FT_Get_Sfnt_Table(self.0, FT_SFNT_HEAD).cast();
            (!head.is_null()).then(|| (*head).lowest_rec_ppem)
        }
    }

    /// `FT_Set_Pixel_Sizes(face, 0, pixel_height)`.
    #[expect(unsafe_code, reason = "a FreeType call on an open face")]
    pub(crate) fn set_pixel_sizes(self, pixel_height: u32) -> Result<(), Error> {
        // SAFETY: The module's contract.
        check(unsafe { FT_Set_Pixel_Sizes(self.0, 0, pixel_height) })
    }

    /// The `height` of each of the `available_sizes`.
    #[expect(unsafe_code, reason = "reads the record of an open face")]
    pub(crate) fn fixed_heights(self) -> Vec<i32> {
        // SAFETY: The module's contract: the face has this many sizes.
        let sizes =
            unsafe { ffi_slice((*self.0).available_sizes, length((*self.0).num_fixed_sizes)) };
        sizes.iter().map(|bs| i32::from(bs.height)).collect()
    }

    /// `FT_Select_Size`.
    #[expect(unsafe_code, reason = "a FreeType call on an open face")]
    pub(crate) fn select_size(self, strike_index: i32) -> Result<(), Error> {
        // SAFETY: The module's contract; `FreeType` checks the index.
        check(unsafe { FT_Select_Size(self.0, strike_index) })
    }

    /// `size->metrics.ascender >> 6` and `size->metrics.descender >> 6`, in pixels.
    #[expect(unsafe_code, reason = "reads the record of an open face")]
    pub(crate) fn size_metrics(self) -> (i32, i32) {
        // SAFETY: The module's contract; `FT_New_Face` makes the size.
        unsafe {
            let size = (*self.0).size;
            (pixels((*size).ascender), pixels((*size).descender))
        }
    }

    /// `FT_Select_Charmap(face, ft_encoding_unicode)`.
    #[expect(unsafe_code, reason = "a FreeType call on an open face")]
    pub(crate) fn select_unicode_charmap(self) -> Result<(), Error> {
        // SAFETY: The module's contract.
        check(unsafe { FT_Select_Charmap(self.0, FT_ENCODING_UNICODE) })
    }

    /// The `charmaps`, each with its `platform_id` and `encoding_id`.
    #[expect(unsafe_code, reason = "reads the records of an open face")]
    pub(crate) fn charmaps(self) -> Vec<(CharMap, u16, u16)> {
        // SAFETY: The module's contract: the face has this many maps, which live as long as it.
        unsafe {
            ffi_slice((*self.0).charmaps, length((*self.0).num_charmaps))
                .iter()
                .map(|&map| (CharMap(map), (*map).platform_id, (*map).encoding_id))
                .collect()
        }
    }

    /// `FT_Set_Charmap`, of one of the face's `charmaps`.
    #[expect(unsafe_code, reason = "a FreeType call on an open face")]
    pub(crate) fn set_charmap(self, charmap: CharMap) -> Result<(), Error> {
        // SAFETY: The module's contract; the map is of an open face, and `FreeType` checks whose.
        check(unsafe { FT_Set_Charmap(self.0, charmap.0) })
    }

    /// `FT_Get_Char_Index`: the glyph of a character, or 0.
    #[expect(unsafe_code, reason = "a FreeType call on an open face")]
    pub(crate) fn get_char_index(self, charcode: u32) -> u32 {
        // SAFETY: The module's contract.
        unsafe { FT_Get_Char_Index(self.0, c_ulong::from(charcode)) }
    }

    /// `FT_Load_Glyph` and `FT_Render_Glyph`, with 256 levels of gray if `aa`. The errors of both
    /// are ignored: the glyph is what the slot then holds.
    #[expect(unsafe_code, reason = "FreeType calls on an open face and its slot")]
    pub(crate) fn render_glyph(self, glyph_index: u32, aa: bool) -> Glyph {
        let render_mode = if aa {
            FT_RENDER_MODE_NORMAL
        } else {
            FT_RENDER_MODE_MONO
        };
        // SAFETY: The module's contract; `FT_New_Face` makes the slot, which stays the face's.
        unsafe {
            FT_Load_Glyph(self.0, glyph_index, load_target(aa));
            let slot = (*self.0).glyph;
            FT_Render_Glyph(slot, render_mode);
            let bitmap = &raw const (*slot).bitmap;
            Glyph {
                width: (*bitmap).width,
                rows: (*bitmap).rows,
                pitch: (*bitmap).pitch,
                buffer: (*bitmap).buffer,
                is_gray: (*bitmap).pixel_mode == FT_PIXEL_MODE_GRAY,
                left: (*slot).bitmap_left,
                top: (*slot).bitmap_top,
                advance: (*slot).advance[0],
            }
        }
    }
}

/// `FT_CharMap`: a character map of an open face.
#[repr(transparent)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct CharMap(*mut CharMapRec);
