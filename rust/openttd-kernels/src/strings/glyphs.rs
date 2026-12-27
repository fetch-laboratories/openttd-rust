/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! The search for glyphs that the fonts lack, and the numbers that measure a column's width
//! (`strings.cpp`).
//!
//! Contract: as the font caches', [`crate::fontcache`], and no language pack is read during a
//! search.

use crate::company_type::CompanyID;
use crate::control_codes::{
    SCC_FIRST_FONT, SCC_LAST_FONT, SCC_SPRITE_END, SCC_SPRITE_START, SCC_YELLOW,
};
use crate::debug::debug;
use crate::error::{WarningLevel, show_error_message};
#[cfg(any(feature = "fontconfig", windows, target_os = "macos"))]
use crate::fontcache::get_font_cache_sub_setting;
use crate::fontcache::truetypefontcache::{
    find_fallback_font, has_native_layout, is_supported, map_char_to_glyph,
};
use crate::fontcache::{fcsettings, load_font_caches};
use crate::gfx_func::{get_broadest_digit, load_string_width_table};
use crate::gfx_type::{FontSize, FontSizes, font_size_to_name};
#[cfg(any(feature = "fontconfig", windows, target_os = "macos"))]
use crate::industrytype::NativeVec;
use crate::language::{current_text_dir, isocode, langpack};
use crate::services::ByteSpan;
use crate::string_func::{is_printable, is_text_direction_char, utf8_view};
use crate::strings_func::get_encoded_string;
use crate::strings_type::{EncodedString, StringParameterData};
use crate::table::strings::STR_JUST_RAW_STRING;
use crate::utf8;
use openttd_core::strings_type::{TEXT_TAB_END, TextDirection};
use std::ffi::c_void;
use std::ptr;

crate::abi::shared_records! {
    fn abi_record;
    /// The lines of a text file window, for one search.
    #[derive(Debug)]
    "OpenTTDTextLines" ["strings"] => pub struct TextLines {
        /// The window.
        pub context: *const c_void,
        /// The number of its lines.
        pub count: usize,
        /// The text of the line at an index below `count`, and its size.
        pub line: extern "C" fn(context: *const c_void, index: usize, size: *mut usize) -> *const u8,
    }
}

/// `MissingGlyphSearcher`: a searcher for missing glyphs.
#[derive(Clone, Copy, Debug)]
pub(crate) enum MissingGlyphSearcher<'a> {
    /// `LanguagePackGlyphSearcher`: searches through the language pack.
    LanguagePack,
    /// `TextfileWindow`: searches the lines of a text file, which are in the mono font.
    Textfile(&'a TextLines),
}

impl MissingGlyphSearcher<'_> {
    /// `Monospace`: whether to search for a monospace font or not.
    pub(crate) const fn monospace(self) -> bool {
        matches!(self, Self::Textfile(_))
    }

    /// The font sizes that the search loads and measures.
    pub(crate) fn font_sizes(self) -> FontSizes {
        if self.monospace() {
            FontSizes::from_element(FontSize::FS_MONO)
        } else {
            FontSizes::REQUIRED
        }
    }

    /// `SetFontNames`: set the right font names. `os_data` is an opaque pointer to OS-specific
    /// data, which the settings hold until the search ends.
    #[cfg(any(feature = "fontconfig", windows, target_os = "macos"))]
    #[expect(unsafe_code, reason = "stores to the font settings")]
    pub(crate) fn set_font_names(self, font_name: &[u8], os_data: *const c_void) {
        for fs in self.font_sizes().iter() {
            let setting = get_font_cache_sub_setting(fs);
            // SAFETY: The module's contract; `font_name` is not the setting's own text.
            unsafe {
                (*setting).font = NativeVec::from_vec(font_name.to_vec());
                (*setting).os_handle = os_data;
            }
        }
    }

    /// `FindMissingGlyphs`: check whether there are glyphs missing in the current language.
    pub(crate) fn find_missing_glyphs(self) -> bool {
        load_font_caches(self.font_sizes());

        match self {
            Self::LanguagePack => is_glyph_missing_in_pack(),
            Self::Textfile(lines) => (0..lines.count).any(|index| {
                let mut size = 0;
                let data = (lines.line)(lines.context, index, &raw mut size);
                is_glyph_missing(ByteSpan { data, size }, FontSize::FS_MONO)
            }),
        }
    }
}

