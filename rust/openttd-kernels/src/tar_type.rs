/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Structs used for TAR file handling (`tar_type.h`), and the lists of the tar files found
//! and of the files in them, one of each per subdirectory.
//!
//! The lists change only while a tar scan or `TarScanner::AddFile` runs. A borrow of a list
//! ends before any callback, which can open files and so read the lists.

use crate::fileio_type::Subdirectory;
use crate::game_state::GameState;
use std::collections::BTreeMap;

/// `TarFileListEntry`: where a file in a tar is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct TarFileListEntry {
    /// The tar.
    pub(crate) tar_filename: Vec<u8>,
    /// The size of the file.
    pub(crate) size: usize,
    /// The position of the file in the tar.
    pub(crate) position: usize,
}

/// `TarList`: map of tar file to tar directory. A map of bytes iterates in the order of the
/// original's map of strings.
pub(crate) type TarList = BTreeMap<Vec<u8>, Vec<u8>>;
/// `TarFileList`: map of a file, named `<tar's file name>/<file in the tar>`, to its place.
pub(crate) type TarFileList = BTreeMap<Vec<u8>, TarFileListEntry>;

/// One list per subdirectory.
const SUBDIRS: usize = Subdirectory::NUM_SUBDIRS.index();

/// `_tar_list`.
static TAR_LIST: GameState<[TarList; SUBDIRS]> =
    GameState::new([const { TarList::new() }; SUBDIRS]);
/// `_tar_filelist`.
static TAR_FILELIST: GameState<[TarFileList; SUBDIRS]> =
    GameState::new([const { TarFileList::new() }; SUBDIRS]);

/// Read `_tar_list[subdir]`; `read` calls nothing that scans.
#[expect(unsafe_code, reason = "a borrow of the static that ends with `read`")]
pub(crate) fn with_tar_list<R>(subdir: Subdirectory, read: impl FnOnce(&TarList) -> R) -> R {
    // SAFETY: The module's contract: no list changes while `read` runs.
    read(unsafe { &(&*TAR_LIST.get())[subdir.index()] })
}

/// Read `_tar_filelist[subdir]`; `read` calls nothing that scans.
#[expect(unsafe_code, reason = "a borrow of the static that ends with `read`")]
pub(crate) fn with_tar_filelist<R>(
    subdir: Subdirectory,
    read: impl FnOnce(&TarFileList) -> R,
) -> R {
    // SAFETY: As `with_tar_list`.
    read(unsafe { &(&*TAR_FILELIST.get())[subdir.index()] })
}

/// Change both lists of `subdir`; `edit` reaches neither static by another way.
#[expect(
    unsafe_code,
    reason = "the only borrow of the statics while `edit` runs"
)]
pub(crate) fn edit_tar_lists<R>(
    subdir: Subdirectory,
    edit: impl FnOnce(&mut TarList, &mut TarFileList) -> R,
) -> R {
    // SAFETY: The module's contract: accesses are serialized, and no other borrow is live.
    unsafe {
        edit(
            &mut (&mut *TAR_LIST.get())[subdir.index()],
            &mut (&mut *TAR_FILELIST.get())[subdir.index()],
        )
    }
}
