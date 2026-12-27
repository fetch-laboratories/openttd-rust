/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `os/windows/font_win32.cpp`: functions related to font handling on Win32.
//!
//! Contract: as the font caches', [`crate::fontcache`]. A [`Win32Font`] is loaded until
//! [`Win32Font::done`], after which nothing uses a copy of it. GDI reads and writes only the
//! font's own record and local buffers of the lengths it is given, and calls nothing of the
//! game but [`enum_font_callback`].

use super::truetypefontcache::{
    GlyphBitmap, GlyphEntry, GlyphSize, TrueTypeFontCache, UpperFont, determine_font_size,
};
use super::{
    FontMetrics, GlyphID, get_font_cache_font_name, get_font_cache_font_size,
    get_font_cache_sub_setting, spritefontcache,
};
use crate::byte_strings::native_str_contains_ignore_case;
use crate::control_codes::{SCC_SPRITE_END, SCC_SPRITE_START};
use crate::debug::{Bytes, debug, format};
use crate::error_func::user_error;
use crate::fileio_func::{file_exists, fio_find_full_path};
use crate::fileio_type::Subdirectory;
use crate::gfx_type::{FontSize, font_size_to_name};
use crate::library_loader::{get_symbol, open_library};
use crate::math::align;
use crate::services_assert::native_assert;
use crate::string_func::is_printable;
use crate::strings::MissingGlyphSearcher;
use crate::win32::{convert_from_fs, convert_to_fs, from_wide, int, show_info, to_wide, until_nul};
use crate::zoom_func::scale_gui_trad;
use std::ffi::c_void;
use std::ptr::{NonNull, null, null_mut};
use std::sync::OnceLock;
use windows_sys::Win32::Foundation::{GetLastError, LPARAM, MAX_PATH};
use windows_sys::Win32::Globalization::{
    GetLocaleInfoEx, LOCALE_FONTSIGNATURE, LOCALESIGNATURE, NEWTEXTMETRICEXW,
};
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, AddFontResourceExW, CLIP_DEFAULT_PRECIS, CreateCompatibleDC,
    CreateFontIndirectW, DEFAULT_CHARSET, DeleteDC, DeleteObject, ENUMLOGFONTEXW,
    EnumFontFamiliesExW, FF_MODERN, FIXED, FIXED_PITCH, FR_PRIVATE, FW_BOLD, FW_NORMAL, GDI_ERROR,
    GGI_MARK_NONEXISTING_GLYPHS, GGO_BITMAP, GGO_GLYPH_INDEX, GGO_GRAY8_BITMAP, GLYPHMETRICS,
    GetDC, GetGlyphIndicesW, GetGlyphOutlineW, GetOutlineTextMetricsW, HDC, HFONT, HGDIOBJ,
    LOGFONTW, MAT2, OUT_OUTLINE_PRECIS, OUT_TT_ONLY_PRECIS, OUTLINETEXTMETRICW, ReleaseDC,
    SYMBOL_CHARSET, SelectObject, TEXTMETRICW, TRUETYPE_FONTTYPE, VARIABLE_PITCH,
};

/// A character in UTF-16, and its number of units.
#[expect(
    clippy::cast_possible_truncation,
    reason = "each unit has 16 bits; the original cuts a character to a wide one"
)]
const fn surrogates(key: u32) -> ([u16; 2], i32) {
    if key >= 0x01_0000 {
        let lead = ((key - 0x01_0000) >> 10) + 0xD800;
        let trail = ((key - 0x01_0000) & 0x3FF) + 0xDC00;
        ([lead as u16, trail as u16], 2)
    } else {
        ([key as u16, 0], 1)
    }
}

/// `EFCParam`: what [`enum_font_callback`] works on.
struct EFCParam<'a> {
    locale: LOCALESIGNATURE,
    callback: MissingGlyphSearcher<'a>,
    fonts: Vec<Vec<u16>>,
}

