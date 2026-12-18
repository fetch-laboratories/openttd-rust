/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared definitions from `newgrf_text_type.h`, with `LanguageMap::GetMapping` and
//! `GetReverseMapping` (`newgrf_text.cpp`).
//!
//! A [`GRFTextWrapper`] is the original's `std::shared_ptr<GRFTextList>`: its copies share one
//! list and its count, and any holder may change the list. The count and the list change only
//! under the game-state mutex or during serialized startup, and the list is changed through
//! its raw pointer, never through a `&mut` while another holder exists.
use crate::industrytype::NativeVec;

/// GRF-internal string ID, distinct from an `OpenTTD` string ID.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GRFStringID(u32);
crate::strong_typedef_type::impl_base!(GRFStringID, u32);

impl GRFStringID {
    /// Miscellaneous GRF text range.
    pub const GRFSTR_MISC_GRF_TEXT: Self = Self(0xD000);
}
/// `StrongType::Integer`'s `TType + TBaseType`, wrapping as `uint32_t` does.
impl std::ops::Add<u32> for GRFStringID {
    type Output = Self;
    fn add(self, rhs: u32) -> Self {
        Self(self.0.wrapping_add(rhs))
    }
}
crate::abi::shared_records! {
    fn abi_record;
    /// `GRFText`: a GRF text with associated language ID.
    #[derive(Clone, Debug)]
    "GRFText" ["newgrf_text_type"] => pub struct GRFText {
        /// The language associated with this `GRFText`.
        pub langid: u8,
        /// The actual (translated) text.
        pub text: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// `GRFTextWrapper`: reference counted wrapper around a `GRFText` pointer. Null holds no
    /// list.
    #[derive(Debug)]
    "GRFTextWrapper" ["newgrf_text_type"] => pub struct GRFTextWrapper {
        /// The shared list and its count, or null.
        pub shared: *mut GRFTextShared => "struct GRFTextShared *",
    }
    /// `LanguageMap::Mapping`: mapping between `NewGRF` and `OpenTTD` IDs.
    #[derive(Clone, Copy, Default, Debug)]
    "LanguageMapping" ["newgrf_text_type"] => pub struct LanguageMapping {
        /// `NewGRF`'s internal ID for a case/gender.
        pub newgrf_id: u8,
        /// `OpenTTD`'s internal ID for a case/gender.
        pub openttd_id: u8,
    }
    /// `LanguageMap`: mapping of language data between a `NewGRF` and `OpenTTD`, stored in
    /// its `GRFFile`.
    ///
    /// We need a vector and can't use `SmallMap` due to the fact that for "setting" a gender
    /// of a string or requesting a case for a substring we want to map from the `NewGRF`'s
    /// internal ID to `OpenTTD`'s ID whereas for the choice lists we map the
    /// genders/cases/plural `OpenTTD` IDs to the `NewGRF`'s internal IDs. In this case a
    /// `NewGRF` developer/translator might want a different translation for both cases. Thus
    /// we are basically implementing a multi-map.
    #[derive(Clone, Default, Debug)]
    "LanguageMap" ["newgrf_text_type"] => pub struct LanguageMap {
        /// Mapping of `NewGRF` and `OpenTTD` IDs for genders.
        pub gender_map: NativeVec<LanguageMapping> => "RustVector<LanguageMapping>",
        /// Mapping of `NewGRF` and `OpenTTD` IDs for cases.
        pub case_map: NativeVec<LanguageMapping> => "RustVector<LanguageMapping>",
        /// The plural form used for this language.
        pub plural_form: i32 => "int",
    }
}

/// Thorn indicates a Unicode string to NFO.
pub const NFO_UTF8_IDENTIFIER: u32 = 0x00DE;

/// `GRFTextList`: a GRF text with a list of translations.
pub type GRFTextList = NativeVec<GRFText>;

/// The pointee of a [`GRFTextWrapper`]: the list and the number of wrappers that hold it.
#[derive(Debug)]
pub struct GRFTextShared {
    /// The number of wrappers holding the list.
    count: usize,
    /// The list.
    list: GRFTextList,
}

impl GRFTextWrapper {
    /// An empty `std::shared_ptr`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            shared: std::ptr::null_mut(),
        }
    }

    /// `get()`: the shared list, or null.
    #[must_use]
    #[expect(unsafe_code, reason = "the address of a live shared pointee's list")]
    pub(crate) fn list(&self) -> *mut GRFTextList {
        if self.shared.is_null() {
            return std::ptr::null_mut();
        }
        // The field's address, without a reference to the shared pointee.
        // SAFETY: The module's contract: a non-null pointer names a live pointee.
        unsafe { &raw mut (*self.shared).list }
    }

    /// `if (list == nullptr) list = std::make_shared<GRFTextList>()`: the list, made when
    /// there was none.
    pub(crate) fn make_list(&mut self) -> *mut GRFTextList {
        if self.shared.is_null() {
            self.shared = Box::into_raw(Box::new(GRFTextShared {
                count: 1,
                list: GRFTextList::new(),
            }));
        }
        self.list()
    }

    /// `operator=(const std::shared_ptr &)`: share `src`'s list, releasing the one held
    /// before. Sharing with itself changes nothing.
    pub(crate) fn assign(&mut self, src: &Self) {
        let shared = src.clone();
        *self = shared;
    }
}

impl Default for GRFTextWrapper {
    fn default() -> Self {
        Self::new()
    }
}

impl Clone for GRFTextWrapper {
    /// The copy constructor: one more holder of the same list.
    #[expect(unsafe_code, reason = "the shared count of a live pointee")]
    fn clone(&self) -> Self {
        if !self.shared.is_null() {
            // SAFETY: The module's contract: a non-null pointer names a live pointee, whose
            // count changes under the mutex.
            unsafe { (*self.shared).count += 1 };
        }
        Self {
            shared: self.shared,
        }
    }
}

impl Drop for GRFTextWrapper {
    /// The destructor: the last holder frees the list.
    #[expect(
        unsafe_code,
        reason = "the shared count of a live pointee and its release by the last holder"
    )]
    fn drop(&mut self) {
        if self.shared.is_null() {
            return;
        }
        // SAFETY: The module's contract: a non-null pointer names a live pointee from
        // `make_list`, whose count changes under the mutex; the last holder owns it.
        unsafe {
            (*self.shared).count -= 1;
            if (*self.shared).count == 0 {
                drop(Box::from_raw(self.shared));
            }
        }
    }
}
