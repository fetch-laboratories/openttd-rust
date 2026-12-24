/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of what a scan finds and of its early ends.

use super::*;
use crate::fileio_func::fixture::{TestSearchPaths, tar_entry};
use crate::fileio_func::tar::openttd_rust_tar_scanner_add_file;
use crate::test_kit::TestDir;

/// Records each file, and stops after `limit` of them.
struct Recorder {
    files: Vec<(Subdirectory, Vec<u8>, Vec<u8>)>,
    limit: usize,
}

impl FileScanner for Recorder {
    fn add_file(
        &mut self,
        subdir: Subdirectory,
        filename: &[u8],
        basepath_length: usize,
        tar_filename: &[u8],
    ) -> ControlFlow<(), bool> {
        let relative = filename[basepath_length..].to_vec();
        self.files.push((subdir, relative, tar_filename.to_vec()));
        if self.files.len() == self.limit {
            return ControlFlow::Break(());
        }
        ControlFlow::Continue(true)
    }
}

fn recorder(limit: usize) -> Recorder {
    Recorder {
        files: Vec::new(),
        limit,
    }
}

/// The result of a scan of `NEWGRF_DIR` for GRFs, and the names found, sorted.
fn scan(limit: usize) -> (Result<u32, ScanEnd>, Vec<String>) {
    let mut recorder = recorder(limit);
    let mut scan = Scan {
        scanner: &mut recorder,
        extension: b".grf",
    };
    let result = scan.scan(Subdirectory::NEWGRF_DIR, true, true);
    let mut names: Vec<String> = recorder
        .files
        .into_iter()
        .map(|(_, name, _)| {
            let name = String::from_utf8(name).expect("text");
            name.replace(std::path::MAIN_SEPARATOR, "/")
        })
        .collect();
    names.sort();
    (result, names)
}

#[test]
#[expect(unsafe_code, reason = "calls the export over live bytes")]
fn a_scan_enters_folders_tars_and_the_old_directory() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write("newgrf/a.GRF", b"");
    dir.write("newgrf/deep/b.grf", b"");
    dir.write("newgrf/c.txt", b"");
    dir.write("data/d.grf", b"");
    let tar = [tar_entry("e.grf", b'0', b""), tar_entry("e.txt", b'0', b"")];
    let tar = dir.write("t.tar", &tar.concat());
    // SAFETY: The name is live for the call.
    unsafe { openttd_rust_tar_scanner_add_file(Subdirectory::NEWGRF_DIR, ByteSpan::of(&tar)) };
    let (result, names) = scan(usize::MAX);
    assert_eq!(result.expect("a scan"), 4);
    assert_eq!(names, ["a.GRF", "d.grf", "deep/b.grf", "t.tar/e.grf"]);
}

#[test]
fn a_scanner_stops_the_scan() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    for name in ["newgrf/a/1.grf", "newgrf/b/2.grf", "data/3.grf"] {
        dir.write(name, b"");
    }
    let (result, names) = scan(1);
    assert!(matches!(result, Err(ScanEnd::Stopped)));
    assert_eq!(names.len(), 1);
}

/// A dangling link is neither file nor folder, and a link to itself raises an error that names
/// it.
#[cfg(unix)]
#[test]
fn a_link_is_followed_or_ends_the_scan() {
    use std::os::unix::fs::symlink;
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    dir.write("newgrf/a.grf", b"");
    dir.write("other/b.grf", b"");
    let newgrf = dir.path().join("newgrf");
    symlink("../other", newgrf.join("folder")).expect("a link");
    symlink("missing", newgrf.join("dangling.grf")).expect("a link");
    let (result, names) = scan(usize::MAX);
    assert_eq!(result.expect("a scan"), 2);
    assert_eq!(names, ["a.grf", "folder/b.grf"]);

    symlink("loop.grf", newgrf.join("loop.grf")).expect("a link");
    let (Err(ScanEnd::Failed { step, error, path }), _) = scan(usize::MAX) else {
        panic!("the link to itself did not end the scan");
    };
    assert_eq!(step, ScanStep::STATUS);
    assert_eq!(path, newgrf.join("loop.grf"));
    assert_eq!(error.raw_os_error(), Some(libc::ELOOP));
    assert_eq!(error_message(&error), "Too many levels of symbolic links");
}

#[test]
fn a_scan_of_one_directory_keeps_to_it() {
    let dir = TestDir::new();
    dir.write("lang/a.txt", b"");
    dir.write("lang/deep/b.txt", b"");
    let mut recorder = recorder(usize::MAX);
    let mut scan = Scan {
        scanner: &mut recorder,
        extension: b".txt",
    };
    assert_eq!(
        scan.scan_directory(&dir.name("lang"), false)
            .expect("a scan"),
        1
    );
    assert_eq!(
        scan.scan_directory(&dir.name("missing"), false)
            .expect("a scan"),
        0
    );
    assert_eq!(recorder.files[0].1, b"a.txt");
}
