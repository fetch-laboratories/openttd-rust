/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `newgrf_text.cpp` up to `CleanUpStrings`: implementation of Action 04 "universal holder"
//! structure and functions. This file implements a linked-lists of strings, holding everything
//! that the newgrf action 04 will send over to `OpenTTD`. One of the biggest problems is that
//! Dynamic lang Array uses ISO codes as way to identifying current user lang, while newgrf uses
//! bit shift codes not related to ISO. So equivalence functionality had to be set.
//!
//! The text table and the current language are the original's file statics, process-wide; every
//! access holds the game-state mutex, including serialized GUI and game-thread calls. A native
//! `GRFText` list a caller passes is live for the call. A text view borrows the table until the
//! next replacement, addition or cleanup, and no table borrow spans a translation or a native
//! callback.
pub(crate) mod actions;
mod translation;
use crate::debug::{Bytes, grf_msg};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::newgrf_text_type::{GRFStringID, GRFText, GRFTextList, GRFTextWrapper, LanguageMap};
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::strings_func::make_string_id;
use crate::strings_type::{StringID, StringIndexInTab, StringTab, TAB_SIZE_NEWGRF};
use crate::table::strings::{STR_EMPTY, STR_UNDEFINED};
#[cfg(test)]
pub(crate) use translation::tests::services as test_services;
pub(crate) use translation::translate_ttdpatch_codes;

/// The text table's leaves: the current language pack's counts.
#[repr(C)]
pub struct Services {
    /// `_current_language->num_cases`.
    num_cases: extern "C" fn() -> u8,
    /// `_current_language->num_genders`.
    num_genders: extern "C" fn() -> u8,
}
crate::abi::layouts! {
    fn abi_layout;
    "OpenTTDGrfTextServices" ["grf_loading"] => Services {
        num_cases,
        num_genders,
    };
}

impl Services {
    /// `_current_language->num_cases`.
    fn num_cases(&self) -> u8 {
        (self.num_cases)()
    }

    /// `_current_language->num_genders`.
    fn num_genders(&self) -> u8 {
        (self.num_genders)()
    }
}

/// `LanguageMap::GetLanguageMap(grfid, language_id)`: the map of a file, or `None`.
fn get_language_map(grfid: u32, language_id: u8) -> Option<LanguageMapRef> {
    std::ptr::NonNull::new(crate::newgrf::get_language_map(grfid, language_id).cast_mut())
        .map(LanguageMapRef)
}

/// A `const LanguageMap *` that `LanguageMap::GetLanguageMap` returned non-null. The map lives in
/// its file until the loader next changes the file, which no translation does; each read borrows
/// it for that read alone.
#[derive(Clone, Copy)]
struct LanguageMapRef(std::ptr::NonNull<LanguageMap>);

#[expect(
    unsafe_code,
    reason = "a member of a live file's language map, loaded or borrowed in place"
)]
impl LanguageMapRef {
    /// `LanguageMap::GetMapping`: get the mapping from the `NewGRF` supplied ID to `OpenTTD`'s
    /// internal ID. `gender` says whether to map genders or cases. Returns the, to `OpenTTD`'s
    /// internal ID, mapped index, or -1 if there is no mapping.
    fn get_mapping(self, newgrf_id: i32, gender: bool) -> i32 {
        let lm = self.0.as_ptr();
        // SAFETY: The type's contract; the borrow of the one vector ends with this scan, which
        // makes no call.
        let map = unsafe {
            if gender {
                &*std::ptr::addr_of!((*lm).gender_map)
            } else {
                &*std::ptr::addr_of!((*lm).case_map)
            }
        };
        for m in map {
            if i32::from(m.newgrf_id) == newgrf_id {
                return i32::from(m.openttd_id);
            }
        }
        -1
    }

    /// `LanguageMap::GetReverseMapping`: get the mapping from `OpenTTD`'s internal ID to the
    /// `NewGRF` supplied ID. `gender` says whether to map genders or cases. Returns the, to
    /// the `NewGRF` supplied ID, mapped index, or -1 if there is no mapping.
    fn get_reverse_mapping(self, openttd_id: i32, gender: bool) -> i32 {
        let lm = self.0.as_ptr();
        // SAFETY: As `get_mapping`.
        let map = unsafe {
            if gender {
                &*std::ptr::addr_of!((*lm).gender_map)
            } else {
                &*std::ptr::addr_of!((*lm).case_map)
            }
        };
        for m in map {
            if i32::from(m.openttd_id) == openttd_id {
                return i32::from(m.newgrf_id);
            }
        }
        -1
    }

