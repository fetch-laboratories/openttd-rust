/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Generic function implementations for base data (graphics, sounds) (`base_media_func.h`).
//! [`crate::base_media_base`] states the contract.
//!
//! A borrow of a list ends before the list changes and before a graphics set's extra config is
//! asked for, which loads a `NewGRF`.

use crate::base_media_base::{BaseSet, BaseSetKind, ChecksumResult, MD5File, Set};
use crate::base_media_graphics::GraphicsSet;
use crate::base_media_music::MusicSet;
use crate::base_media_sounds::SoundsSet;
use crate::byte_strings::hex_as_array;
use crate::debug::{Bytes, debug, format};
use crate::fileio_func::scan::{FileScanner, Scan};
use crate::fileio_func::{PATHSEPCHAR, fio_fopen_file};
use crate::fileio_type::Subdirectory;
use crate::fmt::compute_width;
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::ini_type::{IniGroup, IniItem, IniLoadFile};
use crate::md5::{MD5_HASH_BYTES, MD5Hash, md5_of_file};
use crate::owned_record::Owned;
use crate::services::ByteSpan;
use crate::tcp_content_type::ContentInfo;
use crate::textfile_type::TextfileType;
use openttd_core::string_consumer::StringConsumer;
use std::ops::ControlFlow;

/// `BaseSet::LogError`: log error from reading basesets. `full_filename` is the full filename of
/// the loaded file, `detail` the detail log message and `level` the debug level.
fn log_error<T: Set>(full_filename: &[u8], detail: &[u8], level: i32) {
    debug!(
        misc,
        level,
        "Loading base {}set details failed: {}",
        T::SET_TYPE,
        Bytes(full_filename)
    );
    debug!(misc, level, "  {}", Bytes(detail));
}

/// `BaseSet::GetMandatoryItem`: the value of a single piece of metadata, or `None` if it doesn't
/// exist or is empty. Log error, if the data is missing.
pub(crate) fn get_mandatory_item<'a, T: Set>(
    full_filename: &[u8],
    group: &'a IniGroup,
    name: &str,
) -> Option<&'a [u8]> {
    let item = group.item(name.as_bytes()).and_then(IniItem::value);
    if let Some(value) = item
        && !value.is_empty()
    {
        return Some(value);
    }
    let detail = format(format_args!("{}.{name} field missing.", Bytes(&group.name)));
    log_error::<T>(full_filename, &detail, 0);
    None
}

/// The parts of `metadata.version`, or `None` when it is not numbers with `.` between them.
fn parse_version(value: &[u8]) -> Option<Vec<u32>> {
    let mut version = Vec::new();
    let mut consumer = StringConsumer::new(value);
    loop {
        version.push(consumer.try_read_integer_base::<u32>(10)?);
        if !consumer.any_bytes_left() {
            return Some(version);
        }
        if !consumer.read_char_if(b'.') {
            return None;
        }
    }
}

/// `std::string{text}`.
fn owned(text: &[u8]) -> NativeVec<u8> {
    NativeVec::from_vec(text.to_vec())
}

/// `BaseSet::FillSetDetails` for the group `metadata`; `None` where loading was not successful.
fn fill_metadata<T: Set>(
    set: &mut BaseSet,
    metadata: &IniGroup,
    full_filename: &[u8],
) -> Option<()> {
    let mandatory = |name| get_mandatory_item::<T>(full_filename, metadata, name);

    set.name = owned(mandatory("name")?);

    set.set_description(b"", mandatory("description")?);

    if let Some(url) = metadata.item(b"url") {
        set.url = owned(url.value().unwrap_or_default());
    }

    // Add the translations of the descriptions too.
    for titem in metadata.items.iter().map(Owned::get) {
        let Some(isocode) = titem.name.strip_prefix(b"description.") else {
            continue;
        };

        set.set_description(isocode, titem.value().unwrap_or_default());
    }

    for (i, &c) in (0..4).zip(mandatory("shortname")?) {
        set.shortname |= u32::from(c) << (i * 8);
    }

    let version = mandatory("version")?;
    let Some(parts) = parse_version(version) else {
        let detail = format(format_args!(
            "metadata.version field is invalid: {}",
            Bytes(version)
        ));
        log_error::<T>(full_filename, &detail, 0);
        return None;
    };
    set.version = NativeVec::from_vec(parts);

    let fallback = metadata.item(b"fallback").and_then(IniItem::value);
    set.fallback = fallback.is_some_and(|value| value != b"0" && value != b"false");
    Some(())
}

