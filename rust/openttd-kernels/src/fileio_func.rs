/*
 * This file is part of OpenTTD.
 * OpenTTD is free software; you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, version 2.
 * OpenTTD is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.
 * See the GNU General Public License for more details. You should have received a copy of the GNU General Public License along with OpenTTD. If not, see <https://www.gnu.org/licenses/old-licenses/gpl-2.0>.
 */

//! Functions for standard in/out file operations (`fileio_func.h`, `fileio.cpp`).
//!
//! The search paths and `_personal_dir` change only in `DeterminePaths`, which runs at startup
//! before any other thread uses them. File names are bytes in the game's encoding, UTF-8; they
//! become the system's only where a file is opened or asked about.

#[cfg(test)]
pub(crate) mod fixture;
pub(crate) mod paths;
pub(crate) mod scan;
pub(crate) mod tar;

use crate::byte_strings::strtolower;
use crate::debug::{Bytes, debug};
use crate::fileio_type::{Searchpath, Subdirectory};
use crate::game_state::GameState;
use crate::industrytype::NativeVec;
use crate::news_func::Sink;
use crate::services::ByteSpan;
use crate::services_assert::native_assert;
use crate::stdio::{FileHandle, SEEK_END, SEEK_SET, ottd2fs, position_to_size};
use crate::tar_type::{TarFileListEntry, with_tar_filelist};
use std::ffi::c_void;

/// The mode of tar scanning (`TarScanner::Mode`).
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TarScannerMode(u8);
crate::enum_type::impl_underlying!(TarScannerMode, u8; to_underlying);
impl TarScannerMode {
    /// Scan for base sets.
    pub const Baseset: Self = Self(0);
    /// Scan for non-base sets.
    pub const NewGRF: Self = Self(1);
    /// Scan for AIs and its libraries.
    pub const AI: Self = Self(2);
    /// Scan for scenarios and heightmaps.
    pub const Scenario: Self = Self(3);
    /// Scan for game scripts.
    pub const Game: Self = Self(4);
}

/// `TarScanner::Modes`; elements are `TarScanner::Mode` bit positions.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TarScannerModes(u8);
crate::strong_typedef_type::impl_base!(TarScannerModes, u8; base);
crate::base_bitset_type::impl_enum_bitset!(
    TarScannerModes, TarScannerMode, u8;
    from_element, test
);

/// `PATHSEPCHAR`: `\` on Windows, else `/`.
pub(crate) const PATHSEPCHAR: u8 = std::path::MAIN_SEPARATOR as u8;

/// `_subdirs` with `/` where the original has `PATHSEP`.
const SUBDIRS: [&str; Subdirectory::NUM_SUBDIRS.index()] = [
    "",
    "save/",
    "save/autosave/",
    "scenario/",
    "scenario/heightmap/",
    "gm/",
    "data/",
    "baseset/",
    "newgrf/",
    "lang/",
    "ai/",
    "ai/library/",
    "game/",
    "game/library/",
    "screenshot/",
    "social_integration/",
    "docs/",
];

/// `_searchpaths`: the search paths `OpenTTD` could search through.
/// At least one of the slots has to be filled with a path. An empty string tells that there is
/// no such path for the current operating system.
static SEARCHPATHS: GameState<[Vec<u8>; Searchpath::NUM_SEARCHPATHS]> =
    GameState::new([const { Vec::new() }; Searchpath::NUM_SEARCHPATHS]);

/// `_valid_searchpaths`, which C++ reads in place.
#[unsafe(export_name = "_valid_searchpaths")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static VALID_SEARCHPATHS: GameState<NativeVec<Searchpath>> = GameState::new(NativeVec::new());

/// `_personal_dir`: custom directory for personal settings, saves, newgrf, etc. C++ reads it in
/// place, a crash handler included.
#[unsafe(export_name = "_personal_dir")]
#[expect(unsafe_code, reason = "a static C++ reads by its symbol")]
static PERSONAL_DIR: GameState<NativeVec<u8>> = GameState::new(NativeVec::new());

/// `_personal_dir`.
#[expect(unsafe_code, reason = "borrows a static that only the startup changes")]
pub(crate) fn personal_dir() -> &'static [u8] {
    // SAFETY: The module's contract.
    unsafe { &*PERSONAL_DIR.get() }
}

/// `_do_scan_working_directory`: whether the working directory should be scanned.
static DO_SCAN_WORKING_DIRECTORY: GameState<bool> = GameState::new(true);

