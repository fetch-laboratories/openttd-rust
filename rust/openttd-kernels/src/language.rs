/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! `language.h`: information about languages and their files, with the language list and the
//! language pack of `strings.cpp`.
//!
//! C++ reads the list, the current language, the text direction and the loaded pack in place.
//! Safety contract: startup alone fills the list, so an element of it lives for the process and
//! does not change. The current language and the pack change only in [`read_language_pack`], on
//! the main thread with the game-state mutex held; every other access holds the mutex or is made
//! by the main thread. No borrow of the pack is live while `GetString` runs, which reads it.

use crate::debug::{Bytes, debug};
use crate::error_func::user_error;
use crate::fileio_func::scan::directory_entries;
use crate::fileio_func::{error_message, fio_get_directory, read_file_to_vec, valid_searchpaths};
use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::stdio::{FileHandle, fs2ottd, ottd2fs};
use crate::string_validation::valid;
use crate::strings_func::get_string;
use crate::strings_type::{MAX_LANG, TAB_SIZE};
use crate::table::strings::{
    LANGUAGE_MAX_PLURAL, LANGUAGE_PACK_VERSION, LANGUAGE_TOTAL_STRINGS, STR_LIST_SEPARATOR,
    STR_TRUNCATION_ELLIPSIS,
};
#[cfg(windows)]
use crate::win32::get_current_locale;
use crate::window_func::invalidate_window_classes_data;
use crate::window_type::WindowClass;
use openttd_core::strings_type::{TEXT_TAB_END, TextDirection};
use std::ffi::{CStr, OsStr};
use std::path::Path;

pub use openttd_core::language::{LanguagePackHeader, MAX_NUM_CASES, MAX_NUM_GENDERS};

crate::abi::layouts! {
    fn abi_layout;
    "LanguagePackHeader" ["language"] => LanguagePackHeader {
        ident,
        version,
        name,
        own_name,
        isocode,
        offsets,
        digit_group_separator,
        digit_group_separator_currency,
        digit_decimal_separator,
        missing,
        plural_form,
        text_dir,
        winlangid,
        newgrflangid,
        num_genders,
        num_cases,
        pad,
        genders,
        cases,
    };
}

crate::abi::shared_records! {
    fn abi_record;
    /// Metadata about a single language.
    #[derive(Debug)]
    "LanguageMetadata" ["language"] => pub struct LanguageMetadata {
        /// Header of the language file.
        pub header: LanguagePackHeader => "LanguagePackHeader",
        /// Name of the file we read this data from, in the game's encoding.
        pub file: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// The currently loaded language pack.
    #[derive(Debug)]
    "LoadedLanguagePack" ["language"] => pub struct LoadedLanguagePack {
        /// The pack's own header: its file can have changed after the list was read.
        pub header: LanguagePackHeader => "LanguagePackHeader",
        /// The pack's file with a zero behind it, which `strings` views.
        pub data: NativeVec<u8> => "RustVector<uint8_t>",
        /// The strings of all tabs, in order.
        pub strings: NativeVec<ByteSpan> => "RustVector<OpenTTDByteSpan>",
        /// Number of strings of each tab.
        pub langtab_num: [u32; TEXT_TAB_END as usize] => "uint32_t[TEXT_TAB_END]",
        /// Index into `strings` of each tab's first string.
        pub langtab_start: [u32; TEXT_TAB_END as usize] => "uint32_t[TEXT_TAB_END]",
        /// Current list separator string.
        pub list_separator: NativeVec<u8> => "RustVector<uint8_t>",
        /// Current ellipsis string.
        pub ellipsis: NativeVec<u8> => "RustVector<uint8_t>",
    }
}

/// `_languages`: the actual list of language meta data.
#[unsafe(export_name = "_languages")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static LANGUAGES: GameState<NativeVec<LanguageMetadata>> = GameState::new(NativeVec::new());

/// `_current_language`: the currently loaded language, an element of [`LANGUAGES`] or null.
#[unsafe(export_name = "_current_language")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static CURRENT_LANGUAGE: GameState<*const LanguageMetadata> = GameState::new(std::ptr::null());

/// `_current_text_dir`: text direction of the currently selected language.
#[unsafe(export_name = "_current_text_dir")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static CURRENT_TEXT_DIR: GameState<TextDirection> = GameState::new(TextDirection::TD_LTR);

/// `_langpack`: the loaded pack; without any strings until the first is read.
#[unsafe(export_name = "_langpack")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static LANGPACK: GameState<LoadedLanguagePack> = GameState::new(LoadedLanguagePack {
    header: NO_HEADER,
    data: NativeVec::new(),
    strings: NativeVec::new(),
    langtab_num: [0; _],
    langtab_start: [0; _],
    list_separator: NativeVec::new(),
    ellipsis: NativeVec::new(),
});