impl EFCParam<'_> {
    /// `Add`: note the font. Returns whether it is new.
    fn add(&mut self, font: &[u16]) -> bool {
        if self.fonts.iter().any(|known| known == font) {
            return false;
        }

        self.fonts.push(font.to_vec());

        true
    }
}

/// `EnumFontCallback`: whether to go on after this font, which is 0 once a font has every glyph.
#[expect(unsafe_code, reason = "a callback of GDI over its records")]
unsafe extern "system" fn enum_font_callback(
    logfont: *const LOGFONTW,
    metric: *const TEXTMETRICW,
    r#type: u32,
    lparam: LPARAM,
) -> i32 {
    // SAFETY: `find_fallback_font` passes its record, which only this uses during the enumeration.
    // The records of GDI live for the call, and a TrueType font has the longer form of both.
    let (info, logfont, metric) = unsafe {
        let info = std::ptr::with_exposed_provenance_mut::<EFCParam<'_>>(lparam.cast_unsigned());
        (
            &mut *info,
            &*logfont.cast::<ENUMLOGFONTEXW>(),
            metric.cast::<NEWTEXTMETRICEXW>(),
        )
    };
    let full_name = until_nul(&logfont.elfFullName);

    /* Skip duplicates */
    if !info.add(full_name) {
        return 1;
    }
    /* Only use TrueType fonts */
    if r#type & TRUETYPE_FONTTYPE == 0 {
        return 1;
    }
    /* Don't use SYMBOL fonts */
    if logfont.elfLogFont.lfCharSet == SYMBOL_CHARSET {
        return 1;
    }
    /* Use monospaced fonts when asked for it. */
    let monospaced = FF_MODERN | FIXED_PITCH;
    if info.callback.monospace() && logfont.elfLogFont.lfPitchAndFamily & monospaced != monospaced {
        return 1;
    }

    /* The font has to have at least one of the supported locales to be usable. */
    // SAFETY: As above.
    let font_sig = unsafe { (*metric).ntmFontSig };
    let has_common = |font: &[u32], locale: &[u32]| {
        let mut bits = font.iter().zip(locale);
        bits.any(|(font, locale)| font & locale != 0)
    };
    /* First try Unicode Subset Bitfield. Keep Code Page Bitfield as a fallback. */
    if !has_common(&font_sig.fsUsb, &info.locale.lsUsb)
        && !has_common(&font_sig.fsCsb, &info.locale.lsCsbSupported)
    {
        return 1;
    }

    let mut font_name = [0; MAX_PATH as usize];
    let font_name = convert_from_fs(full_name, &mut font_name);

    info.callback
        .set_font_names(font_name, (&raw const logfont.elfLogFont).cast());
    if info.callback.find_missing_glyphs() {
        return 1;
    }
    debug!(fontcache, 1, "Fallback font: {}", Bytes(font_name));
    0 // stop enumerating
}

/// What a [`Win32Font`] owns.
struct FontRecord {
    /// Logical font information for selecting the font face.
    logfont: LOGFONTW,
    /// The font face associated with this font.
    font: HFONT,
    /// Cached GDI device context.
    dc: HDC,
    /// Old font selected into the GDI context.
    old_font: HGDIOBJ,
    /// Requested font size.
    req_size: i32,
    /// Cached copy of loaded font facename
    fontname: Vec<u8>,
    /// Temporary buffer for rendering glyphs.
    render_buffer: Vec<u8>,
}

/// `Win32FontCache`: a font that is based on a Win32 font.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Win32Font(NonNull<FontRecord>);

/// The measures of a font, `OUTLINETEXTMETRIC` with the texts that GDI puts behind it.
struct OutlineTextMetric(Vec<u64>);

