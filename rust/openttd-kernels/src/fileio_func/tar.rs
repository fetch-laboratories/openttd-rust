/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! `TarScanner` of `fileio_func.h`: the scan for tar archives, the reading of their headers and
//! the extraction of one.

use super::scan::{FileScanner, Scan, ScanEnd, ScanFailed, report};
use super::{
    PATHSEPCHAR, TarScannerMode, TarScannerModes, fio_create_directory, fio_fopen_file_tar,
};
use crate::byte_strings::lower;
use crate::debug::{Bytes, debug};
use crate::fileio_type::Subdirectory;
use crate::math::align;
use crate::services::ByteSpan;
use crate::stdio::{FileHandle, SEEK_CUR, fs2ottd, ottd2fs};
use crate::string_validation::str_make_valid;
use crate::tar_type::{TarFileListEntry, edit_tar_lists, with_tar_filelist, with_tar_list};
use std::collections::btree_map::Entry;
use std::ffi::c_void;
use std::ops::{ControlFlow, Range};

/// `TarScanner`: helper for scanning for files with tar as extension.
struct TarScanner;

impl FileScanner for TarScanner {
    fn add_file(
        &mut self,
        subdir: Subdirectory,
        filename: &[u8],
        _basepath_length: usize,
        _tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        ControlFlow::Continue(add_file(subdir, filename))
    }
}

/// `TarScanner::DoScan(sd)`: perform the scanning of a particular subdirectory. Returns the
/// number of found tar files.
fn do_scan_subdir(sd: Subdirectory) -> Result<u32, ScanEnd> {
    edit_tar_lists(sd, |list, filelist| {
        filelist.clear();
        list.clear();
    });
    let mut scan = Scan {
        scanner: &mut TarScanner,
        extension: b".tar",
    };
    let mut num = scan.scan(sd, false, true)?;
    if sd == Subdirectory::BASESET_DIR || sd == Subdirectory::NEWGRF_DIR {
        num += scan.scan(Subdirectory::OLD_DATA_DIR, false, true)?;
    }
    Ok(num)
}

/// `TarScanner::DoScan(modes)`: do the scan for Tars.
fn do_scan(modes: TarScannerModes) -> Result<u32, ScanEnd> {
    debug!(misc, 2, "Scanning for tars");
    let mut num = 0;
    if modes.test(TarScannerMode::Baseset) {
        num += do_scan_subdir(Subdirectory::BASESET_DIR)?;
    }
    if modes.test(TarScannerMode::NewGRF) {
        num += do_scan_subdir(Subdirectory::NEWGRF_DIR)?;
    }
    if modes.test(TarScannerMode::AI) {
        num += do_scan_subdir(Subdirectory::AI_DIR)?;
        num += do_scan_subdir(Subdirectory::AI_LIBRARY_DIR)?;
    }
    if modes.test(TarScannerMode::Game) {
        num += do_scan_subdir(Subdirectory::GAME_DIR)?;
        num += do_scan_subdir(Subdirectory::GAME_LIBRARY_DIR)?;
    }
    if modes.test(TarScannerMode::Scenario) {
        num += do_scan_subdir(Subdirectory::SCENARIO_DIR)?;
        num += do_scan_subdir(Subdirectory::HEIGHTMAP_DIR)?;
    }
    debug!(misc, 2, "Scan complete, found {} files", num);
    Ok(num)
}

/// [`do_scan`] for a caller with no frame that catches: an entry whose status fails ends the
/// program, as the original's exception does in `AI::Initialize` and its siblings.
pub(crate) fn tar_scanner_do_scan(modes: TarScannerModes) {
    if let Err(end) = do_scan(modes) {
        end.terminate();
    }
}

/// `SimplifyFileName`: simplify filenames from tars. Replace '/' by [`PATHSEPCHAR`], and force
/// `name` to lowercase.
fn simplify_file_name(name: &mut [u8]) {
    for c in name {
        // Force lowercase
        *c = lower(*c);
        // Tar-files always have '/' path-separator, but we want our PATHSEPCHAR
        if *c == b'/' {
            *c = PATHSEPCHAR;
        }
    }
}