/// The header before a pack is loaded: zeros, as nothing reads it then.
const NO_HEADER: LanguagePackHeader = LanguagePackHeader {
    ident: 0,
    version: 0,
    name: [0; _],
    own_name: [0; _],
    isocode: [0; _],
    offsets: [0; _],
    digit_group_separator: [0; _],
    digit_group_separator_currency: [0; _],
    digit_decimal_separator: [0; _],
    missing: 0,
    plural_form: 0,
    text_dir: 0,
    winlangid: 0,
    newgrflangid: 0,
    num_genders: 0,
    num_cases: 0,
    pad: [0; _],
    genders: [[0; _]; _],
    cases: [[0; _]; _],
};

/// `_languages`.
#[expect(unsafe_code, reason = "a borrow of the static's elements")]
#[must_use]
pub fn languages() -> &'static [LanguageMetadata] {
    // SAFETY: The module's contract: the list does not change after startup filled it, and
    // `fill_language_list` holds no element while it adds one.
    unsafe { &*LANGUAGES.get() }.as_slice()
}

/// `_current_language`, or `None` before a pack is loaded.
#[expect(unsafe_code, reason = "a borrow of a listed language")]
#[must_use]
pub fn current_language() -> Option<&'static LanguageMetadata> {
    // SAFETY: The module's contract: null or an element of the list, which lives for the process.
    unsafe { (*CURRENT_LANGUAGE.get()).as_ref() }
}

/// `_current_language->missing`: the number of strings that the current language lacks.
///
/// # Panics
/// No language is loaded, which the start of the game ensures.
#[must_use]
pub fn current_language_missing() -> u16 {
    let language = current_language().expect("a language is loaded");
    language.header.missing
}

/// `_langpack`.
///
/// # Safety
/// During `'a` no pack is read ([`read_language_pack`]).
#[expect(unsafe_code, reason = "a borrow of the static")]
pub(crate) unsafe fn langpack<'a>() -> &'a LoadedLanguagePack {
    // SAFETY: The caller's contract, and the module's: accesses are serialized.
    unsafe { &*LANGPACK.get() }
}

/// `GetEllipsis`: get the ellipsis string for the current language.
///
/// # Safety
/// During `'a` no pack is read ([`read_language_pack`]).
#[expect(unsafe_code, reason = "a borrow of the static")]
pub(crate) unsafe fn get_ellipsis<'a>() -> &'a [u8] {
    // SAFETY: The caller's contract.
    unsafe { langpack() }.ellipsis.as_slice()
}

/// `_current_text_dir`.
#[expect(unsafe_code, reason = "a load of the static")]
pub fn current_text_dir() -> TextDirection {
    // SAFETY: The module's contract.
    unsafe { *CURRENT_TEXT_DIR.get() }
}

/// The ISO code of a valid header.
pub(crate) fn isocode(header: &LanguagePackHeader) -> &CStr {
    CStr::from_bytes_until_nul(&header.isocode).expect("IsValid checks the ISO code's end")
}