/// `_do_scan_working_directory`.
#[expect(unsafe_code, reason = "one read of the static")]
pub(crate) fn do_scan_working_directory() -> bool {
    // SAFETY: The module's contract: only startup writes it.
    unsafe { *DO_SCAN_WORKING_DIRECTORY.get() }
}

/// Read `_searchpaths[sp]` in place; `read` stores no search path.
#[expect(unsafe_code, reason = "a borrow of the static's path")]
fn with_searchpath<R>(sp: Searchpath, read: impl FnOnce(&[u8]) -> R) -> R {
    // SAFETY: As `do_scan_working_directory`; the borrow ends with `read`.
    read(unsafe { &(&*SEARCHPATHS.get())[sp.index()] })
}

/// A copy of `_searchpaths[sp]`.
fn searchpath(sp: Searchpath) -> Vec<u8> {
    with_searchpath(sp, <[u8]>::to_vec)
}

/// `_searchpaths[sp] = path`.
#[expect(unsafe_code, reason = "a store to the static's path")]
fn set_searchpath(sp: Searchpath, path: Vec<u8>) {
    // SAFETY: The module's contract: startup alone uses the paths while they change.
    unsafe { (&mut *SEARCHPATHS.get())[sp.index()] = path };
}

/// The search paths of `_valid_searchpaths`, each read when the loop reaches it.
#[expect(unsafe_code, reason = "one copy of the static's element per step")]
pub(crate) fn valid_searchpaths() -> impl Iterator<Item = Searchpath> {
    (0..).map_while(|index| {
        // SAFETY: As `do_scan_working_directory`; the borrow ends with the copy.
        unsafe { (*VALID_SEARCHPATHS.get()).as_slice().get(index).copied() }
    })
}

/// `AppendPathSeparator`: appends, if necessary, the path separator character to the end of the
/// string. It does not add the path separator to zero-sized strings.
fn append_path_separator(buf: &mut Vec<u8>) {
    if buf.last().is_some_and(|&last| last != PATHSEPCHAR) {
        buf.push(PATHSEPCHAR);
    }
}

/// `path` with `/` replaced by the separator of the platform, for the constants that spell
/// their separators as `/` where the original has `PATHSEP`.
fn with_pathsep(path: &str) -> impl Iterator<Item = u8> {
    path.bytes()
        .map(|c| if c == b'/' { PATHSEPCHAR } else { c })
}

/// `std::error_code::message()`: the system's text, without the number Rust adds.
pub(crate) fn error_message(error: &std::io::Error) -> String {
    let mut message = error.to_string();
    if let Some(end) = message.rfind(" (os error ") {
        message.truncate(end);
    }
    message
}

/// `FioCheckFileExists`: whether the file can be opened, looked for in `subdir`.
pub(crate) fn fio_check_file_exists(filename: &[u8], subdir: Subdirectory) -> bool {
    fio_fopen_file(filename, b"rb", subdir, None).is_some()
}

/// `FileExists`: whether the file exists.
pub(crate) fn file_exists(filename: &[u8]) -> bool {
    std::fs::metadata(ottd2fs(filename)).is_ok()
}

/// `FioFindFullPath`: find a path to the filename in one of the search directories, an empty
/// one when there is none.
pub(crate) fn fio_find_full_path(subdir: Subdirectory, filename: &[u8]) -> Vec<u8> {
    native_assert!(subdir < Subdirectory::NUM_SUBDIRS);

    for sp in valid_searchpaths() {
        let mut buf = fio_get_directory(sp, subdir);
        buf.extend_from_slice(filename);
        if file_exists(&buf) {
            return buf;
        }
        // Be, as opening files, aware that sometimes the filename might be in uppercase when it
        // is in lowercase on the disk. Of course Windows doesn't care about casing.
        if cfg!(not(windows))
            && strtolower(&mut buf, with_searchpath(sp, <[u8]>::len) - 1)
            && file_exists(&buf)
        {
            return buf;
        }
    }

    Vec::new()
}

/// `FioGetDirectory`: the directory of `subdir` in the search path.
pub(crate) fn fio_get_directory(sp: Searchpath, subdir: Subdirectory) -> Vec<u8> {
    native_assert!(subdir < Subdirectory::NUM_SUBDIRS);
    native_assert!(sp.index() < Searchpath::NUM_SEARCHPATHS);

    let mut directory = searchpath(sp);
    directory.extend(with_pathsep(SUBDIRS[subdir.index()]));
    directory
}