/// The TAR-header, repeated for every file.
struct TarHeader([u8; 512]);

impl TarHeader {
    /// Name of the file.
    const NAME: Range<usize> = 0..100;
    /// Size of the file, in ASCII octals.
    const SIZE: Range<usize> = 124..136;
    const TYPEFLAG: usize = 156;
    const LINKNAME: Range<usize> = 157..257;
    const MAGIC: usize = 257;
    /// Path of the file.
    const PREFIX: Range<usize> = 345..500;

    /// `ExtractString`: extract a string for the tar header. We must assume that the tar header
    /// contains garbage and is malicious. So, we cannot rely on the string being properly
    /// terminated.
    fn extract_string(&self, field: Range<usize>) -> Vec<u8> {
        str_make_valid(&self.0[field])
    }
}

/// The entry of `TarScanner::AddFile`: store the file or the folder `name`, whose header is `th`,
/// in the lists. `filename_base` is the simplified name of the tar without its path, and
/// `position` is where the `size` bytes of a file start. Returns whether the file list grew.
fn add_entry(
    subdir: Subdirectory,
    filename: &[u8],
    filename_base: &[u8],
    th: &TarHeader,
    mut name: Vec<u8>,
    size: usize,
    position: usize,
) -> bool {
    match th.0[TarHeader::TYPEFLAG] {
        // regular file
        0 | b'0' => {
            if name.is_empty() {
                return false;
            }

            // Convert to lowercase and our PATHSEPCHAR
            simplify_file_name(&mut name);

            debug!(
                misc,
                6,
                "Found file in tar: {} ({} bytes, {} offset)",
                Bytes(&name),
                size,
                position
            );
            // Store this entry in the list
            let key = [filename_base, &[PATHSEPCHAR], &name].concat();
            return edit_tar_lists(subdir, |_, filelist| {
                let Entry::Vacant(vacant) = filelist.entry(key) else {
                    return false;
                };
                vacant.insert(TarFileListEntry {
                    tar_filename: filename.to_vec(),
                    size,
                    position,
                });
                true
            });
        }

        // hard links and symbolic links
        b'1' | b'2' => {
            let link = th.extract_string(TarHeader::LINKNAME);

            debug!(
                misc,
                5,
                "Ignoring link in tar: {} -> {}",
                Bytes(&name),
                Bytes(&link)
            );
        }

        // directory
        b'5' => {
            // Convert to lowercase and our PATHSEPCHAR
            simplify_file_name(&mut name);

            // Store the first directory name we detect
            debug!(misc, 6, "Found dir in tar: {}", Bytes(&name));
            edit_tar_lists(subdir, |list, _| {
                let dirname = list.entry(filename.to_vec()).or_default();
                if dirname.is_empty() {
                    *dirname = name;
                }
            });
        }

        // Ignore other types
        _ => {}
    }
    false
}