/// `GetCurrentLanguageIsoCode`: get the ISO language code of the currently loaded language.
///
/// # Safety
/// During `'a` no pack is read ([`read_language_pack`]).
#[expect(unsafe_code, reason = "a borrow of the static")]
pub(crate) unsafe fn get_current_language_iso_code<'a>() -> &'a [u8] {
    // SAFETY: The caller's contract.
    isocode(unsafe { &langpack().header }).to_bytes()
}

/// A copy of `_langpack.header.isocode`, so callers can pass it without borrowing `_langpack`.
#[expect(unsafe_code, reason = "copies the 16-byte ISO code from the static")]
#[must_use]
pub fn current_language_isocode() -> [u8; 16] {
    // SAFETY: The module's contract; the borrow ends with the copy.
    unsafe { langpack().header.isocode }
}

/// `LanguagePackHeader::IsValid`: check whether the header is a valid header for `OpenTTD`.
fn is_valid(header: &LanguagePackHeader) -> bool {
    header.ident == LanguagePackHeader::IDENT
        && header.version == LANGUAGE_PACK_VERSION
        && u32::from(header.plural_form) < LANGUAGE_MAX_PLURAL
        && header.text_dir <= 1
        && u32::from(header.newgrflangid) < MAX_LANG
        && header.num_genders < MAX_NUM_GENDERS
        && header.num_cases < MAX_NUM_CASES
        && valid(&header.name)
        && valid(&header.own_name)
        && valid(&header.isocode)
        && valid(&header.digit_group_separator)
        && valid(&header.digit_group_separator_currency)
        && valid(&header.digit_decimal_separator)
}

/// `LanguagePackHeader::IsReasonablyFinished`: check whether a translation is sufficiently
/// finished to offer it to the public.
#[must_use]
pub fn is_reasonably_finished(header: &LanguagePackHeader) -> bool {
    /* "Less than 25% missing" is "sufficiently finished". */
    4 * u32::from(header.missing) < LANGUAGE_TOTAL_STRINGS
}

/// What `ReadLanguagePack` takes from a pack's file.
struct ParsedPack {
    header: LanguagePackHeader,
    /// Views of the file's bytes.
    strings: Vec<ByteSpan>,
    tab_num: [u32; TEXT_TAB_END as usize],
    tab_start: [u32; TEXT_TAB_END as usize],
}

/// Check and index a pack's file, which `lang_pack` holds with a zero behind it. `None` when the
/// pack is refused.
fn parse_language_pack(lang_pack: &[u8]) -> Option<ParsedPack> {
    /* End of read data (+ terminating zero) */
    let end = lang_pack.len();

    /* We need at least one byte of lang_pack->data */
    let header = LanguagePackHeader::from_bytes(lang_pack)?;
    if end <= LanguagePackHeader::SIZE || !is_valid(&header) {
        return None;
    }

    let mut tab_start = [0; TEXT_TAB_END as usize];
    let mut tab_num = [0; TEXT_TAB_END as usize];

    let mut count = 0;
    for (i, &offset) in header.offsets.iter().enumerate() {
        let num = u32::from(offset);
        if num > TAB_SIZE {
            return None;
        }

        tab_start[i] = count;
        tab_num[i] = num;
        count += num;
    }

    /* Allocate offsets */
    let mut strings = Vec::new();

    /* Fill offsets */
    // Each check leaves at least the terminating zero ahead, so every length read is inside.
    let mut s = LanguagePackHeader::SIZE;
    for _ in 0..count {
        let mut len = usize::from(lang_pack[s]);
        s += 1;
        if s + len >= end {
            return None;
        }

        if len >= 0xC0 {
            len = ((len & 0x3F) << 8) + usize::from(lang_pack[s]);
            s += 1;
            if s + len >= end {
                return None;
            }
        }
        strings.push(ByteSpan::of(&lang_pack[s..s + len]));
        s += len;
    }
    native_assert!(strings.len() == count as usize);

    Some(ParsedPack {
        header,
        strings,
        tab_num,
        tab_start,
    })
}