    /// `LanguageMap::plural_form`; one field-sized load.
    fn plural_form(self) -> i32 {
        crate::raw_field::read_field!(self.0.as_ptr(), plural_form)
    }
}

/// `GRFBaseLanguages`: explains the newgrf shift bit positioning. The grf base will not be
/// used in order to find the string, but rather for jumping from standard langID scheme to the
/// new one.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GRFBaseLanguages(u8);
impl GRFBaseLanguages {
    const GRFLB_AMERICAN: Self = Self(0x01);
    const GRFLB_ENGLISH: Self = Self(0x02);
    const GRFLB_GERMAN: Self = Self(0x04);
    const GRFLB_FRENCH: Self = Self(0x08);
    const GRFLB_SPANISH: Self = Self(0x10);
}

/// `GRFExtendedLanguages`.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GRFExtendedLanguages(u8);
impl GRFExtendedLanguages {
    const GRFLX_AMERICAN: Self = Self(0x00);
    const GRFLX_ENGLISH: Self = Self(0x01);
    const GRFLX_GERMAN: Self = Self(0x02);
    const GRFLX_FRENCH: Self = Self(0x03);
    const GRFLX_SPANISH: Self = Self(0x04);
    const GRFLX_UNSPECIFIED: Self = Self(0x7F);
}

/// Holder of the above structure. Putting both grfid and stringid together allows us to avoid
/// duplicates, since it is NOT SUPPOSED to happen.
struct GRFTextEntry {
    textholder: GRFTextList,
    def_string: StringID,
    grfid: u32,
    stringid: GRFStringID,
}

/// `_grf_text`, indexed by `StringIndexInTab`.
static GRF_TEXT: GameState<Vec<GRFTextEntry>> = GameState::new(Vec::new());
/// `_current_lang_id`: by default, english is used.
static CURRENT_LANG_ID: GameState<u8> = GameState::new(GRFExtendedLanguages::GRFLX_ENGLISH.0);

/// `_current_lang_id`.
#[allow(
    unsafe_code,
    reason = "the process-wide language (the module's contract)"
)]
fn current_lang_id() -> u8 {
    // SAFETY: The module's contract: access is serialized by the game-state mutex.
    unsafe { *CURRENT_LANG_ID.get() }
}

/// `AddGRFTextToList(list, langid, text_to_add)`: add a new text to a `GRFText` list.
fn add_grf_text_to_list(list: &mut GRFTextList, langid: u8, text_to_add: &[u8]) {
    // Loop through all languages and see if we can replace a string
    for text in list.iter_mut() {
        if text.langid == langid {
            text.text.edit(|text| text_to_add.clone_into(text));
            return;
        }
    }

    // If a string wasn't replaced, then we must append the new string
    list.push(GRFText {
        langid,
        text: NativeVec::from_vec(text_to_add.to_vec()),
    });
}

/// `AddGRFTextToList(list, langid, grfid, allow_newlines, text_to_add)`: add a string to a
/// `GRFText` list, translating all text-codes. `list` is live and nothing else borrows it.
#[expect(
    unsafe_code,
    reason = "a live list the caller names (the module's contract)"
)]
pub(crate) fn add_translated_grf_text_to_list(
    s: &Services,
    list: *mut GRFTextList,
    langid: u8,
    grfid: u32,
    allow_newlines: bool,
    text_to_add: &[u8],
) {
    let text = translate_ttdpatch_codes(
        s,
        grfid,
        langid,
        allow_newlines,
        text_to_add,
        crate::control_codes::StringControlCode::SCC_NEWGRF_PRINT_WORD_STRING_ID,
    );
    // SAFETY: The caller's list is live, and the translation has returned.
    add_grf_text_to_list(unsafe { &mut *list }, langid, &text);
}

/// `AddGRFTextToList(GRFTextWrapper &list, langid, grfid, allow_newlines, text_to_add)`: the
/// wrapper's list, made when there is none, takes the translated string. `list` is live and
/// nothing else borrows it.
#[expect(
    unsafe_code,
    reason = "a live wrapper the caller names (the module's contract)"
)]
pub(crate) fn add_grf_text_to_wrapper(
    s: &Services,
    list: *mut GRFTextWrapper,
    langid: u8,
    grfid: u32,
    allow_newlines: bool,
    text_to_add: &[u8],
) {
    // SAFETY: The caller's wrapper is live; the borrow ends with the statement.
    let list = unsafe { &mut *list }.make_list();
    add_translated_grf_text_to_list(s, list, langid, grfid, allow_newlines, text_to_add);
}