/// Whether the text has a character that its font lacks. The text starts in the font `size`.
#[expect(unsafe_code, reason = "a view of the searched text")]
fn is_glyph_missing(text: ByteSpan, mut size: FontSize) -> bool {
    // SAFETY: The module's contract: neither the pack nor the window changes during a search.
    for (_, c) in utf8_view(unsafe { text.bytes() }) {
        if (SCC_FIRST_FONT..=SCC_LAST_FONT).contains(&c) {
            size = FontSize::from_underlying((c - SCC_FIRST_FONT).to_le_bytes()[0]);
        } else if !(SCC_SPRITE_START..SCC_SPRITE_END).contains(&c)
            && is_printable(c)
            && !is_text_direction_char(c)
            && map_char_to_glyph(size, c, false) == 0
        {
            // The character is printable, but not in the normal font. This is the case we were
            // testing for.
            debug!(
                fontcache,
                0,
                "Font is missing glyphs to display char 0x{c:X} in {} font size",
                font_size_to_name(size)
            );
            return true;
        }
    }
    false
}

/// The search of `LanguagePackGlyphSearcher`, over `NextString`.
#[expect(unsafe_code, reason = "a borrow of the loaded pack")]
fn is_glyph_missing_in_pack() -> bool {
    const TAB_END: usize = TEXT_TAB_END as usize;

    // SAFETY: The module's contract.
    let langpack = unsafe { langpack() };
    // Iterator for the primary language tables.
    let mut i = 0;
    // Iterator for the secondary language tables.
    let mut j = 0;
    while i < TAB_END {
        let text = langpack.strings[(langpack.langtab_start[i] + j) as usize];

        j += 1;
        while i < TAB_END && j >= langpack.langtab_num[i] {
            i += 1;
            j = 0;
        }

        if is_glyph_missing(text, FontSize::FS_NORMAL) {
            return true;
        }
    }
    false
}

/// `ShowErrorMessage(GetEncodedString(STR_JUST_RAW_STRING, ...), {}, wl)` of `text` in yellow.
///
/// As we do not want the string to be translated by the translators, we 'force' it into the
/// binary. To do this properly we have to set the colour of the string, otherwise we end up with
/// a lot of artifacts.
fn show_font_message(text: &str, wl: WarningLevel) {
    let colour = utf8::encode(SCC_YELLOW);
    let mut err_str = colour.bytes[..colour.length].to_vec();
    err_str.extend_from_slice(text.as_bytes());
    show_error_message(
        &get_encoded_string(
            STR_JUST_RAW_STRING,
            &[StringParameterData::String(&err_str)],
        ),
        &EncodedString::default(),
        wl,
        0,
        0,
        &EncodedString::default(),
        CompanyID::Invalid,
    );
}