/// A set whose loading was not successful, which is logged.
struct Refused;

/// The groups of an ini file that describe the files of its set.
struct FileGroups<'a> {
    files: Option<&'a IniGroup>,
    md5s: Option<&'a IniGroup>,
    origin: Option<&'a IniGroup>,
}

impl FileGroups<'_> {
    /// `BaseSet::FillSetDetails` for the file `entry` of a set, up to its check: find the
    /// file, MD5 checksum and warning message. Returns its name in the ini file, or `None` where
    /// the set says that it has no such file.
    fn fill_file<T: Set>(
        &self,
        file: &mut MD5File,
        entry: &str,
        path: &[u8],
        full_filename: &[u8],
        allow_empty_filename: bool,
    ) -> Result<Option<&[u8]>, Refused> {
        let error = |detail: std::fmt::Arguments<'_>, level| {
            log_error::<T>(full_filename, &format(detail), level);
        };

        // Find the filename first.
        let item = self.files.and_then(|files| files.item(entry.as_bytes()));
        let filename = match item.map(IniItem::value) {
            Some(Some(filename)) => filename,
            Some(None) if allow_empty_filename => return Ok(None),
            _ => {
                error(format_args!("files.{entry} field missing"), 0);
                return Err(Refused);
            }
        };

        file.filename = NativeVec::from_vec([path, filename].concat());

        // Then find the MD5 checksum
        let checksum = self.md5s.and_then(|md5s| md5s.item(filename));
        let Some(checksum) = checksum.and_then(IniItem::value) else {
            error(format_args!("md5s.{} field missing", Bytes(filename)), 0);
            return Err(Refused);
        };
        if !hex_as_array(checksum, &mut file.hash) {
            let (name, value) = (Bytes(filename), Bytes(checksum));
            error(format_args!("md5s.{name} is malformed: {value}"), 0);
            return Err(Refused);
        }

        // Then find the warning message when the file's missing
        let origin = |name: &[u8]| self.origin.and_then(|origin| origin.item(name));
        let warning = origin(filename).or_else(|| origin(b"default"));
        if let Some(warning) = warning.and_then(IniItem::value) {
            file.missing_warning = owned(warning);
        } else {
            error(format_args!("origin.{} field missing", Bytes(filename)), 1);
            file.missing_warning = NativeVec::new();
        }
        Ok(Some(filename))
    }
}

/// `BaseSet::FillSetDetails`: read the set information from a loaded ini. `path` is the path to
/// this ini file (for filenames), `full_filename` the full filename of the loaded file (for error
/// reporting purposes), `allow_empty_filename` whether empty filenames are valid, and `check` the
/// kind's `CheckMD5`. Returns whether loading was successful.
pub(crate) fn fill_set_details<T: Set>(
    set: &mut BaseSet,
    ini: &IniLoadFile,
    path: &[u8],
    full_filename: &[u8],
    allow_empty_filename: bool,
    check: fn(&MD5File, Subdirectory) -> ChecksumResult,
) -> bool {
    let Some(metadata) = ini.group(b"metadata") else {
        let detail = b"Is the file readable for the user running OpenTTD?";
        log_error::<T>(full_filename, detail, 0);
        return false;
    };
    if fill_metadata::<T>(set, metadata, full_filename).is_none() {
        return false;
    }

    // For each of the file types we want to find the file, MD5 checksums and warning messages.
    let groups = FileGroups {
        files: ini.group(b"files"),
        md5s: ini.group(b"md5s"),
        origin: ini.group(b"origin"),
    };
    let original_set = matches!(
        &set.shortname.to_le_bytes(),
        b"TTDD" // TTD DOS graphics, TTD DOS music
            | b"TTDW" // TTD WIN graphics, TTD WIN music
            | b"TTDO" // TTD sound
            | b"TTOD" // TTO music
    );

    for (file, file_name) in set.files.iter_mut().zip(T::FILENAMES) {
        let filled =
            groups.fill_file::<T>(file, file_name, path, full_filename, allow_empty_filename);
        let Ok(filename) = filled else {
            return false;
        };
        let Some(filename) = filename else {
            // If we list no file, that file must be valid
            set.valid_files += 1;
            set.found_files += 1;
            continue;
        };

        let error = |problem: &str| {
            let detail = format(format_args!("{problem}: {}", Bytes(filename)));
            log_error::<T>(full_filename, &detail, i32::from(original_set));
        };
        file.check_result = check(file, Subdirectory::BASESET_DIR);
        match file.check_result {
            ChecksumResult::CR_MATCH => {
                set.valid_files += 1;
                set.found_files += 1;
            }

            ChecksumResult::CR_MISMATCH => {
                // This is normal for original sample.cat, which either matches with orig_dos or
                // orig_win.
                error("MD5 checksum mismatch for");
                set.found_files += 1;
            }

            // Missing files is normal for the original basesets. Use lower debug level
            ChecksumResult::CR_NO_FILE => error("File is missing"),

            _ => {}
        }
    }

    true
}