/// `TarScanner::AddFile`: read the headers of the tar `filename`, found in the scan of
/// `subdir`, into the lists.
#[expect(
    clippy::cast_possible_truncation,
    reason = "ParseInteger<size_t> gives a value of size_t's width"
)]
pub(crate) fn add_file(subdir: Subdirectory, filename: &[u8]) -> bool {
    // Check if we already seen this file
    if with_tar_list(subdir, |list| list.contains_key(filename)) {
        return false;
    }

    // Although the file has been found there can be a number of reasons we cannot open the
    // file. Most common case is when we simply have not been given read access.
    let Some(mut f) = FileHandle::open(filename, b"rb") else {
        return false;
    };

    edit_tar_lists(subdir, |list, _| list.insert(filename.to_vec(), Vec::new()));

    let path = ottd2fs(filename);
    let mut filename_base = fs2ottd(path.file_name().unwrap_or_default());
    simplify_file_name(&mut filename_base);

    let mut th = TarHeader([0; 512]);
    let mut num: usize = 0;
    let mut pos: usize = 0;

    loop {
        // Note: feof() always returns 'false' after 'fseek()'. Cool, isn't it?
        let num_bytes_read = f.read(&mut th.0);
        if num_bytes_read != th.0.len() {
            break;
        }
        pos = pos.wrapping_add(num_bytes_read);

        // Check if we have the new tar-format (ustar) or the old one (a lot of zeros after
        // 'link' field)
        let magic = &th.0[TarHeader::MAGIC..];
        if !magic.starts_with(b"ustar") && magic.iter().any(|&c| c != 0) {
            // If we have only zeros in the block, it can be an end-of-file indicator
            if th.0.iter().all(|&c| c == 0) {
                continue;
            }

            debug!(
                misc,
                0,
                "The file '{}' isn't a valid tar-file",
                Bytes(filename)
            );
            return false;
        }

        let mut name = Vec::new();

        // The prefix contains the directory-name
        if th.0[TarHeader::PREFIX.start] != 0 {
            name = th.extract_string(TarHeader::PREFIX);
            name.push(PATHSEPCHAR);
        }

        // Copy the name of the file in a safe way at the end of 'name'
        name.extend(th.extract_string(TarHeader::NAME));

        // The size of the file, for some strange reason, this is stored as a string in octals.
        let size = th.extract_string(TarHeader::SIZE);
        let mut skip: usize = 0;
        if !size.is_empty() {
            let Some(value) = crate::integer::parse_integer(&size, 8, usize::BITS as u8, false)
            else {
                debug!(
                    misc,
                    0,
                    "The file '{}' has an invalid size for '{}'",
                    Bytes(filename),
                    Bytes(&name)
                );
                // The original closes the file here and once more on return, which is undefined;
                // the handle closes it once.
                return false;
            };
            skip = value as usize;
        }

        if add_entry(subdir, filename, &filename_base, &th, name, skip, pos) {
            num += 1;
        }

        // Skip to the next block..
        skip = align(skip, 512);
        if f.seek(skip, SEEK_CUR) < 0 {
            debug!(
                misc,
                0,
                "The file '{}' can't be read as a valid tar-file",
                Bytes(filename)
            );
            return false;
        }
        pos = pos.wrapping_add(skip);
    }

    debug!(
        misc,
        4,
        "Found tar '{}' with {} new files",
        Bytes(filename),
        num
    );

    true
}

/// `ExtractTar`: extract the tar with the given filename in the directory where the tar
/// resides. `subdir` is the sub directory the tar is in. Returns false on failure.
fn extract_tar(tar_filename: &[u8], subdir: Subdirectory) -> bool {
    // We don't know the file.
    let Some(dirname) = with_tar_list(subdir, |list| list.get(tar_filename).cloned()) else {
        return false;
    };

    // The file doesn't have a sub directory!
    if dirname.is_empty() {
        debug!(
            misc,
            3,
            "Extracting {} failed; archive rejected, the contents must be in a sub directory",
            Bytes(tar_filename)
        );
        return false;
    }

    // The file's path does not have a separator?
    let Some(p) = tar_filename.iter().rposition(|&c| c == PATHSEPCHAR) else {
        return false;
    };

    let directory = &tar_filename[..=p];
    let filename = [directory, &dirname].concat();
    debug!(
        misc,
        8,
        "Extracting {} to directory {}",
        Bytes(tar_filename),
        Bytes(&filename)
    );
    fio_create_directory(&filename);

    let files: Vec<(Vec<u8>, TarFileListEntry)> = with_tar_filelist(subdir, |filelist| {
        filelist
            .iter()
            .filter(|(_, entry)| entry.tar_filename == tar_filename)
            .map(|(name, entry)| (name.clone(), entry.clone()))
            .collect()
    });
    for (name, entry) in &files {
        // The key is tarball + PATHSEPCHAR + name.
        let start = name.iter().position(|&c| c == PATHSEPCHAR);
        let filename = [directory, &name[start.map_or(0, |start| start + 1)..]].concat();

        debug!(misc, 9, "  extracting {}", Bytes(&filename));

        // First open the file in the .tar.
        let mut to_copy = 0;
        let Some(mut input) = fio_fopen_file_tar(entry, Some(&mut to_copy)) else {
            debug!(
                misc,
                6,
                "Extracting {} failed; could not open {}",
                Bytes(&filename),
                Bytes(tar_filename)
            );
            return false;
        };

        // Now open the 'output' file.
        let Some(mut output) = FileHandle::open(&filename, b"wb") else {
            debug!(
                misc,
                6,
                "Extracting {} failed; could not open {}",
                Bytes(&filename),
                Bytes(&filename)
            );
            return false;
        };

        // Now read from the tar and write it into the file.
        let mut buffer = [0; 4096];
        while to_copy != 0 {
            let wanted = to_copy.min(buffer.len());
            let read = input.read(&mut buffer[..wanted]);
            if read == 0 || output.write(&buffer[..read]) != read {
                break;
            }
            to_copy -= read;
        }

        if to_copy != 0 {
            debug!(
                misc,
                6,
                "Extracting {} failed; still {} bytes to copy",
                Bytes(&filename),
                to_copy
            );
            return false;
        }
    }

    debug!(misc, 9, "  extraction successful");
    true
}