/// The search for a fallback font, after the current fonts turned out to lack a glyph. Returns
/// whether all attempts have failed.
#[expect(unsafe_code, reason = "changes and restores the font settings")]
fn search_fallback_font(searcher: &MissingGlyphSearcher<'_>) -> bool {
    // We found an unprintable character... lets try whether we can find
    // a fallback font that can print the characters in the current language.
    let settings = fcsettings();
    // SAFETY: The module's contract; the borrows make no call.
    let (any_font_configured, backup) =
        unsafe { (!(*settings).medium.font.is_empty(), (*settings).clone()) };

    // SAFETY: As above.
    unsafe {
        (*settings).mono.os_handle = ptr::null();
        (*settings).medium.os_handle = ptr::null();
    }

    // SAFETY: The module's contract.
    let header = unsafe { &langpack().header };
    let bad_font = !find_fallback_font(isocode(header).to_bytes(), searcher);

    // SAFETY: As above.
    unsafe { *settings = backup };

    if !bad_font && any_font_configured {
        // If the user configured a bad font, and we found a better one,
        // show that we loaded the better font instead of the configured one.
        show_font_message(
            "The current font is missing some of the characters used in the texts for this language. Using system fallback font instead.",
            WarningLevel::WL_WARNING,
        );
    }

    if bad_font {
        // Our fallback font does miss characters too, so keep the
        // user chosen font as that is more likely to be any good than
        // the wild guess we made
        load_font_caches(searcher.font_sizes());
    }
    bad_font
}

/// `CheckForMissingGlyphs`: check whether the currently loaded language pack uses characters that
/// the currently loaded font does not support. If this is the case an error message will be shown
/// in English. The error message will not be localized because that would mean it might use
/// characters that are not in the font, which is the whole reason this check has been added.
///
/// `lines` are those of a text file to check; without them the loaded language pack is searched.
pub(crate) fn check_for_missing_glyphs(lines: Option<&TextLines>) {
    let searcher = lines.map_or(
        MissingGlyphSearcher::LanguagePack,
        MissingGlyphSearcher::Textfile,
    );
    let mut bad_font = searcher.find_missing_glyphs();
    if bad_font && is_supported() {
        bad_font = search_fallback_font(&searcher);
    }

    if bad_font {
        // All attempts have failed. Display an error.
        show_font_message(
            "The current font is missing some of the characters used in the texts for this language. Go to Help & Manuals > Fonts, or read the file docs/fonts.md in your OpenTTD directory, to see how to solve this.",
            WarningLevel::WL_WARNING,
        );

        // Reset the font width
        load_string_width_table(searcher.font_sizes());
        return;
    }

    // Update the font with cache
    load_string_width_table(searcher.font_sizes());

    // For right-to-left languages we need the ICU library. If we do not have support for that
    // library we warn the user about it with a message.
    let has_layout = cfg!(all(feature = "icu-i18n", feature = "harfbuzz")) || has_native_layout();
    if !has_layout && current_text_dir() != TextDirection::TD_LTR {
        show_font_message(
            "This version of OpenTTD does not support right-to-left languages. Recompile with ICU + Harfbuzz enabled.",
            WarningLevel::WL_ERROR,
        );
    }
}

/// `GetParamMaxDigits`: get some number that is suitable for string size computations.
/// `count` is the number of digits which shall be displayable, in the font `size`.
fn get_param_max_digits(count: u32, size: FontSize) -> u64 {
    let (front, next) = get_broadest_digit(size);
    let mut val = u64::from(if count > 1 { front } else { next });
    for _ in 1..count {
        val = val.wrapping_mul(10).wrapping_add(u64::from(next));
    }
    val
}

/// `GetParamMaxValue`: get some number that is suitable for string size computations.
///
/// `max_value` is the biggest value which shall be displayed. For the result only the number of
/// digits of it matter. `min_count` is the minimum number of digits independent of it.
#[must_use]
pub fn get_param_max_value(mut max_value: u64, min_count: u32, size: FontSize) -> u64 {
    let mut num_digits = 1;
    while max_value >= 10 {
        num_digits += 1;
        max_value /= 10;
    }
    get_param_max_digits(min_count.max(num_digits), size)
}

/// [`check_for_missing_glyphs`].
///
/// # Safety
/// `lines` is null or live, and its lines do not change during the call.
#[expect(unsafe_code, reason = "a C ABI export over the caller's record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_check_for_missing_glyphs(lines: *const TextLines) {
    // SAFETY: This function's contract.
    check_for_missing_glyphs(unsafe { lines.as_ref() });
}

