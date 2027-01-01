/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Generic functions for replacing base data (graphics, sounds) (`base_media_base.h`).
//!
//! C++ reads the records in place. A set keeps its address and is never freed once it is in a
//! list, so C++ may hold one. From then on only the config of a graphics set's extra GRF changes,
//! which [`crate::base_media_graphics`] reaches through the set's address; a borrow of a set's
//! other fields may therefore outlive a call. Everything runs at startup or under the game-state
//! mutex.

use crate::fileio_type::Subdirectory;
use crate::industrytype::NativeVec;
use crate::ini_type::IniLoadFile;
use crate::md5::{MD5_HASH_BYTES, MD5Hash};
use crate::textfile_gui::get_textfile;
use crate::textfile_type::TextfileType;

/// `MD5File::ChecksumResult`: the result of a checksum check.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChecksumResult(u8);
impl ChecksumResult {
    /// The file has not been checked yet
    pub const CR_UNKNOWN: Self = Self(0);
    /// The file did exist and the md5 checksum did match
    pub const CR_MATCH: Self = Self(1);
    /// The file did exist, just the md5 checksum did not match
    pub const CR_MISMATCH: Self = Self(2);
    /// The file did not exist
    pub const CR_NO_FILE: Self = Self(3);
}

/// The three kinds of base set, by which C++ names the lists of one: `BaseGraphics`,
/// `BaseMusic` and `BaseSounds`. `OpenTTDBaseSetKind` names the same values in C++.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BaseSetKind(u8);
impl BaseSetKind {
    /// `GraphicsSet`.
    pub const GRAPHICS: Self = Self(0);
    /// `MusicSet`.
    pub const MUSIC: Self = Self(1);
    /// `SoundsSet`.
    pub const SOUNDS: Self = Self(2);
}

crate::abi::shared_records! {
    fn abi_record;
    /// `MD5File`: structure holding filename and MD5 information about a single file.
    #[derive(Debug)]
    "MD5File" ["base_media"] => pub struct MD5File {
        /// filename
        pub filename: NativeVec<u8> => "RustVector<uint8_t>",
        /// md5 sum of the file
        pub hash: MD5Hash => "MD5Hash",
        /// warning when this file is missing
        pub missing_warning: NativeVec<u8> => "RustVector<uint8_t>",
        /// cached result of md5 check
        pub check_result: ChecksumResult,
    }
    /// An entry of `BaseSet::description`, the original's map of translated strings.
    #[derive(Debug)]
    "OpenTTDBaseSetDescription" ["base_media"] => pub struct TranslatedString {
        /// The ISO code of the language, empty for the default.
        pub isocode: NativeVec<u8> => "RustVector<uint8_t>",
        /// The description in that language.
        pub text: NativeVec<u8> => "RustVector<uint8_t>",
    }
    /// `BaseSet`: information about a single base set.
    #[derive(Debug)]
    "OpenTTDBaseSet" ["base_media"] => pub struct BaseSet {
        /// The name of the base set
        pub name: NativeVec<u8> => "RustVector<uint8_t>",
        /// URL for information about the base set
        pub url: NativeVec<u8> => "RustVector<uint8_t>",
        /// Description of the base set
        pub description: NativeVec<TranslatedString> => "RustVector<OpenTTDBaseSetDescription>",
        /// Four letter short variant of the name
        pub shortname: u32,
        /// The version of this base set
        pub version: NativeVec<u32> => "RustVector<uint32_t>",
        /// This set is a fallback set, i.e. it should be used only as last resort
        pub fallback: bool,
        /// All files part of this set, as many as its kind has
        pub files: NativeVec<MD5File> => "RustVector<MD5File>",
        /// Number of the files that could be found
        pub found_files: u32,
        /// Number of the files that could be found and are valid
        pub valid_files: u32,
    }
}

impl MD5File {
    /// A file without a name, not checked yet.
    pub(crate) const fn new() -> Self {
        Self {
            filename: NativeVec::new(),
            hash: [0; MD5_HASH_BYTES],
            missing_warning: NativeVec::new(),
            check_result: ChecksumResult::CR_UNKNOWN,
        }
    }
}

impl BaseSet {
    /// A set of `num_files` files about which nothing is known yet.
    pub(crate) fn new(num_files: usize) -> Self {
        let files = std::iter::repeat_with(MD5File::new).take(num_files);
        Self {
            name: NativeVec::new(),
            url: NativeVec::new(),
            description: NativeVec::new(),
            shortname: 0,
            version: NativeVec::new(),
            fallback: false,
            files: NativeVec::from_vec(files.collect()),
            found_files: 0,
            valid_files: 0,
        }
    }

