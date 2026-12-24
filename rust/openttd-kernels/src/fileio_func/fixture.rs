/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Search paths and tars for the tests of file access.

use super::{DO_SCAN_WORKING_DIRECTORY, PERSONAL_DIR, SEARCHPATHS, VALID_SEARCHPATHS};
use crate::fileio_type::{Searchpath, Subdirectory};
use crate::industrytype::NativeVec;
use crate::stdio::fs2ottd;
use crate::tar_type::edit_tar_lists;
use crate::test_kit::{FixtureGuard, FixtureLock, TestDir};

/// The statics of file access, which one test at a time changes.
static LOCK: FixtureLock = FixtureLock::new();

/// The search paths of one test; dropping it empties every static again.
pub(crate) struct TestSearchPaths(
    #[expect(dead_code, reason = "held until the drop")] FixtureGuard,
);

impl TestSearchPaths {
    /// Search the directories, in the order given, as the first paths of the enumeration.
    pub(crate) fn new(directories: &[&TestDir]) -> Self {
        let guard = LOCK.lock();
        reset();
        let mut valid = Vec::new();
        for (sp, directory) in Searchpath::all().zip(directories) {
            let mut path = fs2ottd(directory.path().as_os_str());
            super::append_path_separator(&mut path);
            super::set_searchpath(sp, path);
            valid.push(sp);
        }
        set_valid(valid);
        Self(guard)
    }
}

impl Drop for TestSearchPaths {
    fn drop(&mut self) {
        reset();
    }
}

#[expect(unsafe_code, reason = "a store to the static under the fixture's lock")]
fn set_valid(valid: Vec<Searchpath>) {
    // SAFETY: The fixture's lock serializes the tests that use the statics.
    unsafe { *VALID_SEARCHPATHS.get() = NativeVec::from_vec(valid) };
}

#[expect(unsafe_code, reason = "stores to the statics under the fixture's lock")]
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