/// `ReadLanguagePack`: read a particular language, make it the current one, open its collator
/// and refresh all language-dependent lists and windows. Returns whether the loading went okay
/// or not.
#[expect(unsafe_code, reason = "stores to the module's statics")]
pub fn read_language_pack(lang: &'static LanguageMetadata) -> bool {
    /* Current language pack */
    let Some(mut lang_pack) = read_file_to_vec(&lang.file, 1 << 20) else {
        return false;
    };
    lang_pack.push(0);
    // The bytes keep their address when the pack takes them, so the strings may view them.
    let Some(pack) = parse_language_pack(&lang_pack) else {
        return false;
    };

    let loaded = LANGPACK.get();
    // SAFETY: The module's contract; the borrow ends with the block.
    unsafe {
        let loaded = &mut *loaded;
        loaded.header = pack.header;
        loaded.strings = NativeVec::from_vec(pack.strings);
        loaded.data = NativeVec::from_vec(lang_pack);
        loaded.langtab_num = pack.tab_num;
        loaded.langtab_start = pack.tab_start;
    }

    // SAFETY: The module's contract.
    unsafe {
        *CURRENT_LANGUAGE.get() = lang;
        *CURRENT_TEXT_DIR.get() = TextDirection::from_underlying(lang.header.text_dir);
    }
    crate::newgrf_text::set_current_grf_lang_id(lang.header.newgrflangid);
    let list_separator = NativeVec::from_vec(get_string(STR_LIST_SEPARATOR, []));
    // SAFETY: The module's contract; `GetString` has returned.
    unsafe { (*loaded).list_separator = list_separator };
    let ellipsis = NativeVec::from_vec(get_string(STR_TRUNCATION_ELLIPSIS, []));
    // SAFETY: As above.
    unsafe { (*loaded).ellipsis = ellipsis };

    /* Create a collator instance for our current locale. */
    #[cfg(feature = "icu-i18n")]
    crate::icu::open_collator(isocode(&lang.header));

    #[cfg(feature = "harfbuzz")]
    crate::gfx_layout_icu::initialize_layouter(isocode(&lang.header));

    #[cfg(windows)]
    crate::win32::win32_set_current_locale_name(isocode(&lang.header).to_bytes());

    crate::strings::set_config_language_file(&filename(lang));

    /* Some lists need to be sorted again after a language change. */
    crate::game_text::reconsider_game_script_language();
    crate::cargo_registry::initialize_sorted_cargo_specs(crate::services_assert::shared());
    crate::industry_gui::sort_industry_types();
    crate::smallmap_gui::build_industries_legend();
    crate::window::installed::build_content_type_string_list();
    invalidate_window_classes_data(WindowClass::WC_BUILD_VEHICLE, 0, false); // Build vehicle window.
    invalidate_window_classes_data(WindowClass::WC_TRAINS_LIST, 0, false); // Train group window.
    invalidate_window_classes_data(WindowClass::WC_ROADVEH_LIST, 0, false); // Road vehicle group window.
    invalidate_window_classes_data(WindowClass::WC_SHIPS_LIST, 0, false); // Ship group window.
    invalidate_window_classes_data(WindowClass::WC_AIRCRAFT_LIST, 0, false); // Aircraft group window.
    invalidate_window_classes_data(WindowClass::WC_INDUSTRY_DIRECTORY, 0, false); // Industry directory window.
    invalidate_window_classes_data(WindowClass::WC_STATION_LIST, 0, false); // Station list window.

    true
}

/// `GetCurrentLocale`: determine the current charset based on the environment. First check some
/// default values, after this one we passed ourselves and if none exist return the value for
/// `$LANG`. `param` is the environment variable to check conditionally if default ones are not
/// set, or `None` if you don't want additional checks. `None` if not determinable.
#[cfg(all(unix, not(target_os = "macos")))]
fn get_current_locale(param: Option<&str>) -> Option<Vec<u8>> {
    use crate::string_func::get_env;
    get_env("LANGUAGE")
        .or_else(|| get_env("LC_ALL"))
        .or_else(|| param.and_then(get_env))
        .or_else(|| get_env("LANG"))
}

