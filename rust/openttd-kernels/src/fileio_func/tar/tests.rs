/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the tar lists and of the extraction of a tar.

use super::*;
use crate::fileio_func::fixture::{TestSearchPaths, tar_entry};
use crate::fileio_func::with_pathsep;
use crate::test_kit::TestDir;

const SUBDIR: Subdirectory = Subdirectory::BASESET_DIR;

fn key(name: &str) -> Vec<u8> {
    with_pathsep(name).collect()
}

/// The files of the list with their positions and sizes, in its order.
fn files() -> Vec<(Vec<u8>, usize, usize)> {
    with_tar_filelist(SUBDIR, |list| {
        list.iter()
            .map(|(name, entry)| (name.clone(), entry.position, entry.size))
            .collect()
    })
}

#[test]
fn a_tar_lists_its_files_until_a_bad_header() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let mut prefixed = tar_entry("Name", b'0', b"");
    prefixed[345..348].copy_from_slice(b"Pre");
    let mut bad = tar_entry("bad", b'0', b"");
    bad[257..262].copy_from_slice(b"other");
    let tar = [
        tar_entry("Dir/", b'5', b""),
        tar_entry("second/", b'5', b""),
        tar_entry("Dir/B", b'0', b"12345"),
        // A block of zeros does not end the tar.
        vec![0; 512],
        tar_entry("Dir/A", 0, b""),
        tar_entry("link", b'2', b""),
        tar_entry("dir/b", b'0', b"later"),
        prefixed,
        bad,
        tar_entry("after", b'0', b""),
    ];
    let name = dir.write("X.tar", &tar.concat());
    assert!(!add_file(SUBDIR, &name));
    assert_eq!(
        files(),
        [
            (key("x.tar/dir/a"), 3072, 0),
            (key("x.tar/dir/b"), 1536, 5),
            (key("x.tar/pre/name"), 5120, 0),
        ]
    );
    let dirname = with_tar_list(SUBDIR, |list| list.get(&name).cloned());
    assert_eq!(dirname, Some(key("dir/")));
    // The tar is not read again.
    assert!(!add_file(SUBDIR, &name));
}

#[test]
fn an_invalid_size_ends_the_tar() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let mut bad = tar_entry("bad", b'0', b"");
    bad[124..127].copy_from_slice(b"9 1");
    let mut blanks = tar_entry("blanks", b'0', b"abc");
    blanks[124..136].copy_from_slice(b"  3 \0\0\0\0\0\0\0\0");
    let name = dir.write("a.tar", &[blanks, bad, tar_entry("c", b'0', b"")].concat());
    assert!(!add_file(SUBDIR, &name));
    assert_eq!(files(), [(key("a.tar/blanks"), 512, 3)]);
}

#[test]
fn a_tar_with_a_folder_extracts_beside_itself() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    // More than one buffer, and not a multiple of it.
    let long = [b"0123456789".repeat(1000), b"end".to_vec()].concat();
    let tar = [
        tar_entry("music/", b'5', b""),
        tar_entry("music/long.gm", b'0', &long),
        tar_entry("music/empty.gm", b'0', b""),
    ];
    let name = dir.write("music.tar", &tar.concat());
    assert!(!extract_tar(&name, SUBDIR), "a tar that is not in the list");
    assert!(add_file(SUBDIR, &name));
    assert!(extract_tar(&name, SUBDIR));
    let read = |name: &str| std::fs::read(dir.path().join("music").join(name)).expect("the file");
    assert_eq!(read("long.gm"), long);
    assert_eq!(read("empty.gm"), b"");
}

#[test]
fn a_tar_without_a_folder_or_with_missing_bytes_is_refused() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let name = dir.write("flat.tar", &tar_entry("file.gm", b'0', b"x"));
    assert!(add_file(SUBDIR, &name));
    assert!(!extract_tar(&name, SUBDIR));
    assert!(!dir.path().join("file.gm").exists());

    let mut tar = [
        tar_entry("d/", b'5', b""),
        tar_entry("d/f", b'0', &[1; 600]),
    ]
    .concat();
    tar.truncate(512 * 2 + 100);
    let name = dir.write("short.tar", &tar);
    assert!(add_file(SUBDIR, &name));
    assert!(!extract_tar(&name, SUBDIR));
}

#[test]
fn a_scan_gives_each_tar_to_the_directory_it_was_found_in() {
    let (first, second) = (TestDir::new(), TestDir::new());
    let _paths = TestSearchPaths::new(&[&first, &second]);
    first.write("baseset/same.tar", &tar_entry("a", b'0', b"1"));
    second.write("baseset/deep/same.TAR", &tar_entry("a", b'0', b"22"));
    second.write("data/old.tar", &tar_entry("o", b'0', b""));
    second.write("gm/songs.tar", &tar_entry("s", b'0', b""));
    let modes = TarScannerModes::from_element(TarScannerMode::Baseset);
    // The second look at the old directory adds nothing.
    assert_eq!(do_scan(modes).expect("a scan"), 4);
    assert_eq!(files(), [(key("same.tar/a"), 512, 1)]);
    let count = |subdir| with_tar_filelist(subdir, std::collections::BTreeMap::len);
    assert_eq!(count(Subdirectory::OLD_DATA_DIR), 1);
    assert_eq!(count(Subdirectory::OLD_GM_DIR), 1);
}