impl OutlineTextMetric {
    /// `GetOutlineTextMetrics` of the font that is selected into the context.
    #[expect(unsafe_code, reason = "GDI fills a buffer of the size it asks for")]
    fn new(dc: HDC) -> Self {
        // SAFETY: Without a buffer the call asks for the size.
        let size = unsafe { GetOutlineTextMetricsW(dc, 0, null_mut()) };
        // Aligned for the record, and at least as long.
        let bytes = (size as usize).max(size_of::<OUTLINETEXTMETRICW>());
        let mut otm = Self(vec![0; bytes.div_ceil(size_of::<u64>())]);
        // SAFETY: The buffer has the size given.
        unsafe { GetOutlineTextMetricsW(dc, size, otm.0.as_mut_ptr().cast()) };
        otm
    }

    /// The record at the start.
    #[expect(unsafe_code, reason = "a view of the buffer's first bytes")]
    const fn record(&self) -> &OUTLINETEXTMETRICW {
        // SAFETY: `new` made the buffer long enough and aligned, and any bytes are a record.
        unsafe { &*self.0.as_ptr().cast() }
    }

    /// The text that `otmpFaceName` names by its offset from the record's start.
    #[expect(unsafe_code, reason = "a view of the buffer as UTF-16")]
    fn face_name(&self) -> &[u16] {
        // SAFETY: Every eight bytes of the buffer are four units.
        let units = unsafe { std::slice::from_raw_parts(self.0.as_ptr().cast(), self.0.len() * 4) };
        until_nul(&units[self.record().otmpFaceName.addr() / size_of::<u16>()..])
    }
}

/// The value of 0 to 64, inclusively, that GDI uses for anti-aliased rendering, mapped to 0 to
/// 255: we shift left by two and then subtract one.
fn alpha(value: u8) -> u8 {
    (value << 2).wrapping_sub(1)
}

impl Win32Font {
    /// `Win32FontCache`: create a new font. `logfont` is the font that has to be loaded, and
    /// `pixels` the number of pixels this font should be high.
    #[expect(unsafe_code, reason = "a GDI call without a precondition")]
    fn new(fs: FontSize, logfont: LOGFONTW, pixels: i32, metrics: &mut FontMetrics) -> Self {
        let record = Box::new(FontRecord {
            logfont,
            font: null_mut(),
            // SAFETY: A null asks for a context of the screen's kind.
            dc: unsafe { CreateCompatibleDC(null_mut()) },
            old_font: null_mut(),
            req_size: pixels,
            fontname: Vec::new(),
            render_buffer: Vec::new(),
        });
        let record = Box::leak(record);
        record.set_font_size(fs, metrics);
        Self(NonNull::from(record))
    }

    /// Use the font's record. `access` makes no call that comes back to it.
    #[expect(unsafe_code, reason = "the one borrow of the record")]
    fn with<R>(self, access: impl FnOnce(&mut FontRecord) -> R) -> R {
        let mut record = self.0;
        // SAFETY: The module's contract; the borrow ends with `access`.
        access(unsafe { record.as_mut() })
    }

    /// `ClearFontCache` but for the glyphs: GUI scaling might have changed, determine font size
    /// anew if it was automatically selected.
    pub(super) fn clear(self, fs: FontSize, metrics: &mut FontMetrics) {
        self.with(|record| {
            if !record.font.is_null() {
                record.set_font_size(fs, metrics);
            }
        });
    }

    /// `InternalGetGlyph`, for a font with this `ascender`.
    pub(super) fn internal_get_glyph(
        self,
        fs: FontSize,
        ascender: i32,
        key: GlyphID,
        aa: bool,
    ) -> GlyphEntry {
        self.with(|record| record.internal_get_glyph(fs, ascender, key, aa))
    }

