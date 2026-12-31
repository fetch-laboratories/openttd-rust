/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `FileScanner` of `fileio_func.h`: the scan of the search paths and of the files in tars.

use super::{
    append_path_separator, do_scan_working_directory, error_message, fio_get_directory,
    valid_searchpaths,
};
use crate::byte_strings::native_str_compare_ignore_case;
use crate::debug::{Bytes, debug};
use crate::error_func::terminate_thrown;
use crate::fileio_type::{Searchpath, Subdirectory};
use crate::services::ByteSpan;
use crate::stdio::{fs2ottd, ottd2fs};
use crate::tar_type::with_tar_filelist;
use std::ffi::c_void;
use std::io;
use std::ops::Bound;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

/// The step of a scan at which `std::filesystem` raises an error.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScanStep(u8);
impl ScanStep {
    /// `directory_entry::is_directory` or `is_regular_file`.
    pub const STATUS: Self = Self(0);
    /// `directory_iterator::operator++`.
    pub const ADVANCE: Self = Self(1);
}

/// Why a scan ended early.
#[derive(Debug)]
pub(crate) enum ScanEnd {
    /// The scanner asked for it.
    Stopped,
    /// The original raises `filesystem_error` out of `Scan`; what follows is its caller's
    /// decision.
    Failed {
        /// The failed step.
        step: ScanStep,
        /// The system's error.
        error: io::Error,
        /// The entry whose status failed.
        path: PathBuf,
    },
}

impl ScanEnd {
    /// End the program, as the original's exception does where nothing catches it.
    pub(crate) fn terminate(&self) -> ! {
        let what = match self {
            Self::Stopped => String::new(),
            Self::Failed { step, error, path } if *step == ScanStep::STATUS => format!(
                "filesystem error: status: {} [{}]",
                error_message(error),
                path.display()
            ),
            Self::Failed { error, .. } => format!(
                "filesystem error: directory iterator cannot advance: {}",
                error_message(error)
            ),
        };
        terminate_thrown("std::filesystem::__cxx11::filesystem_error", &what)
    }
}

/// `FileScanner`: helper for scanning for files with a given name.
pub(crate) trait FileScanner {
    /// Add a file with the given filename, found in the scan of `subdir`. `filename` is the
    /// full path to the file to read, `basepath_length` the amount of characters to chop of
    /// before to get a filename relative to the search path, and `tar_filename` the name of the
    /// tar file the file is read from. Returns whether the file is added, or that the scan stops.
    fn add_file(
        &mut self,
        subdir: Subdirectory,
        filename: &[u8],
        basepath_length: usize,
        tar_filename: &[u8],
    ) -> ControlFlow<(), bool>;
}

/// What a scan looks for, and what it gives the files to.
pub(crate) struct Scan<'a, S> {
    /// The scanner.
    pub(crate) scanner: &'a mut S,
    /// The extension of files to search for.
    pub(crate) extension: &'a [u8],
}