/// `GetGRFStringFromGRFText(const GRFTextList &)`: the text of the current language or the
/// default, borrowed from the list.
pub(crate) fn get_grf_string_from_grf_text_list(list: &GRFTextList) -> Option<&[u8]> {
    get_grf_string_from_grf_text(list.iter().map(|text| text.langid))
        .map(|index| list[index].text.as_slice())
}

/// `GetGRFStringFromGRFText(const GRFTextWrapper &)`: as the list's, or none without a list.
/// Any holder of the shared list can add to it, so the text is a raw span, as the original's
/// `std::optional<std::string_view>`: live until a text is next added to the list or the
/// list is destroyed, which its reader ensures.
#[expect(
    unsafe_code,
    reason = "a wrapper's live shared list (the module's contract)"
)]
pub(crate) fn get_grf_string_from_grf_text_wrapper(text: &GRFTextWrapper) -> Option<ByteSpan> {
    let list = text.list();
    if list.is_null() {
        return None;
    }
    // SAFETY: The module's contract: the list is live while the wrapper holds it; the borrow
    // ends with the statement, and only the raw span leaves it.
    get_grf_string_from_grf_text_list(unsafe { &*list }).map(ByteSpan::of)
}

/// A found text as a span, or a null span for none, which an empty text never is.
fn text_span(text: Option<&[u8]>) -> ByteSpan {
    text.map_or(ByteSpan::EMPTY, ByteSpan::of)
}

/// The parameters of `AddGRFString`, in its order.
pub(crate) struct AddGRFString<'a> {
    pub(crate) grfid: u32,
    pub(crate) stringid: GRFStringID,
    pub(crate) langid_to_add: u8,
    pub(crate) new_scheme: bool,
    pub(crate) allow_newlines: bool,
    pub(crate) text_to_add: &'a [u8],
    pub(crate) def_string: StringID,
}

/// `AddGRFString`: add the new read string into our structure.
#[allow(
    unsafe_code,
    reason = "the process-wide text table (the module's contract)"
)]
pub(crate) fn add_grf_string(s: &Services, args: &AddGRFString<'_>) -> StringID {
    let &AddGRFString {
        grfid,
        stringid,
        mut langid_to_add,
        new_scheme,
        allow_newlines,
        text_to_add,
        def_string,
    } = args;
    // When working with the old language scheme (grf_version is less than 7) and
    // English or American is among the set bits, simply add it as English in
    // the new scheme, i.e. as langid = 1.
    // If English is set, it is pretty safe to assume the translations are not
    // actually translated.
    if !new_scheme {
        if langid_to_add & (GRFBaseLanguages::GRFLB_AMERICAN.0 | GRFBaseLanguages::GRFLB_ENGLISH.0)
            != 0
        {
            langid_to_add = GRFExtendedLanguages::GRFLX_ENGLISH.0;
        } else {
            let mut ret = STR_EMPTY;
            let add = |langid_to_add: GRFExtendedLanguages| {
                add_grf_string(
                    s,
                    &AddGRFString {
                        langid_to_add: langid_to_add.0,
                        new_scheme: true,
                        ..*args
                    },
                )
            };
            if langid_to_add & GRFBaseLanguages::GRFLB_GERMAN.0 != 0 {
                ret = add(GRFExtendedLanguages::GRFLX_GERMAN);
            }
            if langid_to_add & GRFBaseLanguages::GRFLB_FRENCH.0 != 0 {
                ret = add(GRFExtendedLanguages::GRFLX_FRENCH);
            }
            if langid_to_add & GRFBaseLanguages::GRFLB_SPANISH.0 != 0 {
                ret = add(GRFExtendedLanguages::GRFLX_SPANISH);
            }
            return ret;
        }
    }

    let it = {
        // SAFETY: The module's contract; the borrow ends before the translation, which reads
        // the table through `MapGRFStringID`.
        let grf_text = unsafe { &mut *GRF_TEXT.get() };
        if let Some(it) = grf_text
            .iter()
            .position(|grf_text| grf_text.grfid == grfid && grf_text.stringid == stringid)
        {
            it
        } else {
            // Too many strings allocated, return empty.
            if grf_text.len() == TAB_SIZE_NEWGRF as usize {
                return STR_EMPTY;
            }

            // We didn't find our stringid and grfid in the list, allocate a new id.
            grf_text.push(GRFTextEntry {
                textholder: GRFTextList::new(),
                def_string,
                grfid,
                stringid,
            });
            grf_text.len() - 1
        }
    };

    let newtext = translate_ttdpatch_codes(
        s,
        grfid,
        langid_to_add,
        allow_newlines,
        text_to_add,
        crate::control_codes::StringControlCode::SCC_NEWGRF_PRINT_WORD_STRING_ID,
    );
    // SAFETY: The module's contract; the translation has returned and no other borrow of the
    // table is live.
    add_grf_text_to_list(
        &mut unsafe { &mut *GRF_TEXT.get() }[it].textholder,
        langid_to_add,
        &newtext,
    );

    let id = make_string_id(StringTab::TEXT_TAB_NEWGRF_START, string_index_in_tab(it));
    grf_msg!(
        3,
        "Added 0x{:X} grfid {:08X} string 0x{:X} lang 0x{:X} string '{}' ({:X})",
        it,
        grfid,
        stringid.base(),
        langid_to_add,
        Bytes(&newtext),
        id.base()
    );

    id
}

