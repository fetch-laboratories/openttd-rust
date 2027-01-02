/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Search paths and tars for the tests of file access.

use super::{DO_SCAN_WORKING_DIRECTORY, PERSONAL_DIR, SEARCHPATHS, VALID_SEARCHPATHS};
use crate::fileio_type::{Searchpath, Subdirectory};
use crate::industrytype::NativeVec;
use crate::stdio::fs2ottd;
use crate::tar_type::edit_tar_lists;
use crate::test_kit::TestDir;

/// The search paths of one test; dropping it empties every static again.
pub(crate) struct TestSearchPaths;

impl TestSearchPaths {
    /// Search the directories, in the order given, as the first paths of the enumeration.
    pub(crate) fn new(directories: &[&TestDir]) -> Self {
        reset();
        let mut valid = Vec::new();
        for (sp, directory) in Searchpath::all().zip(directories) {
            let mut path = fs2ottd(directory.path().as_os_str());
            super::append_path_separator(&mut path);
            super::set_searchpath(sp, path);
            valid.push(sp);
        }
        set_valid(valid);
        Self
    }
}

impl Drop for TestSearchPaths {
    fn drop(&mut self) {
        reset();
    }
}

/// Make the directory `_personal_dir`.
#[expect(unsafe_code, reason = "a store to the static of one test's process")]
pub(crate) fn set_personal_dir(directory: &std::path::Path) {
    let mut path = fs2ottd(directory.as_os_str());
    super::append_path_separator(&mut path);
    // SAFETY: As `set_valid`.
    unsafe { *PERSONAL_DIR.get() = NativeVec::from_vec(path) };
}

/// Make the directory `_searchpaths[SP_AUTODOWNLOAD_DIR]`.
pub(crate) fn set_autodownload_dir(directory: &std::path::Path) {
    let mut path = fs2ottd(directory.as_os_str());
    super::append_path_separator(&mut path);
    super::set_searchpath(Searchpath::SP_AUTODOWNLOAD_DIR, path);
}

#[expect(unsafe_code, reason = "a store to the static of one test's process")]
fn set_valid(valid: Vec<Searchpath>) {
    // SAFETY: Each test has a process of its own, and one thread of it uses the statics.
    unsafe { *VALID_SEARCHPATHS.get() = NativeVec::from_vec(valid) };
}

#[expect(unsafe_code, reason = "stores to the statics of one test's process")]
fn reset() {
    set_valid(Vec::new());
    // SAFETY: As `set_valid`.
    unsafe {
        (&mut *SEARCHPATHS.get()).fill(Vec::new());
        *PERSONAL_DIR.get() = NativeVec::new();
        *DO_SCAN_WORKING_DIRECTORY.get() = true;
    }
    for subdir in [
        Subdirectory::SCENARIO_DIR,
        Subdirectory::HEIGHTMAP_DIR,
        Subdirectory::OLD_GM_DIR,
        Subdirectory::OLD_DATA_DIR,
        Subdirectory::BASESET_DIR,
        Subdirectory::NEWGRF_DIR,
        Subdirectory::AI_DIR,
        Subdirectory::GAME_DIR,
    ] {
        edit_tar_lists(subdir, |list, filelist| {
            list.clear();
            filelist.clear();
        });
    }
}

/// One entry of a tar: a header of `type` for `name`, and `contents` with its padding.
pub(crate) fn tar_entry(name: &str, r#type: u8, contents: &[u8]) -> Vec<u8> {
    let mut entry = vec![0; 512];
    entry[..name.len()].copy_from_slice(name.as_bytes());
    entry[124..135].copy_from_slice(format!("{:011o}", contents.len()).as_bytes());
    entry[156] = r#type;
    entry[257..262].copy_from_slice(b"ustar");
    entry.extend_from_slice(contents);
    entry.resize(entry.len().next_multiple_of(512), 0);
    entry
}