/// `GetParamMaxDigits`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_param_max_digits(count: u32, size: FontSize) -> u64 {
    get_param_max_digits(count, size)
}

/// `GetParamMaxValue`.
#[expect(unsafe_code, reason = "a C ABI export")]
#[unsafe(no_mangle)]
pub extern "C" fn openttd_rust_get_param_max_value(
    max_value: u64,
    min_count: u32,
    size: FontSize,
) -> u64 {
    get_param_max_value(max_value, min_count, size)
}

/// `MissingGlyphSearcher::Monospace`, for the platform's search.
///
/// # Safety
/// `searcher` is the one its `find_fallback_font` was called with.
#[cfg(any(windows, target_os = "macos"))]
#[expect(unsafe_code, reason = "a C ABI export over the search's own record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_missing_glyphs_monospace(
    searcher: *const MissingGlyphSearcher<'_>,
) -> u8 {
    // SAFETY: This function's contract.
    unsafe { *searcher }.monospace().into()
}

/// `MissingGlyphSearcher::SetFontNames`, for the platform's search.
///
/// # Safety
/// As [`openttd_rust_missing_glyphs_monospace`], and `font_name` views live bytes outside the
/// font settings.
#[cfg(any(windows, target_os = "macos"))]
#[expect(unsafe_code, reason = "a C ABI export over the search's own record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_missing_glyphs_set_font_names(
    searcher: *const MissingGlyphSearcher<'_>,
    font_name: ByteSpan,
    os_data: *const c_void,
) {
    // SAFETY: This function's contract.
    unsafe { (*searcher).set_font_names(font_name.bytes(), os_data) };
}

/// `MissingGlyphSearcher::FindMissingGlyphs`, for the platform's search.
///
/// # Safety
/// As [`openttd_rust_missing_glyphs_monospace`].
#[cfg(any(windows, target_os = "macos"))]
#[expect(unsafe_code, reason = "a C ABI export over the search's own record")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openttd_rust_missing_glyphs_find(
    searcher: *const MissingGlyphSearcher<'_>,
) -> u8 {
    // SAFETY: This function's contract.
    unsafe { *searcher }.find_missing_glyphs().into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fontcache::spritefontcache::set_unicode_glyph;
    use crate::gfxinit::testing::{bind_blitters, install_default, select};
    use crate::language::testing::{install_strings, set_right_to_left};
    use crate::news_func::testing::{Effect, take};
    use crate::strings_type::StringID;

    /// The severity of each error message since the last call, and whether it names ICU.
    fn messages() -> Vec<(u8, bool)> {
        let message = |effect| match effect {
            Effect::ShowErrorMessage {
                summary_msg, wl, ..
            } => Some((wl, summary_msg.windows(3).any(|text| text == b"ICU"))),
            _ => None,
        };
        take().into_iter().filter_map(message).collect()
    }

    /// The scenarios' build has ICU and `HarfBuzz`, so no scenario shows this warning.
    #[test]
    fn a_right_to_left_language_needs_icu() {
        install_default();
        bind_blitters(false, false);
        select("8bpp-simple");
        set_unicode_glyph(FontSize::FS_NORMAL, u32::from(b'a'), 1);
        install_strings(&[(StringID::from_base(1), b"a".to_vec())]);

        check_for_missing_glyphs(None);
        assert_eq!(messages(), []);

        set_right_to_left();
        check_for_missing_glyphs(None);
        let warned = !cfg!(feature = "harfbuzz");
        let warning = (WarningLevel::WL_ERROR.to_underlying(), true);
        assert_eq!(messages(), Vec::from_iter(warned.then_some(warning)));

        // A glyph that no font has gives the other message, and that one alone.
        install_strings(&[(StringID::from_base(1), "\u{10FFFD}".into())]);
        check_for_missing_glyphs(None);
        assert_eq!(
            messages(),
            [(WarningLevel::WL_WARNING.to_underlying(), false)]
        );
    }
}