    /// `MapCharToGlyph`; a sprite character that the font lacks is
    /// `spritefontcache::map_char_to_glyph`'s.
    #[expect(unsafe_code, reason = "a GDI call over local buffers")]
    pub(super) fn map_char_to_glyph(self, fs: FontSize, key: u32, allow_fallback: bool) -> GlyphID {
        native_assert!(is_printable(key));

        /* Convert characters outside of the BMP into surrogate pairs. */
        let (chars, length) = surrogates(key);

        let mut glyphs = [0_u16; 2];
        let dc = self.with(|record| record.dc);
        // SAFETY: The module's contract; both buffers have the length given.
        unsafe {
            GetGlyphIndicesW(
                dc,
                chars.as_ptr(),
                length,
                glyphs.as_mut_ptr(),
                GGI_MARK_NONEXISTING_GLYPHS,
            )
        };

        if glyphs[0] != 0xFFFF {
            return glyphs[0].into();
        }
        if allow_fallback && (SCC_SPRITE_START..=SCC_SPRITE_END).contains(&key) {
            return spritefontcache::map_char_to_glyph(fs, key);
        }
        0
    }

    /// `GetFontName`.
    pub(super) fn get_font_name(self) -> Vec<u8> {
        self.with(|record| record.fontname.clone())
    }

    /// `GetOSHandle`: the description of the font in its size.
    pub(super) fn get_os_handle(self) -> LOGFONTW {
        self.with(|record| record.logfont)
    }

    /// The end of `~Win32FontCache`, after [`Self::clear`].
    #[expect(unsafe_code, reason = "frees the record and its GDI objects")]
    pub(super) fn done(self) {
        // SAFETY: `new` leaked the record, and the module's contract: nothing uses it afterwards.
        unsafe {
            let record = Box::from_raw(self.0.as_ptr());
            DeleteDC(record.dc);
            DeleteObject(record.font);
        }
    }
}

impl FontRecord {
    /// `SetFontSize(req_size)`: give the font its size, and store its measures, with the size
    /// used as `font_size`.
    #[expect(unsafe_code, reason = "GDI calls on the record's objects")]
    fn set_font_size(&mut self, fs: FontSize, metrics: &mut FontMetrics) {
        let pixels = if self.req_size == 0 {
            /* Try to determine a good height based on the minimal height recommended by the font. */
            // SAFETY: The module's contract; the font is new and deleted once.
            let minimum = unsafe {
                let temp = CreateFontIndirectW(&raw const self.logfont);
                (!temp.is_null()).then(|| {
                    let old = SelectObject(self.dc, temp);

                    let otm = OutlineTextMetric::new(self.dc);

                    SelectObject(self.dc, old);
                    DeleteObject(temp);
                    otm.record().otmusMinimumPPEM.cast_signed()
                })
            };
            determine_font_size(fs, minimum)
        } else {
            scale_gui_trad(self.req_size)
        };
        metrics.font_size = pixels;

        /* Create GDI font handle. */
        self.logfont.lfHeight = -pixels;
        self.logfont.lfWidth = 0;
        self.logfont.lfOutPrecision = OUT_TT_ONLY_PRECIS;
        self.logfont.lfQuality = ANTIALIASED_QUALITY;

        // SAFETY: The module's contract; the old font is no longer selected when it is deleted.
        unsafe {
            if !self.font.is_null() {
                SelectObject(self.dc, self.old_font);
                DeleteObject(self.font);
            }
            self.font = CreateFontIndirectW(&raw const self.logfont);
            self.old_font = SelectObject(self.dc, self.font);
        }

        /* Query the font metrics we needed. */
        let otm = OutlineTextMetric::new(self.dc);

        metrics.ascender = otm.record().otmTextMetrics.tmAscent;
        metrics.descender = otm.record().otmTextMetrics.tmDescent;
        metrics.height = metrics.ascender + metrics.descender;

        self.fontname = from_wide(otm.face_name());

        debug!(
            fontcache,
            2,
            "Loaded font '{}' with size {pixels}",
            Bytes(&self.fontname)
        );
    }