/// `GetLanguage`: get the language with the given `NewGRF` language ID, or `None` if it is not
/// known.
pub(crate) fn get_language(newgrflangid: u8) -> Option<&'static LanguageMetadata> {
    languages()
        .iter()
        .find(|lang| newgrflangid == lang.header.newgrflangid)
}

/// `GetLanguageFileHeader`: reads the language file header and checks compatibility. `None` if
/// the language file is not of a compatible version.
fn get_language_file_header(file: &[u8]) -> Option<LanguagePackHeader> {
    let mut f = FileHandle::open(file, b"rb")?;

    let mut hdr = [0; LanguagePackHeader::SIZE];
    if f.read(&mut hdr) != hdr.len() {
        return None;
    }

    /* Convert endianness for the windows language ID, and for every other field. */
    LanguagePackHeader::from_bytes(&hdr).filter(is_valid)
}

/// `FillLanguageList`: search for the languages in the given directory and add them to the
/// `_languages` list. `path` is the base directory to search in.
#[expect(unsafe_code, reason = "a store to the static list")]
fn fill_language_list(path: &[u8]) {
    let unreadable = |error: &std::io::Error| {
        debug!(
            misc,
            9,
            "Unable to open directory {}: {}",
            Bytes(path),
            error_message(error)
        );
    };
    let result = directory_entries(&ottd2fs(path), unreadable, |entry_path, file_type| {
        if !file_type.is_file() || entry_path.extension() != Some(OsStr::new("lng")) {
            return Ok(());
        }

        /* Check whether the file is of the correct version */
        let file = fs2ottd(entry_path.as_os_str());
        let Some(header) = get_language_file_header(&file) else {
            debug!(misc, 3, "{} is not a valid language file", Bytes(&file));
            return Ok(());
        };
        if get_language(header.newgrflangid).is_some() {
            debug!(misc, 3, "{}'s language ID is already known", Bytes(&file));
            return Ok(());
        }
        let file = NativeVec::from_vec(file);
        // SAFETY: The module's contract: startup alone uses the list while it is filled, and the
        // search above holds no element any more.
        unsafe { &mut *LANGUAGES.get() }.push(LanguageMetadata { header, file });
        Ok(())
    });
    if let Err(end) = result {
        end.terminate();
    }
}

/// `path.filename()` of a language's file.
pub(crate) fn filename(language: &LanguageMetadata) -> Vec<u8> {
    let path = ottd2fs(&language.file);
    Path::new(&path).file_name().map_or_else(Vec::new, fs2ottd)
}

/// `_current_language->file.stem()`: the name of the current language, empty before a pack is
/// loaded.
pub(crate) fn current_language_stem() -> Vec<u8> {
    current_language().map_or_else(Vec::new, |language| {
        let path = ottd2fs(&language.file);
        Path::new(&path).file_stem().map_or_else(Vec::new, fs2ottd)
    })
}

/// Choose a language from `_languages` by configuration file, locale, or fallback.
/// `matches_config` reports whether a language's filename matches `_config_language_file`, and
/// `locale` is the locale of the current system. `None` without any pack.
fn choose_language(
    matches_config: impl Fn(&[u8]) -> bool,
    locale: Option<&[u8]>,
) -> Option<&'static LanguageMetadata> {
    /* Acquire the locale of the current system */
    let lang = locale.unwrap_or(b"en_GB");

    // Matching the language in the configuration file or the current locale
    let mut chosen_language = None;
    // Using pt_PT for pt_BR locale when pt_BR is not available
    let mut language_fallback = None;
    // Fallback when no locale-matching language has been found
    let mut en_gb_fallback = languages().first()?;

    /* Find a proper language. */
    for lng in languages() {
        /* We are trying to find a default language. The priority is by
         * configuration file, local environment and last, if nothing found,
         * English. */
        if matches_config(&filename(lng)) {
            chosen_language = Some(lng);
            break;
        }

        let iso_code = isocode(&lng.header).to_bytes();
        if iso_code == b"en_GB" {
            en_gb_fallback = lng;
        }

        /* Only auto-pick finished translations */
        if !is_reasonably_finished(&lng.header) {
            continue;
        }

        if iso_code.starts_with(&lang[..lang.len().min(5)]) {
            chosen_language = Some(lng);
        }
        if iso_code.starts_with(&lang[..lang.len().min(2)]) {
            language_fallback = Some(lng);
        }
    }

    /* We haven't found the language in the config nor the one in the locale.
     * Now we set it to one of the fallback languages */
    Some(
        chosen_language
            .or(language_fallback)
            .unwrap_or(en_gb_fallback),
    )
}