    /// `NUM_FILES - found`, of which no kind has more than 31.
    fn files_but(&self, found: u32) -> i32 {
        i32::try_from(self.files.len()).unwrap_or(i32::MAX) - found.cast_signed()
    }

    /// `GetNumMissing`: get the number of missing files.
    pub(crate) fn get_num_missing(&self) -> i32 {
        self.files_but(self.found_files)
    }

    /// `GetNumInvalid`: get the number of invalid files. A missing file is invalid too!
    #[must_use]
    pub fn get_num_invalid(&self) -> i32 {
        self.files_but(self.valid_files)
    }

    /// `Name`: the name of the base set.
    #[must_use]
    pub fn name(&self) -> &[u8] {
        &self.name
    }

    /// `Url`: URL for information about the base set.
    #[must_use]
    pub fn url(&self) -> &[u8] {
        &self.url
    }

    /// `GetTextfile`: search a textfile file next to this base media. `r#type` is the type of the
    /// textfile to search for. Returns the filename for the textfile.
    #[must_use]
    pub fn get_textfile(&self, r#type: TextfileType) -> Option<Vec<u8>> {
        let mut files = self.files.iter();
        files.find_map(|file| get_textfile(r#type, Subdirectory::BASESET_DIR, &file.filename))
    }

    /// `description.find(isocode)`.
    fn find_description(&self, isocode: &[u8]) -> Option<&[u8]> {
        let mut entries = self.description.iter();
        let entry = entries.find(|entry| *entry.isocode == *isocode)?;
        Some(entry.text.as_slice())
    }

    /// `description[isocode] = text`.
    pub(crate) fn set_description(&mut self, isocode: &[u8], text: &[u8]) {
        let text = NativeVec::from_vec(text.to_vec());
        let mut entries = self.description.iter_mut();
        if let Some(entry) = entries.find(|entry| *entry.isocode == *isocode) {
            entry.text = text;
            return;
        }
        self.description.push(TranslatedString {
            isocode: NativeVec::from_vec(isocode.to_vec()),
            text,
        });
    }

    /// `GetDescription`: get the description for the given ISO code. It falls back to the first
    /// two characters of the ISO code in case no match could be made with the full ISO code. If
    /// even then the matching fails the default is returned.
    ///
    /// # Panics
    /// The set lacks the default empty-ISO-code description that loading requires.
    #[must_use]
    pub fn get_description(&self, isocode: &[u8]) -> &[u8] {
        if !isocode.is_empty() {
            // First the full ISO code
            if let Some(description) = self.find_description(isocode) {
                return description;
            }

            // Then the first two characters
            let language = &isocode[..isocode.len().min(2)];
            if let Some(description) = self.find_description(language) {
                return description;
            }
        }
        // Then fall back
        self.find_description(b"")
            .expect("a set of a list has the description it is refused without")
    }
}

/// What sets one kind of base set apart: the original's `BaseSetTraits`, the members its
/// `BaseMedia` specializes and those its set hides `BaseSet`'s with.
pub(crate) trait Set: Sized + 'static {
    /// The internal names of the files in this set (`GetFilenames`), one for each of `NUM_FILES`.
    const FILENAMES: &'static [&'static str];
    /// Whether to search in the tars or not.
    const SEARCH_IN_TARS: bool;
    /// `BaseSet` type name.
    const SET_TYPE: &'static str;
    /// `GetExtension`: the extension that is used to identify this set.
    const EXTENSION: &'static [u8];

    /// A set about which nothing is known yet.
    fn new() -> Self;

    /// What every kind has, with which the record starts.
    fn base(&self) -> &BaseSet;

    /// `FillSetDetails`: read the set information from a loaded ini. `path` is the path to this
    /// ini file (for filenames) and `full_filename` the full filename of the loaded file (for
    /// error reporting purposes). Returns whether loading was successful.
    fn fill_set_details(&mut self, ini: &IniLoadFile, path: &[u8], full_filename: &[u8]) -> bool;

    /// `CopyCompatibleConfig`: take over the configuration of `src`, which `set` replaces. Both
    /// are live sets that no borrow reaches.
    fn copy_compatible_config(_set: *mut Self, _src: *const Self) {}

    /// Whether `DetermineBestSet` prefers `current` over `best`, the best of the sets before it.
    fn is_better(best: &Self, current: &Self) -> bool {
        let (best, current) = (best.base(), current.base());
        (best.fallback && !current.fallback)
            || best.valid_files < current.valid_files
            || (best.valid_files == current.valid_files
                && (best.shortname == current.shortname
                    && best.version.as_slice() < current.version.as_slice()))
    }

    /// The lists of this kind.
    fn media() -> &'static crate::base_media_func::BaseMedia<Self>;
}