    /// See [`Win32Font::internal_get_glyph`].
    #[expect(unsafe_code, reason = "GDI calls over the record's buffer")]
    fn internal_get_glyph(
        &mut self,
        fs: FontSize,
        ascender: i32,
        key: GlyphID,
        aa: bool,
    ) -> GlyphEntry {
        const ZERO: FIXED = FIXED { fract: 0, value: 0 };
        const ONE: FIXED = FIXED { fract: 0, value: 1 };
        let mat = MAT2 {
            eM11: ONE,
            eM12: ZERO,
            eM21: ZERO,
            eM22: ONE,
        };
        let mut gm = GLYPHMETRICS::default();
        let format = GGO_GLYPH_INDEX | if aa { GGO_GRAY8_BITMAP } else { GGO_BITMAP };
        let dc = self.dc;
        let get_glyph_outline = |gm: &mut GLYPHMETRICS, size: u32, bmp: *mut u8| {
            // SAFETY: The module's contract; `bmp` is writable for `size` bytes.
            unsafe { GetGlyphOutlineW(dc, key, format, gm, size, bmp.cast(), &raw const mat) }
        };

        /* Call GetGlyphOutline with zero size initially to get required memory size. */
        let size = get_glyph_outline(&mut gm, 0, null_mut());
        if size == GDI_ERROR.cast_unsigned() {
            user_error(b"Unable to render font glyph");
        }
        let length = size as usize;
        if self.render_buffer.len() < length {
            self.render_buffer.resize(length, 0);
        }

        let glyph_size = GlyphSize::new(fs, gm.gmBlackBoxX, gm.gmBlackBoxY);

        /* Call GetGlyphOutline again with size to actually render the glyph. */
        get_glyph_outline(&mut gm, size, self.render_buffer.as_mut_ptr());

        /* All pixel data returned by GDI is in the form of DWORD-aligned rows.
         * For a non anti-aliased glyph, the returned bitmap has one bit per pixel. */
        let row = if aa {
            gm.gmBlackBoxX
        } else {
            gm.gmBlackBoxX.div_ceil(8).max(1)
        };
        let pitch = align(row as usize, 4);
        let rows = self.render_buffer[..length].chunks_exact(pitch.max(4));

        /* GDI has rendered the glyph, now we allocate a sprite and copy the image into it. */
        let bitmap = GlyphBitmap {
            width: gm.gmBlackBoxX,
            rows: rows.take(gm.gmBlackBoxY as usize),
            left: gm.gmptGlyphOrigin.x,
            top: ascender.wrapping_sub(gm.gmptGlyphOrigin.y),
            aa,
            alpha,
        };
        GlyphEntry::render(&glyph_size, bitmap, gm.gmCellIncX.to_le_bytes()[0])
    }
}

/// `Win32FontCacheFactory::LoadFont`: loads the GDI font.
///
/// If a GDI font description is present, e.g. from the automatic font fallback search, use it.
/// Otherwise, try to resolve it by font name.
#[expect(unsafe_code, reason = "reads the description a font search points to")]
pub(super) fn load_font(fs: FontSize) -> Option<TrueTypeFontCache> {
    let font = get_font_cache_font_name(fs);
    if font.is_empty() {
        return None;
    }

    let mut logfont = LOGFONTW {
        lfPitchAndFamily: if fs == FontSize::FS_MONO {
            FIXED_PITCH
        } else {
            VARIABLE_PITCH
        },
        lfCharSet: DEFAULT_CHARSET,
        lfOutPrecision: OUT_OUTLINE_PRECIS,
        lfClipPrecision: CLIP_DEFAULT_PRECIS,
        ..LOGFONTW::default()
    };

    // SAFETY: The settings are a static of the font caches' contract. Their handle is null, or
    // during a search the address of the description that `enum_font_callback` was given.
    let os_handle = unsafe {
        let os_handle = (*get_font_cache_sub_setting(fs)).os_handle;
        os_handle.cast::<LOGFONTW>().as_ref()
    };
    if let Some(os_handle) = os_handle {
        logfont = *os_handle;
    } else if font.contains(&b'.') {
        /* Might be a font file name, try load it. */
        if !try_load_font_from_file(&font, &mut logfont) {
            show_info(&format(format_args!(
                "Unable to load file '{}' for {} font, using default windows font selection instead",
                Bytes(&font),
                font_size_to_name(fs)
            )));
        }
    }

    if logfont.lfFaceName[0] == 0 {
        // Poor man's way to allow selecting bold fonts.
        logfont.lfWeight = weight(native_str_contains_ignore_case(&font, b" bold"));
        convert_to_fs(&font, &mut logfont.lfFaceName);
    }

    load_win32_font(fs, logfont, get_font_cache_font_size(fs), &font)
}