/// `InitializeLanguagePacks`: make a list of the available language packs in `_languages` and
/// load the chosen pack.
pub(crate) fn initialize_language_packs() {
    for sp in valid_searchpaths() {
        fill_language_list(&fio_get_directory(sp, Subdirectory::LANG_DIR));
    }
    if languages().is_empty() {
        user_error(b"No available language packs (invalid versions?)");
    }

    /* Acquire the locale of the current system */
    let locale = get_current_locale(Some("LC_MESSAGES"));
    let chosen_language = choose_language(
        crate::strings::config_language_file_equals,
        locale.as_deref(),
    )
    .expect("languages is non-empty");

    if !read_language_pack(chosen_language) {
        let message = [
            b"Can't read language pack '",
            chosen_language.file.as_slice(),
            b"'",
        ]
        .concat();
        user_error(&message);
    }
}

/* Exports for the C++ facades of language.h and strings.cpp. */

/// `LanguagePackHeader::IsReasonablyFinished`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_language_is_reasonably_finished(header: &LanguagePackHeader) -> u8 {
    u8::from(is_reasonably_finished(header))
}

/// `ReadLanguagePack`, for an element of `_languages`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_read_language_pack(lang: &'static LanguageMetadata) -> u8 {
    u8::from(read_language_pack(lang))
}

/// `GetLanguage`: the language's metadata, or null if it is not known.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "the exported symbol")]
pub extern "C" fn openttd_rust_get_language(newgrflangid: u8) -> *const LanguageMetadata {
    get_language(newgrflangid).map_or(std::ptr::null(), std::ptr::from_ref)
}

/// Test-only: a current language for one test.
#[cfg(test)]
pub(crate) mod testing {
    use super::{
        ByteSpan, CURRENT_LANGUAGE, CURRENT_TEXT_DIR, LANGPACK, LanguageMetadata, NO_HEADER,
        NativeVec, TAB_SIZE, TextDirection,
    };
    use crate::control_codes::SCC_NUM;
    use crate::strings_type::StringID;

