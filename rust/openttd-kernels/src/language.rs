/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `language.h`: the language pack's metadata, which stays a C++ record of the language
//! pack (phase 4) and is read through [`LanguageMetadataRef`].
//!
//! A metadata record `GetLanguage` returns is an element of `_languages`, which the language
//! list fills once at start-up and does not change while a `NewGRF` loads.
use crate::services::Services as Shared;

/// Maximum number of supported genders.
pub const MAX_NUM_GENDERS: u8 = 8;
/// Maximum number of supported cases.
pub const MAX_NUM_CASES: u8 = 16;

/// `LanguageMetadata`, stored in C++. Opaque to Rust.
#[repr(C)]
pub struct LanguageMetadata {
    _private: [u8; 0],
}

/// A language `GetLanguage` returned.
#[derive(Clone, Copy)]
pub(crate) struct LanguageMetadataRef<'a> {
    shared: &'a Shared,
    lang: *const LanguageMetadata,
}

impl LanguageMetadataRef<'_> {
    /// `GetGenderIndex`: get the index for the given gender.
    /// @param `gender_str` The string representation of the gender.
    /// @return The index of the gender, or `MAX_NUM_GENDERS` when the gender is unknown.
    pub(crate) fn get_gender_index(self, gender_str: &[u8]) -> u8 {
        (self.shared.language_metadata_get_gender_index)(
            self.lang,
            gender_str.as_ptr(),
            gender_str.len(),
        )
    }

    /// `GetCaseIndex`: get the index for the given case.
    /// @param `case_str` The string representation of the case.
    /// @return The index of the case, or `MAX_NUM_CASES` when the case is unknown.
    pub(crate) fn get_case_index(self, case_str: &[u8]) -> u8 {
        (self.shared.language_metadata_get_case_index)(self.lang, case_str.as_ptr(), case_str.len())
    }
}

/// `GetLanguage`: get the language with the given `NewGRF` language ID.
/// @param newgrflangid The `NewGRF` languages ID to check.
/// @return The language's metadata, or `None` when it is not known.
pub(crate) fn get_language(shared: &Shared, newgrflangid: u8) -> Option<LanguageMetadataRef<'_>> {
    let lang = (shared.get_language)(newgrflangid);
    (!lang.is_null()).then_some(LanguageMetadataRef { shared, lang })
}