/// `MD5File::CheckMD5`: calculate and check the MD5 hash of the supplied filename, looked for in
/// `subdir`, over at most `max_size` bytes from the file start: `CR_MATCH` if the MD5 hash
/// matches, `CR_MISMATCH` if it does not and `CR_NO_FILE` if the file misses.
pub(crate) fn check_md5(file: &MD5File, subdir: Subdirectory, max_size: usize) -> ChecksumResult {
    let mut size = 0;
    let Some(mut f) = fio_fopen_file(&file.filename, b"rb", subdir, Some(&mut size)) else {
        return ChecksumResult::CR_NO_FILE;
    };

    if file.hash == md5_of_file(&mut f, size.min(max_size)) {
        ChecksumResult::CR_MATCH
    } else {
        ChecksumResult::CR_MISMATCH
    }
}

/// `BaseSet::CheckMD5`: [`check_md5`] of the whole file.
pub(crate) fn check_whole_md5(file: &MD5File, subdir: Subdirectory) -> ChecksumResult {
    check_md5(file, subdir, usize::MAX)
}

/// `BaseMedia`: base for all base media (graphics, sounds).
pub(crate) struct BaseMedia<T> {
    /// All available sets
    available_sets: GameState<Vec<Owned<T>>>,
    /// All sets that aren't available, but needed for not downloading base sets when a newer
    /// version than the one on `BaNaNaS` is loaded.
    duplicate_sets: GameState<Vec<Owned<T>>>,
    /// The currently used set, null for none
    used_set: GameState<*const T>,
}

/// `BaseMedia<Tbase_set>` as the scanner of its files.
struct BaseMediaScanner<T: 'static>(&'static BaseMedia<T>);

impl<T: Set> FileScanner for BaseMediaScanner<T> {
    fn add_file(
        &mut self,
        _subdir: Subdirectory,
        filename: &[u8],
        basepath_length: usize,
        _tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        ControlFlow::Continue(self.0.add_file(filename, basepath_length))
    }
}

impl<T> BaseMedia<T> {
    /// No set yet.
    pub(crate) const fn new() -> Self {
        Self {
            available_sets: GameState::new(Vec::new()),
            duplicate_sets: GameState::new(Vec::new()),
            used_set: GameState::new(std::ptr::null()),
        }
    }
}

impl<T: Set> BaseMedia<T> {
    /// `GetAvailableSets`: return the available sets.
    #[expect(unsafe_code, reason = "a borrow of the static's list")]
    fn get_available_sets(&self) -> &[Owned<T>] {
        // SAFETY: The module's contract: the borrow ends before the list changes.
        unsafe { &*self.available_sets.get() }
    }

    /// `GetDuplicateSets`: return the duplicate sets.
    #[expect(unsafe_code, reason = "a borrow of the static's list")]
    fn get_duplicate_sets(&self) -> &[Owned<T>] {
        // SAFETY: As `get_available_sets`.
        unsafe { &*self.duplicate_sets.get() }
    }

    /// Change one of the two lists, which nothing else borrows meanwhile.
    #[expect(unsafe_code, reason = "a change of a static's list")]
    fn edit<R>(sets: *mut Vec<Owned<T>>, edit: impl FnOnce(&mut Vec<Owned<T>>) -> R) -> R {
        // SAFETY: The module's contract; `edit` reaches no list by another way.
        edit(unsafe { &mut *sets })
    }