/// `bold ? FW_BOLD : FW_NORMAL`.
const fn weight(bold: bool) -> i32 {
    (if bold { FW_BOLD } else { FW_NORMAL }).cast_signed()
}

/// `LoadWin32Font`.
#[expect(unsafe_code, reason = "GDI calls over a local record")]
fn load_win32_font(
    fs: FontSize,
    logfont: LOGFONTW,
    size: u32,
    font_name: &[u8],
) -> Option<TrueTypeFontCache> {
    // SAFETY: The record lives for the call.
    let font = unsafe { CreateFontIndirectW(&raw const logfont) };
    if font.is_null() {
        // SAFETY: The call has no arguments.
        let error = unsafe { GetLastError() };
        show_info(&format(format_args!(
            "Unable to use '{}' for {} font, Win32 reported error 0x{error:X}, using sprite font instead",
            Bytes(font_name),
            font_size_to_name(fs)
        )));
        return None;
    }
    // SAFETY: The font is new, and nothing uses it.
    unsafe { DeleteObject(font) };

    let mut metrics = FontMetrics::default();
    let font = Win32Font::new(fs, logfont, size.cast_signed(), &mut metrics);
    Some(TrueTypeFontCache::new(UpperFont::Win32(font), metrics))
}

/// `GetFontResourceInfoW` of `gdi32.dll`, which no header declares.
type GetFontResourceInfo = unsafe extern "system" fn(*const u16, *mut u32, *mut c_void, u32) -> i32;

/// [`GetFontResourceInfo`], if the system has it. The library stays loaded.
#[expect(unsafe_code, reason = "the type of a function that no header declares")]
fn get_font_resource_info() -> Option<GetFontResourceInfo> {
    static FUNCTION: OnceLock<Option<GetFontResourceInfo>> = OnceLock::new();
    *FUNCTION.get_or_init(|| {
        let gdi32 = open_library(b"gdi32.dll").ok()?;
        let function = get_symbol(gdi32, b"GetFontResourceInfoW").ok()?;
        // SAFETY: The function has had this type since Windows 2000.
        Some(unsafe { std::mem::transmute::<*mut c_void, GetFontResourceInfo>(function.as_ptr()) })
    })
}