/* Exports for the C++ facades of fileio_func.h. */

/// `TarScanner::DoScan(modes)`.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export")]
pub extern "C" fn openttd_rust_tar_scanner_do_scan(
    modes: TarScannerModes,
    failed: ScanFailed,
    target: *mut c_void,
) -> u32 {
    report(do_scan(modes), failed, target)
}

/// `TarScanner::AddFile(sd, filename)`: add a single file to the scanned files of a tar,
/// circumventing the scanning code.
///
/// # Safety
/// `filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_tar_scanner_add_file(
    sd: Subdirectory,
    filename: ByteSpan,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(add_file(sd, unsafe { filename.bytes() }))
}

/// `ExtractTar`.
///
/// # Safety
/// `tar_filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_extract_tar(
    tar_filename: ByteSpan,
    subdir: Subdirectory,
) -> u8 {
    // SAFETY: This function's contract.
    u8::from(extract_tar(unsafe { tar_filename.bytes() }, subdir))
}

/// The files of the tar `tar_filename` in `_tar_filelist[subdir]`, given to `visit` in the
/// order of the list; 0 when `_tar_list[subdir]` does not hold the tar. `visit` scans nothing.
///
/// # Safety
/// `tar_filename` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_tar_files(
    subdir: Subdirectory,
    tar_filename: ByteSpan,
    visit: crate::news_func::Sink,
    target: *mut c_void,
) -> u8 {
    // SAFETY: This function's contract.
    let tar_filename = unsafe { tar_filename.bytes() };
    if !with_tar_list(subdir, |list| list.contains_key(tar_filename)) {
        return 0;
    }
    with_tar_filelist(subdir, |filelist| {
        for (name, entry) in filelist {
            if entry.tar_filename == tar_filename {
                visit(target, name.as_ptr(), name.len());
            }
        }
    });
    1
}

/// The tar that holds the file `name` of `_tar_filelist[subdir]`, given to `sink`; 0 when none
/// does. `sink` scans nothing.
///
/// # Safety
/// `name` views live bytes.
#[unsafe(no_mangle)]
#[expect(unsafe_code, reason = "export over the caller's live bytes")]
pub unsafe extern "C" fn openttd_rust_tar_of_file(
    subdir: Subdirectory,
    name: ByteSpan,
    sink: crate::news_func::Sink,
    target: *mut c_void,
) -> u8 {
    // SAFETY: This function's contract.
    let name = unsafe { name.bytes() };
    with_tar_filelist(subdir, |filelist| {
        let Some(entry) = filelist.get(name) else {
            return 0;
        };
        sink(
            target,
            entry.tar_filename.as_ptr(),
            entry.tar_filename.len(),
        );
        1
    })
}

#[cfg(test)]
mod tests;