    /// `GetUsedSet`: return the used set, null for none.
    #[expect(unsafe_code, reason = "one load of the static")]
    pub(crate) fn get_used_set(&self) -> *const T {
        // SAFETY: The module's contract.
        unsafe { *self.used_set.get() }
    }

    /// `GetUsedSet()`, to read what every kind of set has; `None` where there is no used set.
    #[expect(unsafe_code, reason = "a borrow of the used set")]
    pub(crate) fn used_base_set(&self) -> Option<&BaseSet> {
        // SAFETY: The module's contract: no set of a list is freed, and what every kind has does
        // not change.
        unsafe { self.get_used_set().as_ref() }.map(T::base)
    }

    /// `used_set = set`.
    #[expect(unsafe_code, reason = "one store to the static")]
    fn set_used_set(&self, set: *const T) {
        // SAFETY: The module's contract.
        unsafe { *self.used_set.get() = set };
    }

    /// `AddFile`: read the set of the file `filename` and add it to the available sets, unless a
    /// better one of the same name or short name is there. Returns whether it was added.
    fn add_file(&self, filename: &[u8], basepath_length: usize) -> bool {
        debug!(
            misc,
            1,
            "Checking {} for base {} set",
            Bytes(filename),
            T::SET_TYPE
        );

        let mut set = T::new();
        let mut path = filename[basepath_length..].to_vec();
        let ini = IniLoadFile::from_disk(&path, Subdirectory::BASESET_DIR);

        let psep = path.iter().rposition(|&c| c == PATHSEPCHAR);
        path.truncate(psep.map_or(0, |psep| psep + 1));

        if !set.fill_set_details(&ini, &path, filename) {
            return false;
        }

        let set = Owned::new(set);
        let new = set.get().base();
        let version = |set: &BaseSet| {
            let parts: Vec<_> = set.version.iter().map(u32::to_string).collect();
            parts.join(".")
        };
        let position = self.get_available_sets().iter().position(|c| {
            let c = c.get().base();
            *c.name == *new.name || c.shortname == new.shortname
        });
        let Some(position) = position else {
            debug!(
                grf,
                1,
                "Adding {} ({:?}) as base {} set",
                Bytes(&new.name),
                new.version.as_slice(),
                T::SET_TYPE
            );
            Self::edit(self.available_sets.get(), |sets| sets.push(set));
            return true;
        };

        let existing = self.get_available_sets()[position].as_ptr();
        {
            let old = self.get_available_sets()[position].get().base();
            // The more complete set takes precedence over the version number.
            if (old.valid_files == new.valid_files
                && old.version.as_slice() >= new.version.as_slice())
                || old.valid_files > new.valid_files
            {
                debug!(
                    misc,
                    1,
                    "Not adding {} ({}) as base {} set (duplicate, {})",
                    Bytes(&new.name),
                    version(new),
                    T::SET_TYPE,
                    if old.valid_files > new.valid_files {
                        "fewer valid files"
                    } else {
                        "lower version"
                    }
                );

                Self::edit(self.duplicate_sets.get(), |sets| sets.push(set));
                return false;
            }
        }

        // If the duplicate set is currently used (due to rescanning this can happen)
        // update the currently used set to the new one. This will 'lie' about the
        // version number until a new game is started which isn't a big problem
        if std::ptr::eq(self.get_used_set(), existing) {
            self.set_used_set(set.as_ptr());
        }

        // Keep baseset configuration, if compatible
        T::copy_compatible_config(set.as_ptr(), existing);

        let old = self.get_available_sets()[position].get().base();
        debug!(
            misc,
            1,
            "Removing {} ({}) as base {} set (duplicate, {})",
            Bytes(&old.name),
            version(old),
            T::SET_TYPE,
            if old.valid_files < new.valid_files {
                "fewer valid files"
            } else {
                "lower version"
            }
        );

        debug!(
            misc,
            1,
            "Adding {} ({}) as base {} set",
            Bytes(&new.name),
            version(new),
            T::SET_TYPE
        );
        // Existing set is worse, move it to duplicates and replace with the current set.
        let old = Self::edit(self.available_sets.get(), |sets| {
            std::mem::replace(&mut sets[position], set)
        });
        Self::edit(self.duplicate_sets.get(), |sets| sets.push(old));

        true
    }