/// `GetGRFStringID`: returns the index for this stringid associated with its grfID.
#[allow(
    unsafe_code,
    reason = "the process-wide text table (the module's contract)"
)]
pub(crate) fn get_grf_string_id(grfid: u32, stringid: GRFStringID) -> StringID {
    // SAFETY: The module's contract: serialized access, and no mutable borrow is live.
    let grf_text = unsafe { &*GRF_TEXT.get() };
    if let Some(it) = grf_text
        .iter()
        .position(|grf_text| grf_text.grfid == grfid && grf_text.stringid == stringid)
    {
        return make_string_id(StringTab::TEXT_TAB_NEWGRF_START, string_index_in_tab(it));
    }

    STR_UNDEFINED
}

/// `GetGRFStringFromGRFText`: get a C-string from a `GRFText`-list. If there is a translation
/// for the current language it is returned, otherwise the default translation is returned. If
/// there is neither a default nor a translation for the current language nothing is returned.
/// It answers with the position of that text in `langids`, the list's languages in order.
fn get_grf_string_from_grf_text(langids: impl Iterator<Item = u8>) -> Option<usize> {
    let mut default_text = None;

    // Search the list of lang-strings of this stringid for current lang
    for (text, langid) in langids.enumerate() {
        if langid == current_lang_id() {
            return Some(text);
        }

        // If the current string is English or American, set it as the
        // fallback language if the specific language isn't available.
        if langid == GRFExtendedLanguages::GRFLX_UNSPECIFIED.0
            || (default_text.is_none()
                && (langid == GRFExtendedLanguages::GRFLX_ENGLISH.0
                    || langid == GRFExtendedLanguages::GRFLX_AMERICAN.0))
        {
            default_text = Some(text);
        }
    }

    default_text
}

/// `GetGRFStringPtr`: get a C-string from a stringid set by a newgrf. Without a text in the
/// current or a fallback language it answers the default string ID, which the C++ facade looks
/// up with `GetStringPtr`.
#[allow(
    unsafe_code,
    reason = "the process-wide text table (the module's contract)"
)]
fn get_grf_string_ptr(stringid: StringIndexInTab) -> Result<ByteSpan, StringID> {
    let index = stringid.base() as usize;
    // SAFETY: The module's contract; each read ends before the assertion handler, which may
    // return.
    native_assert!(index < unsafe { &*GRF_TEXT.get() }.len());
    native_assert!(unsafe { (*(*GRF_TEXT.get()).as_ptr().add(index)).grfid != 0 });

    // `_grf_text[stringid]` is unchecked where assertions are disabled.
    // SAFETY: The module's contract; the borrow ends here, and the span it answers lasts
    // until the table next changes.
    let entry = unsafe { &*(*GRF_TEXT.get()).as_ptr().add(index) };
    let str = get_grf_string_from_grf_text_list(&entry.textholder);
    if let Some(text) = str {
        return Ok(ByteSpan {
            data: text.as_ptr(),
            size: text.len(),
        });
    }

    // Use the default string ID if the fallback string isn't available
    Err(entry.def_string)
}

/// `SetCurrentGrfLangID`: equivalence setter function between game and newgrf langID. This
/// function will adjust `_currentLangID` as to what is the `LangID` of the current language set
/// by the user. This function is called after the user changed language, from
/// `strings.cpp:ReadLanguagePack`.
#[allow(
    unsafe_code,
    reason = "the process-wide language (the module's contract)"
)]
fn set_current_grf_lang_id(language_id: u8) {
    // SAFETY: The module's contract: access is serialized by the game-state mutex.
    unsafe { *CURRENT_LANG_ID.get() = language_id };
}