    /// Load a pack in which each string of `texts` has its text, and any other is empty.
    #[expect(
        unsafe_code,
        reason = "a store to the static of the test's own process"
    )]
    pub(crate) fn install_strings(texts: &[(StringID, Vec<u8>)]) {
        let mut strings = Vec::new();
        // SAFETY: Each test has its own process, and nothing formats a string now.
        let pack = unsafe { &mut *LANGPACK.get() };
        for start in &mut pack.langtab_start {
            *start = u32::try_from(strings.len()).unwrap();
            strings.resize(strings.len() + TAB_SIZE as usize, ByteSpan::EMPTY);
        }
        for (id, text) in texts {
            strings[id.base() as usize] = ByteSpan::of(text.clone().leak());
        }
        pack.langtab_num = [TAB_SIZE; _];
        pack.strings = NativeVec::from_vec(strings);
    }

    /// Load a pack of empty strings, unless the test has loaded one.
    #[expect(unsafe_code, reason = "a load of the static of the test's own process")]
    pub(crate) fn install_empty_strings() {
        // SAFETY: Each test has its own process, and nothing loads a pack now.
        if unsafe { (*LANGPACK.get()).strings.is_empty() } {
            install_strings(&[]);
        }
    }

    /// A text that prints the `count` numbers it takes, as [`formatted`] gives it.
    #[cfg(test)]
    pub(crate) fn numbers(id: StringID, count: usize) -> (StringID, Vec<u8>) {
        let mut text = formatted(id.base(), &[]);
        for i in 0..count {
            if i != 0 {
                text.push(b',');
            }
            text.extend(code(SCC_NUM));
        }
        (id, text)
    }

    /// Make right-to-left the direction of the current language.
    #[cfg(test)]
    #[expect(
        unsafe_code,
        reason = "a store to the static of the test's own process"
    )]
    pub(crate) fn set_right_to_left() {
        // SAFETY: Each test has its own process.
        unsafe { *CURRENT_TEXT_DIR.get() = TextDirection::TD_RTL };
    }

    /// The bytes of a control code.
    #[cfg(test)]
    pub(crate) fn code(scc: u32) -> Vec<u8> {
        let encoded = crate::utf8::encode(scc);
        encoded.bytes[..encoded.length].to_vec()
    }

    /// What a text of [`numbers`] prints: `S<string>:<params>`.
    #[cfg(test)]
    pub(crate) fn formatted(string: u32, params: &[u64]) -> Vec<u8> {
        let params: Vec<String> = params.iter().map(u64::to_string).collect();
        format!("S{string}:{}", params.join(",")).into_bytes()
    }

    /// Make a language with these numbers of cases and genders the current one.
    #[cfg(test)]
    pub(crate) fn install(num_cases: u8, num_genders: u8) {
        let mut header = NO_HEADER;
        header.num_cases = num_cases;
        header.num_genders = num_genders;
        install_language(LanguageMetadata {
            header,
            file: NativeVec::new(),
        });
    }

    /// Make a language with this Windows language ID the current one.
    #[cfg(test)]
    #[cfg(windows)]
    pub(crate) fn install_winlangid(winlangid: u16) {
        let mut header = NO_HEADER;
        header.winlangid = winlangid;
        install_language(LanguageMetadata {
            header,
            file: NativeVec::new(),
        });
    }

    /// Make the language read from `file` the current one.
    #[cfg(test)]
    pub(crate) fn install_file(file: &[u8]) {
        install_language(LanguageMetadata {
            header: NO_HEADER,
            file: NativeVec::from_vec(file.to_vec()),
        });
    }

    /// Make `language` the current one.
    #[cfg(test)]
    #[expect(
        unsafe_code,
        reason = "a store to the static of the test's own process"
    )]
    fn install_language(language: LanguageMetadata) {
        let language = Box::leak(Box::new(language));
        // SAFETY: Each test has its own process, and the language lives as long as it.
        unsafe { *CURRENT_LANGUAGE.get() = language };
    }
}

#[cfg(test)]
mod tests {
    use super::{
        LANGUAGE_PACK_VERSION, LANGUAGE_TOTAL_STRINGS, LanguagePackHeader, Subdirectory,
        choose_language, fill_language_list, fio_get_directory, initialize_language_packs, isocode,
        languages, valid_searchpaths,
    };
    use crate::fileio_func::fixture::TestSearchPaths;
    use crate::test_kit::TestDir;

    /// Write a valid language pack header to `dir/lang/{name}`.
    fn write_pack(
        dir: &TestDir,
        name: &str,
        iso: &[u8],
        newgrflangid: u8,
        missing: u16,
        tab0_strings: u16,
    ) {
        let mut header = LanguagePackHeader {
            ident: LanguagePackHeader::IDENT,
            version: LANGUAGE_PACK_VERSION,
            newgrflangid,
            missing,
            ..LanguagePackHeader::default()
        };
        header.isocode[..iso.len()].copy_from_slice(iso);
        header.offsets[0] = tab0_strings;
        dir.write(&format!("lang/{name}"), &header.to_bytes());
    }

