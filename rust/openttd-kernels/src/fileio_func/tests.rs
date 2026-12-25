/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the order in which files are opened, and of the small file operations.

use super::fixture::{TestSearchPaths, tar_entry};
use super::tar::openttd_rust_tar_scanner_add_file;
use super::*;
use crate::test_kit::TestDir;

/// The contents `FioFOpenFile` leads to, read to the size it reports.
fn contents(filename: &str, subdir: Subdirectory) -> Option<String> {
    let mut size = 0;
    let filename: Vec<u8> = with_pathsep(filename).collect();
    let mut f = fio_fopen_file(&filename, b"rb", subdir, Some(&mut size))?;
    let mut buffer = vec![0; size];
    assert_eq!(f.read(&mut buffer), size);
    Some(String::from_utf8(buffer).expect("text"))
}

/// Add the tar at `name` to the lists of `subdir`.
#[expect(unsafe_code, reason = "calls the export over live bytes")]
fn add_tar(subdir: Subdirectory, name: &[u8]) -> bool {
    // SAFETY: `name` is live for the call.
    unsafe { openttd_rust_tar_scanner_add_file(subdir, ByteSpan::of(name)) != 0 }
}

#[test]
fn a_file_opens_from_the_paths_then_the_tar_then_the_old_directories() {
    let (first, second) = (TestDir::new(), TestDir::new());
    let _paths = TestSearchPaths::new(&[&first, &second]);
    let tar = first.write(
        "baseset/set.tar",
        &[
            tar_entry("dir/a", b'0', b"tar"),
            tar_entry("sub/b", b'0', b"b"),
        ]
        .concat(),
    );
    assert!(add_tar(Subdirectory::BASESET_DIR, &tar));

    let baseset = Subdirectory::BASESET_DIR;
    second.write("data/set.tar/dir/a", b"data");
    assert_eq!(contents("SET.tar/dir/A", baseset).as_deref(), Some("tar"));
    first.write("data/c", b"data");
    assert_eq!(contents("c", baseset).as_deref(), Some("data"));
    assert_eq!(
        contents("c", Subdirectory::NEWGRF_DIR).as_deref(),
        Some("data")
    );
    first.write("gm/c", b"gm");
    assert_eq!(contents("c", baseset).as_deref(), Some("gm"));
    assert_eq!(
        contents("c", Subdirectory::NEWGRF_DIR).as_deref(),
        Some("data")
    );
    second.write("baseset/c", b"second");
    assert_eq!(contents("c", baseset).as_deref(), Some("second"));
    first.write("baseset/c", b"first");
    assert_eq!(contents("c", baseset).as_deref(), Some("first"));
    // No other directory falls back to the old ones.
    assert_eq!(contents("c", Subdirectory::AI_DIR), None);
    // A tar serves reads alone; no folder on the disk has this name.
    assert_eq!(contents("set.tar/sub/b", baseset).as_deref(), Some("b"));
    assert!(
        fio_fopen_file(
            &with_pathsep("set.tar/sub/b").collect::<Vec<u8>>(),
            b"ab",
            baseset,
            None
        )
        .is_none()
    );
}

#[test]
fn a_full_path_opens_from_any_directory_but_only_with_a_search_path() {
    let dir = TestDir::new();
    let name = dir.write("elsewhere", b"x");
    let open = || fio_check_file_exists(&name, Subdirectory::SAVE_DIR);
    {
        let _paths = TestSearchPaths::new(&[&dir]);
        assert!(open());
        // The way out of a tar's name ends the whole search, the bare name included.
        let mut parent = Vec::from(&b".."[..]);
        parent.push(PATHSEPCHAR);
        parent.extend_from_slice(&name);
        assert!(!fio_check_file_exists(&parent, Subdirectory::SAVE_DIR));
    }
    let _paths = TestSearchPaths::new(&[]);
    assert!(!open());
    assert!(!fio_check_file_exists(&name, Subdirectory::NO_DIRECTORY));
}

#[test]
fn names_in_tars_drop_single_dots_and_resolve_double_ones() {
    for (name, expected) in [
        ("A.tar/B", Some("a.tar/b")),
        ("a/./b", Some("a/b")),
        ("a/b/../c", Some("a/c")),
        ("a/../b", None),
        ("..", None),
        ("a//b", Some("a//b")),
        ("a/b/", Some("a/b")),
        ("", Some("")),
    ] {
        let name: Vec<u8> = with_pathsep(name).collect();
        let expected: Option<Vec<u8>> = expected.map(|name| with_pathsep(name).collect());
        assert_eq!(resolve_tar_name(&name), expected);
    }
}

/// Only the part after the search path is lowered, and only where file names have a case.
#[cfg(not(windows))]
#[test]
fn a_failed_name_is_tried_in_lower_case() {
    let dir = TestDir::new();
    dir.write("Upper/save/name", b"x");
    let mut path = dir.name("Upper");
    let _paths = TestSearchPaths::new(&[&dir]);
    append_path_separator(&mut path);
    set_searchpath(Searchpath::SP_WORKING_DIR, path.clone());
    assert_eq!(
        contents("NAME", Subdirectory::SAVE_DIR).as_deref(),
        Some("x")
    );
    let found = fio_find_full_path(Subdirectory::SAVE_DIR, b"NAME");
    assert_eq!(found, [path.as_slice(), b"save/name"].concat());
    assert_eq!(fio_find_full_path(Subdirectory::SAVE_DIR, b"other"), b"");
}

#[test]
fn directories_have_the_separator_of_the_platform() {
    let dir = TestDir::new();
    let _paths = TestSearchPaths::new(&[&dir]);
    let mut expected = dir.path().join("ai").join("library").into_os_string();
    expected.push(std::path::MAIN_SEPARATOR_STR);
    assert_eq!(
        fio_get_directory(Searchpath::SP_WORKING_DIR, Subdirectory::AI_LIBRARY_DIR),
        crate::stdio::fs2ottd(&expected)
    );
}

#[test]
fn remove_takes_files_and_empty_directories() {
    let dir = TestDir::new();
    let file = dir.write("full/file", b"");
    assert!(!fio_remove(&dir.name("full")));
    assert!(fio_remove(&file));
    assert!(!fio_remove(&file));
    assert!(fio_remove(&dir.name("full")));
}

#[test]
#[expect(unsafe_code, reason = "gives the read a live buffer")]
fn a_file_loads_unless_it_is_empty_or_too_long() {
    let dir = TestDir::new();
    let load = |name: &[u8], maxsize| {
        let mut memory = Vec::new();
        // SAFETY: The buffer has the length asked for and lives past the read.
        let length = unsafe {
            read_file_to_mem(name, maxsize, |length| {
                memory.resize(length, 0);
                memory.as_mut_ptr()
            })
        };
        length.map(|_| memory)
    };
    let name = dir.write("four", b"four");
    assert_eq!(load(&name, 4).as_deref(), Some(&b"four"[..]));
    assert_eq!(load(&name, 3), None);
    assert_eq!(load(&dir.write("empty", b""), 4), None);
    assert_eq!(load(&dir.name("missing"), 4), None);
}

#[test]
fn a_filename_loses_the_characters_no_system_allows() {
    let mut name = b"a:b\\c*d?e/f<g>h|i\"j.k".to_vec();
    sanitize_filename(&mut name);
    assert_eq!(name, b"a_b_c_d_e_f_g_h_i_j.k");
}