/// `CheckGrfLangID`.
pub(crate) fn check_grf_lang_id(lang_id: u8, grf_version: u8) -> bool {
    if grf_version < 7 {
        return match GRFExtendedLanguages(current_lang_id()) {
            GRFExtendedLanguages::GRFLX_GERMAN => lang_id & GRFBaseLanguages::GRFLB_GERMAN.0 != 0,
            GRFExtendedLanguages::GRFLX_FRENCH => lang_id & GRFBaseLanguages::GRFLB_FRENCH.0 != 0,
            GRFExtendedLanguages::GRFLX_SPANISH => lang_id & GRFBaseLanguages::GRFLB_SPANISH.0 != 0,
            _ => {
                lang_id & (GRFBaseLanguages::GRFLB_ENGLISH.0 | GRFBaseLanguages::GRFLB_AMERICAN.0)
                    != 0
            }
        };
    }

    lang_id == current_lang_id() || lang_id == GRFExtendedLanguages::GRFLX_UNSPECIFIED.0
}

/// `CleanUpStrings`: house cleaning. Remove all strings.
#[allow(
    unsafe_code,
    reason = "the process-wide text table (the module's contract)"
)]
pub(crate) fn clean_up_strings() {
    // SAFETY: The module's contract: serialized access, and no borrow of the table is live.
    unsafe { &mut *GRF_TEXT.get() }.clear();
}

/// The `StringControlCode` the C++ facade widened to `uint32_t`.
#[allow(
    clippy::cast_possible_truncation,
    reason = "TranslateTTDPatchCodes' StringControlCode, which the facade passes as uint32_t"
)]
const fn string_control_code(byte80: u32) -> crate::control_codes::StringControlCode {
    crate::control_codes::StringControlCode::from_underlying(byte80 as u16)
}

/// A `StringIndexInTab` from a `usize`: the `uint32_t` base the C++ facade widens to the export's
/// `size_t`, or a text's position in `_grf_text` (`StringIndexInTab id(it -
/// std::begin(_grf_text))`), below `TAB_SIZE_NEWGRF` since `AddGRFString` allocates no entry
/// beyond it.
#[allow(
    clippy::cast_possible_truncation,
    reason = "GetGRFStringPtr's StringIndexInTab, whose uint32_t base the facade widens to size_t, and AddGRFString's `StringIndexInTab id(it - std::begin(_grf_text))`"
)]
const fn string_index_in_tab(stringid: usize) -> StringIndexInTab {
    StringIndexInTab::from_base(stringid as u32)
}

/// `TranslateTTDPatchCodes` for the C++ `AddGRFTextToList` overloads and the town-name loader.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    clippy::too_many_arguments,
    reason = "export over a live byte range and output string; positional per root's ruling on #735, which adds no argument record to a cleanup PR"
)]
pub unsafe extern "C" fn openttd_rust_grf_text_translate(
    services: &Services,
    grfid: u32,
    language_id: u8,
    allow_newlines: bool,
    str: *const u8,
    length: usize,
    byte80: u32,
    output: *mut std::ffi::c_void,
    assign: unsafe extern "C" fn(*mut std::ffi::c_void, *const u8, usize),
) {
    let result = translate_ttdpatch_codes(
        services,
        grfid,
        language_id,
        allow_newlines,
        // SAFETY: The caller passes a live byte range.
        unsafe { crate::utf8::borrow(str, length) },
        string_control_code(byte80),
    );
    // SAFETY: The caller's output and its assignment callback.
    unsafe { assign(output, result.as_ptr(), result.len()) };
}

/// `AddGRFString` for its C++ callers.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    clippy::too_many_arguments,
    reason = "export over a live byte range; positional per root's ruling on #735, which adds no argument record to a cleanup PR"
)]
pub unsafe extern "C" fn openttd_rust_grf_text_add(
    s: &Services,
    grfid: u32,
    stringid: u32,
    langid_to_add: u8,
    new_scheme: bool,
    allow_newlines: bool,
    text_to_add: *const u8,
    length: usize,
    def_string: u32,
) -> u32 {
    add_grf_string(
        s,
        &AddGRFString {
            grfid,
            stringid: GRFStringID::from_base(stringid),
            langid_to_add,
            new_scheme,
            allow_newlines,
            // SAFETY: The caller passes a live byte range.
            text_to_add: unsafe { crate::utf8::borrow(text_to_add, length) },
            def_string: StringID::from_base(def_string),
        },
    )
    .base()
}

/// `GetGRFStringID` for its C++ callers.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_grf_text_id(grfid: u32, stringid: u32) -> u32 {
    get_grf_string_id(grfid, GRFStringID::from_base(stringid)).base()
}

