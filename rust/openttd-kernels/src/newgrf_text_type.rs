/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Shared definitions from `newgrf_text_type.h`, with `LanguageMap::GetMapping` and
//! `GetReverseMapping` (`newgrf_text.cpp`).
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
/// `GRFTextWrapper`: a reference-counted `GRFTextList`, a C++ `std::shared_ptr` opaque to
/// Rust.
#[repr(C)]
pub struct GRFTextWrapper {
    _private: [u8; 0],
}

crate::abi::shared_records! {
    fn abi_record;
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

impl LanguageMap {
    /// `LanguageMap::GetMapping`: get the mapping from the `NewGRF` supplied ID to `OpenTTD`'s
    /// internal ID. `gender` says whether to map genders or cases. Returns the, to `OpenTTD`'s
    /// internal ID, mapped index, or -1 if there is no mapping.
    pub(crate) fn get_mapping(&self, newgrf_id: i32, gender: bool) -> i32 {
        let map = if gender {
            &self.gender_map
        } else {
            &self.case_map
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
    pub(crate) fn get_reverse_mapping(&self, openttd_id: i32, gender: bool) -> i32 {
        let map = if gender {
            &self.gender_map
        } else {
            &self.case_map
        };
        for m in map {
            if i32::from(m.openttd_id) == openttd_id {
                return i32::from(m.newgrf_id);
            }
        }
        -1
    }
}

/// Thorn indicates a Unicode string to NFO.
pub const NFO_UTF8_IDENTIFIER: u32 = 0x00DE;