    fn iso_of(picked: Option<&super::LanguageMetadata>) -> &[u8] {
        isocode(&picked.expect("a pack was chosen").header).to_bytes()
    }

    #[test]
    fn choose_language_follows_config_locale_and_fallback_order() {
        let dir = TestDir::new();
        let _paths = TestSearchPaths::new(&[&dir]);
        let finished_boundary = u16::try_from((LANGUAGE_TOTAL_STRINGS - 1) / 4).unwrap();
        let unfinished_boundary = u16::try_from(LANGUAGE_TOTAL_STRINGS.div_ceil(4)).unwrap();
        write_pack(&dir, "english.lng", b"en_GB", 1, 0, 0);
        write_pack(&dir, "portuguese.lng", b"pt_PT", 2, 0, 0);
        write_pack(&dir, "portuguese_br.lng", b"pt_BR", 3, 0, 0);
        write_pack(&dir, "spanish.lng", b"es_ES", 4, 0, 0);
        write_pack(&dir, "french.lng", b"fr_FR", 5, finished_boundary, 0);
        write_pack(&dir, "german_wip.lng", b"de_DE", 6, unfinished_boundary, 0);

        for sp in valid_searchpaths() {
            fill_language_list(&fio_get_directory(sp, Subdirectory::LANG_DIR));
        }
        assert_eq!(languages().len(), 6);

        let pick = |config: &[u8], locale| choose_language(|name| name == config, locale);
        // Config filename takes priority over locale and skips the finished check.
        assert_eq!(
            iso_of(pick(b"german_wip.lng", Some(b"pt_BR.UTF-8"))),
            b"de_DE"
        );
        // 5-byte locale match beats 2-byte fallback regardless of directory order.
        assert_eq!(iso_of(pick(b"", Some(b"pt_BR.UTF-8"))), b"pt_BR");
        assert_eq!(iso_of(pick(b"", Some(b"pt_PT.UTF-8"))), b"pt_PT");
        // 2-byte fallback when exact 5-byte match is absent.
        assert_eq!(iso_of(pick(b"", Some(b"es_MX.UTF-8"))), b"es_ES");
        // Unfinished (< 75% complete) pack is skipped during auto-pick, falling back to en_GB.
        assert_eq!(iso_of(pick(b"", Some(b"de_DE.UTF-8"))), b"en_GB");
        // Pack just below the 25% missing threshold is auto-picked.
        assert_eq!(iso_of(pick(b"", Some(b"fr_FR.UTF-8"))), b"fr_FR");
        // Unknown or missing locale falls back to en_GB.
        assert_eq!(iso_of(pick(b"", Some(b"xx_XX"))), b"en_GB");
        assert_eq!(iso_of(pick(b"", None)), b"en_GB");

        // Zero-allocation comparison against CONFIG_LANGUAGE_FILE passes through to choose_language.
        crate::strings::set_config_language_file(b"spanish.lng");
        let picked = choose_language(
            crate::strings::config_language_file_equals,
            Some(b"fr_FR.UTF-8"),
        );
        assert_eq!(iso_of(picked), b"es_ES");
    }

    #[test]
    fn initialize_language_packs_exits_on_unreadable_pack() {
        let suffix = format!("lang{}broken.lng'", std::path::MAIN_SEPARATOR);
        crate::services_assert::isolate_test!(isolate_test_ends_matching, 1, |stderr: &str| {
            assert!(
                stderr.lines().any(|line| {
                    line.starts_with("Error: Can't read language pack '") && line.ends_with(&suffix)
                }),
                "unexpected stderr: {stderr:?}",
            );
        });
        let dir = TestDir::new();
        let _paths = TestSearchPaths::new(&[&dir]);
        // Valid header claiming 1 string in tab 0, with no string payload so ReadLanguagePack fails.
        write_pack(&dir, "broken.lng", b"en_GB", 1, 0, 1);
        initialize_language_packs();
        unreachable!("unreadable language pack ends the process");
    }
}