/// `GetGRFStringPtr`: the text, or a null span and the default string ID in `def_string`.
#[unsafe(no_mangle)]
#[allow(
    unsafe_code,
    reason = "export writing the caller's default string slot"
)]
pub unsafe extern "C" fn openttd_rust_grf_text_get(
    _shared: &crate::services::Services,
    stringid: usize,
    def_string: *mut u32,
) -> ByteSpan {
    match get_grf_string_ptr(string_index_in_tab(stringid)) {
        Ok(text) => text,
        Err(fallback) => {
            // SAFETY: The caller passes a live slot.
            unsafe {
                def_string.write(fallback.base());
            }
            ByteSpan::EMPTY
        }
    }
}

/// `GetGRFStringFromGRFText(const GRFTextList &)` for the C++ facade: the text, or a null
/// span for none.
///
/// # Safety
/// `list` names a live list.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live list")]
pub unsafe extern "C" fn openttd_rust_grf_text_list_get(list: *const GRFTextList) -> ByteSpan {
    // SAFETY: This function's contract.
    text_span(get_grf_string_from_grf_text_list(unsafe { &*list }))
}

/// `GetGRFStringFromGRFText(const GRFTextWrapper &)` for the C++ facade: the text, or a null
/// span for none.
///
/// # Safety
/// `text` names a live wrapper.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live wrapper")]
pub unsafe extern "C" fn openttd_rust_grf_text_wrapper_get(
    text: *const GRFTextWrapper,
) -> ByteSpan {
    // SAFETY: This function's contract.
    get_grf_string_from_grf_text_wrapper(unsafe { &*text }).unwrap_or(ByteSpan::EMPTY)
}

/// `AddGRFTextToList(GRFTextWrapper &list, std::string_view text_to_add)`: add a text with no
/// text-codes as a 'default language' text, making the list when there is none.
///
/// # Safety
/// `list` names a live wrapper and `text` live bytes, for the call.
#[unsafe(no_mangle)]
#[expect(
    unsafe_code,
    reason = "export over the caller's live wrapper and bytes"
)]
pub unsafe extern "C" fn openttd_rust_grf_text_wrapper_add_default(
    list: *mut GRFTextWrapper,
    text: ByteSpan,
) {
    // SAFETY: This function's contract.
    let list = unsafe { &mut *list }.make_list();
    // SAFETY: As above: the list is live, and the text is the caller's.
    add_grf_text_to_list(
        unsafe { &mut *list },
        GRFExtendedLanguages::GRFLX_UNSPECIFIED.0,
        unsafe { text.bytes() },
    );
}

/// `GRFTextWrapper::operator=`: `dst` shares `src`'s list.
///
/// # Safety
/// `dst` and `src` name live wrappers.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live wrappers")]
pub unsafe extern "C" fn openttd_rust_grf_text_wrapper_assign(
    dst: *mut GRFTextWrapper,
    src: *const GRFTextWrapper,
) {
    // SAFETY: This function's contract; the source is cloned before the destination is
    // borrowed, so the same wrapper may be both.
    let shared = unsafe { &*src }.clone();
    // SAFETY: The module's contract; the access ends with its statement.
    unsafe { *dst = shared };
}

/// `SetCurrentGrfLangID` for its C++ caller.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_grf_text_set_language(language_id: u8) {
    set_current_grf_lang_id(language_id);
}

/// `CheckGrfLangID` for its C++ callers.
#[unsafe(no_mangle)]
#[allow(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_grf_text_check_language_abi(lang_id: u8, grf_version: u8) -> u8 {
    u8::from(check_grf_lang_id(lang_id, grf_version))
}