    /// `FindSets`: do the scan for files. An entry whose status cannot be read ends the program,
    /// as the original's exception does, which none of its callers catches.
    pub(crate) fn find_sets(&'static self) -> u32 {
        // Searching in tars is only done in the old "data" directories basesets.
        let old_dir = if T::SEARCH_IN_TARS {
            Subdirectory::OLD_DATA_DIR
        } else {
            Subdirectory::OLD_GM_DIR
        };
        let mut scanner = BaseMediaScanner(self);
        let mut fs = Scan {
            scanner: &mut scanner,
            extension: T::EXTENSION,
        };
        let mut num = 0;
        for subdir in [old_dir, Subdirectory::BASESET_DIR] {
            match fs.scan(subdir, T::SEARCH_IN_TARS, true) {
                Ok(found) => num += found,
                Err(end) => end.terminate(),
            }
        }
        num
    }

    /// `DetermineBestSet`: determine the graphics pack that has to be used. The one with the most
    /// correct files wins. Returns true if a best set has been found.
    fn determine_best_set(&self) -> bool {
        if !self.get_used_set().is_null() {
            return true;
        }

        let mut best: Option<&Owned<T>> = None;
        for c in self.get_available_sets() {
            // Skip unusable sets
            if c.get().base().get_num_missing() != 0 {
                continue;
            }

            if best.is_none_or(|best| T::is_better(best.get(), c.get())) {
                best = Some(c);
            }
        }

        self.set_used_set(best.map_or(std::ptr::null(), |best| best.as_ptr().cast_const()));
        !self.get_used_set().is_null()
    }

    /// `SetSet`: set the set to be used, null for the best one. Returns true if it could be
    /// loaded.
    pub(crate) fn set_set(&self, set: *const T) -> bool {
        if set.is_null() {
            if !self.determine_best_set() {
                return false;
            }
        } else {
            self.set_used_set(set);
        }
        crate::gfxinit::check_external_files();
        true
    }

    /// Use the first available set that `matches`. Returns true if it could be loaded.
    fn set_first_set(&self, matches: impl Fn(&BaseSet) -> bool) -> bool {
        let mut sets = self.get_available_sets().iter();
        let set = sets.find(|s| matches(s.get().base()));
        let Some(set) = set.map(Owned::as_ptr) else {
            return false;
        };
        self.set_set(set)
    }

    /// `SetSetByName`: set the set with the name to be used, or for an empty name the best one.
    /// Returns true if it could be loaded.
    pub(crate) fn set_set_by_name(&self, name: &[u8]) -> bool {
        if name.is_empty() {
            return self.set_set(std::ptr::null());
        }

        self.set_first_set(|s| *name == *s.name)
    }

    /// `SetSetByShortname`: set the set with the short name to be used, or for 0 the best one.
    /// Returns true if it could be loaded.
    pub(crate) fn set_set_by_shortname(&self, shortname: u32) -> bool {
        if shortname == 0 {
            return self.set_set(std::ptr::null());
        }

        self.set_first_set(|s| shortname == s.shortname)
    }

    /// `GetSetsList`: returns a list with the sets.
    pub(crate) fn get_sets_list(&self) -> Vec<u8> {
        let mut output = format(format_args!("List of {} sets:\n", T::SET_TYPE));
        for s in self.get_available_sets() {
            let s = s.get().base();
            // `{:>18}` pads by fmt's width estimate of the name.
            let padding = 18_usize.saturating_sub(compute_width(&s.name));
            output.resize(output.len() + padding, b' ');
            output.extend_from_slice(&s.name);
            output.extend_from_slice(b": ");
            output.extend_from_slice(s.get_description(b""));
            let invalid = s.get_num_invalid();
            let plural = |count: i32| if count == 1 { "" } else { "s" };
            output.extend(if invalid == 0 {
                b"\n".to_vec()
            } else {
                let missing = s.get_num_missing();
                if missing == 0 {
                    format(format_args!(
                        " ({invalid} corrupt file{})\n",
                        plural(invalid)
                    ))
                } else {
                    format(format_args!(
                        " (unusable: {missing} missing file{})\n",
                        plural(missing)
                    ))
                }
            });
        }
        output.push(b'\n');
        output
    }