impl<S: FileScanner> Scan<'_, S> {
    fn add(
        &mut self,
        subdir: Subdirectory,
        filename: &[u8],
        basepath_length: usize,
        tar_filename: &[u8],
    ) -> Result<u32, ScanEnd> {
        match self
            .scanner
            .add_file(subdir, filename, basepath_length, tar_filename)
        {
            ControlFlow::Continue(added) => Ok(u32::from(added)),
            ControlFlow::Break(()) => Err(ScanEnd::Stopped),
        }
    }

    /// `ScanPath`: scan a single directory (and recursively its children) and add any files that
    /// are found. `path` is the full path we're currently at, `basepath_length` from where in
    /// the path are we 'based' on the search path, and `recursive` whether to recursively search
    /// the sub directories.
    fn scan_path(
        &mut self,
        subdir: Subdirectory,
        path: &Path,
        basepath_length: usize,
        recursive: bool,
    ) -> Result<u32, ScanEnd> {
        let mut num = 0;

        let unreadable = |error: &io::Error| {
            debug!(
                misc,
                9,
                "Unable to read directory {}: {}",
                Bytes(&fs2ottd(path.as_os_str())),
                error_message(error)
            );
        };
        directory_entries(path, unreadable, |entry_path, file_type| {
            if file_type.is_dir() {
                if recursive {
                    num += self.scan_path(subdir, entry_path, basepath_length, recursive)?;
                }
            } else if file_type.is_file() {
                let file = fs2ottd(entry_path.as_os_str());
                if matches_extension(self.extension, &file) {
                    num += self.add(subdir, &file, basepath_length, &[])?;
                }
            }
            Ok(())
        })?;
        Ok(num)
    }

    /// The files in the tars of `subdir`, in the order of the list. The scanner may change the
    /// list, so each step finds the entry after the last one.
    fn scan_tars(&mut self, subdir: Subdirectory) -> Result<u32, ScanEnd> {
        let mut num = 0;
        let mut last: Option<Vec<u8>> = None;
        loop {
            let after = last.as_deref().map_or(Bound::Unbounded, Bound::Excluded);
            let next = with_tar_filelist(subdir, |list| {
                list.range::<[u8], _>((after, Bound::Unbounded))
                    .find(|(name, _)| matches_extension(self.extension, name))
                    .map(|(name, entry)| (name.clone(), entry.tar_filename.clone()))
            });
            let Some((name, tar_filename)) = next else {
                return Ok(num);
            };
            num += self.add(subdir, &name, 0, &tar_filename)?;
            last = Some(name);
        }
    }

    /// `FileScanner::Scan(extension, sd, tars, recursive)`: scan for files with the given
    /// extension in the given search path. `sd` is the sub directory to search in, `tars`
    /// whether to search in the tars too, and `recursive` whether to search recursively. Returns
    /// the number of found files, i.e. the number of times that `AddFile` returned true.
    pub(crate) fn scan(
        &mut self,
        sd: Subdirectory,
        tars: bool,
        recursive: bool,
    ) -> Result<u32, ScanEnd> {
        let mut num = 0;

        for sp in valid_searchpaths() {
            // Don't search in the working directory
            if sp == Searchpath::SP_WORKING_DIR && !do_scan_working_directory() {
                continue;
            }

            let path = fio_get_directory(sp, sd);
            num += self.scan_path(sd, &ottd2fs(&path), path.len(), recursive)?;
        }

        if tars && sd != Subdirectory::NO_DIRECTORY {
            num += self.scan_tars(sd)?;
        }

        if sd == Subdirectory::BASESET_DIR {
            num += self.scan(Subdirectory::OLD_GM_DIR, tars, recursive)?;
        }
        if sd == Subdirectory::BASESET_DIR || sd == Subdirectory::NEWGRF_DIR {
            num += self.scan(Subdirectory::OLD_DATA_DIR, tars, recursive)?;
        }

        Ok(num)
    }

    /// `FileScanner::Scan(extension, directory, recursive)`: scan for files with the given
    /// extension in the directory `directory`.
    pub(crate) fn scan_directory(
        &mut self,
        directory: &[u8],
        recursive: bool,
    ) -> Result<u32, ScanEnd> {
        let mut path = directory.to_vec();
        append_path_separator(&mut path);
        let no_directory = Subdirectory::NO_DIRECTORY;
        self.scan_path(no_directory, &ottd2fs(&path), path.len(), recursive)
    }
}

/// `std::filesystem::directory_iterator(path, error_code)` and the steps of a loop over it: give
/// `visit` the path and the type of each entry. `unreadable` takes the error when the directory
/// cannot be read.
pub(crate) fn directory_entries(
    path: &Path,
    unreadable: impl Fn(&io::Error),
    mut visit: impl FnMut(&Path, std::fs::FileType) -> Result<(), ScanEnd>,
) -> Result<(), ScanEnd> {
    let entries = match std::fs::read_dir(path) {
        Ok(entries) => entries,
        Err(error) => {
            unreadable(&error);
            return Ok(());
        }
    };
    for (index, dir_entry) in entries.enumerate() {
        let dir_entry = match dir_entry {
            Ok(dir_entry) => dir_entry,
            // The constructor of the original's iterator reads the first entry and stores
            // the error; the step to a later one raises it.
            Err(error) if index == 0 => {
                unreadable(&error);
                return Ok(());
            }
            Err(error) => {
                return Err(ScanEnd::Failed {
                    step: ScanStep::ADVANCE,
                    error,
                    path: PathBuf::new(),
                });
            }
        };
        let entry_path = dir_entry.path();
        if let Some(file_type) = status(&dir_entry, &entry_path)? {
            visit(&entry_path, file_type)?;
        }
    }
    Ok(())
}

/// `dir_entry.status()`, as `is_directory()` and `is_regular_file()` read it: the type the
/// directory holds, or for a symbolic link that of what it leads to. `None` for an entry that
/// is not there, such as a dangling link; any other error raises.
fn status(
    dir_entry: &std::fs::DirEntry,
    path: &Path,
) -> Result<Option<std::fs::FileType>, ScanEnd> {
    if let Ok(file_type) = dir_entry.file_type()
        && !file_type.is_symlink()
    {
        return Ok(Some(file_type));
    }
    path_status(path)
}