/// Fixture-only table observation; the visitor may look up strings but cannot mutate the table.
///
/// # Safety
/// The module's contract holds for the call. `visitor` accepts `context` and, for one call,
/// the entry's text as a byte span that lives only until it returns; it may read the text
/// table but adds, removes or changes no entry of it.
#[cfg(any(test, feature = "native-test-support"))]
#[allow(
    unsafe_code,
    reason = "the process-wide text table and the fixture's visitor"
)]
pub(crate) unsafe fn visit(
    context: *const std::ffi::c_void,
    visitor: unsafe extern "C" fn(*const std::ffi::c_void, u32, u32, u8, u32, u32, ByteSpan),
) -> u8 {
    // SAFETY: The module's contract; each borrow ends before the visitor runs.
    let count = unsafe { &*GRF_TEXT.get() }.len();
    for index in 0..count {
        // SAFETY: As above; the visitor changes no entry, so `index` stays in range.
        let languages = unsafe { &(&*GRF_TEXT.get())[index] }.textholder.len();
        for language in 0..languages {
            let (grfid, stringid, langid, def_string, bytes) = {
                // SAFETY: As above; the borrow ends with this block, before the visitor runs.
                let entry = unsafe { &(&*GRF_TEXT.get())[index] };
                let text = &entry.textholder[language];
                (
                    entry.grfid,
                    entry.stringid,
                    text.langid,
                    entry.def_string,
                    ByteSpan {
                        data: text.text.as_ptr(),
                        size: text.text.len(),
                    },
                )
            };
            // SAFETY: This function's contract: the visitor takes the context and the span,
            // whose text the unchanged table keeps live through the call.
            unsafe {
                visitor(
                    context,
                    grfid,
                    stringid.base(),
                    langid,
                    def_string.base(),
                    make_string_id(StringTab::TEXT_TAB_NEWGRF_START, string_index_in_tab(index))
                        .base(),
                    bytes,
                );
            };
        }
    }
    current_lang_id()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::newgrf_stringmapping::map_grf_string_id;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static ASSERTIONS: AtomicUsize = AtomicUsize::new(0);

    extern "C" fn unused_random(_: *mut std::ffi::c_void) -> u32 {
        std::process::abort()
    }
    fn shared() -> crate::services::Services {
        crate::services::fixture(std::ptr::null_mut(), unused_random)
    }
    /// `MakeStringID(TEXT_TAB_NEWGRF_START, index)`.
    fn newgrf_string_id(index: u32) -> StringID {
        make_string_id(
            StringTab::TEXT_TAB_NEWGRF_START,
            StringIndexInTab::from_base(index),
        )
    }
    /// Seeds the table through the production path.
    fn add(s: &Services, grfid: u32, stringid: u32, langid: u8, text: &[u8], def: u32) -> StringID {
        add_grf_string(
            s,
            &AddGRFString {
                grfid,
                stringid: GRFStringID::from_base(stringid),
                langid_to_add: langid,
                new_scheme: true,
                allow_newlines: false,
                text_to_add: text,
                def_string: StringID::from_base(def),
            },
        )
    }
    /// A returning assertion handler that fills the table between the two assertions, as a
    /// stand-in the test builds, without a table borrow across the handler.
    #[allow(
        unsafe_code,
        reason = "the process-wide text table and the native exports under test"
    )]
    extern "C" fn returning_assert(_: *const u8, _: usize, _: *const u8, _: usize, _: u32) {
        // SAFETY: The isolated child runs this test alone; `openttd_rust_grf_text_get` holds no
        // table borrow across the assertion, so each borrow here is the only one.
        unsafe {
            match ASSERTIONS.fetch_add(1, Ordering::SeqCst) {
                0 => {
                    (*GRF_TEXT.get()).push(GRFTextEntry {
                        textholder: GRFTextList::new(),
                        def_string: StringID::from_base(42),
                        grfid: 0,
                        stringid: GRFStringID::from_base(0xd000),
                    });
                }
                1 => {
                    let entry = &mut (&mut *GRF_TEXT.get())[0];
                    entry.grfid = 123;
                    entry.textholder.push(GRFText {
                        langid: 1,
                        text: NativeVec::from_vec(b"assertion".to_vec()),
                    });
                    openttd_rust_grf_text_set_language(1);
                }
                _ => std::process::abort(),
            }
        }
    }

    fn select(language: u8, langids: &[u8]) -> Option<usize> {
        set_current_grf_lang_id(language);
        get_grf_string_from_grf_text(langids.iter().copied())
    }

    #[test]
    #[allow(
        unsafe_code,
        reason = "the process-wide text table and the native exports under test"
    )]
    fn language_priority_and_process_state() {
        let _guard = crate::town::tests::GLOBAL_LOCK.lock().unwrap();
        assert_eq!(select(9, &[0, 1, 0x7f, 0x7f]), Some(3));
        assert_eq!(select(1, &[0x7f, 1, 0x7f]), Some(1));
        assert_eq!(select(9, &[1, 0]), Some(0));
        assert_eq!(select(9, &[2, 3]), None);
        set_current_grf_lang_id(1);
        let services = translation::tests::services();
        // SAFETY: The lock serializes the process-wide table; no borrow of it outlives its
        // statement, and the native exports take live locals and the test's tables.
        unsafe {
            clean_up_strings();
            let first = add(&services, 123, 0xd000, 1, b"English", 42);
            assert_eq!(first, newgrf_string_id(0));
            // The same language replaces its text, and the first default stays.
            assert_eq!(add(&services, 123, 0xd000, 1, b"Replaced", 99), first);
            assert_eq!((&*GRF_TEXT.get())[0].textholder.len(), 1);
            assert_eq!((&*GRF_TEXT.get())[0].def_string, StringID::from_base(42));
            for (local, expected) in [
                (0xd000, newgrf_string_id(0).base()),
                (0xd400, newgrf_string_id(0).base()),
                (0xd800, STR_UNDEFINED.base()),
                (0xffff, STR_UNDEFINED.base()),
                (0x10000, STR_EMPTY.base()),
                (1, STR_EMPTY.base()),
            ] {
                assert_eq!(
                    map_grf_string_id(123, GRFStringID::from_base(local)).base(),
                    expected
                );
            }
            let inline = translate_ttdpatch_codes(
                &services,
                123,
                1,
                false,
                b"\x81\x00\xd4",
                crate::control_codes::StringControlCode::from_underlying(0),
            );
            assert_eq!(inline, b"\xee\x81\xb4\xf0\xa0\x80\x80");
            let mut list = GRFTextList::new();
            for language in [2, 3] {
                add_grf_text_to_list(&mut list, language, &[b'a' + language]);
            }
            assert!(
                openttd_rust_grf_text_list_get(&raw const list)
                    .data
                    .is_null()
            );
            openttd_rust_grf_text_set_language(3);
            assert_eq!(
                openttd_rust_grf_text_list_get(&raw const list).bytes(),
                b"d"
            );
            let empty = GRFTextList::new();
            assert!(
                openttd_rust_grf_text_list_get(&raw const empty)
                    .data
                    .is_null()
            );
            // A language the selection does not pick, beside the replaced English text.
            clean_up_strings();
            add(&services, 123, 0xd000, 2, b"German", 42);
            openttd_rust_grf_text_set_language(1);
            let mut default = 0;
            assert!(
                openttd_rust_grf_text_get(&shared(), 0, &raw mut default)
                    .data
                    .is_null()
            );
            assert_eq!(default, 42);
            openttd_rust_grf_text_set_language(2);
        }
        std::thread::scope(|scope| {
            scope
                // SAFETY: As above; the spawning thread waits, holding the lock, and the span
                // is read before the table changes again.
                .spawn(|| unsafe {
                    let mut default = 0;
                    let text = openttd_rust_grf_text_get(&shared(), 0, &raw mut default);
                    assert_eq!(crate::utf8::borrow(text.data, text.size), b"German");
                    assert_eq!(openttd_rust_grf_text_check_language_abi(4, 6), 1);
                    assert_eq!(openttd_rust_grf_text_check_language_abi(1, 7), 0);
                    assert_eq!(openttd_rust_grf_text_check_language_abi(0x7f, 7), 1);
                    add(&services, 123, 0xd000, 2, b"Deutsch", 42);
                })
                .join()
                .unwrap();
        });
        // SAFETY: As above; the span is read before the table is cleaned.
        unsafe {
            let mut default = 0;
            let text = openttd_rust_grf_text_get(&shared(), 0, &raw mut default);
            assert_eq!(crate::utf8::borrow(text.data, text.size), b"Deutsch");
            clean_up_strings();
            assert_eq!(openttd_rust_grf_text_id(123, 0xd000), STR_UNDEFINED.base());
            openttd_rust_grf_text_set_language(1);
        }
    }

    /// Where assertions return, `GetGRFStringPtr` reads the entry again after each of its two
    /// assertions, and evaluates each operand only when the assertion is taken.
    #[test]
    #[allow(
        unsafe_code,
        reason = "the process-wide text table and the native exports under test"
    )]
    fn returning_assertions_read_the_table_after_the_handler() {
        const NAME: &str =
            "newgrf_text::tests::returning_assertions_read_the_table_after_the_handler";
        if crate::services_assert::isolate_test_check(NAME, returning_assert) {
            return;
        }
        clean_up_strings();
        let mut default = 0;
        // SAFETY: The isolated child runs this test alone; `default` is a live local.
        let text = unsafe { openttd_rust_grf_text_get(&shared(), 0, &raw mut default) };
        assert_eq!(
            // SAFETY: The span is the table's entry text, which nothing changes before this read.
            unsafe { crate::utf8::borrow(text.data, text.size) },
            b"assertion"
        );
        assert_eq!(ASSERTIONS.load(Ordering::SeqCst), 2);
        clean_up_strings();
    }
}