/// `FioFindDirectory`: the first valid directory of `subdir`.
#[expect(unsafe_code, reason = "a copy of the static's path")]
pub(crate) fn fio_find_directory(subdir: Subdirectory) -> Vec<u8> {
    // Find and return the first valid directory
    for sp in valid_searchpaths() {
        let ret = fio_get_directory(sp, subdir);
        if file_exists(&ret) {
            return ret;
        }
    }

    // Could not find the directory, fall back to a base path
    // SAFETY: The module's contract: only startup writes it; the borrow ends with the copy.
    unsafe { (*PERSONAL_DIR.get()).as_slice().to_vec() }
}

/// `FiosGetScreenshotDir`: the directory for screenshots, found once.
pub(crate) fn fios_get_screenshot_dir() -> &'static [u8] {
    static FIOS_SCREENSHOT_PATH: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();

    FIOS_SCREENSHOT_PATH.get_or_init(|| fio_find_directory(Subdirectory::SCREENSHOT_DIR))
}

/// `FioFOpenFileSp`: open the file in `subdir` of one search path.
fn fio_fopen_file_sp(
    filename: &[u8],
    mode: &[u8],
    sp: Searchpath,
    subdir: Subdirectory,
    filesize: Option<&mut usize>,
) -> Option<FileHandle> {
    let mut buf = if subdir == Subdirectory::NO_DIRECTORY {
        filename.to_vec()
    } else {
        let mut buf = fio_get_directory(sp, subdir);
        buf.extend_from_slice(filename);
        buf
    };

    let mut f = FileHandle::open(&buf, mode);
    if cfg!(not(windows)) && f.is_none() {
        let offset = if subdir == Subdirectory::NO_DIRECTORY {
            0
        } else {
            with_searchpath(sp, <[u8]>::len) - 1
        };
        if strtolower(&mut buf, offset) {
            f = FileHandle::open(&buf, mode);
        }
    }
    if let (Some(f), Some(filesize)) = (&mut f, filesize) {
        // Find the size of the file
        f.seek(0, SEEK_END);
        *filesize = position_to_size(f.tell());
        f.seek(0, SEEK_SET);
    }
    f
}

/// `FioFOpenFileTar`: opens a file from inside a tar archive. The file is read from within the
/// tar file, and may not return EOF after reading the whole file. `filesize` takes the size of
/// the opened file.
fn fio_fopen_file_tar(
    entry: &TarFileListEntry,
    filesize: Option<&mut usize>,
) -> Option<FileHandle> {
    let mut f = FileHandle::open(&entry.tar_filename, b"rb")?;

    if f.seek(entry.position, SEEK_SET) < 0 {
        return None;
    }

    if let Some(filesize) = filesize {
        *filesize = entry.size;
    }
    Some(f)
}

/// The name a file of a tar has in `_tar_filelist`; `None` when `..` leads out of the tar.
fn resolve_tar_name(filename: &[u8]) -> Option<Vec<u8>> {
    // Filenames in tars are always forced to be lowercase
    let mut resolved_name = filename.to_vec();
    strtolower(&mut resolved_name, 0);

    // Resolve ".."
    let mut tokens: Vec<&[u8]> = Vec::new();
    let mut rest = resolved_name.split(|&c| c == PATHSEPCHAR).peekable();
    while let Some(token) = rest.next() {
        // Nothing follows the last separator for `std::getline`.
        if token.is_empty() && rest.peek().is_none() {
            break;
        }
        match token {
            b".." => {
                if tokens.len() < 2 {
                    return None;
                }
                tokens.pop();
            }
            // Do nothing. "." means current folder, but you can create tar files with "." in the
            // path. This confuses our file resolver. So, act like this folder doesn't exist.
            b"." => {}
            _ => tokens.push(token),
        }
    }

    Some(tokens.join(&PATHSEPCHAR))
}