/// `TryLoadFontFromFile`: make the fonts of a file known to GDI, and describe the first in
/// `logfont`. Returns whether that has a name.
#[expect(unsafe_code, reason = "system calls over local buffers")]
fn try_load_font_from_file(font_name: &[u8], logfont: &mut LOGFONTW) -> bool {
    /// `_MAX_FNAME`.
    const MAX_FNAME: usize = 256;
    unsafe extern "C" {
        fn _wsplitpath(
            path: *const u16,
            drive: *mut u16,
            dir: *mut u16,
            fname: *mut u16,
            ext: *mut u16,
        );
    }

    let mut font_path = [0_u16; MAX_PATH as usize];

    /* See if this is an absolute path. */
    if file_exists(font_name) {
        convert_to_fs(font_name, &mut font_path);
    } else {
        /* Scan the search-paths to see if it can be found. */
        let full_font = fio_find_full_path(Subdirectory::BASE_DIR, font_name);
        if !full_font.is_empty() {
            // GDI gets the name as it was given, and not the full path.
            convert_to_fs(font_name, &mut font_path);
        }
    }

    // SAFETY: The path is terminated.
    let add_font = || unsafe { AddFontResourceExW(font_path.as_ptr(), FR_PRIVATE, null()) };
    if font_path[0] != 0 && add_font() != 0 {
        /* Try a nice little undocumented function first for getting the internal font name.
         * Some documentation is found at: http://www.undocprint.org/winspool/getfontresourceinfo */
        if let Some(get_font_resource_info) = get_font_resource_info() {
            /* Try to query an array of LOGFONTs that describe the file. */
            let mut len = 0;
            // SAFETY: The path is terminated, and the buffer has the length that the first call
            // asks for.
            unsafe {
                if get_font_resource_info(font_path.as_ptr(), &raw mut len, null_mut(), 2) != 0
                    && len as usize >= size_of::<LOGFONTW>()
                {
                    let count = (len as usize).div_ceil(size_of::<LOGFONTW>());
                    let mut buf = vec![LOGFONTW::default(); count];
                    let buffer = buf.as_mut_ptr().cast();
                    if get_font_resource_info(font_path.as_ptr(), &raw mut len, buffer, 2) != 0 {
                        *logfont = buf[0]; // Just use first entry.
                    }
                }
            }
        }

        /* No dice yet. Use the file name as the font face name, hoping it matches. */
        if logfont.lfFaceName[0] == 0 {
            let mut fname = [0_u16; MAX_FNAME];
            // SAFETY: The path is terminated, and no part of it is longer than the buffer.
            unsafe {
                _wsplitpath(
                    font_path.as_ptr(),
                    null_mut(),
                    null_mut(),
                    fname.as_mut_ptr(),
                    null_mut(),
                );
            }

            // `wcsncpy_s` with `_TRUNCATE`.
            let room = logfont.lfFaceName.len() - 1;
            let fname = until_nul(&fname);
            let length = fname.len().min(room);
            logfont.lfFaceName[..length].copy_from_slice(&fname[..length]);
            logfont.lfFaceName[length] = 0;
            // Poor man's way to allow selecting bold fonts.
            logfont.lfWeight = weight(
                native_str_contains_ignore_case(font_name, b" bold")
                    || native_str_contains_ignore_case(font_name, b"-bold"),
            );
        }
    }

    logfont.lfFaceName[0] != 0
}

/// `Win32FontCacheFactory::FindFallbackFont`: set the font settings to the first installed font
/// that has every glyph the searcher needs, and load it. Returns whether there is one.
#[expect(unsafe_code, reason = "system calls over local records")]
pub(super) fn find_fallback_font(
    language_isocode: &[u8],
    callback: MissingGlyphSearcher<'_>,
) -> bool {
    debug!(fontcache, 1, "Trying fallback fonts");
    let mut lang_info = EFCParam {
        locale: LOCALESIGNATURE::default(),
        callback,
        fonts: Vec::new(),
    };
    let end = language_isocode.iter().position(|&c| c == b'_');
    let mut lang = to_wide(&language_isocode[..end.unwrap_or(language_isocode.len())]);
    lang.push(0);
    // The size of the signature in the units of a text.
    let size = int(size_of::<LOCALESIGNATURE>() / size_of::<u16>());
    let locale = (&raw mut lang_info.locale).cast();
    // SAFETY: The name is terminated, and the signature has the size given.
    if unsafe { GetLocaleInfoEx(lang.as_ptr(), LOCALE_FONTSIGNATURE, locale, size) } == 0 {
        /* Invalid isocode or some other mysterious error, can't determine fallback font. */
        debug!(
            fontcache,
            1,
            "Can't get locale info for fallback font (isocode={})",
            Bytes(language_isocode)
        );
        return false;
    }

    /* Enumerate all fonts. */
    let font = LOGFONTW {
        lfCharSet: DEFAULT_CHARSET,
        ..LOGFONTW::default()
    };

    let lparam = (&raw mut lang_info).expose_provenance().cast_signed();
    // SAFETY: The record is the callback's own until the enumeration ends.
    let ret = unsafe {
        let dc = GetDC(null_mut());
        let ret = EnumFontFamiliesExW(dc, &raw const font, Some(enum_font_callback), lparam, 0);
        ReleaseDC(null_mut(), dc);
        ret
    };
    ret == 0
}

#[cfg(test)]
mod tests;