/// `std::filesystem::exists(path)`, the overload that throws: whether there is something at the
/// path. An error that hides the answer ends the program, as nothing catches it.
#[cfg(feature = "fluidsynth")]
pub(crate) fn exists(path: &Path) -> bool {
    path_status(path)
        .unwrap_or_else(|end| end.terminate())
        .is_some()
}

/// `std::filesystem::status(path)`: the type of what the path leads to, `None` where nothing is
/// there; any other error raises.
fn path_status(path: &Path) -> Result<Option<std::fs::FileType>, ScanEnd> {
    match std::fs::metadata(path) {
        Ok(metadata) => Ok(Some(metadata.file_type())),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::NotADirectory
            ) =>
        {
            Ok(None)
        }
        Err(error) => Err(ScanEnd::Failed {
            step: ScanStep::STATUS,
            error,
            path: path.to_path_buf(),
        }),
    }
}

/// `MatchesExtension`: whether the filename ends with the extension, or there is none.
fn matches_extension(extension: &[u8], filename: &[u8]) -> bool {
    if extension.is_empty() {
        return true;
    }
    if filename.len() < extension.len() {
        return false;
    }

    let end = &filename[filename.len() - extension.len()..];
    native_str_compare_ignore_case(extension, end) == 0
}

/// The end of a scan by an error, for the C++ facade that raises it: the step, the system's
/// error code and the entry's path.
pub type ScanFailed = extern "C" fn(*mut c_void, ScanStep, i32, ByteSpan);

/// Tell `failed` when the scan ended by an error, and return the number of files, which the
/// facade then does not use.
pub(crate) fn report(result: Result<u32, ScanEnd>, failed: ScanFailed, target: *mut c_void) -> u32 {
    match result {
        Ok(num) => num,
        Err(ScanEnd::Stopped) => 0,
        Err(ScanEnd::Failed { step, error, path }) => {
            let path = fs2ottd(path.as_os_str());
            let code = error.raw_os_error().unwrap_or(0);
            failed(target, step, code, ByteSpan::of(&path));
            0
        }
    }
}

/// Receives one file of a scan: its sub directory, name, base path length and tar.
pub type ScanAddFile = extern "C" fn(*mut c_void, Subdirectory, ByteSpan, usize, ByteSpan) -> u8;

crate::abi::shared_records! {
    fn abi_record;
    /// A C++ `FileScanner` during a scan.
    #[derive(Clone, Copy, Debug)]
    "OpenTTDFileScanner" ["file_scanner"] => pub struct NativeFileScanner {
        /// `AddFile`, after storing the sub directory: 0 or 1 is its result, and 2 stops the
        /// scan.
        pub add_file: ScanAddFile => "OpenTTDScanAddFile",
        /// The scan ended by an error.
        pub failed: ScanFailed => "OpenTTDScanFailed",
        /// The scan's C++ frame.
        pub target: *mut c_void,
    }
}

impl FileScanner for NativeFileScanner {
    fn add_file(
        &mut self,
        subdir: Subdirectory,
        filename: &[u8],
        basepath_length: usize,
        tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        match (self.add_file)(
            self.target,
            subdir,
            ByteSpan::of(filename),
            basepath_length,
            ByteSpan::of(tar_filename),
        ) {
            2 => ControlFlow::Break(()),
            added => ControlFlow::Continue(added != 0),
        }
    }
}

/// `FileScanner::Scan(extension, sd, tars, recursive)`.
///
/// # Safety
/// `extension` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_file_scanner_scan(
    scanner: &NativeFileScanner,
    extension: ByteSpan,
    sd: Subdirectory,
    tars: bool,
    recursive: bool,
) -> u32 {
    let mut native = *scanner;
    let mut scan = Scan {
        scanner: &mut native,
        // SAFETY: This function's contract.
        extension: unsafe { extension.bytes() },
    };
    report(
        scan.scan(sd, tars, recursive),
        scanner.failed,
        scanner.target,
    )
}

/// `FileScanner::Scan(extension, directory, recursive)`.
///
/// # Safety
/// `extension` and `directory` view live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_file_scanner_scan_directory(
    scanner: &NativeFileScanner,
    extension: ByteSpan,
    directory: ByteSpan,
    recursive: bool,
) -> u32 {
    let mut native = *scanner;
    // SAFETY: This function's contract.
    let (extension, directory) = unsafe { (extension.bytes(), directory.bytes()) };
    let mut scan = Scan {
        scanner: &mut native,
        extension,
    };
    let result = scan.scan_directory(directory, recursive);
    report(result, scanner.failed, scanner.target)
}

#[cfg(test)]
mod tests;
