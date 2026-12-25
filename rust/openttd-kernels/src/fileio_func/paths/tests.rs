/* This file is part of OpenTTD and is licensed under the GNU General Public License version 2. */
//! Tests of the search paths' order and of the folder of a configuration file.

use super::*;
use crate::fileio_func::DO_SCAN_WORKING_DIRECTORY;
use crate::fileio_func::fixture::TestSearchPaths;

/// `_valid_searchpaths` for the given paths, by their text.
#[expect(unsafe_code, reason = "a store to the static of one test's process")]
fn valid(paths: &[(Searchpath, &str)], scan: bool, only_local_path: bool) -> Vec<Searchpath> {
    let _paths = TestSearchPaths::new(&[]);
    // SAFETY: Each test has a process of its own, and one thread of it uses the statics.
    unsafe { *DO_SCAN_WORKING_DIRECTORY.get() = scan };
    for &(sp, path) in paths {
        set_searchpath(sp, path.as_bytes().to_vec());
    }
    fill_valid_search_paths(only_local_path);
    valid_searchpaths().collect()
}

#[test]
fn valid_paths_keep_their_order_and_the_first_of_equal_ones() {
    use Searchpath as Sp;
    let paths = [
        (Sp::SP_WORKING_DIR, "w"),
        (Sp::SP_PERSONAL_DIR, "p"),
        (Sp::SP_BINARY_DIR, "w"),
        (Sp::SP_INSTALLATION_DIR, "i"),
        (Sp::SP_AUTODOWNLOAD_DIR, "a"),
    ];
    let (working, personal, binary) = (Sp::SP_WORKING_DIR, Sp::SP_PERSONAL_DIR, Sp::SP_BINARY_DIR);
    let (installation, autodownload) = (Sp::SP_INSTALLATION_DIR, Sp::SP_AUTODOWNLOAD_DIR);
    assert_eq!(
        valid(&paths, true, false),
        [working, personal, installation, autodownload]
    );
    assert_eq!(valid(&paths, true, true), [working, autodownload]);
    // A working directory that is not scanned gives way to its equal...
    assert_eq!(
        valid(&paths, false, false),
        [personal, binary, installation, autodownload]
    );
    // ... and is first where it has none.
    assert_eq!(valid(&paths[..2], false, false), [working, personal]);
    assert_eq!(valid(&paths[..1], false, true), [working]);
}

/// The answers are those of `weakly_canonical(path).parent_path()` in libstdc++ 13, run over
/// the same folders; `<D>` is the folder of the test.
#[cfg(unix)]
#[test]
fn the_folder_of_a_configuration_file_is_resolved_as_far_as_it_exists() {
    let dir = crate::test_kit::TestDir::new();
    let real = std::fs::canonicalize(dir.path()).expect("the folder");
    let real = real.to_str().expect("text");
    std::fs::create_dir_all(dir.path().join("real/sub")).expect("folders");
    std::os::unix::fs::symlink("real", dir.path().join("link")).expect("a link");
    for (path, expected) in [
        ("none/x.cfg", "none"),
        ("none/../x.cfg", ""),
        ("none/", "none"),
        ("none/a/../b/x.cfg", "none/b"),
        ("none/a/..", "none"),
        ("none/a/../", "none"),
        ("none/..", ""),
        ("none/../..", ""),
        ("none//a//x.cfg", "none/a"),
        ("none/./x.cfg", "none"),
        ("none/../../x.cfg", ".."),
        ("none/.", "none"),
        ("/none/../../x.cfg", "/"),
        ("/none/..", "/"),
        ("/x.cfg", "/"),
        ("/", "/"),
        ("<D>/x.cfg", "<D>"),
        ("<D>/./x.cfg", "<D>"),
        ("<D>/real/", "<D>"),
        ("<D>/real/x.cfg", "<D>/real"),
        ("<D>/link/x.cfg", "<D>/real"),
        ("<D>/link/../x.cfg", "<D>"),
        ("<D>/real/../none/x.cfg", "<D>/none"),
        ("<D>/real/none/../..", "<D>"),
        ("<D>/real/./sub/..", "<D>"),
    ] {
        let name = path.replace("<D>", real);
        let parent = unix::weakly_canonical_parent(std::path::Path::new(&name)).expect("a path");
        let parent = String::from_utf8(parent).expect("text");
        assert_eq!(parent, expected.replace("<D>", real), "{path}");
    }
    std::os::unix::fs::symlink("loop", dir.path().join("loop")).expect("a link");
    let error = unix::weakly_canonical_parent(&dir.path().join("loop/x.cfg"));
    assert_eq!(
        error.expect_err("a link to itself").raw_os_error(),
        Some(libc::ELOOP)
    );
}