/// `FioFOpenFile`: opens a `OpenTTD` file somewhere in a personal or global directory.
/// `filename` is the name of the file to open, `subdir` the subdirectory to open it in, and
/// `filesize`, where given, takes its size.
pub(crate) fn fio_fopen_file(
    filename: &[u8],
    mode: &[u8],
    subdir: Subdirectory,
    mut filesize: Option<&mut usize>,
) -> Option<FileHandle> {
    let mut f = None;
    native_assert!(subdir < Subdirectory::NUM_SUBDIRS || subdir == Subdirectory::NO_DIRECTORY);

    for sp in valid_searchpaths() {
        f = fio_fopen_file_sp(filename, mode, sp, subdir, filesize.as_deref_mut());
        if f.is_some() || subdir == Subdirectory::NO_DIRECTORY {
            break;
        }
    }

    // We can only use .tar in case of data-dir, and read-mode
    if f.is_none() && mode.first() == Some(&b'r') && subdir != Subdirectory::NO_DIRECTORY {
        let resolved_name = resolve_tar_name(filename)?;
        let entry = with_tar_filelist(subdir, |list| list.get(&resolved_name).cloned());
        if let Some(entry) = entry {
            f = fio_fopen_file_tar(&entry, filesize.as_deref_mut());
        }
    }

    // Sometimes a full path is given. To support the 'subdirectory' must be 'removed'.
    if f.is_none() && subdir != Subdirectory::NO_DIRECTORY {
        if subdir == Subdirectory::BASESET_DIR {
            let old_gm_dir = Subdirectory::OLD_GM_DIR;
            f = fio_fopen_file(filename, mode, old_gm_dir, filesize.as_deref_mut());
        }
        if f.is_none() {
            let next = match subdir {
                Subdirectory::BASESET_DIR | Subdirectory::NEWGRF_DIR => Subdirectory::OLD_DATA_DIR,
                _ => Subdirectory::NO_DIRECTORY,
            };
            f = fio_fopen_file(filename, mode, next, filesize);
        }
    }

    f
}

/// `FioCreateDirectory`: create a directory with the given name. If the parent directory does
/// not exist, it will try to create that as well.
fn fio_create_directory(name: &[u8]) {
    // Ignore directory creation errors; they'll surface later on.
    let _ = std::fs::create_dir_all(ottd2fs(name));
}

/// `FioRemove`: remove a file, or as `std::filesystem::remove` an empty directory. Returns
/// whether the file was removed.
pub(crate) fn fio_remove(filename: &[u8]) -> bool {
    let path = ottd2fs(filename);
    let removed = std::fs::symlink_metadata(&path).and_then(|metadata| {
        if metadata.is_dir() {
            std::fs::remove_dir(&path)
        } else {
            std::fs::remove_file(&path)
        }
    });
    match removed {
        Ok(()) => true,
        Err(error)
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
            ) =>
        {
            debug!(
                misc,
                0,
                "Removing {} failed: file does not exist",
                Bytes(filename)
            );
            false
        }
        Err(error) => {
            debug!(
                misc,
                0,
                "Removing {} failed: {}",
                Bytes(filename),
                error_message(&error)
            );
            false
        }
    }
}

/// `SanitizeFilename`: sanitizes a filename, i.e. removes all illegal characters from it.
pub(crate) fn sanitize_filename(filename: &mut [u8]) {
    for c in filename {
        // The following characters are not allowed in filenames on at least one of the
        // supported operating systems:
        if matches!(
            c,
            b':' | b'\\' | b'*' | b'?' | b'/' | b'<' | b'>' | b'|' | b'"'
        ) {
            *c = b'_';
        }
    }
}

/// `ReadFileToMem`: load a file of at most `maxsize` bytes into the memory `allocate` gives for
/// its length. Returns the length, or `None` when loading failed, as it does for an empty file.
///
/// # Safety
/// `allocate` returns as many writable bytes as it is asked for.
#[expect(unsafe_code, reason = "a read into the caller's raw memory")]
unsafe fn read_file_to_mem(
    filename: &[u8],
    maxsize: usize,
    allocate: impl FnOnce(usize) -> *mut u8,
) -> Option<usize> {
    let mut input = FileHandle::open(filename, b"rb")?;

    input.seek(0, SEEK_END);
    let len = position_to_size(input.tell());
    input.seek(0, SEEK_SET);
    if len > maxsize {
        return None;
    }

    let mem = allocate(len);
    // SAFETY: This function's contract, and the handle's file is open. The original reads one
    // block of `len` bytes, of which there is none when `len` is 0.
    let read = unsafe { crate::stdio::read_file(input.as_ptr(), mem, len) };
    (len != 0 && read == len).then_some(len)
}

/// `ReadFileToMem` into a vector, without the terminating zero of the original's memory.
#[expect(unsafe_code, reason = "a read into the vector's storage")]
pub(crate) fn read_file_to_vec(filename: &[u8], maxsize: usize) -> Option<Vec<u8>> {
    let mut data = Vec::new();
    let allocate = |len| {
        data.resize(len, 0);
        data.as_mut_ptr()
    };
    // SAFETY: The vector holds as many bytes as the read asks for.
    unsafe { read_file_to_mem(filename, maxsize, allocate) }?;
    Some(data)
}

/* Exports for the C++ facades of fileio_func.h and fileio_type.h. */