    /// `HasSet`: check whether we have an set with the exact characteristics as `ci`, its
    /// shortname and, where `md5sum`, its MD5 checksum.
    fn has_set(&self, ci: &ContentInfo, md5sum: bool) -> bool {
        try_get_base_set_file(ci, md5sum, self.get_available_sets()).is_some()
            || try_get_base_set_file(ci, md5sum, self.get_duplicate_sets()).is_some()
    }

    /// Whether the windows offer the set: every usable one, and the used one.
    fn is_listed(&self, set: &Owned<T>) -> bool {
        std::ptr::eq(set.as_ptr(), self.get_used_set()) || set.get().base().get_num_missing() == 0
    }

    /// `GetNumSets`: count the number of available graphics sets.
    fn get_num_sets(&self) -> i32 {
        let sets = self.get_available_sets().iter();
        let count = sets.filter(|set| self.is_listed(set)).count();
        i32::try_from(count).unwrap_or(i32::MAX)
    }

    /// `GetIndexOfUsedSet`: get the index of the currently active graphics set, -1 for none.
    pub(crate) fn get_index_of_used_set(&self) -> i32 {
        let mut n = 0;
        for s in self.get_available_sets() {
            if std::ptr::eq(s.as_ptr(), self.get_used_set()) {
                return n;
            }
            if s.get().base().get_num_missing() != 0 {
                continue;
            }
            n += 1;
        }
        -1
    }

    /// `GetSet`: get the graphics set at the specified index.
    pub(crate) fn get_set(&self, mut index: i32) -> *const T {
        for s in self.get_available_sets() {
            if !self.is_listed(s) {
                continue;
            }
            if index == 0 {
                return s.as_ptr();
            }
            index -= 1;
        }
        crate::error_func::fatal_error(&format!(
            "Base{}::GetSet(): index {index} out of range",
            T::SET_TYPE
        ))
    }
}

#[cfg(test)]
impl<T: Set> BaseMedia<T> {
    /// Add a set of a test's own making to the available ones.
    pub(crate) fn add_new_set(&self, set: T) -> *mut T {
        let set = Owned::new(set);
        let added = set.as_ptr();
        Self::edit(self.available_sets.get(), |sets| sets.push(set));
        added
    }

    /// Add such a set and use it.
    pub(crate) fn use_new_set(&self, set: T) -> *mut T {
        let added = self.add_new_set(set);
        self.set_used_set(added);
        added
    }

    /// Forget every set.
    fn clear(&self) {
        self.set_used_set(std::ptr::null());
        Self::edit(self.available_sets.get(), Vec::clear);
        Self::edit(self.duplicate_sets.get(), Vec::clear);
    }
}

/// `TryGetBaseSetFile`: check whether there's a base set matching some information. `ci` is the
/// content info to compare it to, `md5sum` whether the MD5 checksum should be tested as well and
/// `sets` the list with sets. Returns the filename of the first file of the base set, or `None`
/// if there is no match.
fn try_get_base_set_file<'a, T: Set>(
    ci: &ContentInfo,
    md5sum: bool,
    sets: &'a [Owned<T>],
) -> Option<&'a [u8]> {
    for s in sets.iter().map(|s| s.get().base()) {
        if s.get_num_missing() != 0 {
            continue;
        }

        if s.shortname != ci.unique_id {
            continue;
        }
        if !md5sum {
            return Some(&s.files[0].filename);
        }

        let mut md5: MD5Hash = [0; MD5_HASH_BYTES];
        for file in &s.files {
            for (byte, other) in md5.iter_mut().zip(file.hash) {
                *byte ^= other;
            }
        }
        if md5 == ci.md5sum {
            return Some(&s.files[0].filename);
        }
    }
    None
}

/// Evaluate an expression on the [`BaseMedia`] of a [`BaseSetKind`].
macro_rules! of_kind {
    ($kind:expr, |$media:ident| $call:expr) => {
        match $kind {
            BaseSetKind::GRAPHICS => {
                let $media = GraphicsSet::media();
                $call
            }
            BaseSetKind::MUSIC => {
                let $media = MusicSet::media();
                $call
            }
            BaseSetKind::SOUNDS => {
                let $media = SoundsSet::media();
                $call
            }
            _ => crate::services_assert::not_reached(),
        }
    };
}