/// Give the bytes of a path to the C++ string `target` through `sink`.
fn sink_path(path: &[u8], sink: Sink, target: *mut c_void) {
    sink(target, path.as_ptr(), path.len());
}

/// `FileHandle::Open`: the `FILE *`, which the caller closes, or null.
///
/// # Safety
/// `filename` and `mode` view live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_file_open(filename: ByteSpan, mode: ByteSpan) -> *mut c_void {
    // SAFETY: This function's contract.
    let (filename, mode) = unsafe { (filename.bytes(), mode.bytes()) };
    FileHandle::open(filename, mode).map_or(std::ptr::null_mut(), FileHandle::release)
}

/// `FioFOpenFile`: the `FILE *`, which the caller closes, or null.
///
/// # Safety
/// `filename` and `mode` view live bytes, and `filesize` is null or writable.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes and size")]
pub unsafe extern "C" fn openttd_rust_fio_fopen_file(
    filename: ByteSpan,
    mode: ByteSpan,
    subdir: Subdirectory,
    filesize: *mut usize,
) -> *mut c_void {
    // SAFETY: This function's contract.
    let (filename, mode) = unsafe { (filename.bytes(), mode.bytes()) };
    let mut size = 0;
    let wanted = (!filesize.is_null()).then_some(&mut size);
    let Some(f) = fio_fopen_file(filename, mode, subdir, wanted) else {
        return std::ptr::null_mut();
    };
    if !filesize.is_null() {
        // SAFETY: As above; the caller's variable may be uninitialized, so it is only written.
        unsafe { filesize.write(size) };
    }
    f.release()
}

/// `FioCheckFileExists`.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fio_check_file_exists(
    filename: ByteSpan,
    subdir: Subdirectory,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(fio_check_file_exists(unsafe { filename.bytes() }, subdir))
}

/// `FileExists`.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_file_exists(filename: ByteSpan) -> u8 {
    // SAFETY: This function's contract.
    u8::from(file_exists(unsafe { filename.bytes() }))
}

/// `FioFindFullPath`.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fio_find_full_path(
    subdir: Subdirectory,
    filename: ByteSpan,
    sink: Sink,
    target: *mut c_void,
) {
    // SAFETY: This function's contract.
    let path = fio_find_full_path(subdir, unsafe { filename.bytes() });
    sink_path(&path, sink, target);
}

/// `FioGetDirectory`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_fio_get_directory(
    sp: Searchpath,
    subdir: Subdirectory,
    sink: Sink,
    target: *mut c_void,
) {
    sink_path(&fio_get_directory(sp, subdir), sink, target);
}

/// `FioFindDirectory`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_fio_find_directory(
    subdir: Subdirectory,
    sink: Sink,
    target: *mut c_void,
) {
    sink_path(&fio_find_directory(subdir), sink, target);
}

/// `FiosGetScreenshotDir`, whose bytes live for the process.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_fios_get_screenshot_dir() -> ByteSpan {
    ByteSpan::of(fios_get_screenshot_dir())
}

/// `FioCreateDirectory`.
///
/// # Safety
/// `name` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fio_create_directory(name: ByteSpan) {
    // SAFETY: This function's contract.
    fio_create_directory(unsafe { name.bytes() });
}

/// `FioRemove`.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_fio_remove(filename: ByteSpan) -> u8 {
    // SAFETY: This function's contract.
    u8::from(fio_remove(unsafe { filename.bytes() }))
}

/// `SanitizeFilename`, in place.
///
/// # Safety
/// `filename` names `size` live bytes that nothing else uses during the call.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_sanitize_filename(filename: *mut u8, size: usize) {
    // SAFETY: This function's contract.
    sanitize_filename(unsafe { crate::game_state::ffi_slice_mut(filename, size) });
}

/// `ReadFileToMem`: whether the file is in the memory `allocate(target, length)` gave, and its
/// length in `length`.
///
/// # Safety
/// `filename` views live bytes, `length` is writable and `allocate` returns as many writable
/// bytes as it is asked for.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes and memory")]
pub unsafe extern "C" fn openttd_rust_read_file_to_mem(
    filename: ByteSpan,
    length: *mut usize,
    maxsize: usize,
    allocate: extern "C" fn(*mut c_void, usize) -> *mut u8,
    target: *mut c_void,
) -> u8 {
    // SAFETY: This function's contract.
    let read =
        unsafe { read_file_to_mem(filename.bytes(), maxsize, |length| allocate(target, length)) };
    let Some(read) = read else {
        return 0;
    };
    // SAFETY: As above.
    unsafe { length.write(read) };
    1
}

#[cfg(test)]
mod tests;