/// `HasSet` of the kind.
pub(crate) fn has_set(kind: BaseSetKind, ci: &ContentInfo, md5sum: bool) -> bool {
    of_kind!(kind, |media| media.has_set(ci, md5sum))
}

/// `BaseMedia::GetNumSets` of the kind.
#[must_use]
pub fn get_num_sets(kind: BaseSetKind) -> i32 {
    of_kind!(kind, |media| media.get_num_sets())
}

/// `BaseMedia::GetIndexOfUsedSet` of the kind.
#[must_use]
pub fn get_index_of_used_set(kind: BaseSetKind) -> i32 {
    of_kind!(kind, |media| media.get_index_of_used_set())
}

/// `BaseMedia::GetUsedSet()` of the kind, to read what every kind of set has.
#[must_use]
pub fn used_base_set(kind: BaseSetKind) -> Option<&'static BaseSet> {
    of_kind!(kind, |media| media.used_base_set())
}

/// `BaseMedia::GetSet(index)` of the kind, to read what every kind of set has.
#[expect(unsafe_code, reason = "a borrow of a set in the static list")]
#[must_use]
pub fn base_set(kind: BaseSetKind, index: i32) -> &'static BaseSet {
    of_kind!(kind, |media| {
        // SAFETY: `get_set` returns a set in the list, which lives for the process and whose
        // `BaseSet` fields never change.
        unsafe { &*media.get_set(index) }.base()
    })
}

/* Exports for the C++ classes of base_media_base.h. */

/// `BaseMedia::FindSets`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_base_media_find_sets(kind: BaseSetKind) -> u32 {
    of_kind!(kind, |media| media.find_sets())
}

/// `BaseMedia::GetIndexOfUsedSet`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_base_media_get_index_of_used_set(kind: BaseSetKind) -> i32 {
    of_kind!(kind, |media| media.get_index_of_used_set())
}

/// `BaseMedia::GetNumSets`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_base_media_get_num_sets(kind: BaseSetKind) -> i32 {
    of_kind!(kind, |media| media.get_num_sets())
}

/// `BaseMedia::GetSet`: the record of the kind's set.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_base_media_get_set(kind: BaseSetKind, index: i32) -> *const BaseSet {
    of_kind!(kind, |media| media.get_set(index).cast())
}

/// `BaseMedia::GetUsedSet`: the record of the kind's set, or null.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_base_media_get_used_set(kind: BaseSetKind) -> *const BaseSet {
    of_kind!(kind, |media| media.get_used_set().cast())
}

/// `BaseMedia::SetSet`; `set` is null or a set of the kind's list.
///
/// # Safety
/// `set` is null or came from one of these exports for the same kind.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's set")]
pub unsafe extern "C" fn openttd_rust_base_media_set_set(
    kind: BaseSetKind,
    set: *const BaseSet,
) -> u8 {
    u8::from(of_kind!(kind, |media| media.set_set(set.cast())))
}

/// `BaseMedia::SetSetByName`.
///
/// # Safety
/// `name` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_base_media_set_set_by_name(
    kind: BaseSetKind,
    name: ByteSpan,
) -> u8 {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    u8::from(of_kind!(kind, |media| media.set_set_by_name(name)))
}

/// `BaseMedia::TryGetBaseSetFile`: check whether there's an available base set matching some
/// information, its checksum included. Returns the filename of the first file of the base set,
/// which lives as long as the process.
pub(crate) fn try_get_file(kind: BaseSetKind, ci: &ContentInfo) -> Option<ByteSpan> {
    of_kind!(kind, |media| {
        try_get_base_set_file(ci, true, media.get_available_sets()).map(ByteSpan::of)
    })
}

/// Whether [`BaseSet::get_textfile`] finds one.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "an export C++ calls by name")]
pub extern "C" fn openttd_rust_base_set_has_textfile(set: &BaseSet, r#type: TextfileType) -> u8 {
    set.get_textfile(r#type).is_some().into()
}

/// `BaseSet::GetDescription`: bytes of the set, which live as long as the process.
///
/// # Safety
/// `isocode` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_base_set_get_description(
    set: &BaseSet,
    isocode: ByteSpan,
) -> ByteSpan {
    // SAFETY: This function's contract.
    ByteSpan::of(set.get_description(unsafe { isocode.bytes() }))
}

#[cfg(test)]
mod tests;
